//! The code editor's side: open and save text safely, keep older copies, and find mistakes
//! before they are saved.
use crate::text;
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use crate::util;
use axum::extract::{Query, State};
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

const MAX_TEXT: u64 = 5_000_000;
const KEEP_VERSIONS: usize = 30;

#[derive(Deserialize)]
pub struct PathQ {
    path: String,
}

pub async fn read(State(app): State<Arc<App>>, user: User, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    let r = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &r)?;
    let m = std::fs::metadata(&r.full)?;
    // A very big file shows its first part, to look at only.
    let cut = m.len() > MAX_TEXT;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(std::fs::File::open(&r.full)?, MAX_TEXT), &mut bytes)?;
    if cut {
        text::end_on_a_line(&mut bytes);
    }
    let content = text::decode(&bytes).ok_or_else(|| ApiError::bad("This isn't a text file."))?.content;
    let origin = crate::peek::origin(&app, &r);
    let server = origin.as_ref().map(|o| json!({"id": o.net, "path": o.path, "name": app.places.read(|l| l.iter().find(|p| p.id == o.net).map(|p| if p.name.is_empty() { p.host.clone() } else { p.name.clone() }))}));
    Ok(Json(json!({
        "path": r.vpath(), "name": r.name(), "content": content, "modified": util::mtime(&m), "size": m.len(),
        "can_edit": !cut && (app.level(&user, &r.root.id) >= Level::Edit || (origin.is_some() && user.admin)), "cut": cut, "server": server,
        "language": util::ext(&r.name()),
    })))
}

pub fn versions_dir(app: &App, vpath: &str) -> PathBuf {
    // A file on a server keeps its older copies under its address there, not under today's preview name.
    let own = app.resolve(vpath).ok().and_then(|r| crate::peek::origin(app, &r)).map(|o| format!("net:{}:{}", o.net, o.path));
    app.data("versions").join(blake3::hash(own.as_deref().unwrap_or(vpath).as_bytes()).to_hex().to_string())
}

/// Keep a copy of the file as it is now, before it changes. Gives the copy's name.
pub fn keep_version(app: &App, vpath: &str, full: &std::path::Path) -> std::io::Result<String> {
    let dir = versions_dir(app, vpath);
    std::fs::create_dir_all(&dir)?;
    let id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0).to_string();
    std::fs::copy(full, dir.join(&id))?;
    let mut all: Vec<_> = std::fs::read_dir(&dir)?.flatten().map(|e| e.path()).collect();
    all.sort();
    while all.len() > KEEP_VERSIONS {
        let _ = std::fs::remove_file(all.remove(0));
    }
    Ok(id)
}

/// Write next to the file, then swap in one step, keeping its permissions and its way of saving text.
pub fn write_text(real: &std::path::Path, content: &str) -> std::io::Result<()> {
    let before = std::fs::read(real).ok();
    let tmp = real.with_file_name(format!(".rfm-save-{}", util::random_id(6)));
    std::fs::write(&tmp, text::encode(content, before.as_deref()))?;
    if let Ok(m) = std::fs::metadata(real) {
        let _ = std::fs::set_permissions(&tmp, m.permissions());
    }
    std::fs::rename(&tmp, real).inspect_err(|_| { let _ = std::fs::remove_file(&tmp); })
}

#[derive(Deserialize)]
pub struct SaveQ {
    path: String,
    content: String,
    /// The modified time the editor opened, to catch changes made elsewhere meanwhile.
    #[serde(default)]
    modified: Option<i64>,
    #[serde(default)]
    force: bool,
}

