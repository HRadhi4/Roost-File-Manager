//! Settings, people and the activity log (admins), plus drawing previews.
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::{Level, Settings};
use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::header;
use axum::response::Response;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

fn admin(u: &User) -> ApiResult<()> {
    if u.admin { Ok(()) } else { Err(ApiError::forbidden("Only an admin can change this.")) }
}

pub async fn get_settings(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    admin(&user)?;
    let roots: Vec<Value> = app.cfg.roots.iter().map(|r| json!({"id": r.id, "label": r.label, "writable": r.writable, "enabled": app.root_enabled(&r.id)})).collect();
    let users = app.ha.users(user.token.as_deref()).await.unwrap_or_default();
    // FTP has its own card and its own checks; its password code never leaves the App.
    let mut settings = serde_json::to_value(app.settings.get()).unwrap_or_default();
    if let Some(o) = settings.as_object_mut() {
        o.remove("ftp");
    }
    Ok(Json(json!({"settings": settings, "roots": roots, "users": users, "me": user.id})))
}

pub async fn set_settings(State(app): State<Arc<App>>, user: User, Json(mut s): Json<Settings>) -> ApiResult<Json<Value>> {
    admin(&user)?;
    s.bin_days = s.bin_days.clamp(1, 365);
    s.protected.retain(|p| !p.trim().is_empty() && p.len() < 200);
    // The default protections can't be removed by accident.
    for d in crate::settings::DEFAULT_PROTECTED {
        if !s.protected.iter().any(|p| p == d) {
            s.protected.push(d.to_string());
        }
    }
    s.share_address = s.share_address.trim().trim_end_matches('/').to_string();
    if !s.share_address.is_empty() && !(s.share_address.starts_with("https://") || s.share_address.starts_with("http://")) {
        return Err(ApiError::bad("The share address must start with https://"));
    }
    // An admin can't lock themself out of a place by mistake: admins always have full access.
    for a in s.access.values_mut() {
        a.roots.retain(|k, _| app.cfg.root(k).is_some());
        if let Some(l) = a.roots.get_mut("config") {
            // Config holds the house's keys; others may at most look.
            *l = (*l).min(Level::View);
        }
    }
    // Watched folders must be real folders the admin can see; at most 20.
    s.watch.retain(|v| app.check(&user, v, Level::View).map(|r| r.full.is_dir()).unwrap_or(false));
    s.watch.dedup();
    s.watch.truncate(20);
    // FTP settings only change through their own card (with its checks), never from here.
    app.settings.update(|cur| {
        s.ftp = cur.ftp.clone();
        *cur = s
    })?;
    app.log(&user, "change settings", "", "");
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct ActQ {
    #[serde(default = "hundred")]
    limit: usize,
}
fn hundred() -> usize { 200 }

pub async fn activity(State(app): State<Arc<App>>, user: User, Query(q): Query<ActQ>) -> ApiResult<Json<Value>> {
    admin(&user)?;
    let text = std::fs::read_to_string(app.data("activity.log")).unwrap_or_default();
    let mut lines: Vec<Value> = text.lines().rev().take(q.limit.min(2000)).filter_map(|l| serde_json::from_str(l).ok()).collect();
    if lines.len() < q.limit {
        let old = std::fs::read_to_string(app.data("activity.1.log")).unwrap_or_default();
        lines.extend(old.lines().rev().take(q.limit - lines.len()).filter_map(|l| serde_json::from_str(l).ok()));
    }
    Ok(Json(json!({"entries": lines})))
}

/// The small picture AutoCAD saves inside every DWG (from version 2004), shown as a preview.
pub async fn dwg_preview(State(app): State<Arc<App>>, user: User, Query(q): Query<crate::fsops::PathQ>) -> ApiResult<Response> {
    let r = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &r)?;
    let full = r.full.clone();
    let (bytes, ctype) = tokio::task::spawn_blocking(move || dwg_image(&full))
        .await
        .map_err(|_| ApiError::internal("Reading stopped."))?
        .ok_or_else(|| ApiError::not_found("This drawing has no saved preview. Save it again in AutoCAD to add one."))?;
    let mut res = Response::new(Body::from(bytes));
    res.headers_mut().insert(header::CONTENT_TYPE, ctype.parse().unwrap());
    Ok(res)
}

