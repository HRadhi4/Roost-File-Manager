//! The app's shared state, the folder jail and the rules for who may do what.
use crate::config::{Config, Root};
use crate::error::{ApiError, ApiResult};
use crate::ha::Ha;
use crate::jobs::Jobs;
use crate::settings::{pattern_matches, AllPrefs, Level, Settings};
use crate::store::Store;
use serde::Serialize;
use std::collections::HashMap;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone, Debug, Serialize)]
pub struct User {
    pub id: String,
    pub name: String,
    pub admin: bool,
    /// Standalone sign-in only: the person's own Home Assistant token.
    #[serde(skip)]
    pub token: Option<String>,
    #[serde(skip)]
    pub username: Option<String>,
}

pub struct Session {
    pub user: User,
    pub refresh: String,
    /// The address this session signed in at (Home Assistant ties the sign-in to it).
    pub public: String,
    pub access_until: Instant,
    pub expires: Instant,
}

pub struct App {
    pub cfg: Config,
    pub settings: Store<Settings>,
    pub prefs: Store<AllPrefs>,
    pub places: Store<Vec<crate::net::Place>>,
    pub shares: Store<Vec<crate::share::Share>>,
    pub ha: Ha,
    pub jobs: Jobs,
    /// (user id, path) → open until.
    pub unlocked: Mutex<HashMap<(String, String), Instant>>,
    /// user id → recent failed password checks.
    pub pw_fails: Mutex<HashMap<String, Vec<Instant>>>,
    pub pending_codes: Mutex<HashMap<String, (String, String, Instant)>>,
    pub sessions: Mutex<HashMap<String, Session>>,
    /// Sign-ins in progress: when each began and the address it began at.
    pub oauth_states: Mutex<HashMap<String, (Instant, String)>>,
    pub uploads: crate::upload::Uploads,
    log_lock: Mutex<()>,
    /// The private key the Home Assistant integration uses.
    pub service_token: Mutex<String>,
    pub events: crate::svc::Events,
    pub casts: crate::cast::Casts,
    pub sizes: crate::svc::Sizes,
    pub rules: Store<Vec<crate::rules::Rule>>,
    pub tags: Store<crate::tags::AllTags>,
    pub photos: Store<crate::photos::Index>,
    pub albums: Store<crate::albums::AllAlbums>,
    /// Files opened straight from a server: which one they came from, so changes can be saved back.
    pub origins: Mutex<HashMap<String, crate::peek::Origin>>,
}

/// A path someone asked for, checked and placed inside one of the folders.
#[derive(Clone, Debug)]
pub struct Resolved {
    pub root: Root,
    /// Path inside the folder, with forward slashes, no leading slash ("" for the folder itself).
    pub rel: String,
    /// The real path on disk.
    pub full: PathBuf,
}

impl Resolved {
    /// "media/photos/a.jpg" style: the folder id and the path inside it.
    pub fn vpath(&self) -> String {
        if self.rel.is_empty() { self.root.id.clone() } else { format!("{}/{}", self.root.id, self.rel) }
    }
    pub fn name(&self) -> String {
        self.rel.rsplit('/').next().filter(|s| !s.is_empty()).unwrap_or(&self.root.label).to_string()
    }
    pub fn parent_vpath(&self) -> Option<String> {
        if self.rel.is_empty() {
            return None;
        }
        Some(match self.rel.rsplit_once('/') {
            Some((p, _)) => format!("{}/{}", self.root.id, p),
            None => self.root.id.clone(),
        })
    }
}

