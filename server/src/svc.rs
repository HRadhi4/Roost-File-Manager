//! For Home Assistant automations (the companion integration): a private key that lets the
//! integration in, the event feed (new files, finished uploads, share downloads, rules that ran),
//! storage numbers for sensors, and telling Home Assistant the App is there.
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use crate::util;
use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The name automations act under in the activity log.
pub const SERVICE_NAME: &str = "Home Assistant automations";

/// What the private key may do: look, and do everyday file work. Never settings, people,
/// unlocking protected files, share links, servers or the bin.
pub fn service_may(method: &axum::http::Method, path: &str) -> bool {
    use axum::http::Method;
    let get = [
        "/api/svc/info", "/api/svc/sensors", "/api/svc/events", "/api/svc/card", "/api/svc/card/pic", "/api/list", "/api/entry", "/api/jobs", "/api/storage/kinds", "/api/rules",
    ];
    let post = [
        "/api/mkdir", "/api/rename", "/api/delete", "/api/transfer", "/api/archive/extract", "/api/archive/create", "/api/svc/clean",
    ];
    if *method == Method::GET {
        return get.contains(&path) || path.starts_with("/api/jobs/") || path.starts_with("/api/svc/cast/") || path.starts_with("/api/svc/share/");
    }
    if *method == Method::POST {
        // The page of a share link sends its PIN this way; the link itself decides what it may show.
        return post.contains(&path) || path.starts_with("/api/svc/share/") || (path.starts_with("/api/rules/") && path.ends_with("/run"));
    }
    false
}

pub fn service_user() -> User {
    User { id: "automation".into(), name: SERVICE_NAME.into(), admin: true, token: None, username: None }
}

/// The private key, made once and kept only in the App's own storage.
pub fn load_token(data: &Path) -> String {
    let p = data.join("service_token");
    if let Ok(t) = std::fs::read_to_string(&p) {
        let t = t.trim().to_string();
        if t.len() >= 32 {
            return t;
        }
    }
    let t = util::random_id(32);
    let _ = crate::store::write_private(&p, t.as_bytes());
    t
}

/// Compare without giving away how much matched.
pub fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

// ---------- the event feed ----------

#[derive(Default)]
pub struct Events {
    inner: Mutex<(u64, VecDeque<Value>)>,
}

impl Events {
    pub fn push(&self, kind: &str, mut data: Value) {
        let mut g = self.inner.lock().unwrap();
        g.0 += 1;
        if let Some(o) = data.as_object_mut() {
            o.insert("id".into(), json!(g.0));
            o.insert("type".into(), json!(kind));
            o.insert("at".into(), json!(util::now()));
        }
        g.1.push_back(data);
        while g.1.len() > 500 {
            g.1.pop_front();
        }
    }
    fn since(&self, after: u64) -> (Vec<Value>, u64) {
        let g = self.inner.lock().unwrap();
        (g.1.iter().filter(|e| e["id"].as_u64().unwrap_or(0) > after).cloned().collect(), g.0)
    }
}

#[derive(Deserialize)]
pub struct EventsQ {
    #[serde(default)]
    after: Option<u64>,
}

/// New events after the last one seen. With no "after", only the newest id (so a fresh start
/// doesn't replay old events).
pub async fn events(State(app): State<Arc<App>>, user: User, h: axum::http::HeaderMap, Query(q): Query<EventsQ>) -> ApiResult<Json<Value>> {
    if !user.admin {
        return Err(ApiError::forbidden("Only an admin can change this."));
    }
    if user.id == "automation" {
        app.casts.heard(&h);
    }
    let (list, last) = app.events.since(q.after.unwrap_or(u64::MAX));
    Ok(Json(json!({"events": if q.after.is_some() { list } else { vec![] }, "last": last})))
}

// ---------- info and sensors ----------

pub async fn info(State(app): State<Arc<App>>, _user: User) -> ApiResult<Json<Value>> {
    Ok(Json(json!({
        "name": "Roost File Manager",
        "version": env!("CARGO_PKG_VERSION"),
        "roots": app.cfg.roots.iter().filter(|r| app.root_enabled(&r.id)).map(|r| json!({"id": r.id, "label": r.label, "writable": r.writable})).collect::<Vec<_>>(),
    })))
}

#[derive(Default)]
pub struct Sizes {
    at: Mutex<Option<Instant>>,
    busy: Mutex<bool>,
    by_root: Mutex<HashMap<String, (u64, u64)>>,
}

