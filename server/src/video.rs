//! Videos the browser can't play by itself (MKV, AVI, WMV, HEVC, old codecs…): FFmpeg turns them into
//! H.264 + AAC on the fly, streamed as fragmented MP4, from any point in the video.
//! FFmpeg is a separate program (LGPL/GPL) run as its own process: the file is passed as one argument
//! (never through a shell), only that file is read, at most two videos are converted at once, and the
//! conversion stops the moment the viewer closes or jumps elsewhere.
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use axum::body::{Body, Bytes};
use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::Response;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::{Arc, OnceLock};
use tokio::io::AsyncReadExt;
use tokio::process::Command;
use tokio::sync::Semaphore;

fn tool(var: &str, name: &str) -> Option<PathBuf> {
    if let Ok(p) = std::env::var(var) {
        let p = PathBuf::from(p);
        return p.is_file().then_some(p);
    }
    ["/usr/bin", "/usr/local/bin"].iter().map(|d| PathBuf::from(d).join(name)).find(|p| p.is_file())
}
fn ffmpeg() -> Option<PathBuf> { tool("RFM_FFMPEG", "ffmpeg") }
fn ffprobe() -> Option<PathBuf> { tool("RFM_FFPROBE", "ffprobe") }

/// Only real video containers may be opened, and only as a local file: a "video" that is really a playlist
/// (HLS, concat…) could otherwise make FFmpeg read other files or reach the network.
const FORMATS: &str = "matroska,webm,mov,mp4,m4a,3gp,3g2,mj2,avi,asf,mpeg,mpegts,mpegvideo,flv,ogg,h264,hevc,m4v,rm,dv,nut,wav,mp3,aac,flac,srt,ass,webvtt";
const SAFE: [&str; 4] = ["-protocol_whitelist", "file", "-format_whitelist", FORMATS];

/// Pictures (song covers, video stills) have their own two places, so they never wait for playing videos.
fn still_slots() -> Arc<Semaphore> {
    static S: OnceLock<Arc<Semaphore>> = OnceLock::new();
    S.get_or_init(|| Arc::new(Semaphore::new(2))).clone()
}

fn slots() -> Arc<Semaphore> {
    static S: OnceLock<Arc<Semaphore>> = OnceLock::new();
    S.get_or_init(|| Arc::new(Semaphore::new(2))).clone()
}

#[derive(Deserialize)]
pub struct InfoQ {
    path: String,
}

/// What is inside a video: length, picture size and codecs. `can_convert` says whether this App can play
/// it through FFmpeg when the browser can't.
pub async fn info(State(app): State<Arc<App>>, user: User, Query(q): Query<InfoQ>) -> ApiResult<Json<Value>> {
    let r = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &r)?;
    if !std::fs::metadata(&r.full)?.is_file() {
        return Err(ApiError::bad("That is a folder."));
    }
    let can_convert = ffmpeg().is_some();
    let Some(probe) = ffprobe() else {
        return Ok(Json(json!({ "can_convert": can_convert, "probed": false })));
    };
    let out = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        Command::new(probe)
            .args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"])
            .args(SAFE)
            .arg(format!("file:{}", r.full.display()))
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| ApiError::bad("This video took too long to read."))?
    .map_err(|_| ApiError::internal("Couldn't read this video."))?;
    let v: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
    let streams = v["streams"].as_array().cloned().unwrap_or_default();
    let first = |kind: &str| streams.iter().find(|s| s["codec_type"] == kind && s["disposition"]["attached_pic"] != 1).cloned();
    let video = first("video");
    let audio = first("audio");
    let duration = v["format"]["duration"].as_str().and_then(|d| d.parse::<f64>().ok()).unwrap_or(0.0);
    Ok(Json(json!({
        "can_convert": can_convert,
        "probed": true,
        "duration": duration,
        "container": v["format"]["format_name"],
        "video": video.as_ref().map(|s| s["codec_name"].clone()),
        "pix_fmt": video.as_ref().map(|s| s["pix_fmt"].clone()),
        "width": video.as_ref().map(|s| s["width"].clone()),
        "height": video.as_ref().map(|s| s["height"].clone()),
        "audio": audio.as_ref().map(|s| s["codec_name"].clone()),
    })))
}

