//! Find and replace in every file and dashboard at once, for example after a device got a new name.
//! It always shows first and changes after; everything it changes can be undone, and a change that would break a
//! file's layout is left out.
use crate::app::{App, Resolved, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use crate::{editor, text, util};
use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_FILE: u64 = 5_000_000;
const MAX_FILES: usize = 1000;
const LINES_SHOWN: usize = 4;
const KEEP_UNDO: usize = 10;

fn admin(user: &User) -> bool {
    user.admin && user.id != "automation"
}

/// Places in the text where `needle` stands (as a whole word when asked): "light.hall" is not found in "light.hall_2".
pub fn places(hay: &str, needle: &str, whole: bool) -> Vec<usize> {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let (starts, ends) = (word(needle.chars().next()), word(needle.chars().next_back()));
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = hay[at..].find(needle).map(|i| i + at) {
        let end = i + needle.len();
        let ok = !whole || !((starts && word(hay[..i].chars().next_back())) || (ends && word(hay[end..].chars().next())));
        if ok {
            out.push(i);
            at = end;
        } else {
            at = i + needle.chars().next().map(char::len_utf8).unwrap_or(1);
        }
    }
    out
}

pub fn swap(hay: &str, needle: &str, with: &str, whole: bool) -> (String, usize) {
    let p = places(hay, needle, whole);
    let mut out = String::with_capacity(hay.len() + p.len() * with.len());
    let mut at = 0;
    for i in &p {
        out.push_str(&hay[at..*i]);
        out.push_str(with);
        at = i + needle.len();
    }
    out.push_str(&hay[at..]);
    (out, p.len())
}

/// The same in a dashboard: in every text and every name in it, keeping the order of everything.
fn swap_json(v: &mut Value, needle: &str, with: &str, whole: bool) -> usize {
    match v {
        Value::String(s) => {
            let (n, c) = swap(s, needle, with, whole);
            if c > 0 {
                *s = n;
            }
            c
        }
        Value::Array(a) => a.iter_mut().map(|x| swap_json(x, needle, with, whole)).sum(),
        Value::Object(o) => {
            let mut c = 0;
            let old = std::mem::take(o);
            for (k, mut x) in old {
                let (nk, n) = swap(&k, needle, with, whole);
                c += n + swap_json(&mut x, needle, with, whole);
                o.insert(nk, x);
            }
            c
        }
        _ => 0,
    }
}

/// Short pieces of a dashboard that hold the words, for showing.
fn lines_json(v: &Value, name: &str, needle: &str, whole: bool, out: &mut Vec<String>) -> usize {
    let hit = |s: &str| places(s, needle, whole).len();
    match v {
        Value::String(s) => {
            let c = hit(s);
            if c > 0 && out.len() < LINES_SHOWN {
                let line = s.lines().find(|l| hit(l) > 0).unwrap_or(s);
                out.push(if name.is_empty() { short(line, needle) } else { format!("{name}: {}", short(line, needle)) });
            }
            c
        }
        Value::Array(a) => a.iter().map(|x| lines_json(x, name, needle, whole, out)).sum(),
        Value::Object(o) => o.iter().map(|(k, x)| {
            let c = hit(k);
            if c > 0 && out.len() < LINES_SHOWN {
                out.push(format!("{k}:"));
            }
            c + lines_json(x, k, needle, whole, out)
        }).sum(),
        _ => 0,
    }
}

/// One line cut to a readable length around the words.
fn short(line: &str, needle: &str) -> String {
    let line = line.trim();
    if line.chars().count() <= 160 {
        return line.to_string();
    }
    let at = line.find(needle).map(|i| line[..i].chars().count()).unwrap_or(0);
    let from = at.saturating_sub(50);
    let piece: String = line.chars().skip(from).take(150).collect();
    format!("{}{piece}…", if from > 0 { "…" } else { "" })
}

/// Parts of Home Assistant's folder that aren't yours to change: programs, caches, copies.
pub fn not_mine(rel: &str) -> bool {
    let mut p = rel.split('/');
    let (a, b) = (p.next().unwrap_or(""), p.next().unwrap_or(""));
    matches!(a, "custom_components" | "deps" | "tts" | "backups" | "tmp_backups") || (a == "www" && b == "community")
        || rel.split('/').any(|x| x.starts_with('.') || matches!(x, "__pycache__" | "node_modules"))
}

/// Every text file this person may change, with its place.
fn my_files(app: &App, user: &User, within: &str, until: Instant, each: &mut dyn FnMut(Resolved, u64)) -> bool {
    let tops: Vec<Resolved> = if within.is_empty() {
        app.cfg.roots.iter().filter(|r| app.level(user, &r.id) >= Level::Edit).filter_map(|r| app.resolve(&r.id).ok()).collect()
    } else {
        app.check(user, within, Level::Edit).into_iter().collect()
    };
    for top in tops {
        let base = top.full.clone();
        let ha = top.root.id == "config";
        for e in walkdir::WalkDir::new(&base).follow_links(false).into_iter().filter_entry(|e| {
            if e.depth() == 0 {
                return true;
            }
            let rel = e.path().strip_prefix(&base).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
            let whole = if top.rel.is_empty() { rel } else { format!("{}/{rel}", top.rel) };
            if ha { !not_mine(&whole) } else { !e.file_name().to_string_lossy().starts_with('.') }
        }).flatten() {
            if Instant::now() > until {
                return false;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if !e.file_type().is_file() || !util::is_text(&name) || name.ends_with(".log") || name.contains(".log.") {
                continue;
            }
            let Ok(m) = e.metadata() else { continue };
            if m.len() == 0 || m.len() > MAX_FILE {
                continue;
            }
            let rel = e.path().strip_prefix(&base).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
            let v = if rel.is_empty() { top.vpath() } else { format!("{}/{rel}", top.vpath()) };
            if app.path_is_protected(&v) {
                continue;
            }
            if let Ok(r) = app.resolve(&v) {
                each(r, m.len());
            }
        }
    }
    true
}

#[derive(Deserialize)]
pub struct FindQ {
    find: String,
    #[serde(default = "yes")]
    whole: bool,
    /// Only this place or folder; empty is every place you may change.
    #[serde(default)]
    within: String,
}
fn yes() -> bool { true }

fn words(s: &str) -> ApiResult<()> {
    if s.trim().chars().count() < 2 {
        return Err(ApiError::bad("Type at least two letters to look for."));
    }
    if s.len() > 300 || s.contains(['\n', '\r']) {
        return Err(ApiError::bad("Look for words on one line, up to 300 letters."));
    }
    Ok(())
}

/// The dashboards made in Home Assistant's own editor: (address, title). The first one has no address.
async fn dashboards(app: &App, user: &User) -> Option<Vec<(String, String)>> {
    let v = app.ha.ask(json!({"type": "lovelace/dashboards/list"}), user.token.as_deref()).await.ok()?;
    let mut out = vec![(String::new(), "Overview".to_string())];
    for d in v.as_array().into_iter().flatten() {
        // Dashboards written in YAML are files, and are found as files.
        if d["mode"].as_str() == Some("yaml") {
            continue;
        }
        if let Some(p) = d["url_path"].as_str().filter(|p| !p.is_empty()) {
            out.push((p.to_string(), d["title"].as_str().unwrap_or(p).to_string()));
        }
    }
    // Newer Home Assistant lists the first dashboard under its own address too: it is one and the same.
    if out.iter().any(|(p, _)| p == "lovelace") {
        out.remove(0);
    }
    Some(out)
}

async fn dashboard(app: &App, user: &User, id: &str) -> Option<Value> {
    app.ha.ask(json!({"type": "lovelace/config", "url_path": if id.is_empty() { Value::Null } else { json!(id) }, "force": false}), user.token.as_deref()).await.ok().filter(|v| v.is_object())
}

pub async fn find(State(app): State<Arc<App>>, user: User, Json(q): Json<FindQ>) -> ApiResult<Json<Value>> {
    words(&q.find)?;
    let everywhere = q.within.is_empty() || q.within == "config";
    let (app2, u2, needle, whole, within) = (app.clone(), user.clone(), q.find.clone(), q.whole, q.within.clone());
    let (files, done, elsewhere) = tokio::task::spawn_blocking(move || {
        let mut files: Vec<Value> = Vec::new();
        let mut more = false;
        let done = my_files(&app2, &u2, &within, Instant::now() + Duration::from_secs(20), &mut |r, _| {
            if files.len() >= MAX_FILES {
                more = true;
                return;
            }
            let Some(t) = std::fs::read(&r.full).ok().and_then(|b| text::decode(&b)) else { return };
            if !t.content.contains(&needle) {
                return;
            }
            let mut lines = Vec::new();
            let mut n = 0;
            for (i, l) in t.content.lines().enumerate() {
                let c = places(l, &needle, whole).len();
                n += c;
                if c > 0 && lines.len() < LINES_SHOWN {
                    lines.push(json!({"n": i + 1, "text": short(l, &needle)}));
                }
            }
            if n > 0 {
                files.push(json!({"path": r.vpath(), "name": r.name(), "kind": util::kind_of(&r.name(), false), "count": n, "lines": lines}));
            }
        });
        // Home Assistant's own settings (helpers, energy, people): shown, but only changed in Home Assistant itself.
        let mut elsewhere = Vec::new();
        if everywhere && admin(&u2) {
            if let Ok(r) = app2.resolve("config/.storage") {
                for e in std::fs::read_dir(&r.full).into_iter().flatten().flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    let what = match name.as_str() {
                        "core.config_entries" => "Helpers and integrations",
                        "energy" => "Energy dashboard",
                        "person" => "People",
                        "lovelace_resources" => "Dashboard resources",
                        n if n.starts_with("input_") || matches!(n, "timer" | "counter" | "schedule" | "zone" | "core.group") => "Helpers",
                        _ => continue,
                    };
                    if app2.path_is_protected(&format!("config/.storage/{name}")) {
                        continue;
                    }
                    let n = std::fs::read_to_string(e.path()).map(|s| places(&s, &needle, whole).len()).unwrap_or(0);
                    if n > 0 {
                        elsewhere.push(json!({"name": what, "count": n}));
                    }
                }
            }
        }
        (files, done && !more, elsewhere)
    })
    .await
    .map_err(|_| ApiError::internal("Looking stopped."))?;
    let mut boards = Vec::new();
    let mut boards_read = true;
    if everywhere && admin(&user) {
        match dashboards(&app, &user).await {
            Some(list) => {
                for (id, title) in list {
                    let Some(c) = dashboard(&app, &user, &id).await else { continue };
                    let mut lines = Vec::new();
                    let n = lines_json(&c, "", &q.find, q.whole, &mut lines);
                    if n > 0 {
                        boards.push(json!({"id": id, "title": title, "count": n, "lines": lines}));
                    }
                }
            }
            None => boards_read = false,
        }
    }
    Ok(Json(json!({"files": files, "dashboards": boards, "dashboards_read": boards_read, "elsewhere": elsewhere, "complete": done})))
}

#[derive(Deserialize)]
pub struct ApplyQ {
    find: String,
    #[serde(default)]
    replace: String,
    #[serde(default = "yes")]
    whole: bool,
    #[serde(default)]
    files: Vec<String>,
    #[serde(default)]
    dashboards: Vec<String>,
}

#[derive(Serialize, Deserialize)]
struct Undo {
    user: String,
    at: i64,
    /// (path, number of the kept copy, fingerprint after the change)
    files: Vec<(String, usize, String)>,
    dashboards: Vec<(String, Value, String)>,
}

fn print(b: &[u8]) -> String {
    blake3::hash(b).to_hex().to_string()
}

fn undo_dir(app: &App, id: &str) -> PathBuf {
    app.data("replace").join(id)
}

/// Mistakes in the layout of a YAML or JSON file (not device names, only what stops it from being read).
fn broken(name: &str, content: &str) -> usize {
    editor::layout_errors(name, content)
}

/// Changes one file. Ok(None) when there is nothing to change any more; Err says why it was left as it was.
fn change_file(app: &App, user: &User, v: &str, q: &ApplyQ, keep: &std::path::Path) -> Result<Option<(usize, String)>, &'static str> {
    let r = app.check(user, v, Level::Edit).map_err(|_| "You can't change this file.")?;
    if app.is_protected(&r) {
        return Err("This file is protected.");
    }
    let before = std::fs::read(&r.full).map_err(|_| "That file isn't there any more.")?;
    if before.len() as u64 > MAX_FILE {
        return Err("This file is too big.");
    }
    let t = text::decode(&before).ok_or("This isn't a text file.")?;
    let (new, n) = swap(&t.content, &q.find, &q.replace, q.whole);
    if n == 0 {
        return Ok(None);
    }
    if broken(&r.name(), &new) > broken(&r.name(), &t.content) {
        return Err("The change would break this file's layout.");
    }
    let real = std::fs::canonicalize(&r.full).unwrap_or_else(|_| r.full.clone());
    crate::app::check_inside(&r.root.path, &real).map_err(|_| "You can't change this file.")?;
    std::fs::write(keep, &before).map_err(|_| "There isn't enough free space.")?;
    let _ = editor::keep_version(app, &r.vpath(), &r.full);
    editor::write_text(&real, &new).map_err(|_| "The system did not allow it.")?;
    let after = std::fs::read(&real).map_err(|_| "The system did not allow it.")?;
    Ok(Some((n, print(&after))))
}

