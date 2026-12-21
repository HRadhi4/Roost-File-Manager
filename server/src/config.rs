//! Where the app runs and which folders it can see.
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    /// Home Assistant App: reached only through Home Assistant's own sign-in (ingress).
    App,
    /// Plain Docker next to Home Assistant: people sign in with their Home Assistant account.
    Standalone,
}

#[derive(Clone, Debug)]
pub struct Root {
    pub id: String,
    pub label: String,
    pub path: PathBuf,
    pub writable: bool,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub mode: Mode,
    pub data: PathBuf,
    pub port: u16,
    pub share_port: Option<u16>,
    pub roots: Vec<Root>,
    pub supervisor_token: Option<String>,
    /// Home Assistant's address, for the API and for signing in.
    pub ha_url: String,
    /// The address people use to open this app (standalone sign-in).
    pub public_url: Option<String>,
    /// The ingress proxy's address; only it may talk to us in App mode.
    pub ingress_peer: String,
    /// RFM_HA_URL was given (otherwise Docker looks for Home Assistant by itself).
    pub ha_url_set: bool,
}

/// Docker without RFM_HA_URL: try the usual places Home Assistant answers from a container.
pub async fn find_home_assistant() -> Option<String> {
    let client = reqwest::Client::builder().timeout(std::time::Duration::from_secs(2)).build().ok()?;
    for base in [
        "http://homeassistant:8123", "http://home-assistant:8123", "http://hass:8123",
        "http://host.docker.internal:8123", "http://172.17.0.1:8123", "http://localhost:8123", "http://homeassistant.local:8123",
    ] {
        if let Ok(r) = client.get(format!("{base}/manifest.json")).send().await {
            if r.status().is_success() && r.text().await.map(|t| t.contains("Home Assistant")).unwrap_or(false) {
                return Some(base.to_string());
            }
        }
    }
    None
}

fn env(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.trim().is_empty())
}

impl Config {
    pub fn from_env() -> Config {
        let token = env("SUPERVISOR_TOKEN");
        let mode = match env("RFM_MODE").as_deref() {
            Some("standalone") => Mode::Standalone,
            Some("app") => Mode::App,
            _ if token.is_some() => Mode::App,
            _ => Mode::Standalone,
        };
        let data = PathBuf::from(env("RFM_DATA").unwrap_or_else(|| "/data".into()));
        let port = env("RFM_PORT").and_then(|p| p.parse().ok()).unwrap_or(8099);
        let share_port = env("RFM_SHARE_PORT").and_then(|p| p.parse().ok());
        let roots = match mode {
            Mode::App => app_roots(),
            Mode::Standalone => match env("RFM_ROOTS") {
                Some(spec) => env_roots(&spec),
                None => detect_roots(),
            },
        };
        let ha_url_set = env("RFM_HA_URL").is_some();
        let ha_url = env("RFM_HA_URL").unwrap_or_else(|| {
            if mode == Mode::App { "http://supervisor/core".into() } else { "http://homeassistant.local:8123".into() }
        });
        Config {
            mode,
            data,
            port,
            share_port,
            roots,
            supervisor_token: token,
            ha_url: ha_url.trim_end_matches('/').to_string(),
            public_url: env("RFM_PUBLIC_URL").map(|u| u.trim_end_matches('/').to_string()),
            ingress_peer: env("RFM_INGRESS_PEER").unwrap_or_else(|| "172.30.32.2".into()),
            ha_url_set,
        }
    }

    pub fn root(&self, id: &str) -> Option<&Root> {
        self.roots.iter().find(|r| r.id == id)
    }
}

fn app_roots() -> Vec<Root> {
    let list = [
        // Plain names: what a person would call each place.
        ("config", "Home Assistant", "/homeassistant", true),
        ("media", "Media", "/media", true),
        ("share", "Shared", "/share", true),
        ("backups", "Backups", "/backup", true),
        ("apps", "Apps' files", "/addon_configs", true),
        ("ssl", "Certificates", "/ssl", false),
    ];
    list.iter()
        .filter(|(_, _, p, _)| std::path::Path::new(p).is_dir())
        .map(|(id, label, p, w)| Root { id: id.to_string(), label: label.to_string(), path: PathBuf::from(p), writable: *w })
        .collect()
}

