//! The clean-up helper: looks for things in Home Assistant's folder that nothing seems to use any more.
//! It only looks. What goes is chosen by the person, and it goes to the recycle bin.
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::util;
use aho_corasick::AhoCorasick;
use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;

/// All the words of the setup: YAML and other text files, and the parts of Home Assistant's own settings that
/// can name a picture, a card or an integration. Read piece by piece so memory stays small.
fn each_text(base: &Path, f: &mut dyn FnMut(&str, &str)) {
    for e in walkdir::WalkDir::new(base).follow_links(false).into_iter().filter_entry(|e| {
        let rel = e.path().strip_prefix(base).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        e.depth() == 0 || !crate::replace::not_mine(&rel)
    }).flatten() {
        let name = e.file_name().to_string_lossy();
        // Logs name everything that ever went wrong, so they don't count as using it.
        if !e.file_type().is_file() || !(util::is_text(&name) || name.ends_with(".jinja2")) || name.ends_with(".log") || name.contains(".log.") {
            continue;
        }
        if e.metadata().map(|m| m.len() > 5_000_000).unwrap_or(true) {
            continue;
        }
        let rel = e.path().strip_prefix(base).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        if let Some(t) = std::fs::read(e.path()).ok().and_then(|b| crate::text::decode(&b)) {
            f(&rel, &t.content);
        }
    }
    for e in std::fs::read_dir(base.join(".storage")).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        // Who may sign in is none of this helper's business; HACS lists everything it has ever seen.
        if name.starts_with("auth") || name.starts_with("hacs") || name.contains("token") || name.contains(".corrupt") || !e.path().is_file() || e.metadata().map(|m| m.len() > 50_000_000).unwrap_or(true) {
            continue;
        }
        if let Ok(t) = std::fs::read_to_string(e.path()) {
            f(&format!(".storage/{name}"), &t);
        }
    }
}

/// The ways a file's name can be written in a dashboard or in YAML.
fn spellings(name: &str) -> Vec<String> {
    let mut v = vec![name.to_string(), urlencoding::encode(name).into_owned(), name.replace(' ', "%20"), serde_json::to_string(name).map(|s| s.trim_matches('"').to_string()).unwrap_or_default()];
    v.sort();
    v.dedup();
    v.retain(|s| !s.is_empty());
    v
}

/// Pictures in www/ that nothing names. A folder that is named as a whole ("/local/photos/" for a slideshow, or with
/// a template after it) counts as used, with everything in it.
fn pictures(base: &Path) -> Vec<Value> {
    let www = base.join("www");
    let mut list = Vec::new();
    for e in walkdir::WalkDir::new(&www).follow_links(false).into_iter().filter_entry(|e| {
        let n = e.file_name().to_string_lossy().to_string();
        e.depth() == 0 || !(n.starts_with('.') || (e.depth() == 1 && n == "community"))
    }).flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if e.file_type().is_file() && matches!(util::kind_of(&name, false), "image" | "svg") {
            let rel = e.path().strip_prefix(&www).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
            if let Ok(m) = e.metadata() {
                list.push((rel, name, m.len(), util::mtime(&m)));
            }
        }
    }
    if list.is_empty() {
        return vec![];
    }
    let mut words: Vec<String> = Vec::new();
    let mut what: Vec<Result<String, String>> = Vec::new(); // Ok(file name) or Err(folder)
    let mut seen = HashSet::new();
    for (rel, name, _, _) in &list {
        if seen.insert(name.clone()) {
            for s in spellings(name) {
                words.push(s);
                what.push(Ok(name.clone()));
            }
        }
        let dir = rel.rsplit_once('/').map(|x| x.0).unwrap_or("");
        let mut d = dir;
        loop {
            if seen.insert(format!("{d}/")) {
                let at = if d.is_empty() { String::new() } else { format!("/{d}") };
                for start in ["local", "config/www"] {
                    for s in spellings(&format!("{start}{at}")) {
                        words.push(s.replace("%2F", "/"));
                        what.push(Err(d.to_string()));
                    }
                }
            }
            if d.is_empty() {
                break;
            }
            d = d.rsplit_once('/').map(|x| x.0).unwrap_or("");
        }
    }
    let Ok(ac) = AhoCorasick::new(&words) else { return vec![] };
    let (mut used, mut folders) = (HashSet::new(), HashSet::new());
    each_text(base, &mut |_, text| {
        for m in ac.find_overlapping_iter(text) {
            match &what[m.pattern().as_usize()] {
                Ok(name) => {
                    // "map.png" inside "roadmap.png" is another picture.
                    let before = text[..m.start()].chars().next_back();
                    if !before.is_some_and(|c| c.is_alphanumeric() || matches!(c, '_' | '-')) || !words[m.pattern().as_usize()].starts_with(|c: char| c.is_alphanumeric()) {
                        used.insert(name.clone());
                    }
                }
                Err(dir) => {
                    let rest = text[m.end()..].trim_start_matches('/');
                    if rest.is_empty() || rest.starts_with(|c: char| c.is_whitespace() || "\"'{*$<\\)],".contains(c)) {
                        folders.insert(dir.clone());
                    }
                }
            }
        }
    });
    // "/local/" on its own is only an example or a prefix, not a folder of pictures.
    folders.remove("");
    list.into_iter()
        .filter(|(rel, name, _, _)| !used.contains(name) && !folders.iter().any(|f| rel.starts_with(&format!("{f}/"))))
        .map(|(rel, name, size, modified)| json!({"path": format!("config/www/{rel}"), "name": name, "size": size, "modified": modified, "kind": util::kind_of(&name, false)}))
        .collect()
}

