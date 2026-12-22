//! Search by name and by words inside files, and the storage map with copies of the same file.
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use crate::util;
use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::Read;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Deserialize)]
pub struct SearchQ {
    q: String,
    /// Search only under this path (else every place you can see).
    #[serde(default)]
    within: String,
    /// "all", "image", "drawing", "document", "big", "week"
    #[serde(default)]
    filter: String,
    #[serde(default = "yes")]
    inside: bool,
    #[serde(default)]
    hidden: bool,
}
fn yes() -> bool { true }

pub async fn search(State(app): State<Arc<App>>, user: User, Query(q): Query<SearchQ>) -> ApiResult<Json<Value>> {
    let needle = q.q.trim().to_lowercase();
    if needle.chars().count() < 2 {
        return Err(ApiError::bad("Type at least two letters."));
    }
    let starts: Vec<crate::app::Resolved> = if q.within.is_empty() {
        app.cfg.roots.iter().filter(|r| app.level(&user, &r.id) >= Level::View).filter_map(|r| app.resolve(&r.id).ok()).collect()
    } else {
        vec![app.check(&user, &q.within, Level::View)?]
    };
    let app2 = app.clone();
    let admin = user.admin;
    let res = tokio::task::spawn_blocking(move || {
        let started = Instant::now();
        let mut found = Vec::new();
        let mut places = std::collections::BTreeSet::new();
        let week_ago = util::now() - 7 * 86400;
        'outer: for start in &starts {
            let base = start.full.clone();
            let walker = walkdir::WalkDir::new(&base).follow_links(false).into_iter().filter_entry(|e| q.hidden || e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'));
            for e in walker.flatten() {
                if started.elapsed() > Duration::from_secs(15) || found.len() >= 300 {
                    break 'outer;
                }
                if e.depth() == 0 {
                    continue;
                }
                let name = e.file_name().to_string_lossy().to_string();
                let rel = e.path().strip_prefix(&base).unwrap().to_string_lossy().to_string();
                let vpath = format!("{}/{}", start.vpath(), rel);
                let is_dir = e.file_type().is_dir();
                let Ok(meta) = e.metadata() else { continue };
                let kind = util::kind_of(&name, is_dir);
                let ok_filter = match q.filter.as_str() {
                    "image" | "pictures" => kind == "image" || kind == "svg",
                    "drawing" | "drawings" => kind == "drawing",
                    "document" | "documents" => matches!(kind, "pdf" | "file" | "code"),
                    "big" => meta.len() > 100_000_000,
                    "week" => util::mtime(&meta) >= week_ago,
                    _ => true,
                };
                if !ok_filter {
                    continue;
                }
                // A shortcut is only followed inside the same place, and is as protected as the file it leads to.
                let protected = if e.path_is_symlink() {
                    let Ok(r) = app2.resolve(&vpath) else { continue };
                    app2.is_protected(&r)
                } else {
                    app2.path_is_protected(&vpath)
                };
                if protected && !admin && !is_dir {
                    continue;
                }
                if name.to_lowercase().contains(&needle) {
                    places.insert(start.root.label.clone());
                    found.push(json!({"path": vpath, "name": name, "kind": if protected && !is_dir {"lock"} else {kind}, "dir": is_dir, "editable": !is_dir && util::is_text(&name), "size": meta.len(), "modified": util::mtime(&meta), "where": parent_of(&vpath)}));
                    continue;
                }
                // Words inside text files (never inside protected ones).
                if q.inside && !is_dir && !protected && util::is_text(&name) && meta.len() < 2_000_000 {
                    if let Some((line_no, line)) = find_in_file(e.path(), &needle) {
                        places.insert(start.root.label.clone());
                        found.push(json!({"path": vpath, "name": name, "kind": kind, "dir": false, "editable": true, "size": meta.len(), "modified": util::mtime(&meta), "where": parent_of(&vpath), "line": line_no, "snippet": line}));
                    }
                }
            }
        }
        json!({"results": found, "places": places, "truncated": found.len() >= 300})
    })
    .await
    .map_err(|_| ApiError::internal("Search stopped."))?;
    Ok(Json(res))
}

#[derive(Deserialize)]
pub struct CollectionQ {
    /// "photos", "videos", "music", "documents", "archives" or "drawings"
    kind: String,
}

