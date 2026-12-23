//! Everyday file work: look around, make, rename, delete, copy, move, download.
use crate::app::{check_name, check_new_name, App, Resolved, User};
use crate::error::{ApiError, ApiResult};
use crate::jobs::Job;
use crate::settings::{Level, Prefs, Recent};
use crate::util;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use axum::response::Response;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Deserialize)]
pub struct PathQ {
    pub path: String,
    #[serde(default)]
    pub hidden: bool,
}

#[derive(Serialize)]
pub struct Entry {
    pub name: String,
    pub path: String,
    pub kind: &'static str,
    pub dir: bool,
    pub size: u64,
    pub items: Option<u64>,
    pub modified: i64,
    pub protected: bool,
    pub link: bool,
    pub editable: bool,
}

pub fn entry(app: &App, r: &Resolved, meta: &std::fs::Metadata, link: bool) -> Entry {
    let name = r.name();
    let dir = meta.is_dir();
    let protected = app.is_protected(r);
    let items = if dir { std::fs::read_dir(&r.full).ok().map(|d| d.take(100_000).count() as u64) } else { None };
    Entry {
        kind: if protected && !dir { "lock" } else { util::kind_of(&name, dir) },
        editable: !dir && util::is_text(&name),
        path: r.vpath(),
        size: if dir { 0 } else { meta.len() },
        modified: util::mtime(meta),
        name,
        dir,
        items,
        protected,
        link,
    }
}

pub async fn me(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    let roots: Vec<Value> = app
        .cfg
        .roots
        .iter()
        .filter(|r| app.level(&user, &r.id) >= Level::View)
        .map(|r| {
            let (free, total) = util::disk_space(&r.path);
            json!({"id": r.id, "label": r.label, "level": app.level(&user, &r.id), "free": free, "total": total, "writable": r.writable})
        })
        .collect();
    let prefs = app.prefs.read(|p| p.get(&user.id).cloned().unwrap_or_default());
    let s = app.settings.get();
    Ok(Json(json!({
        "user": user,
        "roots": roots,
        "prefs": prefs,
        "mode": if app.cfg.mode == crate::config::Mode::App { "app" } else { "standalone" },
        "version": env!("CARGO_PKG_VERSION"),
        "bin_days": s.bin_days,
        "bin_enabled": s.bin_enabled,
        "ask_replace": s.ask_replace,
        "share_links": s.share_links,
    })))
}

pub async fn list(State(app): State<Arc<App>>, user: User, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    let r = app.check(&user, &q.path, Level::View)?;
    let admin = user.admin;
    let app2 = app.clone();
    let (entries, parent_meta) = tokio::task::spawn_blocking(move || -> ApiResult<(Vec<Entry>, std::fs::Metadata)> {
        let pm = std::fs::metadata(&r.full)?;
        if !pm.is_dir() {
            return Err(ApiError::bad("That is a file, not a folder."));
        }
        let mut out = Vec::new();
        for e in std::fs::read_dir(&r.full)? {
            let Ok(e) = e else { continue };
            let name = e.file_name().to_string_lossy().to_string();
            if !q.hidden && name.starts_with('.') {
                continue;
            }
            if check_name(&name).is_err() {
                continue;
            }
            let child = format!("{}/{}", r.vpath(), name);
            let Ok(cr) = app2.resolve(&child) else { continue }; // links leading outside are not shown
            let lm = std::fs::symlink_metadata(&cr.full);
            let link = lm.as_ref().map(|m| m.file_type().is_symlink()).unwrap_or(false);
            let Ok(m) = std::fs::metadata(&cr.full) else { continue };
            // People who aren't admins never see protected files, not even their names.
            if !admin && m.is_file() && app2.is_protected(&cr) {
                continue;
            }
            out.push(entry(&app2, &cr, &m, link));
        }
        Ok((out, pm))
    })
    .await
    .map_err(|_| ApiError::internal("Listing stopped."))??;
    let _ = parent_meta;
    let r = app.resolve(&q.path)?;
    let (free, total) = util::disk_space(&r.full);
    Ok(Json(json!({
        "path": r.vpath(),
        "name": r.name(),
        "root": r.root.id,
        "level": app.level(&user, &r.root.id),
        "free": free, "total": total,
        "entries": entries,
    })))
}