pub async fn save(State(app): State<Arc<App>>, user: User, Json(q): Json<SaveQ>) -> ApiResult<Json<Value>> {
    if q.content.len() as u64 > MAX_TEXT {
        return Err(ApiError::bad("That is too much text to save here."));
    }
    let exists = std::fs::symlink_metadata(app.resolve(&q.path)?.full).is_ok();
    let from_server = crate::peek::origin(&app, &app.resolve(&q.path)?).is_some();
    let r = app.check(&user, &q.path, if from_server { Level::View } else if exists { Level::Edit } else { Level::Upload })?;
    app.require_open(&user, &r)?;
    if let (Some(expected), Ok(m)) = (q.modified, std::fs::metadata(&r.full)) {
        if util::mtime(&m) != expected && !q.force {
            return Err(ApiError::conflict("This file changed somewhere else after you opened it.").with(json!({"changed": true})));
        }
    }
    // Only the first part of a very big file is ever shown, so saving would throw the rest away.
    if exists && std::fs::metadata(&r.full)?.len() > MAX_TEXT {
        return Err(ApiError::bad("This file is too big for the editor (over 5 MB)."));
    }
    // Nothing is saved while there are real mistakes, unless the person insists.
    let problems = check_text(&app, &r.name(), &q.content, None).await;
    if !q.force && problems.iter().any(|p| p.level == "error") {
        return Err(ApiError::new(axum::http::StatusCode::UNPROCESSABLE_ENTITY, "There are mistakes to fix first. Nothing was changed.").with(json!(problems)));
    }
    if exists && app.settings.read(|s| s.copy_before_save) {
        keep_version(&app, &r.vpath(), &r.full)?;
    }
    if from_server {
        let bytes = text::encode(&q.content, std::fs::read(&r.full).ok().as_deref());
        crate::peek::save_back(&app, &user, &r, bytes, q.force).await?;
        return Ok(Json(json!({"modified": util::mtime(&std::fs::metadata(&r.full)?), "warnings": problems})));
    }
    // A link is saved through to the file it points to (always inside the same place), so the
    // link stays a link.
    let real = if exists { std::fs::canonicalize(&r.full).unwrap_or_else(|_| r.full.clone()) } else { r.full.clone() };
    crate::app::check_inside(&r.root.path, &real)?;
    write_text(&real, &q.content)?;
    let m = std::fs::metadata(&r.full)?;
    app.log(&user, "edit", &r.vpath(), &format!("{} bytes", q.content.len()));
    Ok(Json(json!({"modified": util::mtime(&m), "warnings": problems})))
}

pub async fn versions(State(app): State<Arc<App>>, user: User, Query(q): Query<PathQ>) -> ApiResult<Json<Value>> {
    let r = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &r)?;
    let dir = versions_dir(&app, &r.vpath());
    let mut v: Vec<Value> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let id = e.file_name().to_string_lossy().to_string();
            let ms: i64 = id.parse().ok()?;
            Some(json!({"id": id, "at": ms / 1000, "size": e.metadata().ok()?.len()}))
        })
        .collect();
    v.sort_by(|a, b| b["at"].as_i64().cmp(&a["at"].as_i64()));
    Ok(Json(json!({"versions": v})))
}

#[derive(Deserialize)]
pub struct VersionQ {
    path: String,
    id: String,
}

pub async fn version(State(app): State<Arc<App>>, user: User, Query(q): Query<VersionQ>) -> ApiResult<Json<Value>> {
    let r = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &r)?;
    if !q.id.chars().all(|c| c.is_ascii_digit()) {
        return Err(ApiError::bad("Unknown copy."));
    }
    let bytes = std::fs::read(versions_dir(&app, &r.vpath()).join(&q.id)).map_err(|_| ApiError::not_found("That older copy is gone."))?;
    let content = text::decode(&bytes).ok_or_else(|| ApiError::bad("This isn't a text file."))?.content;
    Ok(Json(json!({"content": content})))
}

// ---------- finding mistakes ----------

#[derive(Serialize, Clone, Debug)]
pub struct Problem {
    pub line: usize,
    pub col: usize,
    pub level: &'static str,
    pub message: String,
    /// A one-tap fix: replace `from` with `to` on that line.
    pub fix: Option<(String, String)>,
}


