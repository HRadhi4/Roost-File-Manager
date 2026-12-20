//! Rules that run on their own: keep a folder tidy (remove old files, or keep only the newest),
//! or send new files from a folder to a network server. Admins set them up in Settings; they run
//! on a timer, from "Run now", or from a Home Assistant automation.
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use crate::util;
use axum::extract::{Path as AxPath, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Rule {
    pub id: String,
    pub name: String,
    /// "clean" or "copy".
    pub kind: String,
    pub enabled: bool,
    /// The folder it looks at ("media/camera").
    pub folder: String,
    /// Also look inside the folders in it.
    pub inside_folders: bool,
    /// Clean: remove files older than this many days.
    pub older_than_days: Option<u32>,
    /// Clean: keep only this many of the newest files.
    pub keep_newest: Option<u32>,
    /// Copy: the network place and the folder there.
    pub place: String,
    pub remote_folder: String,
    /// How often: every 1, 6, 24 or 168 hours.
    pub every_hours: u32,
    pub last_run: i64,
    pub last_result: String,
    /// Copy: files changed after this time are sent next time.
    pub sent_until: i64,
}

fn admin(user: &User) -> ApiResult<()> {
    if user.admin { Ok(()) } else { Err(ApiError::forbidden("Only an admin can change this.")) }
}

pub async fn list(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    admin(&user)?;
    Ok(Json(json!({"rules": app.rules.get()})))
}

pub async fn save(State(app): State<Arc<App>>, user: User, Json(mut r): Json<Rule>) -> ApiResult<Json<Value>> {
    admin(&user)?;
    if user.id == "automation" {
        return Err(ApiError::forbidden("Only an admin can change this."));
    }
    r.name = r.name.trim().chars().take(80).collect();
    if r.name.is_empty() {
        return Err(ApiError::bad("Give the rule a name."));
    }
    // The folder must be one the admin can change, and never a whole main place for cleaning.
    let f = app.check(&user, &r.folder, if r.kind == "clean" { Level::Edit } else { Level::View })?;
    if !f.full.is_dir() {
        return Err(ApiError::bad("That is a file, not a folder."));
    }
    match r.kind.as_str() {
        "clean" => {
            if r.older_than_days.is_none() && r.keep_newest.is_none() {
                return Err(ApiError::bad("Choose how old, or how many to keep."));
            }
            if r.older_than_days == Some(0) {
                return Err(ApiError::bad("Choose at least 1 day."));
            }
        }
        "copy" => {
            if !app.places.read(|l| l.iter().any(|p| p.id == r.place)) {
                return Err(ApiError::bad("Choose a server."));
            }
        }
        _ => return Err(ApiError::bad("Unknown action.")),
    }
    if ![1, 6, 24, 168].contains(&r.every_hours) {
        r.every_hours = 24;
    }
    let saved = app.rules.update(|l| {
        if let Some(old) = l.iter_mut().find(|x| !r.id.is_empty() && x.id == r.id) {
            r.last_run = old.last_run;
            r.last_result = old.last_result.clone();
            // A new folder or server starts fresh.
            r.sent_until = if old.folder == r.folder && old.place == r.place && old.remote_folder == r.remote_folder { old.sent_until } else { 0 };
            *old = r.clone();
        } else {
            r.id = util::random_id(8);
            r.last_run = 0;
            r.last_result = String::new();
            r.sent_until = 0;
            l.push(r.clone());
        }
        r.clone()
    })?;
    app.log(&user, "save rule", &saved.folder, &saved.name);
    Ok(Json(json!(saved)))
}

pub async fn remove(State(app): State<Arc<App>>, user: User, AxPath(id): AxPath<String>) -> ApiResult<Json<Value>> {
    admin(&user)?;
    if user.id == "automation" {
        return Err(ApiError::forbidden("Only an admin can change this."));
    }
    app.rules.update(|l| l.retain(|r| r.id != id))?;
    Ok(Json(json!({"ok": true})))
}

pub async fn run(State(app): State<Arc<App>>, user: User, AxPath(id): AxPath<String>) -> ApiResult<Json<Value>> {
    admin(&user)?;
    let r = app.rules.read(|l| l.iter().find(|r| r.id == id).cloned()).ok_or_else(|| ApiError::not_found("That rule is gone."))?;
    Ok(Json(json!({"job": start(&app, &user, r)})))
}

/// What a clean rule would remove now, without removing anything.
pub async fn preview(State(app): State<Arc<App>>, user: User, Json(r): Json<Rule>) -> ApiResult<Json<Value>> {
    admin(&user)?;
    let f = app.check(&user, &r.folder, Level::View)?;
    let rule = r.clone();
    let app2 = app.clone();
    let list = tokio::task::spawn_blocking(move || to_clean(&app2, &f.full, &f.vpath(), &rule)).await.map_err(|_| ApiError::internal("Stopped."))?;
    let size: u64 = list.iter().map(|(_, _, s)| s).sum();
    Ok(Json(json!({"files": list.len(), "size": size, "sample": list.iter().take(5).map(|(_, v, _)| v).collect::<Vec<_>>()})))
}

/// Run every rule whose time has come (called every few minutes).
pub fn run_due(app: &Arc<App>) {
    let now = util::now();
    let due: Vec<Rule> = app.rules.read(|l| l.iter().filter(|r| r.enabled && now - r.last_run >= r.every_hours.max(1) as i64 * 3600).cloned().collect());
    for r in due {
        // Mark it first so a slow rule is not started twice.
        let id = r.id.clone();
        let _ = app.rules.update(|l| if let Some(x) = l.iter_mut().find(|x| x.id == id) { x.last_run = now; });
        start(app, &crate::svc::service_user(), r);
    }
}

fn start(app: &Arc<App>, user: &User, r: Rule) -> String {
    if r.kind == "copy" { start_copy(app, user, r) } else { start_clean(app, user, r, true) }
}

fn finish(app: &App, id: &str, result: &str, name: &str, kind: &str, extra: Value) {
    let r = result.to_string();
    let _ = app.rules.update(|l| {
        if let Some(x) = l.iter_mut().find(|x| x.id == id) {
            x.last_run = util::now();
            x.last_result = r.clone();
        }
    });
    let mut data = json!({"rule": name, "kind": kind, "result": result});
    if let (Some(o), Some(e)) = (data.as_object_mut(), extra.as_object()) {
        o.extend(e.clone());
    }
    app.events.push("rule_done", data);
}

/// Files a clean rule removes: (real path, path in the app, size). Protected files are never touched.
fn to_clean(app: &App, dir: &std::path::Path, vdir: &str, r: &Rule) -> Vec<(PathBuf, String, u64)> {
    let mut files: Vec<(PathBuf, String, u64, i64)> = Vec::new();
    let depth = if r.inside_folders { 32 } else { 1 };
    for e in walkdir::WalkDir::new(dir).min_depth(1).max_depth(depth).follow_links(false).into_iter().flatten() {
        if !e.file_type().is_file() {
            continue;
        }
        let name = e.file_name().to_string_lossy();
        if name.starts_with('.') {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        let rel = e.path().strip_prefix(dir).unwrap().to_string_lossy().to_string();
        let v = format!("{vdir}/{rel}");
        if app.path_is_protected(&v) {
            continue;
        }
        files.push((e.path().to_path_buf(), v, m.len(), util::mtime(&m)));
    }
    files.sort_by_key(|f| std::cmp::Reverse(f.3));
    let cutoff = r.older_than_days.map(|d| util::now() - d as i64 * 86400);
    files
        .into_iter()
        .enumerate()
        .filter(|(i, f)| {
            let too_old = cutoff.map(|c| f.3 < c).unwrap_or(false);
            let too_many = r.keep_newest.map(|k| *i >= k as usize).unwrap_or(false);
            too_old || too_many
        })
        .map(|(_, f)| (f.0, f.1, f.2))
        .collect()
}

pub fn start_clean(app: &Arc<App>, user: &User, r: Rule, saved: bool) -> String {
    let app2 = app.clone();
    let u = user.clone();
    let job = app.jobs.start("clean", &user.id, &format!("Cleaning {}", r.folder.rsplit('/').next().unwrap_or(&r.folder)), move |job| {
        let f = app2.check(&u, &r.folder, Level::Edit).map_err(|e| anyhow::anyhow!(e.msg))?;
        let list = to_clean(&app2, &f.full, &f.vpath(), &r);
        job.add_total(list.len().max(1) as u64);
        let (mut n, mut size) = (0u64, 0u64);
        for (_, v, s) in &list {
            job.checkpoint()?;
            if let Ok(res) = app2.resolve(v) {
                if crate::bin::trash(&app2, &u, &res).is_ok() {
                    n += 1;
                    size += s;
                }
            }
            job.add_done(1);
        }
        let result = format!("Removed {n} files ({})", util::human(size));
        app2.log(&u, "clean", &r.folder, &result);
        if saved {
            finish(&app2, &r.id, &result, &r.name, "clean", json!({"files": n, "size": size, "folder": r.folder}));
        } else {
            app2.events.push("rule_done", json!({"rule": r.name, "kind": "clean", "result": result, "files": n, "size": size, "folder": r.folder}));
        }
        Ok(Some(json!({"files": n, "size": size})))
    });
    job.id.clone()
}

fn start_copy(app: &Arc<App>, user: &User, r: Rule) -> String {
    let app2 = app.clone();
    let u = user.clone();
    let rt = tokio::runtime::Handle::current();
    let job = app.jobs.start("upload", &user.id, &format!("Sending {} to the network", r.folder.rsplit('/').next().unwrap_or(&r.folder)), move |job| {
        let started = util::now();
        let res = (|| -> anyhow::Result<(u64, u64)> {
            let f = app2.check(&u, &r.folder, Level::View).map_err(|e| anyhow::anyhow!(e.msg))?;
            let depth = if r.inside_folders { 32 } else { 1 };
            let mut todo = Vec::new();
            for e in walkdir::WalkDir::new(&f.full).min_depth(1).max_depth(depth).follow_links(false).into_iter().flatten() {
                if !e.file_type().is_file() || e.file_name().to_string_lossy().starts_with('.') {
                    continue;
                }
                let Ok(m) = e.metadata() else { continue };
                let rel = e.path().strip_prefix(&f.full).unwrap().to_string_lossy().to_string();
                // New or changed since the last good run; protected files never leave the house.
                if util::mtime(&m) >= r.sent_until && !app2.path_is_protected(&format!("{}/{rel}", f.vpath())) {
                    todo.push((e.path().to_path_buf(), rel, m.len()));
                }
            }
            if todo.is_empty() {
                return Ok((0, 0));
            }
            job.add_total(todo.iter().map(|t| t.2.max(1)).sum());
            let (n, size) = crate::net::send_files(&app2, &r.place, &r.remote_folder, &todo, job, &rt)?;
            Ok((n, size))
        })();
        match res {
            Ok((n, size)) => {
                let _ = app2.rules.update(|l| if let Some(x) = l.iter_mut().find(|x| x.id == r.id) { x.sent_until = started; });
                let result = format!("Sent {n} files ({})", util::human(size));
                app2.log(&u, "send to server", &r.folder, &result);
                finish(&app2, &r.id, &result, &r.name, "copy", json!({"files": n, "size": size, "folder": r.folder}));
                Ok(Some(json!({"files": n, "size": size})))
            }
            Err(e) => {
                finish(&app2, &r.id, &format!("Didn't finish: {e}"), &r.name, "copy", json!({"folder": r.folder}));
                Err(e)
            }
        }
    });
    job.id.clone()
}