fn dwg_image(p: &std::path::Path) -> Option<(Vec<u8>, &'static str)> {
    let mut f = std::fs::File::open(p).ok()?;
    let mut head = [0u8; 0x11];
    f.read_exact(&mut head).ok()?;
    if &head[0..2] != b"AC" {
        return None;
    }
    let at = u32::from_le_bytes(head[0x0D..0x11].try_into().ok()?) as u64;
    f.seek(SeekFrom::Start(at + 16)).ok()?; // after the 16-byte start marker
    let mut b = [0u8; 5];
    f.read_exact(&mut b).ok()?;
    let count = b[4] as usize;
    let mut best: Option<(u8, u32, u32)> = None;
    for _ in 0..count.min(8) {
        let mut e = [0u8; 9];
        f.read_exact(&mut e).ok()?;
        let code = e[0];
        let start = u32::from_le_bytes(e[1..5].try_into().ok()?);
        let size = u32::from_le_bytes(e[5..9].try_into().ok()?);
        if (code == 6 || code == 2) && size > 0 && size < 20_000_000 && best.map(|b| b.0 != 6).unwrap_or(true) {
            best = Some((code, start, size));
        }
    }
    let (code, start, size) = best?;
    f.seek(SeekFrom::Start(start as u64)).ok()?;
    let mut data = vec![0u8; size as usize];
    f.read_exact(&mut data).ok()?;
    if code == 6 {
        return Some((data, "image/png"));
    }
    // A bare Windows bitmap: add the 14-byte file header so browsers can show it.
    let hdr_size = u32::from_le_bytes(data.get(0..4)?.try_into().ok()?);
    let bits = u16::from_le_bytes(data.get(14..16)?.try_into().ok()?);
    let colors = u32::from_le_bytes(data.get(32..36)?.try_into().ok()?);
    let pal = if bits <= 8 { (if colors == 0 { 1u32 << bits } else { colors }) * 4 } else { 0 };
    let off = 14 + hdr_size + pal;
    let mut out = Vec::with_capacity(data.len() + 14);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&((data.len() as u32 + 14).to_le_bytes()));
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&off.to_le_bytes());
    out.extend_from_slice(&data);
    Some((out, "image/bmp"))
}

/// Speakers in Home Assistant.
pub async fn speakers(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    let all = app.ha.entities(user.token.as_deref()).await.unwrap_or_default();
    let list: Vec<_> = all.into_iter().filter(|e| e.id.starts_with("media_player.")).collect();
    Ok(Json(json!({"speakers": list})))
}

#[derive(Deserialize)]
pub struct SpeakerQ {
    path: String,
    entity_id: String,
}

/// Play a sound from Media on a speaker, through Home Assistant's own media library.
pub async fn speaker(State(app): State<Arc<App>>, user: User, Json(q): Json<SpeakerQ>) -> ApiResult<Json<Value>> {
    let r = app.check(&user, &q.path, Level::View)?;
    if r.root.id != "media" {
        return Err(ApiError::bad("Move it into Media to play it on a speaker."));
    }
    if !q.entity_id.starts_with("media_player.") || !q.entity_id[13..].chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(ApiError::bad("Choose a speaker."));
    }
    let id = format!("media-source://media_source/local/{}", r.rel.split('/').map(|p| urlencoding::encode(p).into_owned()).collect::<Vec<_>>().join("/"));
    let mime = mime_guess::from_path(&r.full).first_or_octet_stream().essence_str().to_string();
    app.ha
        .call_service("media_player", "play_media", json!({"entity_id": q.entity_id, "media_content_id": id, "media_content_type": mime}), user.token.as_deref())
        .await
        .map_err(|_| ApiError::internal("Home Assistant couldn't play it on that speaker."))?;
    app.log(&user, "play on speaker", &r.vpath(), &q.entity_id);
    Ok(Json(json!({"ok": true})))
}