fn yaml_problems(text: &str) -> Vec<Problem> {
    let mut out = Vec::new();
    for (i, line) in text.lines().enumerate() {
        if let Some(c) = line.find('\t') {
            if line[..c].trim().is_empty() {
                out.push(Problem { line: i + 1, col: c + 1, level: "error", message: "Use spaces, not Tab, at the start of a line.".into(), fix: Some(("\t".into(), "  ".into())) });
            }
        }
    }
    // Home Assistant's own tags (!secret, !include …) are fine; the parser only needs to see the shape.
    if let Err(e) = yaml_rust2::YamlLoader::load_from_str(text) {
        let m = e.marker();
        out.push(Problem { line: m.line(), col: m.col() + 1, level: "error", message: plain_yaml_error(&e.to_string()), fix: None });
    }
    out.extend(key_problems(text));
    out
}

/// The only keys an automation can have at its top level (Home Assistant refuses any other).
const AUTOMATION_KEYS: &[&str] = &[
    "id", "alias", "description", "mode", "max", "max_exceeded", "trigger", "triggers", "condition", "conditions", "action",
    "actions", "variables", "trigger_variables", "trace", "initial_state", "use_blueprint",
];
/// The only keys a script can have at its top level.
const SCRIPT_KEYS: &[&str] = &["alias", "description", "icon", "mode", "max", "max_exceeded", "fields", "variables", "sequence", "trace", "use_blueprint"];

/// Wrong keys, found only where Home Assistant allows a fixed list of words: the top level of each automation
/// (automations.yaml) and of each script (scripts.yaml). Anywhere else (cards, integrations, templates) keys are
/// free, so nothing there is guessed at: a word is only marked when Home Assistant would refuse it for certain.
fn key_problems(text: &str) -> Vec<Problem> {
    use yaml_rust2::Yaml;
    let Ok(docs) = yaml_rust2::YamlLoader::load_from_str(text) else { return vec![] };
    let Some(doc) = docs.first() else { return vec![] };
    let has = |h: &yaml_rust2::yaml::Hash, k: &str| h.contains_key(&Yaml::String(k.into()));
    let (allowed, automations): (&[&str], bool) = match doc {
        Yaml::Array(items) if !items.is_empty() && items.iter().all(|i| matches!(i, Yaml::Hash(h) if has(h, "triggers") || has(h, "trigger") || has(h, "use_blueprint"))) => (AUTOMATION_KEYS, true),
        Yaml::Hash(top) if !top.is_empty() && top.values().all(|v| matches!(v, Yaml::Hash(h) if has(h, "sequence") || has(h, "use_blueprint"))) => (SCRIPT_KEYS, false),
        _ => return vec![],
    };
    // Where those keys sit: the column of the first key inside an item.
    let lines: Vec<&str> = text.lines().collect();
    let col = if automations {
        lines.iter().find_map(|l| { let t = l.trim_start(); (t.starts_with("- ") && !l.trim().starts_with('#')).then(|| l.len() - t.len() + 2) })
    } else {
        lines.iter().find_map(|l| { let ind = l.len() - l.trim_start().len(); (ind > 0 && !l.trim().is_empty() && !l.trim().starts_with('#')).then_some(ind) })
    };
    let Some(col) = col else { return vec![] };
    let key_re = regex::Regex::new(r"^([A-Za-z_][A-Za-z0-9_]*):(\s|$)").unwrap();
    let mut out = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        // The key's own place: exactly `col` spaces in, or straight after the item's "- ".
        // Only lines that start with spaces can hold a key at `col` (and slicing them is always on a character edge).
        if line.len() <= col || !line.is_char_boundary(col) || !line[..col].bytes().all(|b| b == b' ' || b == b'-') {
            continue;
        }
        let own_place = line[..col].trim().is_empty() && !line[col..].starts_with(' ');
        let after_dash = automations && col >= 2 && line[..col - 2].trim().is_empty() && line[col - 2..].starts_with("- ");
        if !(own_place || after_dash) {
            continue;
        }
        let rest = &line[col..];
        let Some(c) = key_re.captures(rest) else { continue };
        let key = &c[1];
        if allowed.contains(&key) {
            continue;
        }
        let best = allowed.iter().map(|w| (*w, strsim::damerau_levenshtein(&key.to_lowercase(), w))).filter(|(_, d)| *d <= 2).min_by_key(|(_, d)| *d).map(|(w, _)| w);
        let what = if automations { "an automation" } else { "a script" };
        out.push(Problem {
            line: i + 1,
            col: col + 1,
            level: "error",
            message: match best {
                Some(b) => format!("Home Assistant doesn't accept “{key}” in {what}. Did you mean “{b}”?"),
                None => format!("Home Assistant doesn't accept “{key}” in {what}."),
            },
            fix: best.map(|b| (format!("{key}:"), format!("{b}:"))),
        });
    }
    out
}