/// One name inside a folder: no slashes, no "..", nothing hidden in it.
/// Characters that turn text around invisibly (with U+202E, "photo" + U+202E + "gpj.exe"
/// shows as "photoexe.jpg").
fn hides_direction(c: char) -> bool {
    matches!(c, '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

/// A name for something new: as check_name, and no invisible direction-changing characters,
/// which can make a program look like a picture. Existing files keep working whatever their name.
pub fn check_new_name(name: &str) -> ApiResult<()> {
    check_name(name)?;
    if name.chars().any(hides_direction) {
        return Err(ApiError::bad("That name can't be used. Avoid slashes and leave it shorter than 255 letters."));
    }
    Ok(())
}

pub fn check_name(name: &str) -> ApiResult<()> {
    let bad = name.is_empty()
        || name == "."
        || name == ".."
        || name.len() > 255
        || name.contains('/')
        || name.contains('\\')
        || name.chars().any(|c| c.is_control());
    if bad {
        return Err(ApiError::bad("That name can't be used. Avoid slashes and leave it shorter than 255 letters."));
    }
    Ok(())
}

impl App {
    /// The app path ("media/camera/a.jpg") of a real path inside one of the folders.
    pub fn vpath_of(&self, p: &Path) -> Option<String> {
        for r in &self.cfg.roots {
            let base = std::fs::canonicalize(&r.path).unwrap_or_else(|_| r.path.clone());
            if let Ok(rel) = p.strip_prefix(&base).or_else(|_| p.strip_prefix(&r.path)) {
                let rel = rel.to_string_lossy().to_string();
                return Some(if rel.is_empty() { r.id.clone() } else { format!("{}/{}", r.id, rel) });
            }
        }
        None
    }

    pub fn new(cfg: Config) -> App {
        let d = cfg.data.clone();
        let ha = Ha::new(&cfg);
        App {
            settings: Store::open(d.join("settings.json")),
            prefs: Store::open(d.join("prefs.json")),
            places: Store::open(d.join("places.json")),
            shares: Store::open(d.join("shares.json")),
            ha,
            jobs: Jobs::default(),
            unlocked: Mutex::new(HashMap::new()),
            pw_fails: Mutex::new(HashMap::new()),
            pending_codes: Mutex::new(HashMap::new()),
            sessions: Mutex::new(HashMap::new()),
            oauth_states: Mutex::new(HashMap::new()),
            uploads: crate::upload::Uploads::new(d.join("uploads")),
            log_lock: Mutex::new(()),
            service_token: Mutex::new(crate::svc::load_token(&d)),
            events: Default::default(),
            sizes: Default::default(),
            rules: Store::open(d.join("rules.json")),
            tags: Store::open(d.join("tags.json")),
            photos: Store::open(d.join("photos.json")),
            albums: Store::open(d.join("albums.json")),
            origins: Mutex::new(HashMap::new()),
            casts: Default::default(),
            cfg,
        }
    }

    pub fn data(&self, sub: &str) -> PathBuf {
        self.cfg.data.join(sub)
    }

    pub fn root_enabled(&self, id: &str) -> bool {
        self.settings.read(|s| s.roots_enabled.get(id).copied().unwrap_or(true))
    }

    /// What a person may do in a folder.
    pub fn level(&self, user: &User, root_id: &str) -> Level {
        if root_id == crate::peek::ROOT {
            return Level::View; // whose file it is, is checked in `check`
        }
        let Some(root) = self.cfg.root(root_id) else { return Level::None };
        if !self.root_enabled(root_id) {
            return Level::None;
        }
        let lvl = if user.admin {
            Level::Edit
        } else {
            self.settings.read(|s| s.access.get(&user.id).and_then(|a| a.roots.get(root_id).copied()).unwrap_or(Level::None))
        };
        if !root.writable { lvl.min(Level::View) } else { lvl }
    }

    /// Turn "media/photos/a.jpg" into a checked real path. Nothing outside the folder is ever reached,
    /// not with "..", not through a link.
    pub fn resolve(&self, vpath: &str) -> ApiResult<Resolved> {
        let trimmed = vpath.trim_matches('/');
        let mut parts = trimmed.split('/').filter(|p| !p.is_empty());
        let root_id = parts.next().ok_or_else(|| ApiError::bad("Choose a place first."))?;
        let root = if root_id == crate::peek::ROOT {
            crate::peek::root(self)
        } else {
            self.cfg.root(root_id).ok_or_else(|| ApiError::not_found("That place does not exist."))?.clone()
        };
        if !self.root_enabled(&root.id) {
            return Err(ApiError::forbidden("That place is switched off in Settings."));
        }
        let mut rel = Vec::new();
        for p in parts {
            check_name(p)?;
            rel.push(p.to_string());
        }
        let mut full = root.path.clone();
        for p in &rel {
            full.push(p);
        }
        // Belt and braces: the joined path may only hold normal parts after the folder.
        if full.strip_prefix(&root.path).map(|r| r.components().any(|c| !matches!(c, Component::Normal(_)))).unwrap_or(true) {
            return Err(ApiError::forbidden("That path is not allowed."));
        }
        check_inside(&root.path, &full)?;
        Ok(Resolved { root, rel: rel.join("/"), full })
    }

    /// Resolve and check the person may do `need` there.
    pub fn check(&self, user: &User, vpath: &str, need: Level) -> ApiResult<Resolved> {
        let r = self.resolve(vpath)?;
        // A file opened from an archive, backup or server belongs only to the person who opened it.
        if r.root.id == crate::peek::ROOT && !crate::peek::is_owner(user, &r.rel) {
            return Err(ApiError::not_found("That file isn't there any more."));
        }
        let have = self.level(user, &r.root.id);
        if have < need || have == Level::None {
            return Err(match need {
                Level::View => ApiError::forbidden("You don't have access to this place. Ask the admin in Settings."),
                _ if have >= Level::View => ApiError::forbidden("You can look here but not change things."),
                _ => ApiError::forbidden("You don't have access to this place."),
            });
        }
        Ok(r)
    }

    pub fn is_protected(&self, r: &Resolved) -> bool {
        if r.root.id == "ssl" {
            return true;
        }
        if self.path_is_protected(&r.vpath()) {
            return true;
        }
        // A shortcut with another name is as protected as the file it leads to.
        let (Ok(real), Ok(root)) = (std::fs::canonicalize(&r.full), std::fs::canonicalize(&r.root.path)) else { return false };
        match real.strip_prefix(&root) {
            Ok(rel) if rel != Path::new(&r.rel) => self.path_is_protected(&format!("{}/{}", r.root.id, rel.to_string_lossy())),
            _ => false,
        }
    }

    /// Is anything at or under this path protected? (for copying or zipping folders)
    pub fn path_is_protected(&self, vpath: &str) -> bool {
        if vpath == "ssl" || vpath.starts_with("ssl/") {
            return true;
        }
        self.settings.read(|s| s.protected.iter().any(|p| pattern_matches(p, vpath)))
    }

    /// Would everything protected in `from` still be protected at `to_vpath`? Protection follows
    /// names ("**/.storage/auth*"), so renaming ".storage", or a copy landing as ".storage (2)",
    /// would otherwise leave Home Assistant's sign-in files open like ordinary files.
    pub fn keeps_protection(&self, from: &Resolved, to_vpath: &str) -> bool {
        let base = from.vpath();
        let to = to_vpath.trim_end_matches('/');
        for (i, e) in walkdir::WalkDir::new(&from.full).follow_links(false).into_iter().flatten().enumerate() {
            // Very large folders: protected files there are found the slow way only up to a point.
            if i > 300_000 {
                break;
            }
            let rel = e.path().strip_prefix(&from.full).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
            let (old, new) = if rel.is_empty() { (base.clone(), to.to_string()) } else { (format!("{base}/{rel}"), format!("{to}/{rel}")) };
            if self.path_is_protected(&old) && !self.path_is_protected(&new) {
                return false;
            }
        }
        true
    }

    pub fn is_unlocked(&self, user: &User, vpath: &str) -> bool {
        let mut m = self.unlocked.lock().unwrap();
        m.retain(|_, until| *until > Instant::now());
        m.contains_key(&(user.id.clone(), vpath.to_string()))
    }

    pub fn unlock(&self, user: &User, vpath: &str) {
        self.unlocked.lock().unwrap().insert((user.id.clone(), vpath.to_string()), Instant::now() + Duration::from_secs(600));
    }

    /// Protected files open only for admins who confirmed their password in the last ten minutes.
    pub fn require_open(&self, user: &User, r: &Resolved) -> ApiResult<()> {
        if !self.is_protected(r) {
            return Ok(());
        }
        if user.id == "automation" {
            return Err(ApiError::forbidden("This file is protected, so automations can't touch it."));
        }
        if !user.admin {
            return Err(ApiError::forbidden("This file is protected. Only an admin can open it."));
        }
        if !self.is_unlocked(user, &r.vpath()) {
            return Err(ApiError::locked("This file is protected. Confirm it's you to open it.").with(serde_json::json!({"protected": true, "path": r.vpath()})));
        }
        Ok(())
    }

    /// Write one line to the activity log (kept in the app's private folder, rolled over at 5 MB).
    pub fn log(&self, user: &User, action: &str, path: &str, detail: &str) {
        let _g = self.log_lock.lock().unwrap();
        let p = self.data("activity.log");
        if std::fs::metadata(&p).map(|m| m.len() > 5_000_000).unwrap_or(false) {
            let _ = std::fs::rename(&p, self.data("activity.1.log"));
        }
        let line = serde_json::json!({
            "at": crate::util::now(),
            "user": user.name, "user_id": user.id, "action": action, "path": path, "detail": detail,
        });
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
            let _ = writeln!(f, "{line}");
        }
        tracing::info!(user = %user.name, action, path, "activity");
    }
}

/// The real path (after following links) must stay inside the folder. For a name that does
/// not exist yet, its closest existing parent is checked instead.
pub fn check_inside(root: &Path, full: &Path) -> ApiResult<()> {
    let root_c = std::fs::canonicalize(root).map_err(|_| ApiError::not_found("That place is not available right now."))?;
    let mut probe = full.to_path_buf();
    loop {
        match std::fs::canonicalize(&probe) {
            Ok(c) => {
                if c.starts_with(&root_c) {
                    return Ok(());
                }
                return Err(ApiError::forbidden("That path leads outside the place it belongs to."));
            }
            Err(_) => {
                // A link that points nowhere still must not be followed outside.
                if std::fs::symlink_metadata(&probe).map(|m| m.file_type().is_symlink()).unwrap_or(false) {
                    return Err(ApiError::forbidden("That link points somewhere that is not allowed."));
                }
                if !probe.pop() {
                    return Err(ApiError::forbidden("That path is not allowed."));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        for bad in ["", ".", "..", "a/b", "a\\b", "x\u{0}y", "line\nbreak"] {
            assert!(check_name(bad).is_err(), "{bad:?} should be refused");
        }
        assert!(check_name("Kitchen plan.dwg").is_ok());
        assert!(check_name("صور المطبخ").is_ok());
        assert!(check_new_name("صور المطبخ.jpg").is_ok());
        assert!(check_new_name("invoice\u{202E}gpj.exe").is_err());
    }

    #[test]
    fn links_cannot_escape() {
        let base = std::env::temp_dir().join(format!("rfm-test-{}", std::process::id()));
        let root = base.join("root");
        std::fs::create_dir_all(root.join("inside")).unwrap();
        std::os::unix::fs::symlink("/etc", root.join("out")).unwrap();
        std::os::unix::fs::symlink(root.join("inside"), root.join("ok")).unwrap();
        std::os::unix::fs::symlink("/nowhere/at/all", root.join("dangling")).unwrap();
        assert!(check_inside(&root, &root.join("inside/new.txt")).is_ok());
        assert!(check_inside(&root, &root.join("ok/new.txt")).is_ok());
        assert!(check_inside(&root, &root.join("out/passwd")).is_err());
        assert!(check_inside(&root, &root.join("out")).is_err());
        assert!(check_inside(&root, &root.join("dangling")).is_err());
        let _ = std::fs::remove_dir_all(base);
    }
}
