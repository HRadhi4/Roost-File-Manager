//! Photos by the day they were taken and by place. What the camera wrote into each photo is read once and
//! remembered (in the App's private data), so opening Photos again is quick. Nothing leaves the house.
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use crate::util;
use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Seen {
    /// Changed time and size: a photo that changed is read again.
    m: i64,
    s: u64,
    /// "2024-03-12T08:41:03", the camera's own clock.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    t: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    g: Option<(f64, f64)>,
}

impl Seen {
    pub fn taken(&self) -> Option<String> {
        self.t.clone()
    }
}

pub type Index = HashMap<String, Seen>;
static READING: AtomicBool = AtomicBool::new(false);
const MAX_PHOTOS: usize = 10_000;

pub async fn list(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    let starts: Vec<_> = app.cfg.roots.iter().filter(|r| app.level(&user, &r.id) >= Level::View).filter_map(|r| app.resolve(&r.id).ok()).collect();
    let app2 = app.clone();
    let v = tokio::task::spawn_blocking(move || {
        let began = Instant::now();
        let mut cut = false;
        let mut found: Vec<(String, PathBuf, i64, u64)> = Vec::new();
        'all: for start in &starts {
            let walk = walkdir::WalkDir::new(&start.full).follow_links(false).into_iter().filter_entry(|e| e.depth() == 0 || !e.file_name().to_string_lossy().starts_with('.'));
            for e in walk.flatten() {
                if began.elapsed() > Duration::from_secs(12) || found.len() >= 50_000 {
                    cut = true;
                    break 'all;
                }
                if !e.file_type().is_file() || util::kind_of(&e.file_name().to_string_lossy(), false) != "image" {
                    continue;
                }
                let rel = e.path().strip_prefix(&start.full).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
                let v = format!("{}/{}", start.vpath(), rel);
                if app2.path_is_protected(&v) {
                    continue;
                }
                let Ok(m) = e.metadata() else { continue };
                found.push((v, e.path().to_path_buf(), util::mtime(&m), m.len()));
            }
        }
        found.sort_by_key(|f| std::cmp::Reverse(f.2));
        let total = found.len();
        cut |= total > MAX_PHOTOS;
        found.truncate(MAX_PHOTOS);
        let mut todo = Vec::new();
        let items: Vec<Value> = app2.photos.read(|ix| {
            found
                .into_iter()
                .map(|(v, full, m, s)| match ix.get(&v).filter(|x| x.m == m && x.s == s) {
                    Some(x) => json!({"path": v, "size": s, "modified": m, "taken": x.t, "at": x.g}),
                    None => {
                        let j = json!({"path": v, "size": s, "modified": m});
                        todo.push((v, full, m, s));
                        j
                    }
                })
                .collect()
        });
        let left = todo.len();
        if left > 0 && !READING.swap(true, Ordering::SeqCst) {
            let app3 = app2.clone();
            std::thread::spawn(move || {
                read_all(&app3, todo);
            });
        }
        json!({"items": items, "total": total, "truncated": cut, "left": left})
    })
    .await
    .map_err(|_| ApiError::internal("Looking stopped."))?;
    Ok(Json(v))
}

/// Clears the "reading" mark even if a broken photo stops the thread.
struct Done;
impl Drop for Done {
    fn drop(&mut self) {
        READING.store(false, Ordering::SeqCst);
    }
}

fn read_all(app: &App, todo: Vec<(String, PathBuf, i64, u64)>) {
    let _done = Done;
    // Saved every so often, so a restart in the middle doesn't begin again.
    for piece in todo.chunks(400) {
        let read: Vec<(String, Seen)> = piece
            .iter()
            .map(|(v, full, m, s)| {
                let d = std::panic::catch_unwind(|| crate::imgedit::photo_details(full)).ok().flatten();
                let t = d.as_ref().and_then(|d| d["taken"].as_str().map(String::from));
                let g = d.as_ref().and_then(|d| Some((d["place"]["lat"].as_f64()?, d["place"]["lon"].as_f64()?)));
                (v.clone(), Seen { m: *m, s: *s, t, g })
            })
            .collect();
        let _ = app.photos.update(|ix| {
            ix.extend(read);
            // Photos that were deleted long ago don't pile up.
            if ix.len() > 60_000 {
                ix.retain(|p, _| app.resolve(p).map(|r| r.full.exists()).unwrap_or(false));
            }
        });
    }
}