fn plain_yaml_error(e: &str) -> String {
    let l = e.to_lowercase();
    if l.contains("mapping values are not allowed") {
        "A “:” is in a place it can't be. Check this line's spacing, or put the text in quotes.".into()
    } else if l.contains("did not find expected key") || l.contains("did not find expected") {
        "The spacing here doesn't line up with the lines above.".into()
    } else if l.contains("found character that cannot start") {
        "This line starts with a character that needs quotes around the text.".into()
    } else if l.contains("unclosed quoted") || l.contains("quoted scalar") {
        "A quote is opened but never closed.".into()
    } else {
        format!("The layout isn't valid here: {e}")
    }
}

fn json_problems(text: &str) -> Vec<Problem> {
    match serde_json::from_str::<Value>(text) {
        Ok(_) => vec![],
        Err(e) => vec![Problem { line: e.line(), col: e.column(), level: "error", message: format!("This isn't valid JSON: {e}"), fix: None }],
    }
}

/// How many mistakes stop this file from being read (wrong layout, not wrong names).
pub fn layout_errors(name: &str, text: &str) -> usize {
    match util::ext(name).as_str() {
        "yaml" | "yml" => yaml_problems(text).iter().filter(|p| p.level == "error").count(),
        "json" => json_problems(text).len(),
        _ => 0,
    }
}

pub async fn check_text(app: &App, name: &str, text: &str, token: Option<&str>) -> Vec<Problem> {
    let mut out = match util::ext(name).as_str() {
        "yaml" | "yml" => yaml_problems(text),
        "json" => json_problems(text),
        _ => vec![],
    };
    // Devices named in YAML that don't exist in this home.
    if matches!(util::ext(name).as_str(), "yaml" | "yml") {
        if let Ok(ents) = app.ha.entities(token).await {
            let known: std::collections::HashSet<&str> = ents.iter().map(|e| e.id.as_str()).collect();
            let re = regex::Regex::new(r"\bentity_id:\s*([a-z_]+\.[a-z0-9_]+)\s*$").unwrap();
            for (i, line) in text.lines().enumerate() {
                if let Some(c) = re.captures(line) {
                    let id = c.get(1).unwrap();
                    if !known.contains(id.as_str()) && known.iter().any(|k| k.starts_with(&format!("{}.", id.as_str().split('.').next().unwrap()))) {
                        out.push(Problem { line: i + 1, col: id.start() + 1, level: "warning", message: format!("There's no “{}” in your home.", id.as_str()), fix: None });
                    }
                }
            }
        }
    }
    out.sort_by_key(|p| (p.line, p.col));
    out
}

#[derive(Deserialize)]
pub struct CheckQ {
    name: String,
    content: String,
}

pub async fn check(State(app): State<Arc<App>>, user: User, Json(q): Json<CheckQ>) -> ApiResult<Json<Value>> {
    if q.content.len() > MAX_TEXT as usize {
        return Err(ApiError::bad("Too much text."));
    }
    let p = check_text(&app, &q.name, &q.content, user.token.as_deref()).await;
    Ok(Json(json!({"problems": p})))
}

#[derive(Deserialize)]
pub struct EntQ {
    #[serde(default)]
    q: String,
    /// Everything at once (for the editor's checks), with the action names too.
    #[serde(default)]
    all: bool,
}

