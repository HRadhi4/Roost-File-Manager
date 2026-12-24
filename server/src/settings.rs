//! Settings the admin chooses, and each person's own preferences.
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    #[default]
    None,
    View,
    Upload,
    Edit,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Access {
    /// Folder id → what this person may do there.
    pub roots: HashMap<String, Level>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    /// Folder id → reachable. A folder not listed is reachable.
    pub roots_enabled: HashMap<String, bool>,
    /// Home Assistant user id → access. Admins always have full access.
    pub access: HashMap<String, Access>,
    pub bin_enabled: bool,
    pub bin_days: u32,
    pub ask_replace: bool,
    pub copy_before_save: bool,
    /// Files that need a fresh password check to open, as simple patterns.
    pub protected: Vec<String>,
    pub share_links: bool,
    /// The address people outside use to reach share links (e.g. https://files.example.com).
    pub share_address: String,
    /// How share links open: "ha" through Home Assistant, "own" at share_address. Empty: own if there is one, else Home Assistant.
    pub share_through: String,
    pub notify_downloads: bool,
    /// Folders watched for new files (each new file becomes an event for automations).
    pub watch: Vec<String>,
    /// Letting other devices in by FTP (off until an admin switches it on).
    pub ftp: crate::ftp::FtpSettings,
}

pub const DEFAULT_PROTECTED: &[&str] = &[
    "**/secrets.yaml",
    "**/*.key",
    "**/*.pem",
    "**/*.p12",
    "**/*.pfx",
    "**/id_rsa*",
    "**/id_ed25519*",
    "**/.storage/auth*",
    "**/.storage/*token*",
    "**/.storage/onboarding",
    "**/.cloud/**",
    "**/.ssh/**",
];

impl Default for Settings {
    fn default() -> Self {
        Settings {
            roots_enabled: HashMap::new(),
            access: HashMap::new(),
            bin_enabled: true,
            bin_days: 30,
            ask_replace: true,
            copy_before_save: true,
            protected: DEFAULT_PROTECTED.iter().map(|s| s.to_string()).collect(),
            share_links: false,
            share_address: String::new(),
            share_through: String::new(),
            notify_downloads: true,
            watch: Vec::new(),
            ftp: Default::default(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Favourite {
    pub path: String,
    pub label: String,
    /// A folder (true) or a file (false); older favourites don't say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dir: Option<bool>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Recent {
    pub path: String,
    pub what: String,
    pub at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Prefs {
    /// "system", "light" or "dark".
    pub theme: String,
    pub lang: String,
    /// "list" or "grid".
    pub view: String,
    /// "grid" or "list" on tablets and computers.
    pub tablet_view: String,
    pub show_hidden: bool,
    pub two_panes: bool,
    pub sort: String,
    /// How big grid tiles are: "small", "medium" or "large".
    #[serde(default = "medium")]
    pub grid_size: String,
    /// Tips the person has already read ("Got it"), so each shows only once.
    #[serde(default)]
    pub tips_seen: Vec<String>,
    pub favourites: Vec<Favourite>,
    pub recent: Vec<Recent>,
}

fn medium() -> String {
    "medium".into()
}

impl Default for Prefs {
    fn default() -> Self {
        Prefs {
            theme: "system".into(),
            lang: String::new(),
            view: "list".into(),
            tablet_view: "grid".into(),
            show_hidden: false,
            two_panes: false,
            tips_seen: Vec::new(),
            sort: "name".into(),
            grid_size: "medium".into(),
            favourites: Vec::new(),
            recent: Vec::new(),
        }
    }
}

pub type AllPrefs = HashMap<String, Prefs>;

/// Turn "**/secrets.yaml" style patterns into a test on a path like "config/secrets.yaml".
pub fn pattern_matches(pattern: &str, path: &str) -> bool {
    fn go(p: &[u8], s: &[u8]) -> bool {
        match (p.first(), s.first()) {
            (None, None) => true,
            (None, Some(_)) => false,
            (Some(b'*'), _) if p.get(1) == Some(&b'*') => {
                // "**/" matches zero or more folders.
                let rest = if p.get(2) == Some(&b'/') { &p[3..] } else { &p[2..] };
                if go(rest, s) {
                    return true;
                }
                (0..s.len()).any(|i| (s[i] == b'/' && go(rest, &s[i + 1..])) || (p.get(2) != Some(&b'/') && go(rest, &s[i + 1..])))
            }
            (Some(b'*'), _) => {
                if go(&p[1..], s) {
                    return true;
                }
                match s.first() {
                    Some(c) if *c != b'/' => go(p, &s[1..]),
                    _ => false,
                }
            }
            (Some(b'?'), Some(c)) if *c != b'/' => go(&p[1..], &s[1..]),
            (Some(a), Some(b)) if a.eq_ignore_ascii_case(b) => go(&p[1..], &s[1..]),
            _ => false,
        }
    }
    go(pattern.as_bytes(), path.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::pattern_matches as m;
    #[test]
    fn patterns() {
        assert!(m("**/secrets.yaml", "config/secrets.yaml"));
        assert!(m("**/secrets.yaml", "config/esphome/secrets.yaml"));
        assert!(m("**/*.key", "ssl/privkey.key"));
        assert!(!m("**/*.key", "config/keys.yaml"));
        assert!(m("**/.storage/auth*", "config/.storage/auth_provider.homeassistant"));
        assert!(m("**/.cloud/**", "config/.cloud/x/y"));
        assert!(!m("**/secrets.yaml", "config/notsecrets.yaml.bak"));
    }
}
