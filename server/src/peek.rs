//! Opening one file straight from an archive, a Home Assistant backup or a server, without copying it into
//! your folders. The file is put in the App's own private "peek" area, where the ordinary viewers open it as
//! "peek/<owner>/<ticket>/…". Only the person who opened it can reach it, it can only be looked at, and it is
//! removed after two hours and whenever the App starts.
use crate::app::{App, Resolved, User};
use crate::config::Root;
use crate::error::{ApiError, ApiResult};
use crate::jobs::Job;
use crate::settings::Level;
use crate::util;
use anyhow::{anyhow, bail, Result};
use axum::extract::State;
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

pub const ROOT: &str = "peek";
/// Bigger files are copied to a folder first, so a look never fills the drive.
pub const MAX: u64 = 2_000_000_000;
const KEEP_SECS: u64 = 2 * 3600;
/// Something being changed in the editor may stay open for the day.
const KEEP_EDIT_SECS: u64 = 24 * 3600;

/// Where a file opened from a server came from, and how it was then.
#[derive(Clone)]
pub struct Origin {
    pub net: String,
    pub path: String,
    pub password: String,
    pub size: u64,
    pub modified: i64,
}

fn key_of(rel: &str) -> String {
    rel.splitn(3, '/').take(2).collect::<Vec<_>>().join("/")
}

/// The server file behind a preview, when it has one.
pub fn origin(app: &App, r: &Resolved) -> Option<Origin> {
    if r.root.id != ROOT {
        return None;
    }
    app.origins.lock().unwrap().get(&key_of(&r.rel)).cloned()
}

/// Run work on a server on its own thread and wait for it.
async fn on_server<T: Send + 'static>(app: &Arc<App>, user: &User, title: &str, work: impl FnOnce(&Arc<App>, &Job, &tokio::runtime::Handle) -> Result<T> + Send + 'static) -> ApiResult<T> {
    let (tx, rx) = tokio::sync::oneshot::channel();
    let (app2, rt) = (app.clone(), tokio::runtime::Handle::current());
    app.jobs.start("server", &user.id, title, move |job| {
        let _ = tx.send(work(&app2, job, &rt));
        Ok(None)
    });
    match tokio::time::timeout(std::time::Duration::from_secs(120), rx).await {
        Ok(Ok(Ok(v))) => Ok(v),
        Ok(Ok(Err(e))) => Err(e.downcast::<ApiError>().unwrap_or_else(|e| ApiError::bad(format!("The server said: {e}")))),
        _ => Err(ApiError::bad("The server took too long to answer. Nothing was lost here: try to save again.")),
    }
}

/// Put changed text back on the server it came from. The caller has already checked it and kept the older copy.
pub async fn save_back(app: &Arc<App>, user: &User, r: &Resolved, bytes: Vec<u8>, force: bool) -> ApiResult<()> {
    let o = origin(app, r).ok_or_else(|| ApiError::forbidden("You can look here but not change things."))?;
    if !user.admin {
        return Err(ApiError::forbidden("Only an admin can connect servers."));
    }
    let tmp = r.full.with_file_name(format!(".rfm-save-{}", util::random_id(6)));
    std::fs::write(&tmp, &bytes)?;
    let (o2, t2) = (o.clone(), tmp.clone());
    let res = on_server(app, user, &format!("Saving {}", r.name()), move |app, job, rt| crate::net::put_back(app, &o2, &t2, force, job, rt)).await;
    match res {
        Ok((size, modified)) => {
            std::fs::rename(&tmp, &r.full)?;
            if let Some(x) = app.origins.lock().unwrap().get_mut(&key_of(&r.rel)) {
                (x.size, x.modified) = (size, modified);
            }
            app.log(user, "save on server", &o.path, &format!("{} bytes", bytes.len()));
            Ok(())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(e)
        }
    }
}

pub fn root(app: &App) -> Root {
    Root { id: ROOT.into(), label: "Preview".into(), path: app.data(ROOT), writable: false }
}

/// The folder name of one person inside the area (never their id itself).
pub fn owner(user: &User) -> String {
    blake3::hash(format!("peek:{}", user.id).as_bytes()).to_hex()[..24].to_string()
}

pub fn is_owner(user: &User, rel: &str) -> bool {
    let mut p = rel.split('/');
    p.next() == Some(owner(user).as_str()) && p.next().is_some()
}

/// A fresh, empty place for one file.
pub fn ticket(app: &App, user: &User) -> Result<Resolved> {
    tidy(app, false);
    let rel = format!("{}/{}", owner(user), util::random_id(12));
    let root = root(app);
    let full = root.path.join(&rel);
    std::fs::create_dir_all(&full)?;
    // It may hold something from a protected backup: only the App itself may look in here.
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&root.path, std::fs::Permissions::from_mode(0o700))?;
    Ok(Resolved { root, rel, full })
}

/// Remove old tickets (all of them when the App starts).
pub fn tidy(app: &App, all: bool) {
    let base = app.data(ROOT);
    let mut origins = app.origins.lock().unwrap();
    if all {
        origins.clear();
        let _ = std::fs::remove_dir_all(&base);
        let _ = std::fs::create_dir_all(&base);
        return;
    }
    for person in std::fs::read_dir(&base).into_iter().flatten().flatten() {
        for t in std::fs::read_dir(person.path()).into_iter().flatten().flatten() {
            let key = format!("{}/{}", person.file_name().to_string_lossy(), t.file_name().to_string_lossy());
            let keep = if origins.contains_key(&key) { KEEP_EDIT_SECS } else { KEEP_SECS };
            let old = t.metadata().and_then(|m| m.modified()).map(|m| m.elapsed().unwrap_or_default().as_secs() > keep).unwrap_or(true);
            if old {
                let _ = std::fs::remove_dir_all(t.path());
                origins.remove(&key);
            }
        }
    }
}