pub async fn entities(State(app): State<Arc<App>>, user: User, Query(q): Query<EntQ>) -> ApiResult<Json<Value>> {
    let all = app.ha.entities(user.token.as_deref()).await.unwrap_or_default();
    let needle = q.q.to_lowercase();
    if q.all {
        let services = app.ha.services(user.token.as_deref()).await.unwrap_or_default();
        let list: Vec<_> = all.into_iter().take(20_000).collect();
        return Ok(Json(json!({"entities": list, "services": services})));
    }
    let list: Vec<_> = all.into_iter().filter(|e| needle.is_empty() || e.id.contains(&needle) || e.name.to_lowercase().contains(&needle)).take(200).collect();
    Ok(Json(json!({"entities": list})))
}

// ---------- Working with Home Assistant from the editor (admins only: these change or read the whole setup) ----------

fn ha_admin(user: &User) -> ApiResult<()> {
    if user.admin && user.id != "automation" { Ok(()) } else { Err(ApiError::forbidden("Only an admin can do this.")) }
}

/// Home Assistant's own check of the whole configuration, the same as "Check configuration" in its settings.
/// Run it before restarting: a mistake found here would have stopped Home Assistant from starting.
pub async fn ha_check(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    ha_admin(&user)?;
    let v = app.ha.api_post("config/core/check_config", json!({}), user.token.as_deref()).await.map_err(|e| ApiError::bad(format!("Home Assistant couldn't run the check: {e}")))?;
    app.log(&user, "check", "", "Home Assistant configuration");
    Ok(Json(json!({"valid": v["result"] == "valid", "errors": v["errors"], "warnings": v["warnings"]})))
}

#[derive(Deserialize)]
pub struct ReloadQ {
    path: String,
}

/// Which reload a saved file needs, so changes work without restarting Home Assistant.
/// (domain, service, what it reloads). Only files in the Home Assistant folder.
pub fn reload_for(vpath: &str) -> Option<(&'static str, &'static str, &'static str)> {
    let rel = vpath.strip_prefix("config/")?;
    let ext = util::ext(rel);
    if ext != "yaml" && ext != "yml" {
        return None;
    }
    Some(match rel {
        "automations.yaml" => ("automation", "reload", "Automations"),
        "scripts.yaml" => ("script", "reload", "Scripts"),
        "scenes.yaml" => ("scene", "reload", "Scenes"),
        "groups.yaml" => ("group", "reload", "Groups"),
        "customize.yaml" => ("homeassistant", "reload_core_config", "Customisations"),
        _ if rel.starts_with("themes/") => ("frontend", "reload_themes", "Themes"),
        _ if rel.starts_with(".storage/") || rel.starts_with("custom_components/") => return None,
        // configuration.yaml, packages, templates and anything !included: everything that can be reloaded.
        _ => ("homeassistant", "reload_all", "All YAML"),
    })
}

pub async fn ha_reload(State(app): State<Arc<App>>, user: User, Json(q): Json<ReloadQ>) -> ApiResult<Json<Value>> {
    ha_admin(&user)?;
    let r = app.check(&user, &q.path, Level::View)?;
    let Some((domain, service, what)) = reload_for(&r.vpath()) else {
        return Err(ApiError::bad("This file can't be reloaded. Restart Home Assistant for it to take effect."));
    };
    app.ha.call_service(domain, service, json!({}), user.token.as_deref()).await.map_err(|e| ApiError::bad(format!("Home Assistant couldn't reload: {e}")))?;
    app.log(&user, "reload", &r.vpath(), what);
    Ok(Json(json!({"reloaded": what})))
}

#[derive(Deserialize)]
pub struct TemplateQ {
    template: String,
}

/// What a template gives right now, worked out by Home Assistant with the real devices.
pub async fn ha_template(State(app): State<Arc<App>>, user: User, Json(q): Json<TemplateQ>) -> ApiResult<Json<Value>> {
    ha_admin(&user)?;
    if q.template.len() > 20_000 {
        return Err(ApiError::bad("This template is too long to try."));
    }
    match app.ha.api_post("template", json!({"template": q.template}), user.token.as_deref()).await {
        Ok(v) => Ok(Json(json!({"result": match v { Value::String(s) => s, other => other.to_string() }}))),
        Err(e) => Ok(Json(json!({"error": e.to_string()}))),
    }
}

