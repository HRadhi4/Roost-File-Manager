//! For cards on Home Assistant dashboards (through the companion integration): what is in a folder, the newest
//! pictures, or an album. The integration says which person is looking, so everyone sees only what the App lets
//! them open; protected and hidden files never show, not even to admins, because a dashboard is often a screen on a wall.
use crate::app::{App, Resolved, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use crate::util;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Who is looking at the dashboard. Only the private key's holder (Home Assistant itself) can say so.
fn viewer(user: &User, h: &HeaderMap) -> ApiResult<User> {
    let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
    let id = get("x-roost-for");
    if user.id != "automation" || id.is_empty() || id == "automation" {
        return Err(ApiError::forbidden("Only Home Assistant can ask this."));
    }
    Ok(User { id, name: "Dashboard".into(), admin: get("x-roost-admin") == "1", token: None, username: None })
}

/// Not for a dashboard: hidden, protected, or a file that is only passing through.
fn shown(app: &App, r: &Resolved) -> bool {
    r.root.id != crate::peek::ROOT && !r.rel.split('/').any(|x| x.starts_with('.')) && !app.is_protected(r)
}

#[derive(Deserialize)]
pub struct CardQ {
    #[serde(default)]
    kind: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    album: String,
    #[serde(default)]
    limit: usize,
}

fn item(r: &Resolved, m: &std::fs::Metadata) -> Value {
    let name = r.name();
    json!({"path": r.vpath(), "name": name, "dir": m.is_dir(), "kind": util::kind_of(&name, m.is_dir()), "size": if m.is_dir() { 0 } else { m.len() }, "modified": util::mtime(m)})
}

pub async fn look(State(app): State<Arc<App>>, user: User, h: HeaderMap, Query(q): Query<CardQ>) -> ApiResult<Json<Value>> {
    let who = viewer(&user, &h)?;
    let limit = if q.limit == 0 { 60 } else { q.limit.min(500) };
    // Going through big folders for many screens at once must not slow the App down.
    static FEW: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(3);
    let _turn = FEW.acquire().await;
    let v = tokio::task::spawn_blocking(move || -> ApiResult<Value> {
        match q.kind.as_str() {
            "folder" => folder(&app, &who, &q.path, limit),
            "newest" => newest(&app, &who, &q.path, limit),
            "album" => album(&app, &who, &q.album, limit),
            "places" => Ok(places(&app, &who)),
            _ => Err(ApiError::bad("Choose what to show.")),
        }
    })
    .await
    .map_err(|_| ApiError::internal("Looking stopped."))??;
    Ok(Json(v))
}

fn folder(app: &App, who: &User, path: &str, limit: usize) -> ApiResult<Value> {
    let top = app.check(who, path, Level::View)?;
    if !shown(app, &top) || !top.full.is_dir() {
        return Err(ApiError::not_found("That folder isn't there any more."));
    }
    let mut out = Vec::new();
    for e in std::fs::read_dir(&top.full)?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Ok(r) = app.resolve(&format!("{}/{name}", top.vpath())) else { continue };
        if !shown(app, &r) {
            continue;
        }
        if let Ok(m) = std::fs::metadata(&r.full) {
            out.push((!m.is_dir(), name.to_lowercase(), item(&r, &m)));
        }
    }
    let total = out.len();
    out.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    Ok(json!({"path": top.vpath(), "name": if top.rel.is_empty() { top.root.label.clone() } else { top.name() }, "total": total, "items": out.into_iter().take(limit).map(|x| x.2).collect::<Vec<_>>()}))
}

