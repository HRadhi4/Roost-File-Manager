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
            Mode::Standalone => env_roots(&env("RFM_ROOTS").unwrap_or_else(|| "files=/files".into())),
        };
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

/// "media=/media,config=/config:ro" → roots. Labels come from the name.
fn env_roots(spec: &str) -> Vec<Root> {
    let mut out = Vec::new();
    for part in spec.split(',') {
        let Some((id, rest)) = part.split_once('=') else { continue };
        let id = id.trim().to_lowercase();
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
            continue;
        }
        let (path, writable) = match rest.strip_suffix(":ro") {
            Some(p) => (p, false),
            None => (rest, true),
        };
        let mut label = id.replace(['-', '_'], " ");
        if let Some(f) = label.get_mut(0..1) { f.make_ascii_uppercase(); }
        // The usual folders get the same plain names as in the App ("share" is a folder, not the verb).
        label = match label.as_str() {
            "Share" => "Shared".into(),
            "Config" => "Home Assistant".into(),
            "Ssl" => "Certificates".into(),
            "Apps" => "Apps' files".into(),
            _ => label,
        };
        out.push(Root { id, label, path: PathBuf::from(path.trim()), writable });
    }
    out
}
