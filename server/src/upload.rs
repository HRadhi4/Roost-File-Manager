//! Uploads in pieces, so a dropped Wi-Fi connection only means carrying on where it stopped.
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use crate::util;
use axum::body::Bytes;
use axum::extract::{Path as AxPath, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub struct Upload {
    owner: String,
    dir: String,
    name: String,
    size: u64,
    offset: u64,
    tmp: PathBuf,
    touched: Instant,
}

pub struct Uploads {
    dir: PathBuf,
    map: Mutex<HashMap<String, Upload>>,
}

pub const CHUNK_MAX: usize = 16 * 1024 * 1024;

impl Uploads {
    pub fn new(dir: PathBuf) -> Uploads {
        let _ = std::fs::remove_dir_all(&dir); // leftovers from before a restart
        let _ = std::fs::create_dir_all(&dir);
        Uploads { dir, map: Mutex::new(HashMap::new()) }
    }

    fn sweep(&self, m: &mut HashMap<String, Upload>) {
        m.retain(|_, u| {
            let keep = u.touched.elapsed() < Duration::from_secs(24 * 3600);
            if !keep {
                let _ = std::fs::remove_file(&u.tmp);
            }
            keep
        });
    }
}

#[derive(Deserialize)]
pub struct Start {
    dir: String,
    name: String,
    size: u64,
}

pub async fn start(State(app): State<Arc<App>>, user: User, Json(q): Json<Start>) -> ApiResult<Json<Value>> {
    crate::app::check_new_name(&q.name)?;
    let d = app.check(&user, &q.dir, Level::Upload)?;
    if !std::fs::metadata(&d.full).map(|m| m.is_dir()).unwrap_or(false) {
        return Err(ApiError::bad("Choose a folder to upload into."));
    }
    let (free, _) = util::disk_space(&d.full);
    if free > 0 && q.size > free {
        return Err(ApiError::bad("There isn't enough free space for this file."));
    }
    let mut m = app.uploads.map.lock().unwrap();
    app.uploads.sweep(&mut m);
    if let Some((id, u)) = m.iter().find(|(_, u)| u.owner == user.id && u.dir == d.vpath() && u.name == q.name && u.size == q.size) {
        return Ok(Json(json!({"id": id, "offset": u.offset})));
    }
    if m.values().filter(|u| u.owner == user.id).count() >= 50 {
        return Err(ApiError::bad("Too many uploads at once. Let some finish first."));
    }
    let id = util::random_id(12);
    let tmp = app.uploads.dir.join(format!("{id}.part"));
    std::fs::File::create(&tmp)?;
    m.insert(id.clone(), Upload { owner: user.id.clone(), dir: d.vpath(), name: q.name, size: q.size, offset: 0, tmp, touched: Instant::now() });
    Ok(Json(json!({"id": id, "offset": 0})))
}

#[derive(Deserialize)]
pub struct Off {
    offset: u64,
}

pub async fn status(State(app): State<Arc<App>>, user: User, AxPath(id): AxPath<String>) -> ApiResult<Json<Value>> {
    let m = app.uploads.map.lock().unwrap();
    let u = m.get(&id).filter(|u| u.owner == user.id).ok_or_else(|| ApiError::not_found("That upload expired. Start it again."))?;
    Ok(Json(json!({"offset": u.offset, "size": u.size})))
}

pub async fn chunk(State(app): State<Arc<App>>, user: User, AxPath(id): AxPath<String>, Query(q): Query<Off>, body: Bytes) -> ApiResult<Json<Value>> {
    let tmp = {
        let m = app.uploads.map.lock().unwrap();
        let u = m.get(&id).filter(|u| u.owner == user.id).ok_or_else(|| ApiError::not_found("That upload expired. Start it again."))?;
        if q.offset != u.offset {
            return Err(ApiError::conflict("Out of step").with(json!({"offset": u.offset})));
        }
        if u.offset + body.len() as u64 > u.size {
            return Err(ApiError::bad("More data than the file size."));
        }
        u.tmp.clone()
    };
    let len = body.len() as u64;
    let off = q.offset;
    tokio::task::spawn_blocking(move || -> std::io::Result<()> {
        let mut f = std::fs::OpenOptions::new().write(true).open(&tmp)?;
        f.seek(SeekFrom::Start(off))?;
        f.write_all(&body)?;
        Ok(())
    })
    .await
    .map_err(|_| ApiError::internal("Saving stopped."))??;
    let mut m = app.uploads.map.lock().unwrap();
    let u = m.get_mut(&id).ok_or_else(|| ApiError::not_found("That upload expired."))?;
    u.offset = off + len;
    u.touched = Instant::now();
    Ok(Json(json!({"offset": u.offset})))
}

#[derive(Deserialize)]
pub struct Finish {
    #[serde(default = "kb")]
    conflict: String,
}
fn kb() -> String { "keep_both".into() }

pub async fn finish(State(app): State<Arc<App>>, user: User, AxPath(id): AxPath<String>, Json(q): Json<Finish>) -> ApiResult<Json<Value>> {
    let u = {
        let mut m = app.uploads.map.lock().unwrap();
        let u = m.get(&id).filter(|u| u.owner == user.id).ok_or_else(|| ApiError::not_found("That upload expired."))?;
        if u.offset != u.size {
            return Err(ApiError::bad("The upload isn't complete yet."));
        }
        m.remove(&id).unwrap()
    };
    let d = app.check(&user, &u.dir, Level::Upload)?;
    let target = d.full.join(&u.name);
    let target = if std::fs::symlink_metadata(&target).is_ok() {
        match q.conflict.as_str() {
            "skip" => {
                let _ = std::fs::remove_file(&u.tmp);
                return Ok(Json(json!({"skipped": true})));
            }
            "replace" => {
                let r = app.check(&user, &format!("{}/{}", u.dir, u.name), Level::Edit)?;
                app.require_open(&user, &r)?;
                crate::bin::trash(&app, &user, &r)?;
                target
            }
            _ => util::free_name(&d.full, &u.name),
        }
    } else {
        target
    };
    crate::app::check_inside(&d.root.path, &target)?;
    let (tmp, t2) = (u.tmp.clone(), target.clone());
    tokio::task::spawn_blocking(move || crate::bin::move_any(&tmp, &t2)).await.map_err(|_| ApiError::internal("Saving stopped."))??;
    let name = target.file_name().unwrap().to_string_lossy().to_string();
    let vpath = format!("{}/{}", u.dir, name);
    app.log(&user, "upload", &vpath, &format!("{} bytes", u.size));
    app.events.push("upload_done", json!({"path": vpath, "name": name, "folder": crate::search::parent_of(&vpath), "size": u.size, "by": user.name}));
    Ok(Json(json!({"path": vpath, "name": name})))
}

pub async fn cancel(State(app): State<Arc<App>>, user: User, AxPath(id): AxPath<String>) -> ApiResult<Json<Value>> {
    let mut m = app.uploads.map.lock().unwrap();
    if let Some(u) = m.get(&id).filter(|u| u.owner == user.id) {
        let _ = std::fs::remove_file(&u.tmp);
        m.remove(&id);
    }
    Ok(Json(json!({"ok": true})))
}
