//! Albums: photos from different folders put together under a name, without moving or copying them.
//! Each person has their own.
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use crate::util;
use axum::extract::{Path as AxPath, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::Arc;

const MAX_ALBUMS: usize = 200;
const MAX_ITEMS: usize = 5000;

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Album {
    pub id: String,
    pub name: String,
    pub created: i64,
    /// In the order they were added.
    pub items: Vec<String>,
}

pub type AllAlbums = HashMap<String, Vec<Album>>;

/// The album's photos that are still there and that this person may see.
fn seen<'a>(app: &'a App, user: &'a User, a: &'a Album) -> impl Iterator<Item = (crate::app::Resolved, std::fs::Metadata)> + 'a {
    a.items.iter().filter_map(move |p| {
        let r = app.check(user, p, Level::View).ok()?;
        let m = std::fs::metadata(&r.full).ok().filter(|m| m.is_file())?;
        (!app.is_protected(&r)).then_some((r, m))
    })
}

fn view(app: &App, user: &User) -> Value {
    let all = app.albums.read(|x| x.get(&user.id).cloned().unwrap_or_default());
    let v: Vec<Value> = all
        .iter()
        .map(|a| {
            let list: Vec<(String, i64)> = seen(app, user, a).map(|(r, m)| (r.vpath(), util::mtime(&m))).collect();
            json!({"id": a.id, "name": a.name, "count": list.len(), "covers": list.iter().take(4).map(|(p, m)| json!({"path": p, "modified": m})).collect::<Vec<_>>()})
        })
        .collect();
    json!({"albums": v})
}

async fn later<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> ApiResult<T> {
    tokio::task::spawn_blocking(f).await.map_err(|_| ApiError::internal("Looking stopped."))
}

pub async fn list(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    Ok(Json(later(move || view(&app, &user)).await?))
}

#[derive(Deserialize)]
pub struct SaveQ {
    /// Empty makes a new album.
    #[serde(default)]
    id: String,
    name: String,
}

pub async fn save(State(app): State<Arc<App>>, user: User, Json(q): Json<SaveQ>) -> ApiResult<Json<Value>> {
    let name: String = q.name.trim().chars().filter(|c| !c.is_control()).take(60).collect();
    if name.is_empty() {
        return Err(ApiError::bad("Give the album a name."));
    }
    let id = app.albums.update(|all| {
        let l = all.entry(user.id.clone()).or_default();
        if l.iter().any(|a| a.id != q.id && a.name.to_lowercase() == name.to_lowercase()) {
            return Err(ApiError::conflict("You already have an album with that name."));
        }
        if q.id.is_empty() {
            if l.len() >= MAX_ALBUMS {
                return Err(ApiError::bad("That's the most albums you can have. Delete one first."));
            }
            let id = util::random_id(6);
            l.push(Album { id: id.clone(), name, created: util::now(), items: vec![] });
            return Ok(id);
        }
        let a = l.iter_mut().find(|a| a.id == q.id).ok_or_else(|| ApiError::not_found("That album is gone."))?;
        a.name = name;
        Ok(q.id)
    })??;
    Ok(Json(json!({"id": id})))
}

pub async fn remove(State(app): State<Arc<App>>, user: User, AxPath(id): AxPath<String>) -> ApiResult<Json<Value>> {
    app.albums.update(|all| all.entry(user.id.clone()).or_default().retain(|a| a.id != id))?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct SetQ {
    paths: Vec<String>,
    on: bool,
}

pub async fn set(State(app): State<Arc<App>>, user: User, AxPath(id): AxPath<String>, Json(q): Json<SetQ>) -> ApiResult<Json<Value>> {
    let mut paths = Vec::new();
    for p in q.paths.iter().take(MAX_ITEMS) {
        if q.on {
            let r = app.check(&user, p, Level::View)?;
            // Only pictures go into an album, and nothing that is protected or only passing through.
            if r.root.id == crate::peek::ROOT || app.is_protected(&r) || util::kind_of(&r.name(), false) != "image" || !r.full.is_file() {
                continue;
            }
            paths.push(r.vpath());
        } else {
            paths.push(p.trim_matches('/').to_string());
        }
    }
    let n = app.albums.update(|all| {
        let a = all.entry(user.id.clone()).or_default().iter_mut().find(|a| a.id == id).ok_or_else(|| ApiError::not_found("That album is gone."))?;
        let was = a.items.len();
        if q.on {
            for p in paths {
                if !a.items.contains(&p) {
                    a.items.push(p);
                }
            }
            if a.items.len() > MAX_ITEMS {
                a.items.truncate(MAX_ITEMS);
            }
        } else {
            a.items.retain(|p| !paths.contains(p));
        }
        Ok::<_, ApiError>(a.items.len().abs_diff(was))
    })??;
    Ok(Json(json!({"changed": n})))
}

pub async fn files(State(app): State<Arc<App>>, user: User, AxPath(id): AxPath<String>) -> ApiResult<Json<Value>> {
    let a = app.albums.read(|x| x.get(&user.id).and_then(|l| l.iter().find(|a| a.id == id).cloned())).ok_or_else(|| ApiError::not_found("That album is gone."))?;
    let v = later(move || {
        let taken = |p: &str| app.photos.read(|ix| ix.get(p).and_then(|s| s.taken()));
        let items: Vec<Value> = seen(&app, &user, &a).map(|(r, m)| json!({"path": r.vpath(), "size": m.len(), "modified": util::mtime(&m), "taken": taken(&r.vpath())})).collect();
        json!({"id": a.id, "name": a.name, "items": items})
    })
    .await?;
    Ok(Json(v))
}