pub async fn sensors(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    if !user.admin {
        return Err(ApiError::forbidden("Only an admin can change this."));
    }
    // Folder sizes are measured in the background at most every 30 minutes.
    let stale = app.sizes.at.lock().unwrap().map(|t| t.elapsed() > Duration::from_secs(1800)).unwrap_or(true);
    if stale && !std::mem::replace(&mut *app.sizes.busy.lock().unwrap(), true) {
        let a = app.clone();
        tokio::task::spawn_blocking(move || {
            let mut m = HashMap::new();
            for r in &a.cfg.roots {
                if a.root_enabled(&r.id) {
                    m.insert(r.id.clone(), util::tree_size(&r.path));
                }
            }
            *a.sizes.by_root.lock().unwrap() = m;
            *a.sizes.at.lock().unwrap() = Some(Instant::now());
            *a.sizes.busy.lock().unwrap() = false;
        });
    }
    let first = app.cfg.roots.first().map(|r| r.path.clone()).unwrap_or_else(|| PathBuf::from("/"));
    let (free, total) = util::disk_space(&first);
    let (bin_size, bin_items) = crate::bin::totals(&app);
    let shares = app.shares.read(|l| l.iter().filter(|s| s.active()).count());
    let sizes = app.sizes.by_root.lock().unwrap().clone();
    Ok(Json(json!({
        "version": env!("CARGO_PKG_VERSION"),
        "free": free, "total": total, "used": total.saturating_sub(free),
        "bin_size": bin_size, "bin_items": bin_items,
        "share_links": shares,
        "tasks_running": app.jobs.running(),
        "folders": app.cfg.roots.iter().filter(|r| app.root_enabled(&r.id)).map(|r| {
            let (size, files) = sizes.get(&r.id).copied().map(|(a, b)| (Some(a), Some(b))).unwrap_or((None, None));
            json!({"id": r.id, "label": r.label, "size": size, "files": files})
        }).collect::<Vec<_>>(),
        "rules": app.rules.read(|l| l.iter().map(|r| json!({"id": r.id, "name": r.name, "last_run": r.last_run, "last_result": r.last_result})).collect::<Vec<_>>()),
    })))
}

// ---------- the key, for people who connect the integration by hand ----------

pub async fn token(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    if !user.admin || user.id == "automation" {
        return Err(ApiError::forbidden("Only an admin can change this."));
    }
    Ok(Json(json!({"token": app.service_token.lock().unwrap().clone()})))
}

/// Make a new key; the old one stops working at once.
pub async fn new_token(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    if !user.admin || user.id == "automation" {
        return Err(ApiError::forbidden("Only an admin can change this."));
    }
    let _ = std::fs::remove_file(app.data("service_token"));
    let t = load_token(&app.cfg.data);
    *app.service_token.lock().unwrap() = t.clone();
    app.log(&user, "new automation key", "", "");
    Ok(Json(json!({"token": t})))
}

// ---------- clean a folder once (for automations) ----------

#[derive(Deserialize)]
pub struct CleanQ {
    path: String,
    #[serde(default)]
    older_than_days: Option<u32>,
    #[serde(default)]
    keep_newest: Option<u32>,
    #[serde(default)]
    inside_folders: bool,
}

pub async fn clean(State(app): State<Arc<App>>, user: User, Json(q): Json<CleanQ>) -> ApiResult<Json<Value>> {
    if !user.admin {
        return Err(ApiError::forbidden("Only an admin can change this."));
    }
    let r = app.check(&user, &q.path, Level::Edit)?;
    if q.older_than_days.is_none() && q.keep_newest.is_none() {
        return Err(ApiError::bad("Choose how old, or how many to keep."));
    }
    let rule = crate::rules::Rule {
        name: format!("Clean {}", r.name()),
        folder: q.path.clone(),
        older_than_days: q.older_than_days,
        keep_newest: q.keep_newest,
        inside_folders: q.inside_folders,
        ..Default::default()
    };
    let job = crate::rules::start_clean(&app, &user, rule, false);
    Ok(Json(json!({"job": job})))
}

// ---------- telling Home Assistant the App is here ----------

