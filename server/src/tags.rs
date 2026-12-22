//! Tags: a name and a colour you put on files and folders to group them your own way.
//! Each person has their own; nothing is written into the files themselves.
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use crate::util;
use axum::extract::{Path as AxPath, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

const COLORS: &[&str] = &["red", "orange", "yellow", "green", "blue", "purple", "grey"];
const MAX_TAGS: usize = 50;
const MAX_FILES: usize = 20_000;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub color: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Book {
    pub tags: Vec<Tag>,
    /// path → the ids of its tags.
    pub files: BTreeMap<String, Vec<String>>,
}

pub type AllTags = HashMap<String, Book>;

fn view(b: &Book) -> Value {
    json!({"tags": b.tags, "files": b.files})
}

pub async fn list(State(app): State<Arc<App>>, user: User) -> Json<Value> {
    Json(app.tags.read(|t| t.get(&user.id).map(view).unwrap_or_else(|| view(&Book::default()))))
}

#[derive(Deserialize)]
pub struct SaveQ {
    /// Empty makes a new tag.
    #[serde(default)]
    id: String,
    name: String,
    color: String,
}

pub async fn save(State(app): State<Arc<App>>, user: User, Json(q): Json<SaveQ>) -> ApiResult<Json<Value>> {
    let name: String = q.name.trim().chars().filter(|c| !c.is_control()).take(40).collect();
    if name.is_empty() {
        return Err(ApiError::bad("Give the tag a name."));
    }
    if !COLORS.contains(&q.color.as_str()) {
        return Err(ApiError::bad("Choose a colour."));
    }
    let r = app.tags.update(|all| {
        let b = all.entry(user.id.clone()).or_default();
        if b.tags.iter().any(|t| t.id != q.id && t.name.to_lowercase() == name.to_lowercase()) {
            return Err(ApiError::conflict("You already have a tag with that name."));
        }
        let id = if q.id.is_empty() {
            if b.tags.len() >= MAX_TAGS {
                return Err(ApiError::bad("That's the most tags you can have. Delete one first."));
            }
            let id = util::random_id(6);
            b.tags.push(Tag { id: id.clone(), name, color: q.color });
            id
        } else {
            let t = b.tags.iter_mut().find(|t| t.id == q.id).ok_or_else(|| ApiError::not_found("That tag is gone."))?;
            t.name = name;
            t.color = q.color;
            q.id
        };
        let mut v = view(b);
        v["id"] = id.into();
        Ok(v)
    })??;
    Ok(Json(r))
}

pub async fn remove(State(app): State<Arc<App>>, user: User, AxPath(id): AxPath<String>) -> ApiResult<Json<Value>> {
    let v = app.tags.update(|all| {
        let b = all.entry(user.id.clone()).or_default();
        b.tags.retain(|t| t.id != id);
        for ids in b.files.values_mut() {
            ids.retain(|i| *i != id);
        }
        b.files.retain(|_, ids| !ids.is_empty());
        view(b)
    })?;
    Ok(Json(v))
}

#[derive(Deserialize)]
pub struct SetQ {
    paths: Vec<String>,
    tag: String,
    on: bool,
}

pub async fn set(State(app): State<Arc<App>>, user: User, Json(q): Json<SetQ>) -> ApiResult<Json<Value>> {
    let mut paths = Vec::new();
    for p in q.paths.iter().take(5000) {
        let r = app.check(&user, p, Level::View)?;
        if r.root.id == crate::peek::ROOT {
            continue;
        }
        paths.push(r.vpath());
    }
    let v = app.tags.update(|all| {
        let b = all.entry(user.id.clone()).or_default();
        if !b.tags.iter().any(|t| t.id == q.tag) {
            return Err(ApiError::not_found("That tag is gone."));
        }
        for p in paths {
            if q.on {
                if b.files.len() >= MAX_FILES && !b.files.contains_key(&p) {
                    return Err(ApiError::bad("Too many files have tags already."));
                }
                let ids = b.files.entry(p).or_default();
                if !ids.contains(&q.tag) {
                    ids.push(q.tag.clone());
                }
            } else if let Some(ids) = b.files.get_mut(&p) {
                ids.retain(|i| *i != q.tag);
            }
        }
        b.files.retain(|_, ids| !ids.is_empty());
        Ok(view(b))
    })??;
    Ok(Json(v))
}

/// Everything with one tag that is still there and that this person may see.
pub async fn files(State(app): State<Arc<App>>, user: User, AxPath(id): AxPath<String>) -> ApiResult<Json<Value>> {
    let paths: Vec<String> = app.tags.read(|t| t.get(&user.id).map(|b| b.files.iter().filter(|(_, ids)| ids.contains(&id)).map(|(p, _)| p.clone()).collect()).unwrap_or_default());
    let app2 = app.clone();
    let out = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        for p in paths {
            let Ok(r) = app2.check(&user, &p, Level::View) else { continue };
            let Ok(m) = std::fs::metadata(&r.full) else { continue };
            if !user.admin && m.is_file() && app2.is_protected(&r) {
                continue;
            }
            out.push(crate::fsops::entry(&app2, &r, &m, false));
        }
        out
    })
    .await
    .map_err(|_| ApiError::internal("Looking stopped."))?;
    Ok(Json(json!({"items": out})))
}

