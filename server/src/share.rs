//! Share links: a file, a folder or several files (an album) for someone outside, for a set time, optionally with
//! a 4-number PIN. A folder opens as a page to look through, or comes as one ZIP. Only a fingerprint of the link is stored; five wrong PINs stop the link.
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use crate::util;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::{Form, Path as AxPath, Query, State};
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
    /// Several files under one link (an album, or files chosen together). Empty for a single file or folder.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
    /// When the owner was last told about a download, so looking through an album isn't a hundred messages.
    #[serde(default)]
    pub told: i64,
    /// Made by someone who isn't an admin: it works only as long as that person may still change the files.
    #[serde(default)]
    pub limited: bool,
}

fn hash_token(t: &str) -> String {
    blake3::hash(t.as_bytes()).to_hex().to_string()
}

#[derive(Deserialize)]
pub struct NewShare {
    #[serde(default)]
    path: String,
    /// Several files under one link, with the name shown to the people who open it.
    #[serde(default)]
    paths: Vec<String>,
    #[serde(default)]
    title: String,
    #[serde(default = "day")]
    hours: u32,
    #[serde(default)]
    pin: bool,
    #[serde(default = "yes")]
    notify: bool,
}
fn day() -> u32 { 24 }
fn yes() -> bool { true }

// ---------- where a link opens ----------

/// The part of Home Assistant's address where the companion integration hands on share links.
const THROUGH_HA: &str = "/api/roost_file_manager/share";

/// The address new links start with, and who can open them: "anywhere", or "home" (only on the home network).
/// When links can't work yet, `reach` says what is missing: "integration", "update" or "address".
pub struct Way {
    pub via: &'static str,
    pub base: String,
    pub reach: &'static str,
}

/// An address that only answers inside the home.
pub fn at_home(url: &str) -> bool {
    let host = url.split("://").nth(1).unwrap_or(url).split(['/', '?', '#']).next().unwrap_or("");
    let host = host.rsplit('@').next().unwrap_or("").to_lowercase();
    let host = if let Some(v6) = host.strip_prefix('[') { v6.split(']').next().unwrap_or("").to_string() } else { host.split(':').next().unwrap_or("").to_string() };
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        let o = ip.octets();
        return ip.is_private() || ip.is_loopback() || ip.is_link_local() || (o[0] == 100 && (64..128).contains(&o[1]));
    }
    if let Ok(ip) = host.parse::<std::net::Ipv6Addr>() {
        let s = ip.segments()[0];
        return ip.is_loopback() || (s & 0xfe00) == 0xfc00 || (s & 0xffc0) == 0xfe80;
    }
    !host.contains('.') || [".local", ".lan", ".home", ".internal", ".home.arpa", ".localdomain"].iter().any(|e| host.ends_with(e))
}

pub fn way(app: &App, h: &HeaderMap) -> Way {
    let (through, own) = app.settings.read(|s| (s.share_through.clone(), s.share_address.trim_end_matches('/').to_string()));
    let to = |via: &'static str, base: String, tail: &str| Way { reach: if at_home(&base) { "home" } else { "anywhere" }, via, base: format!("{base}{tail}") };
    let missing = |via: &'static str, what: &'static str| Way { via, base: String::new(), reach: what };
    if through == "own" || (through.is_empty() && !own.is_empty()) {
        if !own.is_empty() {
            return to("own", own, "/s");
        }
        // Docker answers links at the same address as the app itself.
        return match crate::auth::public_base(app, h).filter(|_| app.cfg.mode == crate::config::Mode::Standalone) {
            Some(b) => to("own", b, "/s"),
            None => missing("own", "address"),
        };
    }
    match (app.casts.shares(), app.casts.base()) {
        (Some(Some(outside)), _) => to("ha", outside, THROUGH_HA),
        // No outside address: this is the home one, whatever its number looks like.
        (Some(None), Some(home)) => Way { reach: "home", ..to("ha", home, THROUGH_HA) },
        _ if through.is_empty() && app.cfg.mode == crate::config::Mode::Standalone => match crate::auth::public_base(app, h) {
            Some(b) => to("own", b, "/s"),
            None => missing("own", "address"),
        },
        (None, Some(_)) => missing("ha", "update"),
        _ => missing("ha", "integration"),
    }
}