/// Docker without RFM_ROOTS: find Home Assistant's folders by what is mounted, so the same places show as in
/// the App (Home Assistant, Media, Shared, Backups, Apps' files). Home Assistant's own folder is the one that
/// holds configuration.yaml, wherever it is mounted. Anything else mounted under /files, /mnt or /host
/// shows as its own place. With nothing found, /files (or the whole container) is shown.
pub fn detect_roots() -> Vec<Root> {
    use std::path::Path;
    // Tests point this at a pretend container; normally it is "/".
    let top = env("RFM_DETECT_ROOT").unwrap_or_default();
    let at = |p: &str| PathBuf::from(format!("{}{}", top.trim_end_matches('/'), p));
    let is_ha = |p: &Path| p.join("configuration.yaml").is_file() || p.join(".storage").is_dir();
    let mut out: Vec<Root> = Vec::new();
    let add = |id: &str, label: &str, p: PathBuf, w: bool, out: &mut Vec<Root>| {
        if p.is_dir() && !out.iter().any(|r| r.id == id || r.path == p) {
            out.push(Root { id: id.into(), label: label.into(), path: p, writable: w });
        }
    };
    // Home Assistant's folder: the usual mount points first, then one level inside the general ones.
    let mut ha = ["/homeassistant", "/config", "/ha", "/hass"].iter().map(|p| at(p)).find(|p| is_ha(p));
    if ha.is_none() {
        for base in ["/files", "/mnt", "/host", "/srv", "/data/ha"] {
            if let Ok(rd) = std::fs::read_dir(at(base)) {
                if let Some(p) = rd.flatten().map(|e| e.path()).find(|p| is_ha(p)) { ha = Some(p); break; }
            }
        }
    }
    if let Some(p) = ha {
        add("config", "Home Assistant", p, true, &mut out);
    }
    for (id, label, paths, w) in [
        ("media", "Media", &["/media"][..], true),
        ("share", "Shared", &["/share"][..], true),
        ("backups", "Backups", &["/backup", "/backups"][..], true),
        ("apps", "Apps' files", &["/addon_configs", "/addons"][..], true),
        ("ssl", "Certificates", &["/ssl"][..], false),
    ] {
        if let Some(p) = paths.iter().map(|p| at(p)).find(|p| p.is_dir()) {
            add(id, label, p, w, &mut out);
        }
    }
    // A folder mounted straight at /files (with files in it, not only folders) is one place, "Files".
    let files_is_one = std::fs::read_dir(at("/files")).map(|rd| rd.flatten().any(|e| e.path().is_file())).unwrap_or(false);
    if files_is_one {
        add("files", "Files", at("/files"), true, &mut out);
    }
    // Other folders someone mounted on purpose.
    for base in ["/files", "/mnt"] {
        if base == "/files" && files_is_one { continue; }
        if let Ok(rd) = std::fs::read_dir(at(base)) {
            let mut kids: Vec<_> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
            kids.sort();
            for p in kids {
                if out.iter().any(|r| r.path == p) { continue; }
                let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                let id = slug(&name);
                if id.is_empty() || out.iter().any(|r| r.id == id) { continue; }
                out.push(Root { id, label: nice(&name), path: p, writable: true });
            }
        }
    }
    if at("/host").is_dir() {
        add("server", "Docker server", at("/host"), true, &mut out);
    }
    if out.is_empty() {
        add("files", "Files", at("/files"), true, &mut out);
    }
    out
}

fn slug(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() || c == '_' { out.push(c) } else if !out.ends_with('-') && !out.is_empty() { out.push('-') }
    }
    out.trim_end_matches('-').chars().take(32).collect()
}

fn nice(s: &str) -> String {
    let mut label = s.replace(['-', '_'], " ");
    if let Some(f) = label.get_mut(0..1) { f.make_ascii_uppercase(); }
    label
}

/// "media=/media,config=/config:ro" → roots. A name with capitals or spaces is shown as written:
/// "Docker server=/host" shows "Docker server". Otherwise the usual names get the App's plain labels.
fn env_roots(spec: &str) -> Vec<Root> {
    let mut out = Vec::new();
    for part in spec.split(',') {
        let Some((name, rest)) = part.split_once('=') else { continue };
        let name = name.trim();
        // Home Assistant's own folder keeps the App's name for it, so it gets the same look and note.
        let id = match slug(name).as_str() { "homeassistant" | "home-assistant" | "ha" | "hass" => "config".to_string(), other => other.to_string() };
        if id.is_empty() || out.iter().any(|r: &Root| r.id == id) {
            continue;
        }
        let as_written = name.chars().any(|c| c.is_uppercase() || c == ' ' || c == '\'' || !c.is_ascii());
        let (path, writable) = match rest.strip_suffix(":ro") {
            Some(p) => (p, false),
            None => (rest, true),
        };
        if as_written {
            out.push(Root { id, label: name.to_string(), path: PathBuf::from(path.trim()), writable });
            continue;
        }
        let mut label = nice(&id);
        // The usual folders get the same plain names as in the App ("share" is a folder, not the verb).
        label = match label.as_str() {
            "Share" => "Shared".into(),
            "Config" | "Homeassistant" | "Home assistant" => "Home Assistant".into(),
            "Ssl" => "Certificates".into(),
            "Apps" => "Apps' files".into(),
            _ => label,
        };
        out.push(Root { id, label, path: PathBuf::from(path.trim()), writable });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roots_from_text() {
        let r = env_roots("config=/config,Docker server=/host:ro,media=/media,share=/share");
        assert_eq!((r[0].id.as_str(), r[0].label.as_str()), ("config", "Home Assistant"));
        assert_eq!(env_roots("Home Assistant=/ha")[0].id, "config");
        assert_eq!((r[1].id.as_str(), r[1].label.as_str(), r[1].writable), ("docker-server", "Docker server", false));
        assert_eq!(r[3].label, "Shared");
        assert!(env_roots("bad name!=/x")[0].id == "bad-name");
    }
}
