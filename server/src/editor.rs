//! The code editor's side: open and save text safely, keep older copies, and find mistakes
//! before they are saved.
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
    if m.len() > MAX_TEXT {
        return Err(ApiError::bad("This file is too big for the editor (over 5 MB)."));
    }
    let bytes = std::fs::read(&r.full)?;
    if bytes.iter().take(8000).any(|b| *b == 0) {
        return Err(ApiError::bad("This isn't a text file."));
    }
    let content = String::from_utf8(bytes).map_err(|_| ApiError::bad("This file isn't in a text format the editor can read."))?;
    Ok(Json(json!({
        "path": r.vpath(), "name": r.name(), "content": content, "modified": util::mtime(&m), "size": m.len(),
        "can_edit": app.level(&user, &r.root.id) >= Level::Edit,
        "language": util::ext(&r.name()),
    })))
}

fn versions_dir(app: &App, vpath: &str) -> PathBuf {
    app.data("versions").join(blake3::hash(vpath.as_bytes()).to_hex().to_string())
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
    let r = app.check(&user, &q.path, if exists { Level::Edit } else { Level::Upload })?;
    app.require_open(&user, &r)?;
    if let (Some(expected), Ok(m)) = (q.modified, std::fs::metadata(&r.full)) {
        if util::mtime(&m) != expected && !q.force {
            return Err(ApiError::conflict("This file changed somewhere else after you opened it.").with(json!({"changed": true})));
        }
    }
    // Nothing is saved while there are real mistakes, unless the person insists.
    let problems = check_text(&app, &r.name(), &q.content, None).await;
    if !q.force && problems.iter().any(|p| p.level == "error") {
        return Err(ApiError::new(axum::http::StatusCode::UNPROCESSABLE_ENTITY, "There are mistakes to fix first. Nothing was changed.").with(json!(problems)));
    }
    if exists && app.settings.read(|s| s.copy_before_save) {
        let dir = versions_dir(&app, &r.vpath());
        std::fs::create_dir_all(&dir)?;
        std::fs::copy(&r.full, dir.join(format!("{}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0))))?;
        let mut all: Vec<_> = std::fs::read_dir(&dir)?.flatten().map(|e| e.path()).collect();
        all.sort();
        while all.len() > KEEP_VERSIONS {
            let _ = std::fs::remove_file(all.remove(0));
        }
    }
    // A link is saved through to the file it points to (always inside the same place), so the
    // link stays a link.
    let real = if exists { std::fs::canonicalize(&r.full).unwrap_or_else(|_| r.full.clone()) } else { r.full.clone() };
    crate::app::check_inside(&r.root.path, &real)?;
    // Write next to it, then swap in one step, keeping the file's permissions.
    let tmp = real.with_file_name(format!(".rfm-save-{}", util::random_id(6)));
    std::fs::write(&tmp, q.content.as_bytes())?;
    if let Ok(m) = std::fs::metadata(&real) {
        let _ = std::fs::set_permissions(&tmp, m.permissions());
    }
    if let Err(e) = std::fs::rename(&tmp, &real) {
        let _ = std::fs::remove_file(&tmp);
        return Err(e.into());
    }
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
    let content = std::fs::read_to_string(versions_dir(&app, &r.vpath()).join(&q.id)).map_err(|_| ApiError::not_found("That older copy is gone."))?;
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

/// Words Home Assistant uses in YAML. A word one or two letters away from one of these is likely a typo.
const HA_WORDS: &[&str] = &[
    "alias", "description", "id", "mode", "max", "trigger", "triggers", "condition", "conditions", "action", "actions", "service",
    "target", "entity_id", "device_id", "area_id", "floor_id", "label_id", "data", "data_template", "platform", "event", "event_type",
    "event_data", "offset", "at", "to", "from", "for", "above", "below", "attribute", "state", "value_template", "template", "sequence",
    "delay", "wait_template", "wait_for_trigger", "timeout", "continue_on_timeout", "choose", "default", "conditions", "if", "then",
    "else", "repeat", "count", "while", "until", "for_each", "variables", "stop", "parallel", "enabled", "continue_on_error",
    "response_variable", "name", "icon", "unique_id", "unit_of_measurement", "device_class", "state_class", "friendly_name", "zone",
    "weekday", "after", "before", "hours", "minutes", "seconds", "milliseconds", "brightness", "brightness_pct", "color_temp",
    "rgb_color", "transition", "temperature", "hvac_mode", "fan_mode", "position", "volume_level", "message", "title", "domain",
    "type", "subtype", "command", "payload", "topic", "webhook_id", "local_only", "allowed_methods", "use_blueprint", "path", "input",
    "homeassistant", "automation", "script", "scene", "sensor", "binary_sensor", "input_boolean", "input_number", "input_select",
    "input_text", "input_datetime", "group", "light", "switch", "cover", "climate", "fan", "media_player", "notify", "packages",
    "customize", "recorder", "logger", "default_config", "frontend", "http", "template", "entities", "options", "initial", "min",
    "step", "unit", "lovelace", "views", "cards", "resources", "url", "show_name", "show_state",
];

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
    // Keys that look like a typo of a Home Assistant word.
    let key_re = regex::Regex::new(r"^(\s*(?:-\s+)?)([A-Za-z_][A-Za-z0-9_]*):(\s|$)").unwrap();
    for (i, line) in text.lines().enumerate() {
        if let Some(c) = key_re.captures(line) {
            let key = &c[2];
            let lower = key.to_lowercase();
            if HA_WORDS.contains(&lower.as_str()) || lower.len() < 4 {
                continue;
            }
            if let Some(best) = HA_WORDS.iter().filter(|w| w.len() >= 4).map(|w| (w, strsim::damerau_levenshtein(&lower, w))).filter(|(_, d)| *d == 1 || (*d == 2 && lower.len() > 7)).min_by_key(|(_, d)| *d).map(|(w, _)| *w) {
                out.push(Problem {
                    line: i + 1,
                    col: c[1].len() + 1,
                    level: "error",
                    message: format!("“{key}” isn't a word Home Assistant knows. Did you mean “{best}”?"),
                    fix: Some((format!("{key}:"), format!("{best}:"))),
                });
            }
        }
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn finds_typo() {
        let p = yaml_problems("- alias: x\n  action:\n    - servce: light.turn_on\n");
        assert!(p.iter().any(|p| p.message.contains("service") && p.line == 3));
    }
    #[test]
    fn finds_tab() {
        let p = yaml_problems("a:\n\tb: 1\n");
        assert!(p.iter().any(|p| p.message.contains("Tab")));
    }
    #[test]
    fn ha_tags_ok() {
        let p = yaml_problems("password: !secret wifi\nsensor: !include sensors.yaml\n");
        assert!(p.is_empty(), "{p:?}");
    }
}
