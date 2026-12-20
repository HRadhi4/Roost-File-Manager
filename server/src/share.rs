//! Share links: one file (or a folder as a ZIP) for someone outside, for a set time, optionally with
//! a 4-number PIN. Only a fingerprint of the link is stored; five wrong PINs stop the link.
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use crate::util;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::{Form, Path as AxPath, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Share {
    pub id: String,
    pub token_hash: String,
    pub path: String,
    pub name: String,
    pub by: String,
    pub by_name: String,
    pub created: i64,
    pub expires: i64,
    pub pin_hash: String,
    pub notify: bool,
    pub downloads: u32,
    pub fails: u32,
}

fn hash_token(t: &str) -> String {
    blake3::hash(t.as_bytes()).to_hex().to_string()
}

#[derive(Deserialize)]
pub struct NewShare {
    path: String,
    #[serde(default = "day")]
    hours: u32,
    #[serde(default)]
    pin: bool,
    #[serde(default = "yes")]
    notify: bool,
}
fn day() -> u32 { 24 }
fn yes() -> bool { true }

pub async fn create(State(app): State<Arc<App>>, user: User, Json(q): Json<NewShare>) -> ApiResult<Json<Value>> {
    let s = app.settings.get();
    if !s.share_links {
        return Err(ApiError::forbidden("Share links are switched off. An admin can switch them on in Settings."));
    }
    let r = app.check(&user, &q.path, Level::Edit)?;
    app.require_open(&user, &r)?;
    if !matches!(q.hours, 1 | 24 | 168) {
        return Err(ApiError::bad("Choose 1 hour, 1 day or 7 days."));
    }
    let token = util::random_id(18);
    let pin = if q.pin { Some(format!("{:04}", rand::Rng::gen_range(&mut rand::rngs::OsRng, 0..10000))) } else { None };
    let pin_hash = match &pin {
        Some(p) => Argon2::default().hash_password(p.as_bytes(), &SaltString::generate(&mut rand::rngs::OsRng)).map_err(|_| ApiError::internal("PIN"))?.to_string(),
        None => String::new(),
    };
    let sh = Share {
        id: util::random_id(8),
        token_hash: hash_token(&token),
        path: r.vpath(),
        name: r.name(),
        by: user.id.clone(),
        by_name: user.name.clone(),
        created: util::now(),
        expires: util::now() + q.hours as i64 * 3600,
        pin_hash,
        notify: q.notify,
        downloads: 0,
        fails: 0,
    };
    app.shares.update(|l| {
        l.retain(|x| x.expires > util::now());
        l.push(sh.clone());
    })?;
    let base = s.share_address.trim_end_matches('/');
    let url = if base.is_empty() { format!("/s/{token}") } else { format!("{base}/s/{token}") };
    app.log(&user, "share link", &r.vpath(), &format!("{} hours{}", q.hours, if q.pin { ", PIN" } else { "" }));
    Ok(Json(json!({"id": sh.id, "url": url, "pin": pin, "expires": sh.expires, "address_set": !base.is_empty()})))
}

pub async fn list(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    let v: Vec<Value> = app
        .shares
        .get()
        .into_iter()
        .filter(|s| s.expires > util::now() && (user.admin || s.by == user.id))
        .map(|s| json!({"id": s.id, "path": s.path, "name": s.name, "by": s.by_name, "expires": s.expires, "pin": !s.pin_hash.is_empty(), "downloads": s.downloads}))
        .collect();
    Ok(Json(json!({"shares": v})))
}

pub async fn stop(State(app): State<Arc<App>>, user: User, AxPath(id): AxPath<String>) -> ApiResult<Json<Value>> {
    app.shares.update(|l| l.retain(|s| !(s.id == id || id == "all") || !(user.admin || s.by == user.id)))?;
    app.log(&user, "stop share link", &id, "");
    Ok(Json(json!({"ok": true})))
}

// ---------- the public page ----------

impl Share {
    pub fn active(&self) -> bool {
        self.expires > crate::util::now() && self.fails < 5
    }
}

fn find(app: &App, token: &str) -> Option<Share> {
    // Switching share links off in Settings stops every link at once.
    if !app.settings.read(|s| s.share_links) || token.len() < 20 || token.len() > 40 {
        return None;
    }
    let h = hash_token(token);
    app.shares.get().into_iter().find(|s| s.token_hash == h && s.expires > util::now() && s.fails < 5)
}

fn page(title: &str, body: &str) -> Response {
    let html = format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{title}</title>
<style>body{{margin:0;min-height:100vh;display:grid;place-items:center;background:#F6F3EC;color:#1E1C18;font:16px system-ui,sans-serif}}
main{{width:min(92vw,380px);background:#fff;border:1px solid #E7E1D4;border-radius:24px;padding:28px;box-sizing:border-box;display:flex;flex-direction:column;gap:14px;text-align:center}}
h1{{margin:0;font-size:22px}}p{{margin:0;color:#5F594E}}input{{height:48px;border-radius:12px;border:1px solid #E7E1D4;font-size:22px;text-align:center;letter-spacing:8px}}
button,a.b{{height:52px;border-radius:26px;border:0;background:#F2B84B;color:#1E1C18;font-size:16px;font-weight:600;display:flex;align-items:center;justify-content:center;text-decoration:none;cursor:pointer}}</style></head>
<body><main>{body}</main></body></html>"#
    );
    let mut r = Html(html).into_response();
    r.headers_mut().insert("content-security-policy", "default-src 'none'; style-src 'unsafe-inline'; form-action 'self'; frame-ancestors 'none'".parse().unwrap());
    r.headers_mut().insert("x-robots-tag", "noindex".parse().unwrap());
    r
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

pub async fn public_page(State(app): State<Arc<App>>, AxPath(token): AxPath<String>) -> Response {
    let Some(s) = find(&app, &token) else {
        return (StatusCode::NOT_FOUND, page("Link ended", "<h1>This link has ended</h1><p>Ask for a new one.</p>")).into_response();
    };
    let size = app.resolve(&s.path).ok().and_then(|r| std::fs::metadata(&r.full).ok()).map(|m| m.len()).unwrap_or(0);
    let body = if s.pin_hash.is_empty() {
        format!(r#"<h1>{}</h1><p>{} · shared by {}</p><form method="post"><button type="submit">Download</button></form>"#, esc(&s.name), human(size), esc(&s.by_name))
    } else {
        format!(r#"<h1>{}</h1><p>Shared by {}. Type the 4 numbers you were given.</p><form method="post" style="display:flex;flex-direction:column;gap:12px"><input name="pin" inputmode="numeric" autocomplete="off" maxlength="4" pattern="[0-9]{{4}}" required aria-label="PIN"><button type="submit">Download</button></form>"#, esc(&s.name), esc(&s.by_name))
    };
    page("Shared file", &body).into_response()
}

#[derive(Deserialize)]
pub struct PinForm {
    #[serde(default)]
    pin: String,
}

pub async fn public_download(State(app): State<Arc<App>>, AxPath(token): AxPath<String>, h: HeaderMap, Form(f): Form<PinForm>) -> Response {
    let Some(s) = find(&app, &token) else {
        return (StatusCode::NOT_FOUND, page("Link ended", "<h1>This link has ended</h1>")).into_response();
    };
    if !s.pin_hash.is_empty() {
        let ok = PasswordHash::new(&s.pin_hash).map(|ph| Argon2::default().verify_password(f.pin.as_bytes(), &ph).is_ok()).unwrap_or(false);
        if !ok {
            let id = s.id.clone();
            let _ = app.shares.update(|l| {
                if let Some(x) = l.iter_mut().find(|x| x.id == id) {
                    x.fails += 1;
                }
            });
            return (StatusCode::FORBIDDEN, page("Wrong PIN", "<h1>That PIN didn't match</h1><p>After five wrong tries the link stops.</p>")).into_response();
        }
    }
    let Ok(r) = app.resolve(&s.path) else {
        return (StatusCode::NOT_FOUND, page("Gone", "<h1>The file is no longer there</h1>")).into_response();
    };
    // A file an admin marked as protected after sharing it stops going out at once.
    if app.is_protected(&r) {
        return (StatusCode::NOT_FOUND, page("Link ended", "<h1>This link has ended</h1><p>Ask for a new one.</p>")).into_response();
    }
    let id = s.id.clone();
    let _ = app.shares.update(|l| {
        if let Some(x) = l.iter_mut().find(|x| x.id == id) {
            x.downloads += 1;
        }
    });
    app.events.push("share_downloaded", serde_json::json!({"path": s.path, "name": s.name, "by": s.by_name}));
    if s.notify && app.settings.read(|x| x.notify_downloads) {
        let (app2, name) = (app.clone(), s.name.clone());
        tokio::spawn(async move { app2.ha.notify("Roost File Manager", &format!("Someone downloaded “{name}” from your share link.")).await });
    }
    let sys = User { id: "share".into(), name: format!("share link ({})", s.by_name), admin: false, token: None, username: None };
    app.log(&sys, "share download", &s.path, "");
    match std::fs::metadata(&r.full) {
        Ok(m) if m.is_file() => crate::serve::file(&r.full, &s.name, true, &h).await.unwrap_or_else(|e| e.into_response()),
        Ok(_) => {
            let tmp = app.data("tmp").join(format!("{}.zip", util::random_id(8)));
            let _ = std::fs::create_dir_all(tmp.parent().unwrap());
            let (a2, r2, t2) = (app.clone(), r.clone(), tmp.clone());
            let ok = tokio::task::spawn_blocking(move || crate::archive::zip_tree(&a2, &r2, &t2, None, &|v| !a2.path_is_protected(v))).await;
            if !matches!(ok, Ok(Ok(()))) {
                return (StatusCode::INTERNAL_SERVER_ERROR, page("Error", "<h1>Couldn't prepare the download</h1>")).into_response();
            }
            let res = crate::serve::file(&tmp, &format!("{}.zip", s.name), true, &h).await.unwrap_or_else(|e| e.into_response());
            let _ = std::fs::remove_file(&tmp);
            res
        }
        Err(_) => (StatusCode::NOT_FOUND, page("Gone", "<h1>The file is no longer there</h1>")).into_response(),
    }
}

fn human(n: u64) -> String {
    let u = ["bytes", "KB", "MB", "GB", "TB"];
    let mut f = n as f64;
    let mut i = 0;
    while f >= 1000.0 && i < 4 {
        f /= 1000.0;
        i += 1;
    }
    if i == 0 { format!("{n} bytes") } else { format!("{f:.1} {}", u[i]) }
}
