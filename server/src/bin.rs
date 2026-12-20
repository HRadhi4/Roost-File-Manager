//! Recycle bin: deleted things wait here for the chosen number of days.
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use crate::util;
use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Serialize, Deserialize, Clone)]
pub struct BinItem {
    pub id: String,
    pub name: String,
    pub from: String,
    pub root: String,
    pub deleted_at: i64,
    pub size: u64,
    pub kind: String,
    pub by: String,
}

fn bin_dir(app: &App) -> PathBuf {
    app.data("bin")
}

/// Move across drives too: rename when possible, otherwise copy then remove.
pub fn move_any(src: &Path, dst: &Path) -> std::io::Result<()> {
    if let Some(p) = dst.parent() {
        std::fs::create_dir_all(p)?;
    }
    match std::fs::rename(src, dst) {
        Ok(()) => Ok(()),
        Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
            copy_tree(src, dst)?;
            let m = std::fs::symlink_metadata(src)?;
            if m.is_dir() { std::fs::remove_dir_all(src) } else { std::fs::remove_file(src) }
        }
        Err(e) => Err(e),
    }
}

/// Copy a file or folder; links are copied as links, never followed.
pub fn copy_tree(src: &Path, dst: &Path) -> std::io::Result<()> {
    let m = std::fs::symlink_metadata(src)?;
    if m.file_type().is_symlink() {
        let target = std::fs::read_link(src)?;
        return std::os::unix::fs::symlink(target, dst);
    }
    if m.is_dir() {
        std::fs::create_dir_all(dst)?;
        for e in std::fs::read_dir(src)? {
            let e = e?;
            copy_tree(&e.path(), &dst.join(e.file_name()))?;
        }
        return Ok(());
    }
    std::fs::copy(src, dst).map(|_| ())
}

/// Put something in the bin (or delete it for good when the bin is off).
pub fn trash(app: &App, user: &User, r: &crate::app::Resolved) -> ApiResult<()> {
    let meta = std::fs::symlink_metadata(&r.full)?;
    if !app.settings.read(|s| s.bin_enabled) {
        if meta.is_dir() { std::fs::remove_dir_all(&r.full)? } else { std::fs::remove_file(&r.full)? }
        return Ok(());
    }
    let id = util::random_id(9);
    let dir = bin_dir(app).join(&id);
    std::fs::create_dir_all(&dir)?;
    let size = if meta.is_dir() { util::tree_size(&r.full).0 } else { meta.len() };
    let item = BinItem {
        id: id.clone(),
        name: r.name(),
        from: r.vpath(),
        root: r.root.id.clone(),
        deleted_at: util::now(),
        size,
        kind: util::kind_of(&r.name(), meta.is_dir()).into(),
        by: user.name.clone(),
    };
    crate::store::write_private(&dir.join("meta.json"), &serde_json::to_vec(&item).unwrap())?;
    if let Err(e) = move_any(&r.full, &dir.join("item")) {
        let _ = std::fs::remove_dir_all(&dir);
        return Err(e.into());
    }
    Ok(())
}

/// Size and number of things in the bin.
pub fn totals(app: &App) -> (u64, usize) {
    let v = items(app);
    (v.iter().map(|i| i.size).sum(), v.len())
}

fn items(app: &App) -> Vec<BinItem> {
    let mut v: Vec<BinItem> = std::fs::read_dir(bin_dir(app))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| std::fs::read(e.path().join("meta.json")).ok())
        .filter_map(|b| serde_json::from_slice(&b).ok())
        .collect();
    v.sort_by_key(|i: &BinItem| std::cmp::Reverse(i.deleted_at));
    v
}

/// Remove what has waited longer than the chosen days.
pub fn purge_old(app: &App) {
    let days = app.settings.read(|s| s.bin_days).max(1) as i64;
    for i in items(app) {
        if util::now() - i.deleted_at > days * 86400 {
            let _ = std::fs::remove_dir_all(bin_dir(app).join(&i.id));
        }
    }
}

#[derive(Serialize)]
pub struct BinView {
    items: Vec<serde_json::Value>,
    total: u64,
    days: u32,
}

pub async fn list(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<BinView>> {
    let days = app.settings.read(|s| s.bin_days);
    // People who aren't admins never see protected files, deleted ones included.
    let mine: Vec<BinItem> = items(&app).into_iter().filter(|i| app.level(&user, &i.root) >= Level::Edit && (user.admin || !app.path_is_protected(&i.from))).collect();
    let total = mine.iter().map(|i| i.size).sum();
    let items = mine
        .into_iter()
        .map(|i| {
            let left = (days as i64 * 86400 - (util::now() - i.deleted_at)).max(0) / 86400;
            let mut v = serde_json::to_value(&i).unwrap();
            v["days_left"] = left.into();
            v
        })
        .collect();
    Ok(Json(BinView { items, total, days }))
}

#[derive(Deserialize)]
pub struct Ids {
    #[serde(default)]
    ids: Vec<String>,
    #[serde(default)]
    all: bool,
}

pub async fn restore(State(app): State<Arc<App>>, user: User, Json(q): Json<Ids>) -> ApiResult<Json<serde_json::Value>> {
    let mut restored = Vec::new();
    for i in items(&app) {
        if !(q.all || q.ids.contains(&i.id)) {
            continue;
        }
        if app.level(&user, &i.root) < Level::Edit || (!user.admin && app.path_is_protected(&i.from)) {
            continue;
        }
        let r = app.resolve(&i.from)?;
        let parent = r.full.parent().ok_or_else(|| ApiError::bad("Can't restore here."))?.to_path_buf();
        std::fs::create_dir_all(&parent)?;
        crate::app::check_inside(&r.root.path, &parent)?;
        let dst = util::free_name(&parent, &r.name());
        move_any(&bin_dir(&app).join(&i.id).join("item"), &dst)?;
        let _ = std::fs::remove_dir_all(bin_dir(&app).join(&i.id));
        app.log(&user, "restore", &i.from, "");
        restored.push(i.from);
    }
    Ok(Json(serde_json::json!({ "restored": restored })))
}

pub async fn empty(State(app): State<Arc<App>>, user: User, Json(q): Json<Ids>) -> ApiResult<Json<serde_json::Value>> {
    let mut n = 0;
    for i in items(&app) {
        if (q.all || q.ids.contains(&i.id)) && app.level(&user, &i.root) >= Level::Edit && (user.admin || !app.path_is_protected(&i.from)) {
            std::fs::remove_dir_all(bin_dir(&app).join(&i.id))?;
            app.log(&user, "delete for good", &i.from, "");
            n += 1;
        }
    }
    Ok(Json(serde_json::json!({ "removed": n })))
}