pub async fn create(State(app): State<Arc<App>>, user: User, h: HeaderMap, Json(q): Json<NewShare>) -> ApiResult<Json<Value>> {
    let s = app.settings.get();
    if !s.share_links {
        return Err(ApiError::forbidden("Share links are switched off. An admin can switch them on in Settings."));
    }
    let way = way(&app, &h);
    match way.reach {
        "integration" => return Err(ApiError::bad("Add the Roost File Manager integration in Home Assistant first, or use your own address.")),
        "update" => return Err(ApiError::bad("Update the Roost File Manager integration in HACS and restart Home Assistant first.")),
        "address" => return Err(ApiError::bad("Type your own address in Settings first.")),
        _ => {}
    }
    let (path, name, paths) = if q.paths.is_empty() {
        let r = app.check(&user, &q.path, Level::Edit)?;
        app.require_open(&user, &r)?;
        if r.rel.is_empty() {
            return Err(ApiError::bad("A main place can't be shared as a whole. Open it and choose a folder inside."));
        }
        (r.vpath(), r.name(), vec![])
    } else {
        if q.paths.len() > 5000 {
            return Err(ApiError::bad("Too many files for one link. Put them in a folder and share that."));
        }
        let mut v = Vec::new();
        for p in &q.paths {
            // Each file must be one this person may change (as for a single link), and never a protected one.
            let r = app.check(&user, p, Level::Edit)?;
            if app.is_protected(&r) {
                return Err(ApiError::forbidden("A protected file can't be shared together with others."));
            }
            if r.full.is_file() {
                v.push(r.vpath());
            }
        }
        if v.is_empty() {
            return Err(ApiError::bad("Choose what to share."));
        }
        let title: String = q.title.trim().chars().filter(|c| !c.is_control()).take(80).collect();
        (v[0].clone(), if title.is_empty() { format!("{} files", v.len()) } else { title }, v)
    };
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
        path: path.clone(),
        name,
        by: user.id.clone(),
        by_name: user.name.clone(),
        created: util::now(),
        expires: util::now() + q.hours as i64 * 3600,
        pin_hash,
        notify: q.notify,
        downloads: 0,
        fails: 0,
        paths,
        told: 0,
        limited: !user.admin,
    };
    app.shares.update(|l| {
        l.retain(|x| x.expires > util::now());
        l.push(sh.clone());
    })?;
    let url = format!("{}/{token}", way.base);
    app.log(&user, "share link", &if sh.paths.len() > 1 { format!("{} ({} files)", sh.name, sh.paths.len()) } else { path }, &format!("{} hours{}", q.hours, if q.pin { ", PIN" } else { "" }));
    Ok(Json(json!({"id": sh.id, "url": url, "pin": pin, "expires": sh.expires, "reach": way.reach})))
}