/// Which files belong in a collection.
fn in_collection(kind: &str, name: &str) -> bool {
    let k = util::kind_of(name, false);
    match kind {
        "photos" => k == "image",
        "videos" => k == "video",
        "music" => k == "sound",
        "archives" => k == "zip",
        "drawings" => k == "drawing",
        "documents" => k == "pdf" || matches!(util::ext(name).as_str(), "doc" | "docx" | "odt" | "rtf" | "txt" | "md" | "xls" | "xlsx" | "ods" | "csv" | "ppt" | "pptx" | "odp"),
        _ => false,
    }
}

/// Every file of one kind across the places you can see, newest first (like Photos or Music on a phone).
pub async fn collection(State(app): State<Arc<App>>, user: User, Query(q): Query<CollectionQ>) -> ApiResult<Json<Value>> {
    if !matches!(q.kind.as_str(), "photos" | "videos" | "music" | "documents" | "archives" | "drawings") {
        return Err(ApiError::bad("That collection doesn't exist."));
    }
    let starts: Vec<crate::app::Resolved> =
        app.cfg.roots.iter().filter(|r| app.level(&user, &r.id) >= Level::View).filter_map(|r| app.resolve(&r.id).ok()).collect();
    let app2 = app.clone();
    let res = tokio::task::spawn_blocking(move || {
        let started = Instant::now();
        let mut found: Vec<(i64, Value)> = Vec::new();
        let mut cut_short = false;
        'outer: for start in &starts {
            let base = start.full.clone();
            // Hidden folders (like .storage) are left out, as in the folder view.
            let walker = walkdir::WalkDir::new(&base).follow_links(false).into_iter().filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'));
            for e in walker.flatten() {
                if started.elapsed() > Duration::from_secs(12) || found.len() >= 20_000 {
                    cut_short = true;
                    break 'outer;
                }
                if !e.file_type().is_file() {
                    continue;
                }
                let name = e.file_name().to_string_lossy().to_string();
                if !in_collection(&q.kind, &name) {
                    continue;
                }
                let rel = e.path().strip_prefix(&base).unwrap().to_string_lossy().to_string();
                let vpath = format!("{}/{}", start.vpath(), rel);
                // Protected files never show up here, not even for admins: open them from their folder.
                if app2.path_is_protected(&vpath) {
                    continue;
                }
                let Ok(meta) = e.metadata() else { continue };
                let m = util::mtime(&meta);
                found.push((m, json!({"path": vpath, "name": name, "kind": util::kind_of(&name, false), "dir": false, "editable": util::is_text(&name), "size": meta.len(), "modified": m, "where": parent_of(&vpath)})));
            }
        }
        found.sort_by(|a, b| b.0.cmp(&a.0));
        let total = found.len();
        found.truncate(500);
        json!({"items": found.into_iter().map(|(_, v)| v).collect::<Vec<_>>(), "total": total, "truncated": cut_short || total > 500})
    })
    .await
    .map_err(|_| ApiError::internal("Looking stopped."))?;
    Ok(Json(res))
}

pub fn parent_of(v: &str) -> String {
    v.rsplit_once('/').map(|(p, _)| p.to_string()).unwrap_or_default()
}

fn find_in_file(p: &std::path::Path, needle: &str) -> Option<(usize, String)> {
    let mut s = String::new();
    std::fs::File::open(p).ok()?.read_to_string(&mut s).ok()?;
    for (i, line) in s.lines().enumerate() {
        if line.to_lowercase().contains(needle) {
            let t = line.trim();
            let cut: String = t.chars().take(140).collect();
            return Some((i + 1, cut));
        }
    }
    None
}

#[derive(Deserialize)]
pub struct StorageQ {
    /// A place ("media") or any folder inside one ("media/camera").
    root: String,
}