/// "a/b" moved to "c/d": the path itself and everything under it.
pub fn moved_path(p: &str, from: &str, to: &str) -> Option<String> {
    let rest = p.strip_prefix(from)?;
    (rest.is_empty() || rest.starts_with('/')).then(|| format!("{to}{rest}"))
}

/// After a rename or a move, everyone's tags, favourites and recent files follow.
pub fn moved(app: &App, from: &str, to: &str) {
    let hit = |p: &str| moved_path(p, from, to);
    if app.albums.read(|all| all.values().flatten().any(|a| a.items.iter().any(|p| hit(p).is_some()))) {
        let _ = app.albums.update(|all| {
            for a in all.values_mut().flatten() {
                for p in &mut a.items {
                    if let Some(n) = hit(p) {
                        *p = n;
                    }
                }
            }
        });
    }
    if app.tags.read(|all| all.values().any(|b| b.files.keys().any(|p| hit(p).is_some()))) {
        let _ = app.tags.update(|all| {
            for b in all.values_mut() {
                let old = std::mem::take(&mut b.files);
                b.files = old.into_iter().map(|(p, ids)| (hit(&p).unwrap_or(p), ids)).collect();
            }
        });
    }
    if app.prefs.read(|all| all.values().any(|u| u.favourites.iter().any(|f| hit(&f.path).is_some()) || u.recent.iter().any(|r| hit(&r.path).is_some()))) {
        let old_name = from.rsplit('/').next().unwrap_or(from).to_string();
        let _ = app.prefs.update(|all| {
            for u in all.values_mut() {
                for f in &mut u.favourites {
                    if let Some(n) = hit(&f.path) {
                        // The label follows the new name unless the person chose their own.
                        if f.path == from && f.label == old_name {
                            f.label = to.rsplit('/').next().unwrap_or(to).to_string();
                        }
                        f.path = n;
                    }
                }
                for r in &mut u.recent {
                    if let Some(n) = hit(&r.path) {
                        r.path = n;
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::moved_path as m;
    #[test]
    fn only_the_thing_itself_and_what_is_inside_moves() {
        assert_eq!(m("media/a", "media/a", "media/b").unwrap(), "media/b");
        assert_eq!(m("media/a/x.txt", "media/a", "share/b").unwrap(), "share/b/x.txt");
        assert!(m("media/ab", "media/a", "media/b").is_none());
        assert!(m("config/a", "media/a", "media/b").is_none());
    }
}