pub async fn list(State(app): State<Arc<App>>, user: User, h: HeaderMap) -> ApiResult<Json<Value>> {
    let v: Vec<Value> = app
        .shares
        .get()
        .into_iter()
        .filter(|s| s.expires > util::now() && (user.admin || s.by == user.id))
        .map(|s| json!({"id": s.id, "path": s.path, "name": s.name, "by": s.by_name, "expires": s.expires, "pin": !s.pin_hash.is_empty(), "downloads": s.downloads, "count": s.paths.len()}))
        .collect();
    let w = way(&app, &h);
    Ok(Json(json!({"shares": v, "way": {"via": w.via, "reach": w.reach, "at": w.base.trim_end_matches(THROUGH_HA).trim_end_matches("/s")}})))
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
    let s = app.shares.get().into_iter().find(|s| s.token_hash == h && s.expires > util::now() && s.fails < 5)?;
    // The file or folder was deleted, moved or renamed since: the link is over.
    if s.paths.is_empty() && !app.resolve(&s.path).is_ok_and(|r| r.full.exists()) {
        return None;
    }
    may_still(app, &s, &s.path).then_some(s)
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

// ---------- what a link holds ----------

/// Taking someone's access away in Settings also ends what they shared.
fn may_still(app: &App, s: &Share, path: &str) -> bool {
    !s.limited || app.level(&User { id: s.by.clone(), name: String::new(), admin: false, token: None, username: None }, path.split('/').next().unwrap_or("")) >= Level::Edit
}

/// The link is for something to look through, not one single file.
fn many(app: &App, s: &Share) -> bool {
    !s.paths.is_empty() || app.resolve(&s.path).is_ok_and(|r| r.full.is_dir())
}

/// One thing under a link: `p` is a number in a list of files, or a path inside the shared folder.
/// Anything protected, hidden, or reached through a link that leads out of the shared folder doesn't exist here.
fn pick(app: &App, s: &Share, p: &str) -> Option<crate::app::Resolved> {
    let r = if s.paths.is_empty() {
        if p.split('/').any(|x| x.starts_with('.')) {
            return None;
        }
        let r = app.resolve(&if p.is_empty() { s.path.clone() } else { format!("{}/{p}", s.path) }).ok()?;
        let top = std::fs::canonicalize(app.resolve(&s.path).ok()?.full).ok()?;
        if !std::fs::canonicalize(&r.full).ok()?.starts_with(top) {
            return None;
        }
        r
    } else {
        app.resolve(s.paths.get(p.parse::<usize>().ok()?)?).ok()?
    };
    (!app.is_protected(&r) && may_still(app, s, &r.root.id)).then_some(r)
}

/// Proof that the PIN was right, for the pictures and files on the page. It can't be guessed without the stored
/// fingerprint of the PIN, and works for this link only.
fn proof(s: &Share, token: &str) -> String {
    hash_token(&format!("roost share {token} {} {}", s.pin_hash, s.expires))
}

fn let_in(s: &Share, token: &str, h: &HeaderMap) -> bool {
    if s.pin_hash.is_empty() {
        return true;
    }
    let want = proof(s, token);
    h.get_all("cookie").iter().filter_map(|c| c.to_str().ok()).flat_map(|c| c.split(';')).any(|c| c.trim().strip_prefix("roost_share=").is_some_and(|v| crate::svc::same(v, &want)))
}

fn pin_ok(app: &App, s: &Share, pin: &str) -> bool {
    if s.pin_hash.is_empty() {
        return true;
    }
    // The try is counted before the PIN is looked at, so sending many guesses at the same moment gives no extra ones.
    // The right PIN takes its own try back.
    let count = |f: fn(&mut Share) -> bool| app.shares.update(|l| l.iter_mut().find(|x| x.id == s.id).is_some_and(f)).unwrap_or(false);
    if !count(|x| { let left = x.fails < 5; if left { x.fails += 1; } left }) {
        return false;
    }
    let ok = PasswordHash::new(&s.pin_hash).map(|ph| Argon2::default().verify_password(pin.as_bytes(), &ph).is_ok()).unwrap_or(false);
    if ok {
        count(|x| { x.fails = x.fails.saturating_sub(1); true });
    }
    ok
}

fn ended() -> Response {
    (StatusCode::NOT_FOUND, page("Link ended", "<h1>This link has ended</h1><p>Ask for a new one.</p>")).into_response()
}

/// A page to look through a shared folder or album: pictures as a grid, everything else as a list.
fn look(app: &App, s: &Share, base: &str, token: &str, dir: &str) -> Option<Response> {
    let mut folders = Vec::new();
    let mut pics = String::new();
    let mut files = String::new();
    let mut n = 0;
    let link = |p: &str| urlencoding::encode(p).into_owned();
    let mut add = |key: &str, name: &str, size: u64| {
        n += 1;
        let (k, e) = (link(key), esc(name));
        match util::kind_of(name, false) {
            "image" => pics.push_str(&format!(r#"<a href="{base}/{token}/file?p={k}" title="{e}"><img loading="lazy" src="{base}/{token}/thumb?p={k}" alt="{e}"></a>"#)),
            _ => files.push_str(&format!(r#"<li><a href="{base}/{token}/file?p={k}">{e}</a><span>{}</span><a class="d" href="{base}/{token}/file?p={k}&amp;save=1">Download</a></li>"#, human(size))),
        }
    };
    if s.paths.is_empty() {
        let r = pick(app, s, dir)?;
        let mut list: Vec<_> = std::fs::read_dir(&r.full).ok()?.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|x| !x.starts_with('.')).collect();
        list.sort_by_key(|x| x.to_lowercase());
        for name in list.into_iter().take(3000) {
            let key = if dir.is_empty() { name.clone() } else { format!("{dir}/{name}") };
            let Some(x) = pick(app, s, &key) else { continue };
            let Ok(m) = std::fs::metadata(&x.full) else { continue };
            if m.is_dir() { folders.push((key, name)) } else { add(&key, &name, m.len()) }
        }
    } else {
        for i in 0..s.paths.len() {
            let Some(x) = pick(app, s, &i.to_string()) else { continue };
            if let Ok(m) = std::fs::metadata(&x.full) {
                add(&i.to_string(), &x.name(), m.len());
            }
        }
    }
    let up = if dir.is_empty() { String::new() } else {
        let p = dir.rsplit_once('/').map(|x| x.0).unwrap_or("");
        format!(r#"<p><a href="{base}/{token}?d={}">← Back</a> &nbsp; {}</p>"#, link(p), esc(dir))
    };
    let dirs: String = folders.iter().map(|(k, name)| format!(r#"<li><a href="{base}/{token}?d={}">{}/</a></li>"#, link(k), esc(name))).collect();
    let body = format!(
        r#"<header><div><h1>{}</h1><p>{n} {} · shared by {}</p></div><form method="post"><input type="hidden" name="all" value="1"><button type="submit">Download all</button></form></header>{up}{}{}{}"#,
        esc(&s.name),
        if n == 1 { "file" } else { "files" },
        esc(&s.by_name),
        if dirs.is_empty() { String::new() } else { format!(r#"<ul class="dirs">{dirs}</ul>"#) },
        if pics.is_empty() { String::new() } else { format!(r#"<div class="g">{pics}</div>"#) },
        if files.is_empty() { String::new() } else { format!("<ul>{files}</ul>") },
    );
    let html = format!(
        r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{}</title>
<style>:root{{color-scheme:light dark;--bg:#F6F3EC;--card:#fff;--ink:#1E1C18;--muted:#5F594E;--line:#E7E1D4;--link:#8A5A0B}}@media(prefers-color-scheme:dark){{:root{{--bg:#151412;--card:#211F1C;--ink:#F3EEE4;--muted:#B5AC9C;--line:#36322B;--link:#F2B84B}}}}
body{{margin:0;background:var(--bg);color:var(--ink);font:16px system-ui,sans-serif}}main{{max-width:1100px;margin:auto;padding:24px 16px 48px;display:flex;flex-direction:column;gap:18px}}
header{{display:flex;gap:16px;align-items:center;justify-content:space-between;flex-wrap:wrap}}h1{{margin:0;font-size:24px;overflow-wrap:anywhere}}p{{margin:4px 0 0;color:var(--muted)}}a{{color:var(--link)}}
button{{height:48px;padding:0 22px;border-radius:24px;border:0;background:#F2B84B;color:#1E1C18;font:600 16px system-ui,sans-serif;cursor:pointer}}
.g{{display:grid;grid-template-columns:repeat(auto-fill,minmax(150px,1fr));gap:8px}}.g a{{aspect-ratio:1;border-radius:12px;overflow:hidden;background:var(--line)}}.g img{{width:100%;height:100%;object-fit:cover;display:block}}
ul{{list-style:none;margin:0;padding:0;background:var(--card);border:1px solid var(--line);border-radius:16px}}li{{display:flex;gap:14px;align-items:center;padding:12px 16px}}li+li{{border-top:1px solid var(--line)}}li a:first-child{{flex:1;overflow-wrap:anywhere;color:var(--ink);text-decoration:none;font-weight:600}}li span{{color:var(--muted);white-space:nowrap}}</style></head><body><main>{body}</main></body></html>"#,
        esc(&s.name)
    );
    let mut r = Html(html).into_response();
    r.headers_mut().insert("content-security-policy", "default-src 'none'; style-src 'unsafe-inline'; img-src 'self'; form-action 'self'; frame-ancestors 'none'".parse().unwrap());
    r.headers_mut().insert("x-robots-tag", "noindex".parse().unwrap());
    r.headers_mut().insert("cache-control", "no-store".parse().unwrap());
    Some(r)
}

#[derive(Deserialize)]
pub struct DirQ {
    #[serde(default)]
    d: String,
}

async fn page_at(app: Arc<App>, base: &'static str, token: String, q: DirQ, h: HeaderMap) -> Response {
    let Some(s) = find(&app, &token) else { return ended() };
    if many(&app, &s) && let_in(&s, &token, &h) {
        let (a2, d) = (app.clone(), q.d.trim_matches('/').to_string());
        return tokio::task::spawn_blocking(move || look(&a2, &s, base, &token, &d)).await.ok().flatten().unwrap_or_else(ended);
    }
    let size = app.resolve(&s.path).ok().and_then(|r| std::fs::metadata(&r.full).ok()).filter(|m| m.is_file()).map(|m| m.len());
    let go = if many(&app, &s) { "Open" } else { "Download" };
    let body = if s.pin_hash.is_empty() {
        format!(r#"<h1>{}</h1><p>{} · shared by {}</p><form method="post"><button type="submit">Download</button></form>"#, esc(&s.name), human(size.unwrap_or(0)), esc(&s.by_name))
    } else {
        format!(r#"<h1>{}</h1><p>Shared by {}. Type the 4 numbers you were given.</p><form method="post" style="display:flex;flex-direction:column;gap:12px"><input name="pin" inputmode="numeric" autocomplete="off" maxlength="4" pattern="[0-9]{{4}}" required aria-label="PIN"><button type="submit">{go}</button></form>"#, esc(&s.name), esc(&s.by_name))
    };
    page("Shared file", &body).into_response()
}

/// A name for a Home Assistant notification, which reads Markdown: a name must not turn into a link or a picture.
fn plain(name: &str) -> String {
    name.chars().filter(|c| !c.is_control() && !matches!(c, '[' | ']' | '(' | ')' | '<' | '>' | '!' | '`' | '*' | '|' | '#')).collect()
}

/// Count a download and tell the owner (at most once in ten minutes for one link with many files).
fn count(app: &Arc<App>, s: &Share, what: &str, lots: bool) {
    let id = s.id.clone();
    let now = util::now();
    let tell = app.shares.update(|l| {
        let Some(x) = l.iter_mut().find(|x| x.id == id) else { return false };
        x.downloads += 1;
        let tell = !lots || now - x.told > 600;
        if tell {
            x.told = now;
        }
        tell
    }).unwrap_or(false);
    app.events.push("share_downloaded", serde_json::json!({"path": s.path, "name": s.name, "by": s.by_name}));
    if tell && s.notify && app.settings.read(|x| x.notify_downloads) {
        let (app2, name) = (app.clone(), plain(&s.name));
        tokio::spawn(async move { app2.ha.notify("Roost File Manager", &format!("Someone downloaded “{name}” from your share link.")).await });
    }
    let sys = User { id: "share".into(), name: format!("share link ({})", s.by_name), admin: false, token: None, username: None };
    app.log(&sys, "share download", what, "");
}

#[derive(Deserialize)]
pub struct FileQ {
    p: String,
    #[serde(default)]
    save: u8,
}

/// One file of a shared folder or album: shown in the browser, or downloaded with save=1.
async fn file_at(app: Arc<App>, token: String, q: FileQ, h: HeaderMap) -> Response {
    let Some(s) = find(&app, &token) else { return ended() };
    if !many(&app, &s) || !let_in(&s, &token, &h) {
        return ended();
    }
    let Some(r) = pick(&app, &s, &q.p).filter(|r| r.full.is_file()) else { return ended() };
    // Only the first piece of a file counts, not every jump in a video.
    if q.save == 1 && !h.contains_key("range") {
        count(&app, &s, &r.vpath(), true);
    }
    crate::serve::file(&r.full, &r.name(), q.save == 1, &h).await.unwrap_or_else(|e| e.into_response())
}

async fn thumb_at(app: Arc<App>, token: String, q: FileQ, h: HeaderMap) -> Response {
    let Some(s) = find(&app, &token) else { return ended() };
    if !many(&app, &s) || !let_in(&s, &token, &h) {
        return ended();
    }
    let Some(r) = pick(&app, &s, &q.p).filter(|r| util::kind_of(&r.name(), false) == "image") else { return ended() };
    crate::fsops::thumb_of(&app, &r, 512, &h).await.unwrap_or_else(|e| e.into_response())
}

#[derive(Deserialize)]
pub struct PinForm {
    #[serde(default)]
    pin: String,
    /// "Download all" on the page of a shared folder.
    #[serde(default)]
    all: u8,
}

async fn download_at(app: Arc<App>, base: &'static str, token: String, h: HeaderMap, f: PinForm) -> Response {
    let Some(s) = find(&app, &token) else { return ended() };
    let lots = many(&app, &s);
    let inside = lots && f.all == 1 && let_in(&s, &token, &h);
    if !inside && !pin_ok(&app, &s, &f.pin) {
        return (StatusCode::FORBIDDEN, page("Wrong PIN", "<h1>That PIN didn't match</h1><p>After five wrong tries the link stops.</p>")).into_response();
    }
    if lots && !inside {
        // The right PIN opens the page; the proof is kept by the browser for this link only.
        let secure = if h.get("x-forwarded-proto").is_some_and(|v| v == "https") { "; Secure" } else { "" };
        let mut r = (StatusCode::SEE_OTHER, [("location", format!("{base}/{token}"))]).into_response();
        if let Ok(v) = format!("roost_share={}; Path={base}/{token}; HttpOnly; SameSite=Lax; Max-Age={}{secure}", proof(&s, &token), (s.expires - util::now()).max(0)).parse() {
            r.headers_mut().insert("set-cookie", v);
        }
        return r;
    }
    if !lots {
        // A file an admin marked as protected after sharing it stops going out at once.
        let Some(r) = pick(&app, &s, "") else { return ended() };
        if !r.full.is_file() {
            return (StatusCode::NOT_FOUND, page("Gone", "<h1>The file is no longer there</h1>")).into_response();
        }
        count(&app, &s, &s.path, false);
        return crate::serve::file(&r.full, &s.name, true, &h).await.unwrap_or_else(|e| e.into_response());
    }
    // Making a ZIP takes space and time: one at a time, however many ask for it.
    static ONE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    let Ok(Ok(_turn)) = tokio::time::timeout(std::time::Duration::from_secs(60), ONE.acquire()).await else {
        return (StatusCode::SERVICE_UNAVAILABLE, page("Busy", "<h1>Someone else is downloading right now</h1><p>Try again in a minute.</p>")).into_response();
    };
    count(&app, &s, &s.path, true);
    let tmp = app.data("tmp").join(format!("{}.zip", util::random_id(8)));
    let _ = std::fs::create_dir_all(tmp.parent().unwrap());
    let (a2, s2, t2) = (app.clone(), s.clone(), tmp.clone());
    let ok = tokio::task::spawn_blocking(move || pack(&a2, &s2, &t2)).await;
    if !matches!(ok, Ok(Ok(()))) {
        let _ = std::fs::remove_file(&tmp);
        return (StatusCode::INTERNAL_SERVER_ERROR, page("Error", "<h1>Couldn't prepare the download</h1><p>Download the files one by one instead.</p>")).into_response();
    }
    let res = crate::serve::file(&tmp, &format!("{}.zip", s.name), true, &h).await.unwrap_or_else(|e| e.into_response());
    let _ = std::fs::remove_file(&tmp);
    res
}

// ---------- the two ways in ----------

type Token = AxPath<String>;

pub async fn public_page(State(app): State<Arc<App>>, AxPath(t): Token, Query(q): Query<DirQ>, h: HeaderMap) -> Response {
    page_at(app, "/s", t, q, h).await
}
pub async fn public_file(State(app): State<Arc<App>>, AxPath(t): Token, Query(q): Query<FileQ>, h: HeaderMap) -> Response {
    file_at(app, t, q, h).await
}
pub async fn public_thumb(State(app): State<Arc<App>>, AxPath(t): Token, Query(q): Query<FileQ>, h: HeaderMap) -> Response {
    thumb_at(app, t, q, h).await
}
pub async fn public_download(State(app): State<Arc<App>>, AxPath(t): Token, h: HeaderMap, Form(f): Form<PinForm>) -> Response {
    download_at(app, "/s", t, h, f).await
}

/// Through Home Assistant: only the companion integration may ask, for someone who holds the link.
fn from_ha(user: &User) -> ApiResult<()> {
    if user.id == "automation" { Ok(()) } else { Err(ApiError::forbidden("Only Home Assistant can ask this.")) }
}

pub async fn via_page(State(app): State<Arc<App>>, user: User, AxPath(t): Token, Query(q): Query<DirQ>, h: HeaderMap) -> ApiResult<Response> {
    from_ha(&user)?;
    Ok(page_at(app, THROUGH_HA, t, q, h).await)
}
pub async fn via_file(State(app): State<Arc<App>>, user: User, AxPath(t): Token, Query(q): Query<FileQ>, h: HeaderMap) -> ApiResult<Response> {
    from_ha(&user)?;
    Ok(file_at(app, t, q, h).await)
}
pub async fn via_thumb(State(app): State<Arc<App>>, user: User, AxPath(t): Token, Query(q): Query<FileQ>, h: HeaderMap) -> ApiResult<Response> {
    from_ha(&user)?;
    Ok(thumb_at(app, t, q, h).await)
}
pub async fn via_download(State(app): State<Arc<App>>, user: User, AxPath(t): Token, h: HeaderMap, Form(f): Form<PinForm>) -> ApiResult<Response> {
    from_ha(&user)?;
    Ok(download_at(app, THROUGH_HA, t, h, f).await)
}

/// Everything the link shows, as one ZIP: exactly what the page lists, nothing more.
fn pack(app: &App, s: &Share, out: &std::path::Path) -> anyhow::Result<()> {
    let mut list: Vec<(String, std::path::PathBuf, u64)> = Vec::new();
    if s.paths.is_empty() {
        let mut dirs = vec![String::new()];
        while let Some(d) = dirs.pop() {
            let Some(r) = pick(app, s, &d) else { continue };
            for e in std::fs::read_dir(&r.full)?.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let key = if d.is_empty() { name } else { format!("{d}/{name}") };
                let Some(x) = pick(app, s, &key) else { continue };
                // Folder links could go round in circles: only real folders are entered.
                let Ok(l) = std::fs::symlink_metadata(&x.full) else { continue };
                let Ok(m) = std::fs::metadata(&x.full) else { continue };
                if l.is_dir() { dirs.push(key) } else if m.is_file() { list.push((key, x.full, m.len())) }
            }
        }
    } else {
        let mut used = std::collections::HashSet::new();
        for i in 0..s.paths.len() {
            let Some(x) = pick(app, s, &i.to_string()) else { continue };
            let Ok(m) = std::fs::metadata(&x.full) else { continue };
            // Two photos from different folders can have the same name.
            let name = x.name();
            let (stem, ext) = name.rsplit_once('.').map(|(a, b)| (a.to_string(), format!(".{b}"))).unwrap_or((name.clone(), String::new()));
            let mut free = name.clone();
            let mut n = 2;
            while !used.insert(free.to_lowercase()) {
                free = format!("{stem} ({n}){ext}");
                n += 1;
            }
            list.push((free, x.full, m.len()));
        }
    }
    let total: u64 = list.iter().map(|x| x.2).sum();
    let (free, _) = util::disk_space(out.parent().unwrap_or(out));
    anyhow::ensure!(free == 0 || total + 300_000_000 < free, "no room to prepare it");
    let mut z = zip::ZipWriter::new(std::fs::File::create(out)?);
    for (name, full, _) in list {
        // Pictures and videos are packed already; squeezing them again only takes time.
        let how = if matches!(util::kind_of(&name, false), "image" | "video" | "sound" | "zip") { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
        z.start_file(name, zip::write::SimpleFileOptions::default().compression_method(how).large_file(true))?;
        std::io::copy(&mut std::fs::File::open(full)?, &mut z)?;
    }
    z.finish()?;
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::at_home;
    #[test]
    fn who_can_open_it() {
        for u in ["http://192.168.1.50:8100", "http://10.0.0.2", "http://172.20.1.1:8123/x", "http://homeassistant.local:8123", "http://homeassistant:8123", "http://[fd00::1]:8123", "http://127.0.0.1", "http://100.100.1.2:8100", "http://nas.lan"] {
            assert!(at_home(u), "{u}");
        }
        for u in ["https://abc.ui.nabu.casa", "https://files.example.com", "http://172.32.0.1", "http://8.8.8.8:8100", "https://home.example.org/x", "http://[2a00:1450::1]:8123", "https://local.example.com"] {
            assert!(!at_home(u), "{u}");
        }
    }
}
