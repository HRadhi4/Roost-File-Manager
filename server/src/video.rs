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
const FORMATS: &str = "matroska,webm,mov,mp4,m4a,3gp,3g2,mj2,avi,asf,mpeg,mpegts,mpegvideo,flv,ogg,h264,hevc,m4v,rm,dv,nut,wav,mp3,aac";
const SAFE: [&str; 4] = ["-protocol_whitelist", "file", "-format_whitelist", FORMATS];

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