pub async fn storage(State(app): State<Arc<App>>, user: User, Query(q): Query<StorageQ>) -> ApiResult<Json<Value>> {
    let r = app.check(&user, &q.root, Level::View)?;
    let (free, total) = util::disk_space(&r.full);
    let (admin, app2) = (user.admin, app.clone());
    let res = tokio::task::spawn_blocking(move || {
        let mut groups: HashMap<String, u64> = HashMap::new();
        let mut biggest: Vec<(u64, String)> = Vec::new();
        let mut used = 0u64;
        let mut files = 0u64;
        let mut partial = false;
        let started = Instant::now();
        for e in walkdir::WalkDir::new(&r.full).follow_links(false).into_iter().flatten() {
            // A huge folder answers with what was measured so far instead of keeping you waiting.
            if started.elapsed() > Duration::from_secs(25) {
                partial = true;
                break;
            }
            if !e.file_type().is_file() {
                continue;
            }
            files += 1;
            let len = e.metadata().map(|m| m.len()).unwrap_or(0);
            used += len;
            let rel = e.path().strip_prefix(&r.full).unwrap().to_string_lossy().to_string();
            let top = rel.split('/').next().unwrap_or("").to_string();
            let top = if rel.contains('/') { top } else { "(files here)".into() };
            *groups.entry(top).or_default() += len;
            if admin || !app2.path_is_protected(&format!("{}/{}", r.vpath(), rel)) {
                biggest.push((len, rel));
            }
            if biggest.len() > 200 {
                biggest.sort_by(|a, b| b.0.cmp(&a.0));
                biggest.truncate(20);
            }
        }
        biggest.sort_by(|a, b| b.0.cmp(&a.0));
        biggest.truncate(20);
        let mut g: Vec<_> = groups.into_iter().collect();
        g.sort_by(|a, b| b.1.cmp(&a.1));
        let more = g.len().saturating_sub(60);
        g.truncate(60);
        json!({
            "free": free, "total": total, "used": used, "files": files, "partial": partial, "more": more, "name": r.name(),
            "groups": g.iter().map(|(n, s)| json!({"name": n, "size": s, "path": if n == "(files here)" { r.vpath() } else { format!("{}/{}", r.vpath(), n) }})).collect::<Vec<_>>(),
            "biggest": biggest.iter().map(|(s, p)| json!({"path": format!("{}/{}", r.vpath(), p), "name": p.rsplit('/').next().unwrap_or(p), "size": s, "where": parent_of(&format!("{}/{}", r.vpath(), p)), "kind": util::kind_of(p, false)})).collect::<Vec<_>>(),
        })
    })
    .await
    .map_err(|_| ApiError::internal("Measuring stopped."))?;
    Ok(Json(res))
}

/// Find files saved more than once (same size and same content), as a job.
pub async fn duplicates(State(app): State<Arc<App>>, user: User, Json(q): Json<StorageQ>) -> ApiResult<Json<Value>> {
    let r = app.check(&user, &q.root, Level::View)?;
    let (admin, app2) = (user.admin, app.clone());
    let job = app.jobs.start("duplicates", &user.id, "Looking for copies", move |job| {
        let mut by_size: HashMap<u64, Vec<std::path::PathBuf>> = HashMap::new();
        for e in walkdir::WalkDir::new(&r.full).follow_links(false).into_iter().flatten() {
            job.checkpoint()?;
            if e.file_type().is_file() {
                let rel = e.path().strip_prefix(&r.full).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                if !admin && app2.path_is_protected(&format!("{}/{}", r.vpath(), rel)) {
                    continue;
                }
                let len = e.metadata().map(|m| m.len()).unwrap_or(0);
                if len >= 64 * 1024 {
                    by_size.entry(len).or_default().push(e.path().to_path_buf());
                }
            }
        }
        let candidates: Vec<_> = by_size.into_iter().filter(|(_, v)| v.len() > 1).collect();
        job.add_total(candidates.iter().map(|(s, v)| s * v.len() as u64).sum::<u64>().max(1));
        let mut groups = Vec::new();
        let mut wasted = 0u64;
        for (size, files) in candidates {
            let mut by_hash: HashMap<String, Vec<String>> = HashMap::new();
            for f in files {
                job.checkpoint()?;
                let mut h = blake3::Hasher::new();
                if let Ok(mut file) = std::fs::File::open(&f) {
                    let mut buf = vec![0u8; 1 << 20];
                    while let Ok(n) = file.read(&mut buf) {
                        if n == 0 {
                            break;
                        }
                        h.update(&buf[..n]);
                    }
                }
                job.add_done(size);
                let rel = f.strip_prefix(&r.full).unwrap().to_string_lossy().to_string();
                by_hash.entry(h.finalize().to_hex().to_string()).or_default().push(format!("{}/{}", r.vpath(), rel));
            }
            for (_, paths) in by_hash.into_iter().filter(|(_, p)| p.len() > 1) {
                wasted += size * (paths.len() as u64 - 1);
                groups.push(json!({"size": size, "paths": paths}));
            }
        }
        groups.sort_by(|a, b| b["size"].as_u64().cmp(&a["size"].as_u64()));
        let count: usize = groups.iter().map(|g| g["paths"].as_array().map(|a| a.len()).unwrap_or(0)).sum();
        Ok(Some(json!({"groups": groups, "wasted": wasted, "files": count})))
    });
    Ok(Json(json!({"job": job.id})))
}