/// The one file a ticket holds.
fn found(t: &Resolved) -> Option<PathBuf> {
    walkdir::WalkDir::new(&t.full).follow_links(false).into_iter().flatten().find(|e| e.file_type().is_file()).map(|e| e.into_path())
}

pub fn vpath(t: &Resolved, file: &std::path::Path) -> String {
    format!("{}/{}", t.vpath(), file.strip_prefix(&t.full).map(|p| p.to_string_lossy().to_string()).unwrap_or_default())
}

/// Fill a ticket with `work`; a failed one leaves nothing behind.
pub fn fill(app: &App, user: &User, work: impl FnOnce(&Resolved) -> Result<()>) -> Result<(Resolved, PathBuf)> {
    let t = ticket(app, user)?;
    let res = work(&t).and_then(|_| found(&t).ok_or_else(|| anyhow!(ApiError::not_found("That file isn't there any more."))));
    match res {
        Ok(f) => Ok((t, f)),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&t.full);
            Err(e)
        }
    }
}

/// Where the parts of a backup live now: "homeassistant" is the Home Assistant folder, and so on.
pub fn part_root(app: &App, part: &str) -> Option<String> {
    let id = match part.trim_end_matches(".gz").trim_end_matches(".tar") {
        "homeassistant" => "config",
        "share" => "share",
        "media" => "media",
        "ssl" => "ssl",
        "addons" | "addons_local" => "addons",
        _ => return None,
    };
    app.cfg.root(id).map(|r| r.id.clone())
}

#[derive(Deserialize)]
pub struct PeekQ {
    /// The archive or backup, or the file's path on the server when `net` is given.
    path: String,
    #[serde(default)]
    net: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    part: String,
    /// The file inside the archive.
    #[serde(default)]
    entry: String,
}

pub async fn open(State(app): State<Arc<App>>, user: User, Json(q): Json<PeekQ>) -> ApiResult<Json<Value>> {
    let what = if q.net.is_empty() { q.entry.clone() } else { q.path.clone() };
    let name = what.trim_end_matches('/').rsplit('/').next().unwrap_or("").to_string();
    if name.is_empty() {
        return Err(ApiError::bad("Choose a file to open."));
    }
    let title = format!("Opening {name}");
    let (app2, who) = (app.clone(), user.clone());
    let job = if q.net.is_empty() {
        let src = app.check(&user, &q.path, Level::View)?;
        app.require_open(&user, &src)?;
        // A file that is protected where it belongs (only by its place, like ssl/) is protected here too.
        let short = q.entry.strip_prefix("data/").unwrap_or(&q.entry).to_string();
        if let Some(root) = part_root(&app, &q.part) {
            let origin = format!("{root}/{short}");
            if app.path_is_protected(&origin) && !app.path_is_protected(&format!("x/{short}")) {
                app.require_open(&user, &app.resolve(&origin)?)?;
            }
        }
        app.log(&user, "open inside", &src.vpath(), &q.entry);
        app.jobs.start("peek", &user.id, &title, move |job| {
            let (t, f) = fill(&app2, &who, |t| {
                if q.part.is_empty() {
                    crate::archive::take_one(job, &src.full, &src.name(), t, &q.password, &q.entry)
                } else {
                    crate::backup::take_one(job, &src.full, &q.part, &q.password, &q.entry, t)
                }
            })?;
            Ok(Some(json!({"path": vpath(&t, &f)})))
        })
    } else {
        if !user.admin {
            return Err(ApiError::forbidden("Only an admin can connect servers."));
        }
        crate::app::check_name(&name)?;
        let rt = tokio::runtime::Handle::current();
        app.log(&user, "open from server", &q.path, "");
        app.jobs.start("peek", &user.id, &title, move |job| {
            let mut was = (0, 0);
            let (t, f) = fill(&app2, &who, |t| {
                was = crate::net::take_one(&app2, &q.net, &q.password, &q.path, &t.full.join(&name), job, &rt)?;
                Ok(())
            })?;
            let o = Origin { net: q.net, path: q.path, password: q.password, size: was.0, modified: was.1 };
            app2.origins.lock().unwrap().insert(key_of(&t.rel), o);
            Ok(Some(json!({"path": vpath(&t, &f)})))
        })
    };
    Ok(Json(json!({"job": job.id})))
}

/// Stops files that are too big to only look at.
pub fn size_ok(job: &Job, size: u64) -> Result<()> {
    if size > MAX {
        bail!(ApiError::bad("This file is too big to open from here. Copy it to a folder first."));
    }
    job.add_total(size.max(1));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn who(id: &str) -> User {
        User { id: id.into(), name: id.into(), admin: true, token: None, username: None }
    }
    #[test]
    fn only_the_person_who_opened_it_reaches_it() {
        let (a, b) = (who("a"), who("b"));
        assert!(is_owner(&a, &format!("{}/ticket/x.txt", owner(&a))));
        assert!(!is_owner(&b, &format!("{}/ticket/x.txt", owner(&a))));
        assert!(!is_owner(&a, ""));
        assert!(!is_owner(&a, &owner(&a)), "nobody lists the tickets themselves");
    }
}