pub async fn stat(State(app): State<Arc<App>>, user: User, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    let r = app.check(&user, &q.path, Level::View)?;
    let m = std::fs::metadata(&r.full)?;
    // As in folder lists: people who aren't admins don't learn that a protected file is there.
    if !user.admin && m.is_file() && app.is_protected(&r) {
        return Err(ApiError::not_found("That file isn't there any more."));
    }
    let mut e = serde_json::to_value(entry(&app, &r, &m, false)).unwrap();
    if m.is_dir() {
        let full = r.full.clone();
        let (bytes, files) = tokio::task::spawn_blocking(move || util::tree_size(&full)).await.unwrap_or((0, 0));
        e["size"] = bytes.into();
        e["files"] = files.into();
    }
    e["unlocked"] = app.is_unlocked(&user, &r.vpath()).into();
    Ok(Json(e))
}

#[derive(Deserialize)]
pub struct NameQ {
    path: String,
    name: String,
}

pub async fn mkdir(State(app): State<Arc<App>>, user: User, Json(q): Json<NameQ>) -> ApiResult<Json<Value>> {
    check_new_name(&q.name)?;
    let r = app.check(&user, &format!("{}/{}", q.path, q.name), Level::Upload)?;
    std::fs::create_dir(&r.full)?;
    app.log(&user, "new folder", &r.vpath(), "");
    Ok(Json(json!({"path": r.vpath()})))
}

pub async fn newfile(State(app): State<Arc<App>>, user: User, Json(q): Json<NameQ>) -> ApiResult<Json<Value>> {
    check_new_name(&q.name)?;
    let r = app.check(&user, &format!("{}/{}", q.path, q.name), Level::Upload)?;
    std::fs::OpenOptions::new().write(true).create_new(true).open(&r.full)?;
    app.log(&user, "new file", &r.vpath(), "");
    Ok(Json(json!({"path": r.vpath()})))
}

pub async fn rename(State(app): State<Arc<App>>, user: User, Json(q): Json<NameQ>) -> ApiResult<Json<Value>> {
    check_new_name(&q.name)?;
    let r = app.check(&user, &q.path, Level::Edit)?;
    if r.rel.is_empty() {
        return Err(ApiError::bad("A main place can't be renamed."));
    }
    app.require_open(&user, &r)?;
    let parent = r.parent_vpath().unwrap();
    let to = app.check(&user, &format!("{parent}/{}", q.name), Level::Edit)?;
    if to.full != r.full && std::fs::symlink_metadata(&to.full).is_ok() && !q.name.eq_ignore_ascii_case(&r.name()) {
        return Err(ApiError::conflict("Something with that name is already there."));
    }
    if !app.keeps_protection(&r, &to.vpath()) {
        return Err(ApiError::forbidden("This holds protected files that would stop being protected under the new name. Keep the name, or ask an admin to change the protected list."));
    }
    std::fs::rename(&r.full, &to.full)?;
    crate::tags::moved(&app, &r.vpath(), &to.vpath());
    app.log(&user, "rename", &r.vpath(), &q.name);
    Ok(Json(json!({"path": to.vpath()})))
}

#[derive(Deserialize)]
pub struct RenameMany {
    paths: Vec<String>,
    /// "date_number", "add", "replace", "case"
    mode: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    at_end: bool,
    #[serde(default)]
    find: String,
    #[serde(default)]
    replace: String,
    #[serde(default = "one")]
    start: u32,
    #[serde(default)]
    case: String,
    #[serde(default)]
    dry_run: bool,
}
fn one() -> u32 { 1 }

fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    }
}