/// The newest pictures and videos in a folder and everything inside it (camera snapshots are often one folder per day).
fn newest(app: &App, who: &User, path: &str, limit: usize) -> ApiResult<Value> {
    let top = app.check(who, path, Level::View)?;
    if !shown(app, &top) || !top.full.is_dir() {
        return Err(ApiError::not_found("That folder isn't there any more."));
    }
    let started = Instant::now();
    let mut found: Vec<(i64, String)> = Vec::new();
    let hidden = |e: &walkdir::DirEntry| e.depth() > 0 && e.file_name().to_string_lossy().starts_with('.');
    for e in walkdir::WalkDir::new(&top.full).follow_links(false).into_iter().filter_entry(|e| !hidden(e)).flatten() {
        if started.elapsed() > Duration::from_secs(8) || found.len() > 200_000 {
            break;
        }
        if !e.file_type().is_file() || !matches!(util::kind_of(&e.file_name().to_string_lossy(), false), "image" | "video") {
            continue;
        }
        let (Ok(m), Ok(rel)) = (e.metadata(), e.path().strip_prefix(&top.full)) else { continue };
        found.push((util::mtime(&m), rel.to_string_lossy().to_string()));
    }
    let total = found.len();
    found.sort_by(|a, b| b.cmp(a));
    let items: Vec<Value> = found
        .into_iter()
        .filter_map(|(_, rel)| {
            let r = app.resolve(&format!("{}/{rel}", top.vpath())).ok().filter(|r| shown(app, r))?;
            let m = std::fs::metadata(&r.full).ok()?;
            Some(item(&r, &m))
        })
        .take(limit)
        .collect();
    Ok(json!({"path": top.vpath(), "name": if top.rel.is_empty() { top.root.label.clone() } else { top.name() }, "total": total, "items": items}))
}

/// An album someone made. On a dashboard others may look at it too, each seeing only the photos they may open.
fn album(app: &App, who: &User, id: &str, limit: usize) -> ApiResult<Value> {
    let a = app.albums.read(|all| {
        all.get(&who.id).and_then(|l| l.iter().find(|a| a.id == id)).or_else(|| all.values().flatten().find(|a| a.id == id)).cloned()
    }).ok_or_else(|| ApiError::not_found("That album is gone."))?;
    let items: Vec<Value> = a.items.iter().filter_map(|p| {
        let r = app.check(who, p, Level::View).ok().filter(|r| shown(app, r))?;
        let m = std::fs::metadata(&r.full).ok().filter(|m| m.is_file())?;
        Some(item(&r, &m))
    }).collect();
    Ok(json!({"path": "", "name": a.name, "total": items.len(), "items": items.into_iter().take(limit).collect::<Vec<_>>()}))
}

/// What can be chosen in the card's settings: the places, the folders in them (three deep) and this person's albums.
fn places(app: &App, who: &User) -> Value {
    let mut out = Vec::new();
    let until = Instant::now() + Duration::from_secs(4);
    for root in app.cfg.roots.iter().filter(|r| app.level(who, &r.id) >= Level::View) {
        let Ok(top) = app.resolve(&root.id) else { continue };
        out.push(json!({"path": root.id, "label": root.label}));
        let walk = walkdir::WalkDir::new(&top.full).max_depth(3).sort_by_file_name().follow_links(false).into_iter();
        for e in walk.filter_entry(|e| e.depth() == 0 || (e.file_type().is_dir() && !e.file_name().to_string_lossy().starts_with('.') && !matches!(e.file_name().to_string_lossy().as_ref(), "custom_components" | "node_modules" | "__pycache__" | "deps"))).flatten() {
            if e.depth() == 0 || out.len() >= 1500 || Instant::now() > until {
                continue;
            }
            if let Some(r) = e.path().strip_prefix(&top.full).ok().and_then(|p| app.resolve(&format!("{}/{}", root.id, p.to_string_lossy())).ok()).filter(|r| shown(app, r)) {
                out.push(json!({"path": r.vpath(), "label": format!("{} › {}", root.label, r.rel.replace('/', " › "))}));
            }
        }
    }
    let albums = app.albums.read(|all| all.get(&who.id).map(|l| l.iter().map(|a| json!({"id": a.id, "name": a.name})).collect::<Vec<_>>()).unwrap_or_default());
    json!({"folders": out, "albums": albums})
}

#[derive(Deserialize)]
pub struct PicQ {
    path: String,
    /// The size of the small picture; 0 is the file itself.
    #[serde(default)]
    s: u32,
}

pub async fn pic(State(app): State<Arc<App>>, user: User, h: HeaderMap, Query(q): Query<PicQ>) -> ApiResult<Response> {
    let who = viewer(&user, &h)?;
    let r = app.check(&who, &q.path, Level::View)?;
    if !shown(&app, &r) || !r.full.is_file() {
        return Err(ApiError::not_found("That file isn't there any more."));
    }
    if q.s > 0 {
        return crate::fsops::thumb_of(&app, &r, q.s, &h).await;
    }
    crate::serve::file(&r.full, &r.name(), false, &h).await
}