/// As a Home Assistant App, announce ourselves so the integration offers itself with no typing.
pub async fn announce(app: Arc<App>) {
    let Some(sup) = app.cfg.supervisor_token.clone() else { return };
    let http = reqwest::Client::builder().timeout(Duration::from_secs(10)).build().expect("http client");
    for attempt in 0..10u64 {
        let host = match http.get("http://supervisor/addons/self/info").bearer_auth(&sup).send().await {
            Ok(r) => r.json::<Value>().await.ok().and_then(|v| v["data"]["hostname"].as_str().map(String::from)),
            Err(_) => None,
        };
        if let Some(host) = host {
            let token = app.service_token.lock().unwrap().clone();
            let body = json!({"service": "roost_file_manager", "config": {"host": host, "port": app.cfg.port, "token": token}});
            if let Ok(r) = http.post("http://supervisor/discovery").bearer_auth(&sup).json(&body).send().await {
                if r.status().is_success() {
                    tracing::info!("told Home Assistant the App is here");
                    return;
                }
            }
        }
        tokio::time::sleep(Duration::from_secs(10 * (attempt + 1))).await;
    }
}

// ---------- watching folders for new files ----------

/// Watch the folders chosen in Settings and add a "file added" event once a new file has stopped
/// changing for five seconds (so half-copied files are not announced).
pub fn watch(app: Arc<App>) {
    use notify::{RecursiveMode, Watcher};
    std::thread::spawn(move || {
        let (tx, rx) = std::sync::mpsc::channel::<notify::Result<notify::Event>>();
        let mut watcher = match notify::recommended_watcher(tx) {
            Ok(w) => w,
            Err(e) => {
                tracing::warn!("can't watch folders: {e}");
                return;
            }
        };
        let mut watching: Vec<PathBuf> = Vec::new();
        let mut pending: HashMap<PathBuf, Instant> = HashMap::new();
        let mut last_check = Instant::now() - Duration::from_secs(60);
        loop {
            // Pick up changes to the chosen folders.
            if last_check.elapsed() > Duration::from_secs(15) {
                last_check = Instant::now();
                let want: Vec<PathBuf> = app.settings.read(|s| s.watch.clone()).iter().filter_map(|v| app.resolve(v).ok()).map(|r| r.full).filter(|p| p.is_dir()).collect();
                if want != watching {
                    for p in &watching {
                        let _ = watcher.unwatch(p);
                    }
                    for p in &want {
                        if let Err(e) = watcher.watch(p, RecursiveMode::Recursive) {
                            tracing::warn!("can't watch {}: {e}", p.display());
                        }
                    }
                    watching = want;
                }
            }
            while let Ok(ev) = rx.recv_timeout(Duration::from_millis(1000)) {
                if let Ok(ev) = ev {
                    if matches!(ev.kind, notify::EventKind::Create(_) | notify::EventKind::Modify(_)) {
                        for p in ev.paths {
                            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                            if name.starts_with('.') || name.ends_with(".part") || name.ends_with(".tmp") {
                                continue;
                            }
                            pending.insert(p, Instant::now());
                        }
                    }
                }
            }
            let ready: Vec<PathBuf> = pending.iter().filter(|(_, t)| t.elapsed() > Duration::from_secs(5)).map(|(p, _)| p.clone()).collect();
            for p in ready {
                pending.remove(&p);
                let Ok(m) = std::fs::symlink_metadata(&p) else { continue };
                if !m.is_file() {
                    continue;
                }
                // Only files made in the last minute count as new (a change to an old file is not).
                let created = m.created().or_else(|_| m.modified()).map(|t| t.elapsed().unwrap_or_default() < Duration::from_secs(90)).unwrap_or(false);
                if !created {
                    continue;
                }
                if let Some(v) = app.vpath_of(&p) {
                    let name = p.file_name().unwrap().to_string_lossy().to_string();
                    app.events.push("file_added", json!({"path": v, "name": name, "folder": crate::search::parent_of(&v), "size": m.len(), "kind": util::kind_of(&name, false)}));
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use axum::http::Method;
    #[test]
    fn key_limits() {
        assert!(super::service_may(&Method::POST, "/api/transfer"));
        assert!(super::service_may(&Method::POST, "/api/rules/abc/run"));
        assert!(super::service_may(&Method::GET, "/api/jobs/xyz"));
        for p in ["/api/settings", "/api/unlock", "/api/shares", "/api/net", "/api/svc/token", "/api/rules", "/api/bin/empty", "/api/prefs", "/api/text"] {
            assert!(!super::service_may(&Method::POST, p), "{p}");
        }
        assert!(!super::service_may(&Method::GET, "/api/raw"));
        assert!(!super::service_may(&Method::GET, "/api/download"));
        assert!(!super::service_may(&Method::DELETE, "/api/rules/abc"));
        assert!(super::same("abc", "abc") && !super::same("abc", "abd") && !super::same("abc", "ab"));
    }
}