pub async fn rename_many(State(app): State<Arc<App>>, user: User, Json(q): Json<RenameMany>) -> ApiResult<Json<Value>> {
    if q.paths.is_empty() || q.paths.len() > 5000 {
        return Err(ApiError::bad("Choose between 1 and 5000 files."));
    }
    let width = (q.start as usize + q.paths.len()).to_string().len().max(2);
    let mut plan = Vec::new();
    let mut listed = std::collections::HashSet::new();
    for (i, p) in q.paths.iter().enumerate() {
        let r = app.check(&user, p, Level::Edit)?;
        if r.rel.is_empty() {
            return Err(ApiError::bad("A main place can't be renamed."));
        }
        // The same file twice would be renamed twice.
        if !listed.insert(r.full.clone()) {
            continue;
        }
        app.require_open(&user, &r)?;
        let old = r.name();
        let (stem, ext) = split_ext(&old);
        let new = match q.mode.as_str() {
            "date_number" => {
                let m = std::fs::metadata(&r.full)?;
                let d = util::ymd(util::mtime(&m));
                format!("{}{}_{:0width$}{}", q.text, d, q.start as usize + i, ext.to_lowercase(), width = width)
            }
            "number" => format!("{}{:0width$}{}", q.text, q.start as usize + i, ext.to_lowercase(), width = width),
            "add" if q.at_end => format!("{stem}{}{ext}", q.text),
            "add" => format!("{}{old}", q.text),
            "replace" if !q.find.is_empty() => format!("{}{ext}", stem.replace(&q.find, &q.replace)),
            "case" => match q.case.as_str() {
                "upper" => format!("{}{ext}", stem.to_uppercase()),
                "lower" => format!("{}{ext}", stem.to_lowercase()),
                _ => format!(
                    "{}{ext}",
                    stem.split(' ')
                        .map(|w| {
                            let mut c = w.chars();
                            c.next().map(|f| f.to_uppercase().collect::<String>() + &c.as_str().to_lowercase()).unwrap_or_default()
                        })
                        .collect::<Vec<_>>()
                        .join(" ")
                ),
            },
            _ => old.clone(),
        };
        check_new_name(&new)?;
        if new != old && !app.keeps_protection(&r, &format!("{}/{new}", r.parent_vpath().unwrap_or_default())) {
            return Err(ApiError::forbidden("This holds protected files that would stop being protected under the new name. Keep the name, or ask an admin to change the protected list."));
        }
        plan.push((r, old, new));
    }
    // Two files may not end up with the same name.
    let mut seen = std::collections::HashSet::new();
    let mut preview = Vec::new();
    for (r, old, new) in &plan {
        let key = format!("{}/{}", r.parent_vpath().unwrap_or_default(), new.to_lowercase());
        let clash = !seen.insert(key) || (new != old && std::fs::symlink_metadata(r.full.with_file_name(new)).is_ok() && !new.eq_ignore_ascii_case(old));
        preview.push(json!({"path": r.vpath(), "old": old, "new": new, "clash": clash}));
    }
    if q.dry_run {
        return Ok(Json(json!({ "preview": preview })));
    }
    if preview.iter().any(|p| p["clash"] == true) {
        return Err(ApiError::conflict("Some new names are already taken. Change the pattern and try again.").with(json!(preview)));
    }
    // Rename through temporary names so swaps never collide.
    let mut undo = Vec::new();
    // If anything fails on the way, everything goes back to its old name.
    let tmp: Vec<PathBuf> = plan.iter().map(|(r, _, _)| r.full.with_file_name(format!(".rfm-rename-{}", util::random_id(6)))).collect();
    let mut moved = 0;
    for ((r, _, _), t) in plan.iter().zip(&tmp) {
        if let Err(e) = std::fs::rename(&r.full, t) {
            for ((r2, _, _), t2) in plan.iter().zip(&tmp).take(moved) {
                let _ = std::fs::rename(t2, &r2.full);
            }
            return Err(e.into());
        }
        moved += 1;
    }
    let mut done = 0;
    for ((r, old, new), t) in plan.iter().zip(&tmp) {
        let dst = r.full.with_file_name(new);
        if let Err(e) = std::fs::rename(t, &dst) {
            for (i, ((r2, _, new2), t2)) in plan.iter().zip(&tmp).enumerate() {
                let from = if i < done { r2.full.with_file_name(new2) } else { t2.clone() };
                let _ = std::fs::rename(from, &r2.full);
            }
            return Err(e.into());
        }
        done += 1;
        undo.push(json!({"path": format!("{}/{}", r.parent_vpath().unwrap_or_default(), new), "name": old}));
    }
    // In two steps, so names that swap places ("a" to "b", "b" to "c") don't mix.
    let moves: Vec<(String, String, String)> = plan.iter().map(|(r, _, new)| (r.vpath(), format!("{}\n", r.vpath()), format!("{}/{}", r.parent_vpath().unwrap_or_default(), new))).collect();
    for (from, between, _) in &moves {
        crate::tags::moved(&app, from, between);
    }
    for (_, between, to) in &moves {
        crate::tags::moved(&app, between, to);
    }
    app.log(&user, "rename many", &q.paths[0], &format!("{} files", plan.len()));
    Ok(Json(json!({ "preview": preview, "undo": undo })))
}