pub async fn apply(State(app): State<Arc<App>>, user: User, Json(q): Json<ApplyQ>) -> ApiResult<Json<Value>> {
    words(&q.find)?;
    if q.replace.len() > 300 || q.replace.contains(['\n', '\r']) {
        return Err(ApiError::bad("Look for words on one line, up to 300 letters."));
    }
    if q.find == q.replace {
        return Err(ApiError::bad("The new words are the same as the old ones."));
    }
    if q.files.len() > MAX_FILES {
        return Err(ApiError::bad("Too many files at once."));
    }
    if !q.dashboards.is_empty() && !admin(&user) {
        return Err(ApiError::forbidden("Only an admin can do this."));
    }
    let id = util::random_id(9);
    let dir = undo_dir(&app, &id);
    std::fs::create_dir_all(&dir)?;
    let q = Arc::new(q);
    let (app2, u2, q2, d2) = (app.clone(), user.clone(), q.clone(), dir.clone());
    let (mut undo, mut count, mut skipped) = tokio::task::spawn_blocking(move || {
        let mut undo = Undo { user: u2.id.clone(), at: util::now(), files: vec![], dashboards: vec![] };
        let (mut count, mut skipped) = (0, Vec::new());
        for (i, v) in q2.files.iter().enumerate() {
            match change_file(&app2, &u2, v, &q2, &d2.join(i.to_string())) {
                Ok(Some((n, after))) => {
                    count += n;
                    undo.files.push((v.clone(), i, after));
                }
                Ok(None) => {}
                Err(why) => skipped.push(json!({"name": v, "why": why})),
            }
        }
        (undo, count, skipped)
    })
    .await
    .map_err(|_| ApiError::internal("Looking stopped."))?;
    let known = if q.dashboards.is_empty() { vec![] } else { dashboards(&app, &user).await.unwrap_or_default() };
    for d in &q.dashboards {
        let title = known.iter().find(|(i, _)| i == d).map(|x| x.1.clone()).unwrap_or_else(|| d.clone());
        let Some(before) = dashboard(&app, &user, d).await else {
            skipped.push(json!({"name": title, "why": "Home Assistant didn't give this dashboard."}));
            continue;
        };
        let mut new = before.clone();
        let n = swap_json(&mut new, &q.find, &q.replace, q.whole);
        if n == 0 {
            continue;
        }
        let after = print(new.to_string().as_bytes());
        let to = if d.is_empty() { Value::Null } else { json!(d) };
        match app.ha.ask(json!({"type": "lovelace/config/save", "url_path": to, "config": new}), user.token.as_deref()).await {
            Ok(_) => {
                count += n;
                undo.dashboards.push((d.clone(), before, after));
            }
            Err(_) => skipped.push(json!({"name": title, "why": "Home Assistant didn't accept the change."})),
        }
    }
    let changed = undo.files.len() + undo.dashboards.len();
    if changed == 0 {
        let _ = std::fs::remove_dir_all(&dir);
    } else {
        crate::store::write_private(&dir.join("undo.json"), &serde_json::to_vec(&undo).unwrap_or_default())?;
        tidy(&app);
    }
    app.log(&user, "replace everywhere", "", &format!("“{}” → “{}”: {count} in {changed}", q.find, q.replace));
    Ok(Json(json!({"undo": if changed > 0 { json!(id) } else { Value::Null }, "changed": changed, "count": count, "skipped": skipped, "files": undo.files.iter().map(|f| &f.0).collect::<Vec<_>>()})))
}