#[derive(Deserialize)]
pub struct StreamQ {
    path: String,
    #[serde(default)]
    start: f64,
    /// Picture height: 480, 720 or 1080 (smaller is lighter on the Home Assistant machine).
    #[serde(default = "h720")]
    h: u32,
    /// Keep the picture as it is when it is already H.264 (only the sound and box change). Much lighter.
    #[serde(default)]
    copy: bool,
}
fn h720() -> u32 { 720 }

pub async fn stream(State(app): State<Arc<App>>, user: User, Query(q): Query<StreamQ>) -> ApiResult<Response> {
    let r = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &r)?;
    if !std::fs::metadata(&r.full)?.is_file() {
        return Err(ApiError::bad("That is a folder."));
    }
    let Some(bin) = ffmpeg() else {
        return Err(ApiError::new(StatusCode::NOT_IMPLEMENTED, "This video can't be played here."));
    };
    let permit = slots()
        .try_acquire_owned()
        .map_err(|_| ApiError::new(StatusCode::TOO_MANY_REQUESTS, "Two videos are already playing. Close one and try again."))?;
    let start = if q.start.is_finite() { q.start.clamp(0.0, 1.0e7) } else { 0.0 };
    let height = match q.h { 0..=480 => 480, 481..=720 => 720, _ => 1080 };
    let mut cmd = Command::new(bin);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
    if start > 0.0 {
        cmd.args(["-ss", &format!("{start:.3}")]);
    }
    cmd.args(SAFE);
    cmd.arg("-i").arg(format!("file:{}", r.full.display()));
    cmd.args(["-map", "0:v:0", "-map", "0:a:0?", "-sn", "-dn"]);
    if q.copy {
        cmd.args(["-c:v", "copy"]);
    } else {
        cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-pix_fmt", "yuv420p", "-profile:v", "high", "-g", "60"]);
        cmd.args(["-vf", &format!("scale=-2:'min({height},ih)'")]);
    }
    cmd.args(["-c:a", "aac", "-b:a", "160k", "-ac", "2"]);
    cmd.args(["-movflags", "frag_keyframe+empty_moov+default_base_moof", "-f", "mp4", "pipe:1"]);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).kill_on_drop(true);
    let mut child = cmd.spawn().map_err(|_| ApiError::internal("Couldn't start playing this video."))?;
    let out = child.stdout.take().ok_or_else(|| ApiError::internal("Couldn't start playing this video."))?;
    app.log(&user, "play", &r.vpath(), if q.copy { "converted sound" } else { "converted" });
    // The child and the slot live as long as the stream: closing the video stops FFmpeg at once.
    let body = futures_util::stream::unfold((out, child, permit), |(mut out, child, permit)| async move {
        let mut buf = vec![0u8; 64 * 1024];
        match out.read(&mut buf).await {
            Ok(0) | Err(_) => None,
            Ok(n) => {
                buf.truncate(n);
                Some((Ok::<Bytes, std::io::Error>(Bytes::from(buf)), (out, child, permit)))
            }
        }
    });
    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "video/mp4")
        .header(header::CACHE_CONTROL, "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(Body::from_stream(body))
        .unwrap())
}

// ---------- subtitles ----------

const TEXT_SUBS: [&str; 6] = ["subrip", "ass", "ssa", "webvtt", "mov_text", "text"];
const SUB_EXT: [&str; 4] = ["srt", "vtt", "ass", "ssa"];