#[derive(Deserialize)]
pub struct Paths {
    paths: Vec<String>,
}

pub async fn delete(State(app): State<Arc<App>>, user: User, Json(q): Json<Paths>) -> ApiResult<Json<Value>> {
    let mut done = 0;
    for p in &q.paths {
        let r = app.check(&user, p, Level::Edit)?;
        if r.rel.is_empty() {
            return Err(ApiError::bad("A main place can't be deleted."));
        }
        app.require_open(&user, &r)?;
        crate::bin::trash(&app, &user, &r)?;
        app.log(&user, "delete", &r.vpath(), "");
        done += 1;
    }
    Ok(Json(json!({"deleted": done, "bin": app.settings.read(|s| s.bin_enabled)})))
}

#[derive(Deserialize)]
pub struct Transfer {
    /// "copy" or "move"
    op: String,
    sources: Vec<String>,
    dest: String,
    /// "keep_both", "replace" or "skip"
    #[serde(default = "keep_both")]
    conflict: String,
}
fn keep_both() -> String { "keep_both".into() }

pub async fn conflicts(State(app): State<Arc<App>>, user: User, Json(q): Json<Transfer>) -> ApiResult<Json<Value>> {
    let dest = app.check(&user, &q.dest, Level::View)?;
    let mut names = Vec::new();
    for s in &q.sources {
        let r = app.check(&user, s, Level::View)?;
        if std::fs::symlink_metadata(dest.full.join(r.name())).is_ok() {
            names.push(r.name());
        }
    }
    Ok(Json(json!({ "names": names })))
}