/// Only the last few can be undone; older kept copies go.
fn tidy(app: &App) {
    let mut all: Vec<_> = std::fs::read_dir(app.data("replace")).into_iter().flatten().flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    all.sort();
    while all.len() > KEEP_UNDO {
        let _ = std::fs::remove_dir_all(all.remove(0).1);
    }
}

#[derive(Deserialize)]
pub struct UndoQ {
    id: String,
}

pub async fn undo(State(app): State<Arc<App>>, user: User, Json(q): Json<UndoQ>) -> ApiResult<Json<Value>> {
    if q.id.is_empty() || !q.id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(ApiError::bad("This can't be undone any more."));
    }
    let dir = undo_dir(&app, &q.id);
    let u: Undo = std::fs::read(dir.join("undo.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).filter(|u: &Undo| u.user == user.id).ok_or_else(|| ApiError::bad("This can't be undone any more."))?;
    let (mut back, mut skipped) = (0, Vec::new());
    for (v, i, after) in &u.files {
        let done = (|| -> Option<()> {
            let r = app.check(&user, v, Level::Edit).ok().filter(|r| !app.is_protected(r))?;
            let real = std::fs::canonicalize(&r.full).ok()?;
            crate::app::check_inside(&r.root.path, &real).ok()?;
            // Changed again since: that newer work stays.
            if print(&std::fs::read(&real).ok()?) != *after {
                return None;
            }
            let tmp = real.with_file_name(format!(".rfm-save-{}", util::random_id(6)));
            std::fs::copy(dir.join(i.to_string()), &tmp).ok()?;
            if let Ok(m) = std::fs::metadata(&real) {
                let _ = std::fs::set_permissions(&tmp, m.permissions());
            }
            std::fs::rename(&tmp, &real).ok()
        })();
        if done.is_some() { back += 1 } else { skipped.push(json!({"name": v, "why": "It changed again after that, so it was left as it is."})) }
    }
    for (d, before, after) in &u.dashboards {
        let same = dashboard(&app, &user, d).await.is_some_and(|v| print(v.to_string().as_bytes()) == *after);
        let to = if d.is_empty() { Value::Null } else { json!(d) };
        if same && app.ha.ask(json!({"type": "lovelace/config/save", "url_path": to, "config": before}), user.token.as_deref()).await.is_ok() {
            back += 1;
        } else {
            skipped.push(json!({"name": if d.is_empty() { "Overview" } else { d }, "why": "It changed again after that, so it was left as it is."}));
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
    app.log(&user, "undo", "replace everywhere", &back.to_string());
    Ok(Json(json!({"back": back, "skipped": skipped})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn whole_words_only_when_asked() {
        let t = "light.hall light.hall_2 states.light.hall.state xlight.hall 'light.hall'";
        assert_eq!(places(t, "light.hall", true).len(), 3);
        assert_eq!(places(t, "light.hall", false).len(), 5);
        assert_eq!(swap(t, "light.hall", "light.entry", true).0, "light.entry light.hall_2 states.light.entry.state xlight.hall 'light.entry'");
        assert_eq!(swap("aaa", "aa", "b", false).0, "ba");
        assert_eq!(swap("ضوء الصالة", "الصالة", "المدخل", true).0, "ضوء المدخل");
        assert_eq!(swap("مصالة", "صالة", "x", true).1, 0);
    }
    #[test]
    fn dashboards_keep_their_order() {
        let mut v: Value = serde_json::from_str(r#"{"z":"light.hall","a":[{"light.hall":1},"no"],"m":{"t":"{{ states('light.hall') }}"}}"#).unwrap();
        assert_eq!(swap_json(&mut v, "light.hall", "light.x", true), 3);
        assert_eq!(v.to_string(), r#"{"z":"light.x","a":[{"light.x":1},"no"],"m":{"t":"{{ states('light.x') }}"}}"#);
    }
    #[test]
    fn programs_and_hidden_folders_are_left_alone() {
        for no in ["custom_components/x/a.py", "www/community/card/a.js", ".storage/auth", "packages/.git/config", "tts/a.txt"] {
            assert!(not_mine(no), "{no}");
        }
        for yes in ["automations.yaml", "packages/kitchen.yaml", "www/note.txt"] {
            assert!(!not_mine(yes), "{yes}");
        }
    }
}