/// Integrations HACS installed, by their domain.
fn from_hacs(base: &Path) -> HashSet<String> {
    fn walk(v: &Value, out: &mut HashSet<String>) {
        match v {
            Value::Object(o) => {
                if o.get("installed") == Some(&json!(true)) {
                    if let Some(d) = o.get("domain").and_then(|d| d.as_str()) {
                        out.insert(d.to_string());
                    }
                }
                o.values().for_each(|x| walk(x, out));
            }
            Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut out = HashSet::new();
    for f in ["hacs.repositories", "hacs.data"] {
        if let Some(v) = std::fs::read(base.join(".storage").join(f)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) {
            walk(&v, &mut out);
        }
    }
    out
}

/// Added integrations that aren't running and aren't named in the setup.
fn integrations(base: &Path, running: &HashSet<String>) -> Vec<Value> {
    let hacs = from_hacs(base);
    let mut found: HashMap<String, Value> = HashMap::new();
    for e in std::fs::read_dir(base.join("custom_components")).into_iter().flatten().flatten() {
        let folder = e.file_name().to_string_lossy().to_string();
        let Some(m) = std::fs::read(e.path().join("manifest.json")).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()) else { continue };
        let domain = m["domain"].as_str().unwrap_or(&folder).to_string();
        if domain == "hacs" || running.contains(&domain) {
            continue;
        }
        let modified = e.metadata().map(|m| util::mtime(&m)).unwrap_or(0);
        found.insert(domain, json!({"path": format!("config/custom_components/{folder}"), "name": m["name"].as_str().unwrap_or(&folder), "size": util::tree_size(&e.path()).0, "modified": modified, "dir": true, "kind": "folder", "hacs": hacs.contains(m["domain"].as_str().unwrap_or(&folder))}));
    }
    if !found.is_empty() {
        each_text(base, &mut |rel, text| {
            // A restored device or an old entity can still name it; only the setup itself counts.
            if rel.starts_with(".storage/") && rel != ".storage/core.config_entries" {
                return;
            }
            found.retain(|d, _| crate::replace::places(text, d, true).is_empty());
        });
    }
    found.into_values().collect()
}

/// Cards in www/community that no dashboard loads.
fn cards(base: &Path) -> Vec<Value> {
    let mut found: HashMap<String, Value> = HashMap::new();
    for e in std::fs::read_dir(base.join("www/community")).into_iter().flatten().flatten() {
        if !e.path().is_dir() {
            continue;
        }
        let name = e.file_name().to_string_lossy().to_string();
        let modified = e.metadata().map(|m| util::mtime(&m)).unwrap_or(0);
        found.insert(name.clone(), json!({"path": format!("config/www/community/{name}"), "name": name, "size": util::tree_size(&e.path()).0, "modified": modified, "dir": true, "kind": "folder", "hacs": true}));
    }
    if !found.is_empty() {
        each_text(base, &mut |_, text| found.retain(|n, _| !text.contains(&format!("hacsfiles/{n}/")) && !text.contains(&format!("community/{n}/"))));
    }
    found.into_values().collect()
}

/// Old copies that programs leave behind: "x.yaml.bak", a damaged database put aside, and the like.
pub fn is_leftover(name: &str) -> bool {
    let l = name.to_lowercase();
    [".bak", ".old", ".orig", ".backup", "~"].iter().any(|e| l.ends_with(e) && l.len() > e.len()) || l.contains(".corrupt") || l.starts_with(".rfm-part-") || l.starts_with(".rfm-save-")
}

fn leftovers(app: &App, base: &Path) -> Vec<Value> {
    let week = util::now() - 7 * 86400;
    let mut out = Vec::new();
    for e in walkdir::WalkDir::new(base).follow_links(false).into_iter().filter_entry(|e| {
        let n = e.file_name().to_string_lossy();
        e.depth() == 0 || !(matches!(n.as_ref(), "custom_components" | "deps" | "backups" | ".git" | ".cloud" | "__pycache__") || (e.depth() == 2 && n == "community"))
    }).flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !e.file_type().is_file() || !is_leftover(&name) {
            continue;
        }
        let rel = e.path().strip_prefix(base).map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
        let v = format!("config/{rel}");
        let Ok(m) = e.metadata() else { continue };
        if util::mtime(&m) > week || app.path_is_protected(&v) {
            continue;
        }
        out.push(json!({"path": v, "name": name, "size": m.len(), "modified": util::mtime(&m), "kind": util::kind_of(&name, false)}));
    }
    out
}