/// What fills the drive, by type of file (the Home storage bar). Measured across every place the person
/// can see, on the same drive only (network shares are left out), and kept for ten minutes.
pub async fn storage_kinds(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<String, (Instant, Value)>>> = OnceLock::new();
    let roots: Vec<_> = app.cfg.roots.iter().filter(|r| app.level(&user, &r.id) >= Level::View).filter_map(|r| app.resolve(&r.id).ok()).collect();
    let first = roots.first().ok_or_else(|| ApiError::forbidden("You don't have access to this place."))?;
    let key = roots.iter().map(|r| r.root.id.as_str()).collect::<Vec<_>>().join(",");
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some((at, v)) = cache.lock().unwrap().get(&key) {
        if at.elapsed() < Duration::from_secs(600) {
            return Ok(Json(v.clone()));
        }
    }
    let (free, total) = util::disk_space(&first.full);
    let dev = std::fs::metadata(&first.full).map(|m| std::os::unix::fs::MetadataExt::dev(&m)).ok();
    let v = tokio::task::spawn_blocking(move || {
        let mut sizes: HashMap<&'static str, u64> = HashMap::new();
        let mut seen = std::collections::HashSet::new();
        for r in &roots {
            let same = std::fs::metadata(&r.full).map(|m| Some(std::os::unix::fs::MetadataExt::dev(&m)) == dev).unwrap_or(false);
            if !same {
                continue;
            }
            for e in walkdir::WalkDir::new(&r.full).same_file_system(true).follow_links(false).into_iter().flatten() {
                if !e.file_type().is_file() {
                    continue;
                }
                let Ok(m) = e.metadata() else { continue };
                // The same file reached from two places is counted once.
                if m.nlink() > 1 && !seen.insert((std::os::unix::fs::MetadataExt::dev(&m), std::os::unix::fs::MetadataExt::ino(&m))) {
                    continue;
                }
                *sizes.entry(group_of(&e.file_name().to_string_lossy())).or_default() += m.len();
            }
        }
        let counted: u64 = sizes.values().sum();
        let used = total.saturating_sub(free);
        let order = ["pictures", "videos", "sounds", "documents", "archives", "drawings", "code", "other"];
        json!({
            "free": free, "total": total, "used": used,
            "system": used.saturating_sub(counted),
            "kinds": order.iter().map(|k| json!({"kind": k, "size": sizes.get(k).copied().unwrap_or(0)})).collect::<Vec<_>>(),
        })
    })
    .await
    .map_err(|_| ApiError::internal("Measuring stopped."))?;
    cache.lock().unwrap().insert(key, (Instant::now(), v.clone()));
    Ok(Json(v))
}

use std::os::unix::fs::MetadataExt as _;

fn group_of(name: &str) -> &'static str {
    match util::kind_of(name, false) {
        "image" | "svg" => "pictures",
        "video" => "videos",
        "sound" => "sounds",
        "zip" => "archives",
        "drawing" => "drawings",
        "code" => "code",
        "pdf" => "documents",
        _ => match util::ext(name).as_str() {
            "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "txt" | "md" | "csv" | "rtf" | "pages" | "numbers" | "key" | "epub" => "documents",
            _ => "other",
        },
    }
}

#[cfg(test)]
mod kinds_tests {
    #[test]
    fn groups() {
        assert_eq!(super::group_of("a.JPG"), "pictures");
        assert_eq!(super::group_of("plan.dwg"), "drawings");
        assert_eq!(super::group_of("cv.docx"), "documents");
        assert_eq!(super::group_of("x.bin"), "other");
    }
}