pub async fn transfer(State(app): State<Arc<App>>, user: User, Json(q): Json<Transfer>) -> ApiResult<Json<Value>> {
    let moving = q.op == "move";
    let need_dest = if q.conflict == "replace" { Level::Edit } else { Level::Upload };
    let dest = app.check(&user, &q.dest, need_dest)?;
    if !std::fs::metadata(&dest.full).map(|m| m.is_dir()).unwrap_or(false) {
        return Err(ApiError::bad("Choose a folder to put them in."));
    }
    let mut srcs = Vec::new();
    for s in &q.sources {
        let r = app.check(&user, s, if moving { Level::Edit } else { Level::View })?;
        if r.rel.is_empty() {
            return Err(ApiError::bad("A main place can't be copied or moved as a whole. Open it and choose what's inside."));
        }
        app.require_open(&user, &r)?;
        if dest.full.starts_with(&r.full) {
            return Err(ApiError::bad("A folder can't go inside itself."));
        }
        srcs.push(r);
    }
    let title = format!("{} {} {} to {}", if moving { "Moving" } else { "Copying" }, srcs.len(), if srcs.len() == 1 { "item" } else { "items" }, dest.name());
    // Protected files inside copied folders come along only for a person who is an admin
    // (they stay protected where they land). Automations never take them.
    let admin = user.admin && user.id != "automation";
    let app2 = app.clone();
    let conflict = q.conflict.clone();
    let who = user.clone();
    let dest_v = dest.vpath();
    let job = app.jobs.start(&q.op, &user.id, &title, move |job| {
        for s in &srcs {
            job.add_total(util::tree_size(&s.full).0.max(1));
        }
        // What landed where, so the person can undo it. Replaced files aren't listed: their old
        // copies are already in the bin.
        let mut placed = Vec::new();
        for s in &srcs {
            let name = s.name();
            let target = dest.full.join(&name);
            let mut replaced = false;
            let target = if std::fs::symlink_metadata(&target).is_ok() {
                match conflict.as_str() {
                    "skip" => continue,
                    "replace" => {
                        if target == s.full {
                            continue;
                        }
                        let tr = app2.resolve(&format!("{}/{}", dest.vpath(), name))?;
                        // A protected file is only replaced by someone who opened it just now.
                        app2.require_open(&who, &tr)?;
                        let u = User { id: "system".into(), name: "replace".into(), admin: true, token: None, username: None };
                        crate::bin::trash(&app2, &u, &tr)?;
                        replaced = true;
                        target
                    }
                    _ => util::free_name(&dest.full, &name),
                }
            } else {
                target
            };
            // Whatever lands here keeps its protection, or it doesn't go.
            let landed = format!("{}/{}", dest_v, target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
            if (moving || admin) && !app2.keeps_protection(s, &landed) {
                anyhow::bail!("{} holds protected files that would stop being protected there. Nothing more was moved or copied.", name);
            }
            if moving {
                job.set_current(&name);
                match std::fs::rename(&s.full, &target) {
                    Ok(()) => job.add_done(util::tree_size(&target).0.max(1)),
                    Err(e) if e.raw_os_error() == Some(libc::EXDEV) => {
                        // A move takes everything along (protected files stay protected where they
                        // land), because the original is removed afterwards.
                        copy_with_progress(&app2, job, &s.full, &target, &s.vpath(), true)?;
                        let m = std::fs::symlink_metadata(&s.full)?;
                        if m.is_dir() { std::fs::remove_dir_all(&s.full)? } else { std::fs::remove_file(&s.full)? }
                    }
                    Err(e) => return Err(e.into()),
                }
                crate::tags::moved(&app2, &s.vpath(), &landed);
            } else {
                copy_with_progress(&app2, job, &s.full, &target, &s.vpath(), admin)?;
            }
            if !replaced {
                let to_name = target.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                placed.push(json!({ "from": s.vpath(), "to": format!("{dest_v}/{to_name}") }));
            }
        }
        Ok(Some(json!({ "placed": placed })))
    });
    app.log(&user, &q.op, &q.sources.join(", "), &q.dest);
    Ok(Json(json!({ "job": job.id })))
}

#[derive(Deserialize)]
pub struct Placed {
    from: String,
    to: String,
}
#[derive(Deserialize)]
pub struct UndoTransfer {
    op: String,
    placed: Vec<Placed>,
}

/// Undo a copy (the copies go to the bin) or a move (each item goes back where it was).
/// Every path is checked exactly as if the person did it by hand.
pub async fn undo_transfer(State(app): State<Arc<App>>, user: User, Json(q): Json<UndoTransfer>) -> ApiResult<Json<Value>> {
    if q.placed.len() > 10_000 {
        return Err(ApiError::bad("Too many items to undo at once."));
    }
    let mut undone = 0;
    for p in &q.placed {
        let to = app.check(&user, &p.to, Level::Edit)?;
        if to.rel.is_empty() {
            continue;
        }
        app.require_open(&user, &to)?;
        if q.op == "copy" {
            crate::bin::trash(&app, &user, &to)?;
        } else {
            let from = app.check(&user, &p.from, Level::Upload)?;
            if from.rel.is_empty() {
                continue;
            }
            let back = app.check(&user, p.from.rsplit_once('/').map(|x| x.0).unwrap_or(""), Level::Upload)?;
            if !std::fs::metadata(&back.full).map(|m| m.is_dir()).unwrap_or(false) {
                return Err(ApiError::bad("The folder it came from is gone, so it can't go back."));
            }
            if std::fs::symlink_metadata(&from.full).is_ok() {
                return Err(ApiError::bad("Something with the same name is back in the old folder, so it can't go back."));
            }
            if from.full.starts_with(&to.full) {
                return Err(ApiError::bad("A folder can't go inside itself."));
            }
            if !app.keeps_protection(&to, &from.vpath()) {
                return Err(ApiError::forbidden("This holds protected files that would stop being protected under the new name. Keep the name, or ask an admin to change the protected list."));
            }
            std::fs::rename(&to.full, &from.full).map_err(|_| ApiError::bad("It couldn't go back. Move it by hand."))?;
            crate::tags::moved(&app, &to.vpath(), &from.vpath());
        }
        undone += 1;
    }
    app.log(&user, "undo", &q.op, &undone.to_string());
    Ok(Json(json!({ "undone": undone })))
}

/// Copy a tree, reporting bytes. Links are copied as links. Protected files go along only for admins.
pub fn copy_with_progress(app: &App, job: &Job, src: &Path, dst: &Path, vsrc: &str, admin: bool) -> anyhow::Result<()> {
    use std::io::{Read, Write};
    let m = std::fs::symlink_metadata(src)?;
    if m.file_type().is_symlink() {
        // Only links that stay beside or below themselves are copied; one that climbs up ("..")
        // or starts at "/" could lead somewhere else once it lands in another folder.
        let to = std::fs::read_link(src)?;
        if to.is_relative() && to.components().all(|c| matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir)) {
            std::os::unix::fs::symlink(to, dst)?;
        }
        return Ok(());
    }
    if m.is_dir() {
        std::fs::create_dir_all(dst)?;
        for e in std::fs::read_dir(src)? {
            let e = e?;
            let n = e.file_name().to_string_lossy().to_string();
            copy_with_progress(app, job, &e.path(), &dst.join(&n), &format!("{vsrc}/{n}"), admin)?;
        }
        return Ok(());
    }
    if !admin && app.path_is_protected(vsrc) {
        return Ok(());
    }
    job.set_current(&src.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default());
    let mut r = std::fs::File::open(src)?;
    let tmp = dst.with_file_name(format!(".rfm-part-{}", util::random_id(6)));
    let result = (|| -> anyhow::Result<()> {
        let mut w = std::fs::File::create(&tmp)?;
        let mut buf = vec![0u8; 1 << 20];
        loop {
            job.checkpoint()?;
            let n = r.read(&mut buf)?;
            if n == 0 {
                break;
            }
            w.write_all(&buf[..n])?;
            job.add_done(n as u64);
        }
        w.sync_all()?;
        let _ = std::fs::set_permissions(&tmp, m.permissions());
        let _ = filetime::set_file_mtime(&tmp, filetime::FileTime::from_last_modification_time(&m));
        std::fs::rename(&tmp, dst)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

pub async fn download(State(app): State<Arc<App>>, user: User, Query(q): Query<PathQ>, h: HeaderMap) -> ApiResult<Response> {
    let r = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &r)?;
    let m = std::fs::metadata(&r.full)?;
    if m.is_file() {
        app.log(&user, "download", &r.vpath(), "");
        return crate::serve::file(&r.full, &r.name(), true, &h).await;
    }
    // A folder comes as a ZIP; protected files inside are left out.
    let tmp = app.data("tmp").join(format!("{}.zip", util::random_id(8)));
    std::fs::create_dir_all(tmp.parent().unwrap())?;
    let (app2, r2, tmp2, uid) = (app.clone(), r.clone(), tmp.clone(), user.id.clone());
    tokio::task::spawn_blocking(move || crate::archive::zip_tree(&app2, &r2, &tmp2, None, &|v| !app2.path_is_protected(v) || app2.is_unlocked(&User { id: uid.clone(), name: String::new(), admin: true, token: None, username: None }, v)))
        .await
        .map_err(|_| ApiError::internal("Zipping stopped."))??;
    app.log(&user, "download", &r.vpath(), "as zip");
    let res = crate::serve::file(&tmp, &format!("{}.zip", r.name()), true, &h).await;
    let _ = std::fs::remove_file(&tmp); // the open file keeps streaming
    res
}

pub async fn raw(State(app): State<Arc<App>>, user: User, Query(q): Query<PathQ>, h: HeaderMap) -> ApiResult<Response> {
    let r = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &r)?;
    if !std::fs::metadata(&r.full)?.is_file() {
        return Err(ApiError::bad("That is a folder."));
    }
    crate::serve::file(&r.full, &r.name(), false, &h).await
}

#[derive(Deserialize)]
pub struct ThumbQ {
    path: String,
    #[serde(default = "s256")]
    s: u32,
}
fn s256() -> u32 { 256 }

pub async fn thumb(State(app): State<Arc<App>>, user: User, Query(q): Query<ThumbQ>, h: HeaderMap) -> ApiResult<Response> {
    let r = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &r)?;
    thumb_of(&app, &r, q.s, &h).await
}