pub async fn look(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    if !user.admin || user.id == "automation" {
        return Err(ApiError::forbidden("Only an admin can do this."));
    }
    let r = app.check(&user, "config", crate::settings::Level::Edit)?;
    let running = app.ha.components(user.token.as_deref()).await.ok();
    let v = tokio::task::spawn_blocking(move || {
        let base = r.full.clone();
        let ha = running.is_some();
        let sections = [
            ("pictures", pictures(&base)),
            // Without Home Assistant's own word on what is running, nothing is called unused.
            ("integrations", running.map(|x| integrations(&base, &x)).unwrap_or_default()),
            ("cards", cards(&base)),
            ("leftovers", leftovers(&app, &base)),
        ];
        let list: Vec<Value> = sections
            .into_iter()
            .map(|(id, mut items)| {
                items.sort_by_key(|x| std::cmp::Reverse(x["size"].as_u64().unwrap_or(0)));
                let size: u64 = items.iter().filter_map(|x| x["size"].as_u64()).sum();
                json!({"id": id, "count": items.len(), "size": size, "items": items.into_iter().take(1000).collect::<Vec<_>>()})
            })
            .collect();
        json!({"sections": list, "home_assistant": ha})
    })
    .await
    .map_err(|_| ApiError::internal("Looking stopped."))?;
    Ok(Json(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_only_what_nothing_uses() {
        let base = std::env::temp_dir().join(format!("rfm-clean-{}", std::process::id()));
        let w = |p: &str, t: &str| {
            let f = base.join(p);
            std::fs::create_dir_all(f.parent().unwrap()).unwrap();
            std::fs::write(f, t).unwrap();
        };
        for p in ["www/used.png", "www/my plan.png", "www/map.png", "www/roadmap.png", "www/show/a.jpg", "www/show/b.jpg", "www/tpl/on.png", "www/one/x.png", "www/one/y.png", "www/community/c/c.png"] {
            w(p, "x");
        }
        w("ui-lovelace.yaml", "image: /local/used.png\nb: \"/local/my%20plan.png\"\nc: /local/roadmap.png\nfolder: /local/show/\nt: \"/local/tpl/{{ states('x') }}.png\"\nz: /local/one/x.png\n");
        w("home-assistant.log", "could not load map.png");
        w("custom_components/gone/manifest.json", r#"{"domain":"gone","name":"Gone"}"#);
        w("custom_components/live/manifest.json", r#"{"domain":"live"}"#);
        w("custom_components/yamlish/manifest.json", r#"{"domain":"yamlish"}"#);
        w("custom_components/hidden/manifest.json", r#"{"domain":"hidden"}"#);
        w("configuration.yaml", "sensor:\n  - platform: yamlish\n");
        w(".storage/core.config_entries", r#"{"data":{"entries":[{"domain":"hidden"}]}}"#);
        w(".storage/core.device_registry", r#"{"x":"gone"}"#);
        w(".storage/hacs.repositories", r#"{"data":{"1":{"domain":"gone","installed":true}}}"#);
        w(".storage/lovelace_resources", r#"{"url":"/hacsfiles/c/c.js"}"#);
        std::fs::create_dir_all(base.join("www/community/unused-card")).unwrap();
        let names = |v: Vec<Value>| { let mut n: Vec<String> = v.iter().map(|x| x["path"].as_str().unwrap().replace("config/", "")).collect(); n.sort(); n };
        assert_eq!(names(pictures(&base)), ["www/map.png", "www/one/y.png"]);
        let i = integrations(&base, &HashSet::from(["live".to_string()]));
        assert_eq!(i[0]["hacs"], true);
        assert_eq!(names(i), ["custom_components/gone"]);
        assert_eq!(names(cards(&base)), ["www/community/unused-card"]);
        let _ = std::fs::remove_dir_all(&base);
        assert!(is_leftover("automations.yaml.bak") && is_leftover("home-assistant_v2.db.corrupt.2026-01-01") && !is_leftover("bold.yaml") && !is_leftover("old.yaml"));
    }
}