async fn probe_json(path: &std::path::Path) -> Option<Value> {
    let probe = ffprobe()?;
    let out = tokio::time::timeout(
        std::time::Duration::from_secs(20),
        Command::new(probe)
            .args(["-v", "error", "-print_format", "json", "-show_streams"])
            .args(SAFE)
            .arg(format!("file:{}", path.display()))
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    serde_json::from_slice(&out.stdout).ok()
}

/// The subtitles a video has: text tracks inside it, and files beside it with the same name (.srt, .vtt, .ass).
pub async fn subs(State(app): State<Arc<App>>, user: User, Query(q): Query<InfoQ>) -> ApiResult<Json<Value>> {
    let r = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &r)?;
    let mut tracks = Vec::new();
    if let Some(v) = probe_json(&r.full).await {
        let mut n = 0;
        for s in v["streams"].as_array().cloned().unwrap_or_default() {
            if s["codec_type"] != "subtitle" {
                continue;
            }
            let codec = s["codec_name"].as_str().unwrap_or("");
            if TEXT_SUBS.contains(&codec) {
                let lang = s["tags"]["language"].as_str().unwrap_or("").to_string();
                let title = s["tags"]["title"].as_str().unwrap_or("").to_string();
                tracks.push(json!({ "id": format!("in:{n}"), "lang": lang, "label": if title.is_empty() { lang.clone() } else { title } }));
            }
            n += 1;
        }
    }
    // Files beside it: "Film.srt", "Film.en.srt", "Film.Arabic.vtt"…
    let stem = r.full.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    if let (Some(dir), false) = (r.full.parent(), stem.is_empty()) {
        if let Ok(rd) = std::fs::read_dir(dir) {
            let mut found: Vec<String> = rd
                .flatten()
                .filter(|e| e.path().is_file())
                .map(|e| e.file_name().to_string_lossy().to_string())
                .filter(|n| n.starts_with(&stem) && n != &r.name() && SUB_EXT.iter().any(|x| n.to_lowercase().ends_with(&format!(".{x}"))))
                .collect();
            found.sort();
            for n in found.into_iter().take(20) {
                let vpath = format!("{}/{}", r.vpath().rsplit_once('/').map(|x| x.0).unwrap_or(""), n);
                let Ok(sr) = app.check(&user, &vpath, Level::View) else { continue };
                if app.is_protected(&sr) {
                    continue;
                }
                let middle = n[stem.len()..].trim_start_matches('.').rsplit_once('.').map(|x| x.0.to_string()).unwrap_or_default();
                tracks.push(json!({ "id": format!("file:{n}"), "lang": middle, "label": if middle.is_empty() { n.clone() } else { middle.clone() } }));
            }
        }
    }
    Ok(Json(json!({ "tracks": tracks })))
}

#[derive(Deserialize)]
pub struct SubQ {
    path: String,
    id: String,
    #[serde(default)]
    start: f64,
}