/// A small preview of a picture, made once and kept.
pub async fn thumb_of(app: &App, r: &Resolved, size: u32, h: &HeaderMap) -> ApiResult<Response> {
    let m = std::fs::metadata(&r.full)?;
    let size = size.clamp(64, 1024);
    let key = blake3::hash(format!("{}|{}|{}|{}", r.full.display(), util::mtime(&m), m.len(), size).as_bytes()).to_hex().to_string();
    let out = app.data("thumbs").join(&key[..2]).join(format!("{key}.jpg"));
    if !out.exists() {
        if m.len() > 80_000_000 {
            return Err(ApiError::bad("Too big for a preview."));
        }
        let (src, dst) = (r.full.clone(), out.clone());
        tokio::task::spawn_blocking(move || -> anyhow::Result<()> {
            let img = crate::imgedit::open_oriented(&src)?;
            let t = img.thumbnail(size, size).to_rgb8();
            std::fs::create_dir_all(dst.parent().unwrap())?;
            t.save_with_format(&dst, image::ImageFormat::Jpeg)?;
            Ok(())
        })
        .await
        .map_err(|_| ApiError::internal("Preview stopped."))?
        .map_err(|_| ApiError::bad("No preview for this file."))?;
    }
    let mut res = crate::serve::file(&out, "thumb.jpg", false, h).await?;
    res.headers_mut().insert(axum::http::header::CACHE_CONTROL, "private, max-age=86400".parse().unwrap());
    Ok(res)
}