/// Every action with its settings and what they do, for the editor's suggestions.
pub async fn ha_actions(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    let v = app.ha.service_details(user.token.as_deref()).await.unwrap_or_else(|_| json!({}));
    Ok(Json(json!({"actions": v})))
}

/// The names in secrets.yaml (never what they hold), so `!secret` can be suggested and checked.
pub async fn secret_names(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    ha_admin(&user)?;
    let Ok(r) = app.resolve("config/secrets.yaml") else { return Ok(Json(json!({"names": []}))) };
    let text = std::fs::read_to_string(&r.full).unwrap_or_default();
    let re = regex::Regex::new(r"^([A-Za-z0-9_\-]+)\s*:").unwrap();
    let names: Vec<String> = text.lines().filter_map(|l| re.captures(l).map(|c| c[1].to_string())).collect();
    Ok(Json(json!({"names": names})))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn picks_the_right_reload() {
        assert_eq!(reload_for("config/automations.yaml").unwrap().0, "automation");
        assert_eq!(reload_for("config/scripts.yaml").unwrap().0, "script");
        assert_eq!(reload_for("config/packages/kitchen.yaml").unwrap().1, "reload_all");
        assert_eq!(reload_for("config/themes/roost.yaml").unwrap().1, "reload_themes");
        assert!(reload_for("config/.storage/core.config").is_none());
        assert!(reload_for("media/notes.yaml").is_none());
        assert!(reload_for("config/notes.txt").is_none());
    }
    #[test]
    fn finds_typo() {
        let p = yaml_problems("- alias: x\n  triggers: []\n  actoins:\n    - action: light.turn_on\n");
        assert!(p.iter().any(|p| p.message.contains("“actions”") && p.line == 3), "{p:?}");
        assert_eq!(p.len(), 1, "{p:?}");
        // Inside actions, data and triggers any word may be right, so nothing is marked there.
        let p = yaml_problems("- alias: x\n  triggers:\n    - trigger: state\n      entity_id: a\n  actions:\n    - action: light.turn_on\n      data:\n        brightnes: 5\n");
        assert!(p.is_empty(), "{p:?}");
        let p = yaml_problems("wake_up:\n  alias: Wake\n  sequnce:\n    - delay: 1\n");
        assert!(p.is_empty(), "not a script without sequence: {p:?}");
        let p = yaml_problems("wake_up:\n  alias: Wake\n  sequence: []\n  icn: mdi:sun\n");
        assert!(p.iter().any(|p| p.line == 4 && p.message.contains("“icon”")), "{p:?}");
        let p = yaml_problems("  - id: '1'\n    alias: a\n    triggers: []\n    actions: []\n    descripton: x\n");
        assert!(p.iter().any(|p| p.line == 5 && p.message.contains("“description”")), "indented lists too: {p:?}");
        // Letters from other languages never trip it up.
        let p = yaml_problems("- alias: سلام\n  triggers: []\n  actions: []\n  وصف: x\n");
        assert!(p.iter().all(|p| p.level != "error" || p.line == 4), "{p:?}");
    }
    #[test]
    fn finds_tab() {
        let p = yaml_problems("- type: conditional\n  card:\n    type: entities\n");
        assert!(p.is_empty(), "card is a real word: {p:?}");
        let p = yaml_problems("views:\n  - cards:\n      - type: custom:button-card\n        stlye: x\n");
        assert!(p.is_empty(), "dashboards are not guessed at: {p:?}");
        let p = yaml_problems("template:\n  - sensor:\n      - name: a\n        attributes:\n          b: 1\n");
        assert!(p.is_empty(), "attributes is a real word: {p:?}");
        let p = yaml_problems("a:\n\tb: 1\n");
        assert!(p.iter().any(|p| p.message.contains("Tab")));
    }
    #[test]
    fn ha_tags_ok() {
        let p = yaml_problems("password: !secret wifi\nsensor: !include sensors.yaml\n");
        assert!(p.is_empty(), "{p:?}");
    }
}
