//! Playing a photo, video or song on a TV or speaker. The TV has no sign-in, so it gets an address made for that one
//! file: long, impossible to guess, and gone after six hours. The companion integration hands the file on from Home
//! Assistant's own address, which every TV and speaker in the home already reaches.
use crate::app::{App, Resolved, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use crate::util;
use axum::extract::{Path as UrlPath, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const LASTS: Duration = Duration::from_secs(6 * 3600);
const MOST: usize = 200;

struct Ticket {
    user: User,
    path: String,
    until: Instant,
}

#[derive(Default)]
pub struct Casts {
    tickets: Mutex<HashMap<String, Ticket>>,
    /// Home Assistant's address, as the integration told it, and when.
    base: Mutex<Option<(String, Instant)>>,
    /// What the integration can do for share links, and the address that works from outside (if there is one).
    share: Mutex<Option<(Option<String>, Instant)>>,
}

impl Casts {
    /// The integration says where Home Assistant can be reached each time it asks for news.
    pub fn heard(&self, h: &HeaderMap) {
        let address = |name: &str| {
            let b = h.get(name).and_then(|v| v.to_str().ok())?;
            (b.len() < 300 && (b.starts_with("http://") || b.starts_with("https://"))).then(|| b.trim_end_matches('/').to_string())
        };
        if let Some(b) = address("x-roost-base") {
            *self.base.lock().unwrap() = Some((b, Instant::now()));
        }
        // An older integration doesn't know about share links and doesn't say so.
        *self.share.lock().unwrap() = h.contains_key("x-roost-share").then(|| (address("x-roost-outside"), Instant::now()));
    }

    /// Can Home Assistant hand on share links, and at which outside address? None: not connected, or too old.
    pub fn shares(&self) -> Option<Option<String>> {
        self.share.lock().unwrap().as_ref().filter(|(_, at)| at.elapsed() < Duration::from_secs(180)).map(|(b, _)| b.clone())
    }

    pub fn base(&self) -> Option<String> {
        self.base.lock().unwrap().as_ref().filter(|(_, at)| at.elapsed() < Duration::from_secs(180)).map(|(b, _)| b.clone())
    }

    /// A new address for one file, as the part after Home Assistant's own address.
    fn issue(&self, user: &User, r: &Resolved) -> String {
        let t = util::random_id(32);
        let mut m = self.tickets.lock().unwrap();
        m.retain(|_, x| x.until > Instant::now());
        if m.len() >= MOST {
            if let Some(k) = m.iter().min_by_key(|(_, x)| x.until).map(|(k, _)| k.clone()) {
                m.remove(&k);
            }
        }
        // The sign-in itself is not kept, only who it was.
        m.insert(t.clone(), Ticket { user: User { token: None, ..user.clone() }, path: r.vpath(), until: Instant::now() + LASTS });
        format!("/api/roost_file_manager/cast/{t}/{}", urlencoding::encode(&r.name()))
    }
}

/// Only photos, videos and sounds can be played, and only by someone who may open them.
fn playable(app: &App, user: &User, path: &str) -> ApiResult<Resolved> {
    let r = app.check(user, path, Level::View)?;
    app.require_open(user, &r)?;
    if !r.full.is_file() || !matches!(util::kind_of(&r.name(), false), "image" | "video" | "sound") {
        return Err(ApiError::bad("Only photos, videos and sounds can be played."));
    }
    Ok(r)
}

fn player(id: &str) -> ApiResult<()> {
    if !id.starts_with("media_player.") || !id[13..].chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(ApiError::bad("Choose a TV or speaker."));
    }
    Ok(())
}

/// The TVs and speakers in Home Assistant that can play a file.
pub async fn players(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    let list = app.ha.players(user.token.as_deref()).await.unwrap_or_default();
    Ok(Json(json!({"players": list, "link": app.casts.base().is_some()})))
}

#[derive(Deserialize)]
pub struct CastQ {
    path: String,
    entity_id: String,
}

pub async fn play(State(app): State<Arc<App>>, user: User, Json(q): Json<CastQ>) -> ApiResult<Json<Value>> {
    player(&q.entity_id)?;
    let r = playable(&app, &user, &q.path)?;
    let id = if let Some(base) = app.casts.base() {
        format!("{base}{}", app.casts.issue(&user, &r))
    } else if r.root.id == "media" {
        // Without the integration, Home Assistant can still play what is in its own Media folder.
        format!("media-source://media_source/local/{}", r.rel.split('/').map(|p| urlencoding::encode(p).into_owned()).collect::<Vec<_>>().join("/"))
    } else {
        return Err(ApiError::bad("To play this on a TV, add the Roost File Manager integration, or move the file into Media."));
    };
    let mime = mime_guess::from_path(&r.full).first_or_octet_stream().essence_str().to_string();
    app.ha
        .call_service("media_player", "play_media", json!({"entity_id": q.entity_id, "media_content_id": id, "media_content_type": mime}), user.token.as_deref())
        .await
        .map_err(|_| ApiError::internal("That TV or speaker couldn't play this file."))?;
    app.log(&user, "play on speaker", &r.vpath(), &q.entity_id);
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct StopQ {
    entity_id: String,
}

pub async fn stop(State(app): State<Arc<App>>, user: User, Json(q): Json<StopQ>) -> ApiResult<Json<Value>> {
    player(&q.entity_id)?;
    app.ha
        .call_service("media_player", "media_stop", json!({"entity_id": q.entity_id}), user.token.as_deref())
        .await
        .map_err(|_| ApiError::internal("That TV or speaker didn't answer."))?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct LinkQ {
    path: String,
}

/// For AirPlay and Google Cast from the browser itself: the TV fetches the file, and has no sign-in either.
pub async fn link(State(app): State<Arc<App>>, user: User, Json(q): Json<LinkQ>) -> ApiResult<Json<Value>> {
    let r = playable(&app, &user, &q.path)?;
    if app.casts.base().is_none() {
        return Ok(Json(json!({"url": null})));
    }
    Ok(Json(json!({"url": app.casts.issue(&user, &r)})))
}

/// The file behind one address, for the integration only. Asked again every time: is it still allowed?
pub async fn fetch(State(app): State<Arc<App>>, user: User, UrlPath(ticket): UrlPath<String>, h: HeaderMap) -> ApiResult<Response> {
    if user.id != "automation" {
        return Err(ApiError::forbidden("Only Home Assistant can ask this."));
    }
    let gone = || ApiError::not_found("That file isn't there any more.");
    let (who, path) = {
        let m = app.casts.tickets.lock().unwrap();
        let t = m.get(&ticket).filter(|t| t.until > Instant::now()).ok_or_else(gone)?;
        (t.user.clone(), t.path.clone())
    };
    let r = app.check(&who, &path, Level::View).map_err(|_| gone())?;
    if !r.full.is_file() || app.is_protected(&r) {
        return Err(gone());
    }
    crate::serve::file(&r.full, &r.name(), false, &h).await
}