// ---------- protected files ----------

#[derive(Deserialize)]
pub struct UnlockQ {
    path: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    code: String,
}

pub async fn unlock(State(app): State<Arc<App>>, user: User, Json(q): Json<UnlockQ>) -> ApiResult<Json<Value>> {
    let r = app.check(&user, &q.path, Level::View)?;
    if !user.admin {
        return Err(ApiError::forbidden("Only an admin can open protected files."));
    }
    {
        let mut f = app.pw_fails.lock().unwrap();
        let v = f.entry(user.id.clone()).or_default();
        v.retain(|t| t.elapsed() < std::time::Duration::from_secs(600));
        if v.len() >= 5 {
            return Err(ApiError::new(axum::http::StatusCode::TOO_MANY_REQUESTS, "Too many tries. Wait ten minutes and try again."));
        }
    }
    let ok = if !q.code.is_empty() {
        let flow = app.pending_codes.lock().unwrap().remove(&user.id);
        match flow {
            Some((flow_id, vpath, at)) if vpath == r.vpath() && at.elapsed().as_secs() < 300 => app.ha.check_code(&flow_id, &q.code).await.unwrap_or(false),
            _ => false,
        }
    } else {
        let username = match user.username.clone() {
            Some(u) => u,
            None => app.ha.users(user.token.as_deref()).await.ok().and_then(|l| l.into_iter().find(|u| u.id == user.id)).and_then(|u| u.username).ok_or_else(|| ApiError::bad("Your account has no password sign-in."))?,
        };
        match app.ha.check_password(&username, &q.password).await {
            Ok(crate::ha::PasswordCheck::Ok) => true,
            Ok(crate::ha::PasswordCheck::NeedsCode { flow_id }) => {
                app.pending_codes.lock().unwrap().insert(user.id.clone(), (flow_id, r.vpath(), std::time::Instant::now()));
                return Ok(Json(json!({"needs_code": true})));
            }
            Ok(crate::ha::PasswordCheck::Wrong) => false,
            Err(e) => {
                tracing::warn!("password check failed: {e:#}");
                return Err(ApiError::internal("Couldn't reach Home Assistant to check the password."));
            }
        }
    };
    if !ok {
        app.pw_fails.lock().unwrap().entry(user.id.clone()).or_default().push(std::time::Instant::now());
        app.log(&user, "unlock refused", &r.vpath(), "");
        return Err(ApiError::forbidden("That password didn't match."));
    }
    app.unlock(&user, &r.vpath());
    app.log(&user, "unlock", &r.vpath(), "10 minutes");
    Ok(Json(json!({"unlocked": true, "minutes": 10})))
}