/// One subtitle track as WebVTT, from `start` seconds (so it lines up with a converted video).
pub async fn sub(State(app): State<Arc<App>>, user: User, Query(q): Query<SubQ>) -> ApiResult<Response> {
    let r = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &r)?;
    let Some(bin) = ffmpeg() else {
        return Err(ApiError::new(StatusCode::NOT_IMPLEMENTED, "Subtitles can't be shown here."));
    };
    let (input, map) = if let Some(n) = q.id.strip_prefix("in:") {
        let n: u32 = n.parse().map_err(|_| ApiError::bad("No such subtitles."))?;
        (r.full.clone(), format!("0:s:{n}"))
    } else if let Some(name) = q.id.strip_prefix("file:") {
        if name.contains('/') || name.contains('\\') || name.starts_with('.') || !SUB_EXT.iter().any(|x| name.to_lowercase().ends_with(&format!(".{x}"))) {
            return Err(ApiError::bad("No such subtitles."));
        }
        let vpath = format!("{}/{}", r.vpath().rsplit_once('/').map(|x| x.0).unwrap_or(""), name);
        let sr = app.check(&user, &vpath, Level::View)?;
        app.require_open(&user, &sr)?;
        (sr.full, "0:s:0".to_string())
    } else {
        return Err(ApiError::bad("No such subtitles."));
    };
    let start = if q.start.is_finite() { q.start.clamp(0.0, 1.0e7) } else { 0.0 };
    let mut cmd = Command::new(bin);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"]);
    if start > 0.0 {
        cmd.args(["-ss", &format!("{start:.3}")]);
    }
    cmd.args(SAFE).arg("-i").arg(format!("file:{}", input.display()));
    cmd.args(["-map", &map, "-f", "webvtt", "pipe:1"]);
    cmd.stdin(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
    let out = tokio::time::timeout(std::time::Duration::from_secs(60), cmd.output())
        .await
        .map_err(|_| ApiError::bad("These subtitles took too long to read."))?
        .map_err(|_| ApiError::internal("Couldn't read these subtitles."))?;
    if !out.status.success() || out.stdout.len() > 20_000_000 {
        return Err(ApiError::bad("Couldn't read these subtitles."));
    }
    Ok(Response::builder()
        .header(header::CONTENT_TYPE, "text/vtt; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header("X-Content-Type-Options", "nosniff")
        .body(Body::from(out.stdout))
        .unwrap())
}

// ---------- stills: a video's picture, or a song's cover ----------

#[derive(Deserialize)]
pub struct StillQ {
    path: String,
    /// Seconds into the video; leave out for a picture from a tenth of the way in (or a song's cover).
    at: Option<f64>,
    #[serde(default = "w480")]
    w: u32,
}
fn w480() -> u32 { 480 }

pub async fn still(State(app): State<Arc<App>>, user: User, Query(q): Query<StillQ>, h: axum::http::HeaderMap) -> ApiResult<Response> {
    let r = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &r)?;
    let m = std::fs::metadata(&r.full)?;
    if !m.is_file() {
        return Err(ApiError::bad("That is a folder."));
    }
    let Some(bin) = ffmpeg() else {
        return Err(ApiError::new(StatusCode::NOT_IMPLEMENTED, "No preview for this file."));
    };
    let w = q.w.clamp(64, 3840);
    let at = q.at.filter(|a| a.is_finite()).map(|a| a.clamp(0.0, 1.0e7));
    let key = blake3::hash(format!("still|{}|{}|{}|{}|{:?}", r.full.display(), crate::util::mtime(&m), m.len(), w, at.map(|a| (a * 10.0).round() as i64)).as_bytes()).to_hex().to_string();
    let out = app.data("thumbs").join(&key[..2]).join(format!("{key}.jpg"));
    if !out.exists() {
        let permit = still_slots().acquire_owned().await.map_err(|_| ApiError::internal("Preview stopped."))?;
        let seek = match at {
            Some(a) => a,
            None => {
                let v = probe_json(&r.full).await.unwrap_or(Value::Null);
                let streams = v["streams"].as_array().cloned().unwrap_or_default();
                // A song's cover is a single picture at the start; a video gets a picture from a tenth of the way in.
                if streams.iter().any(|x| x["codec_type"] == "video" && x["disposition"]["attached_pic"] == 1) {
                    0.0
                } else {
                    let d = streams.iter().find_map(|x| x["duration"].as_str().and_then(|d| d.parse::<f64>().ok())).unwrap_or(0.0);
                    (d * 0.1).min(30.0)
                }
            }
        };
        std::fs::create_dir_all(out.parent().unwrap())?;
        let tmp = out.with_extension("tmp.jpg");
        let mut cmd = Command::new(bin);
        cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
        if seek > 0.0 {
            cmd.args(["-ss", &format!("{seek:.3}")]);
        }
        cmd.args(SAFE).arg("-i").arg(format!("file:{}", r.full.display()));
        cmd.args(["-map", "0:v:0", "-frames:v", "1", "-vf", &format!("scale='min({w},iw)':-2"), "-q:v", "4", "-f", "image2", "-c:v", "mjpeg"]);
        cmd.arg(&tmp).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).kill_on_drop(true);
        let ok = tokio::time::timeout(std::time::Duration::from_secs(40), cmd.status()).await.ok().and_then(|s| s.ok()).map(|s| s.success()).unwrap_or(false);
        drop(permit);
        if !ok || !tmp.exists() {
            let _ = std::fs::remove_file(&tmp);
            return Err(ApiError::bad("No preview for this file."));
        }
        std::fs::rename(&tmp, &out)?;
    }
    let mut res = crate::serve::file(&out, "still.jpg", false, &h).await?;
    res.headers_mut().insert(header::CACHE_CONTROL, "private, max-age=86400".parse().unwrap());
    Ok(res)
}