// ---------- personal preferences ----------

pub async fn get_prefs(State(app): State<Arc<App>>, user: User) -> Json<Prefs> {
    Json(app.prefs.read(|p| p.get(&user.id).cloned().unwrap_or_default()))
}

pub async fn set_prefs(State(app): State<Arc<App>>, user: User, Json(mut p): Json<Prefs>) -> ApiResult<Json<Prefs>> {
    if !["system", "light", "dark"].contains(&p.theme.as_str()) {
        p.theme = "system".into();
    }
    // Empty means "follow the phone or computer".
    if !["", "en", "ar", "fr", "es", "ru", "zh"].contains(&p.lang.as_str()) {
        p.lang = String::new();
    }
    p.favourites.truncate(50);
    p.recent.truncate(50);
    // Paths and names are short in real use; keep the saved file small.
    p.favourites.retain(|f| f.path.len() <= 2000 && f.label.len() <= 200);
    p.recent.retain(|r| r.path.len() <= 2000 && r.what.len() <= 40);
    if !["list", "grid"].contains(&p.view.as_str()) {
        p.view = "list".into();
    }
    if !["list", "grid"].contains(&p.tablet_view.as_str()) {
        p.tablet_view = "grid".into();
    }
    if !["small", "medium", "large"].contains(&p.grid_size.as_str()) {
        p.grid_size = "medium".into();
    }
    // Tip names are short words like "hold"; keep at most a few.
    p.tips_seen.retain(|t| !t.is_empty() && t.len() <= 20 && t.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    p.tips_seen.sort();
    p.tips_seen.dedup();
    p.tips_seen.truncate(20);
    if !["name", "date", "size"].contains(&p.sort.as_str()) {
        p.sort = "name".into();
    }
    let saved = p.clone();
    app.prefs.update(|all| {
        all.insert(user.id.clone(), p);
    })?;
    Ok(Json(saved))
}

#[derive(Deserialize)]
pub struct RecentQ {
    path: String,
    what: String,
}

pub async fn add_recent(State(app): State<Arc<App>>, user: User, Json(q): Json<RecentQ>) -> ApiResult<Json<Value>> {
    app.check(&user, &q.path, Level::View)?;
    app.prefs.update(|all| {
        let p = all.entry(user.id.clone()).or_default();
        p.recent.retain(|r| r.path != q.path);
        p.recent.insert(0, Recent { path: q.path.clone(), what: q.what.chars().take(20).collect(), at: util::now() });
        p.recent.truncate(30);
    })?;
    Ok(Json(json!({"ok": true})))
}

pub async fn job_status(State(app): State<Arc<App>>, user: User, axum::extract::Path(id): axum::extract::Path<String>) -> ApiResult<Json<crate::jobs::JobView>> {
    Ok(Json(app.jobs.get(&id, &user.id).ok_or_else(|| ApiError::not_found("That task has finished."))?.view()))
}

pub async fn job_list(State(app): State<Arc<App>>, user: User) -> Json<Vec<crate::jobs::JobView>> {
    Json(app.jobs.list(&user.id))
}

#[derive(Deserialize)]
pub struct JobAct {
    action: String,
}

pub async fn job_action(State(app): State<Arc<App>>, user: User, axum::extract::Path(id): axum::extract::Path<String>, Json(q): Json<JobAct>) -> ApiResult<Json<Value>> {
    use std::sync::atomic::Ordering;
    let j = app.jobs.get(&id, &user.id).ok_or_else(|| ApiError::not_found("That task has finished."))?;
    match q.action.as_str() {
        "pause" => j.paused.store(true, Ordering::Relaxed),
        "resume" => j.paused.store(false, Ordering::Relaxed),
        "cancel" => j.cancelled.store(true, Ordering::Relaxed),
        _ => return Err(ApiError::bad("Unknown action.")),
    }
    Ok(Json(json!({"ok": true})))
}
