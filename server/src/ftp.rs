//! Let other devices in: an FTP server (with FTPS) for your phone or computer.
//!
//! Off until an admin switches it on. It follows the same rules as the screens: only the folders the
//! admin chose, look only or look and change for each; protected files are invisible and can't be
//! touched; deleting puts things in the recycle bin, and so does replacing a file; every change is
//! written to the activity log. Five wrong passwords block that device for 15 minutes.
use crate::app::{check_new_name, App, Resolved, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use async_trait::async_trait;
use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fmt::{self, Debug, Display};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, SystemTime};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use unftp_core::auth::{AuthenticationError, Authenticator, ChannelEncryptionState, Credentials, Principal, UserDetail, UserDetailError, UserDetailProvider};
use unftp_core::storage::{Error as SError, ErrorKind, Fileinfo, Metadata, StorageBackend, FEATURE_RESTART};

/// The port inside the App, and the few ports used to send files (each needs its own mapping).
pub const PORT: u16 = 2121;
pub const PASSIVE: std::ops::RangeInclusive<u16> = 30100..=30104;

/// What the admin chose, kept in the settings file.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct FtpSettings {
    pub enabled: bool,
    pub username: String,
    /// Argon2 hash; the password itself is never kept.
    pub password_hash: String,
    /// Place id → Look only (View) or Look and change (Edit). A place not listed is not shared.
    pub places: HashMap<String, Level>,
    /// Refuse connections that are not encrypted (FTPS).
    pub encrypted_only: bool,
    /// The address devices type, when it can't be found by itself (for example 192.168.1.20).
    pub address: String,
}

// ---------- who is signed in ----------

#[derive(Debug, Clone)]
pub struct FtpUser {
    name: String,
}
impl Display for FtpUser {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name)
    }
}
impl UserDetail for FtpUser {}

/// The person as the rest of the App sees them (for the activity log and the recycle bin).
fn app_user(u: &FtpUser) -> User {
    User { id: "ftp".into(), name: format!("FTP ({})", u.name), admin: false, token: None, username: None }
}

struct Auth {
    app: Arc<App>,
}
impl Debug for Auth {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RoostFtpAuth")
    }
}

#[async_trait]
impl Authenticator for Auth {
    async fn authenticate(&self, username: &str, creds: &Credentials) -> Result<Principal, AuthenticationError> {
        let s = self.app.settings.read(|s| s.ftp.clone());
        if !s.enabled || s.password_hash.is_empty() {
            return Err(AuthenticationError::BadUser);
        }
        if s.encrypted_only && matches!(creds.command_channel_security, ChannelEncryptionState::Plaintext) {
            return Err(AuthenticationError::BadPassword);
        }
        let pass = creds.password.clone().unwrap_or_default();
        let name_ok = crate::svc::same(username, &s.username);
        // The hash is always checked, so a wrong name takes as long as a wrong password.
        let hash = s.password_hash.clone();
        let pass_ok = tokio::task::spawn_blocking(move || PasswordHash::new(&hash).map(|h| Argon2::default().verify_password(pass.as_bytes(), &h).is_ok()).unwrap_or(false))
            .await
            .unwrap_or(false);
        let who = User { id: "ftp".into(), name: format!("FTP ({username})"), admin: false, token: None, username: None };
        if name_ok && pass_ok {
            self.app.log(&who, "Signed in by FTP", "", &creds.source_ip.to_string());
            Ok(Principal { username: username.to_string() })
        } else {
            self.app.log(&who, "Wrong FTP password", "", &creds.source_ip.to_string());
            Err(AuthenticationError::BadPassword)
        }
    }
}

#[derive(Debug)]
struct Users;

#[async_trait]
impl UserDetailProvider for Users {
    type User = FtpUser;
    async fn provide_user_detail(&self, p: &Principal) -> Result<FtpUser, UserDetailError> {
        Ok(FtpUser { name: p.username.clone() })
    }
}

// ---------- files ----------

#[derive(Debug, Clone)]
pub struct Meta {
    len: u64,
    dir: bool,
    modified: SystemTime,
}
impl Metadata for Meta {
    fn len(&self) -> u64 {
        self.len
    }
    fn is_dir(&self) -> bool {
        self.dir
    }
    fn is_file(&self) -> bool {
        !self.dir
    }
    fn is_symlink(&self) -> bool {
        false
    }
    fn modified(&self) -> unftp_core::storage::Result<SystemTime> {
        Ok(self.modified)
    }
    fn gid(&self) -> u32 {
        0
    }
    fn uid(&self) -> u32 {
        0
    }
}
fn dir_meta() -> Meta {
    Meta { len: 0, dir: true, modified: SystemTime::now() }
}
fn meta_of(m: &std::fs::Metadata) -> Meta {
    Meta { len: if m.is_dir() { 0 } else { m.len() }, dir: m.is_dir(), modified: m.modified().unwrap_or(SystemTime::UNIX_EPOCH) }
}

/// The places shared over FTP, each a folder at the top: /media, /share and so on.
pub struct Fs {
    app: Arc<App>,
}
impl Debug for Fs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("RoostFtpFiles")
    }
}

fn not_found() -> SError {
    SError::from(ErrorKind::PermanentFileNotAvailable)
}
fn denied() -> SError {
    SError::from(ErrorKind::PermissionDenied)
}
fn local(e: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> SError {
    SError::new(ErrorKind::LocalError, e)
}
fn api(e: ApiError) -> SError {
    match e.status.as_u16() {
        404 => not_found(),
        403 | 423 | 400 => denied(),
        _ => local(e.msg),
    }
}

/// "/media/photos/a.jpg" → "media/photos/a.jpg" (and "/" → "").
fn vpath_of<P: AsRef<Path>>(p: P) -> String {
    let s = p.as_ref().to_string_lossy().replace('\\', "/");
    s.trim_matches('/').to_string()
}

impl Fs {
    /// How far FTP may go in a place: never further than the admin chose, and never into Certificates.
    fn level(&self, place: &str) -> Level {
        if place == "ssl" || !self.app.root_enabled(place) {
            return Level::None;
        }
        let Some(root) = self.app.cfg.root(place) else { return Level::None };
        let lvl = self.app.settings.read(|s| s.ftp.places.get(place).copied().unwrap_or(Level::None));
        // Home Assistant's own folder holds the house's keys: like other people, FTP may at most look.
        if !root.writable || place == "config" { lvl.min(Level::View) } else { lvl }
    }

    /// Check a path and what may be done there. Protected files and anything under them don't exist for FTP.
    fn reach(&self, v: &str, need: Level) -> unftp_core::storage::Result<Resolved> {
        let place = v.split('/').next().unwrap_or("");
        let have = self.level(place);
        if have == Level::None {
            return Err(not_found());
        }
        if have < need {
            return Err(denied());
        }
        if self.app.path_is_protected(v) {
            return Err(not_found());
        }
        let r = self.app.resolve(v).map_err(api)?;
        // Also when a shortcut with another name leads to a protected file.
        if self.app.is_protected(&r) {
            return Err(not_found());
        }
        Ok(r)
    }

    fn shared_places(&self) -> Vec<String> {
        self.app.cfg.roots.iter().filter(|r| self.level(&r.id) >= Level::View).map(|r| r.id.clone()).collect()
    }
}

#[async_trait]
impl StorageBackend<FtpUser> for Fs {
    type Metadata = Meta;

    fn supported_features(&self) -> u32 {
        FEATURE_RESTART
    }

    async fn metadata<P: AsRef<Path> + Send + Debug>(&self, _u: &FtpUser, path: P) -> unftp_core::storage::Result<Meta> {
        let v = vpath_of(path);
        if v.is_empty() {
            return Ok(dir_meta());
        }
        let r = self.reach(&v, Level::View)?;
        std::fs::metadata(&r.full).map(|m| meta_of(&m)).map_err(|_| not_found())
    }

    async fn list<P: AsRef<Path> + Send + Debug>(&self, _u: &FtpUser, path: P) -> unftp_core::storage::Result<Vec<Fileinfo<PathBuf, Meta>>> {
        let v = vpath_of(&path);
        if v.is_empty() {
            return Ok(self.shared_places().into_iter().map(|id| Fileinfo { path: PathBuf::from(id), metadata: dir_meta() }).collect());
        }
        let r = self.reach(&v, Level::View)?;
        let app = self.app.clone();
        tokio::task::spawn_blocking(move || {
            let mut out = Vec::new();
            for e in std::fs::read_dir(&r.full).map_err(|_| not_found())?.flatten() {
                let name = e.file_name().to_string_lossy().to_string();
                let child = format!("{}/{}", r.vpath(), name);
                if app.path_is_protected(&child) || app.resolve(&child).is_ok_and(|c| app.is_protected(&c)) {
                    continue;
                }
                // A link only shows when it stays inside its place.
                let full = e.path();
                if crate::app::check_inside(&r.root.path, &full).is_err() {
                    continue;
                }
                let Ok(m) = std::fs::metadata(&full) else { continue };
                out.push(Fileinfo { path: PathBuf::from(name), metadata: meta_of(&m) });
            }
            Ok(out)
        })
        .await
        .map_err(local)?
    }

    async fn get<P: AsRef<Path> + Send + Debug>(&self, _u: &FtpUser, path: P, start_pos: u64) -> unftp_core::storage::Result<Box<dyn tokio::io::AsyncRead + Send + Sync + Unpin>> {
        let r = self.reach(&vpath_of(path), Level::View)?;
        let mut f = tokio::fs::File::open(&r.full).await.map_err(|_| not_found())?;
        if f.metadata().await.map(|m| m.is_dir()).unwrap_or(true) {
            return Err(not_found());
        }
        if start_pos > 0 {
            f.seek(std::io::SeekFrom::Start(start_pos)).await.map_err(local)?;
        }
        Ok(Box::new(f))
    }

    async fn put<P: AsRef<Path> + Send + Debug, R: tokio::io::AsyncRead + Send + Sync + Unpin + 'static>(
        &self,
        u: &FtpUser,
        mut input: R,
        path: P,
        start_pos: u64,
    ) -> unftp_core::storage::Result<u64> {
        let v = vpath_of(path);
        let (parent, name) = v.rsplit_once('/').ok_or_else(denied)?;
        check_new_name(name).map_err(api)?;
        self.reach(parent, Level::Edit)?;
        let r = self.reach(&v, Level::Edit)?;
        let who = app_user(u);
        let exists = r.full.exists();
        if exists && r.full.is_dir() {
            return Err(denied());
        }
        // Replacing a file keeps the old one in the recycle bin first.
        if exists && start_pos == 0 {
            crate::bin::trash(&self.app, &who, &r).map_err(api)?;
        }
        let mut f = tokio::fs::OpenOptions::new().create(true).write(true).truncate(start_pos == 0).open(&r.full).await.map_err(local)?;
        if start_pos > 0 {
            f.seek(std::io::SeekFrom::Start(start_pos)).await.map_err(local)?;
        }
        let n = tokio::io::copy(&mut input, &mut f).await.map_err(local)?;
        f.flush().await.map_err(local)?;
        self.app.log(&who, "Uploaded by FTP", &v, if exists { "replaced" } else { "" });
        Ok(n)
    }

    async fn del<P: AsRef<Path> + Send + Debug>(&self, u: &FtpUser, path: P) -> unftp_core::storage::Result<()> {
        let v = vpath_of(path);
        if !v.contains('/') {
            return Err(denied());
        }
        let r = self.reach(&v, Level::Edit)?;
        if r.full.is_dir() {
            return Err(denied());
        }
        let who = app_user(u);
        crate::bin::trash(&self.app, &who, &r).map_err(api)?;
        self.app.log(&who, "Deleted by FTP (in the bin)", &v, "");
        Ok(())
    }

    async fn mkd<P: AsRef<Path> + Send + Debug>(&self, u: &FtpUser, path: P) -> unftp_core::storage::Result<()> {
        let v = vpath_of(path);
        let (parent, name) = v.rsplit_once('/').ok_or_else(denied)?;
        check_new_name(name).map_err(api)?;
        self.reach(parent, Level::Edit)?;
        let r = self.reach(&v, Level::Edit)?;
        std::fs::create_dir(&r.full).map_err(local)?;
        self.app.log(&app_user(u), "New folder by FTP", &v, "");
        Ok(())
    }

    async fn rename<P: AsRef<Path> + Send + Debug>(&self, u: &FtpUser, from: P, to: P) -> unftp_core::storage::Result<()> {
        let (vf, vt) = (vpath_of(from), vpath_of(to));
        if !vf.contains('/') || !vt.contains('/') {
            return Err(denied());
        }
        let name = vt.rsplit('/').next().unwrap_or("");
        check_new_name(name).map_err(api)?;
        let a = self.reach(&vf, Level::Edit)?;
        let b = self.reach(&vt, Level::Edit)?;
        if b.full.exists() {
            return Err(denied());
        }
        // Moving a folder must not carry protected files out with it.
        if a.full.is_dir() && holds_protected(&self.app, &a) {
            return Err(denied());
        }
        crate::bin::move_any(&a.full, &b.full).map_err(local)?;
        self.app.log(&app_user(u), "Renamed by FTP", &vf, &vt);
        Ok(())
    }

    async fn rmd<P: AsRef<Path> + Send + Debug>(&self, u: &FtpUser, path: P) -> unftp_core::storage::Result<()> {
        let v = vpath_of(path);
        if !v.contains('/') {
            return Err(denied());
        }
        let r = self.reach(&v, Level::Edit)?;
        if !r.full.is_dir() {
            return Err(not_found());
        }
        if std::fs::read_dir(&r.full).map(|mut d| d.next().is_some()).unwrap_or(true) {
            return Err(SError::from(ErrorKind::PermanentDirectoryNotEmpty));
        }
        let who = app_user(u);
        crate::bin::trash(&self.app, &who, &r).map_err(api)?;
        self.app.log(&who, "Deleted by FTP (in the bin)", &v, "");
        Ok(())
    }

    async fn cwd<P: AsRef<Path> + Send + Debug>(&self, u: &FtpUser, path: P) -> unftp_core::storage::Result<()> {
        if self.metadata(u, path).await?.dir { Ok(()) } else { Err(not_found()) }
    }
}

/// Is any file or folder under this folder protected?
fn holds_protected(app: &App, r: &Resolved) -> bool {
    walkdir::WalkDir::new(&r.full).follow_links(false).into_iter().flatten().any(|e| {
        let rel = e.path().strip_prefix(&r.root.path).map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
        app.path_is_protected(&format!("{}/{}", r.root.id, rel))
    })
}

// ---------- the encryption certificate ----------

/// A certificate of its own, made once and kept in the App's private folder.
fn certificate(app: &App) -> std::io::Result<(PathBuf, PathBuf)> {
    let (crt, key) = (app.data("ftp/cert.pem"), app.data("ftp/key.pem"));
    if !crt.exists() || !key.exists() {
        std::fs::create_dir_all(app.data("ftp"))?;
        let c = rcgen::generate_simple_self_signed(vec!["roost-file-manager".to_string()]).map_err(std::io::Error::other)?;
        crate::store::write_private(&crt, c.cert.pem().as_bytes())?;
        crate::store::write_private(&key, c.signing_key.serialize_pem().as_bytes())?;
    }
    Ok((crt, key))
}

/// The certificate's fingerprint (SHA-256), to compare with what the FTP app on your device shows.
fn fingerprint(app: &App) -> String {
    use sha2::{Digest, Sha256};
    let Ok(pem) = std::fs::read_to_string(app.data("ftp/cert.pem")) else { return String::new() };
    let b64: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
    use base64::Engine;
    let Ok(der) = base64::engine::general_purpose::STANDARD.decode(b64) else { return String::new() };
    Sha256::digest(&der).iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(":")
}

// ---------- starting and stopping ----------

static RUNNING: OnceLock<Mutex<Option<tokio::sync::oneshot::Sender<()>>>> = OnceLock::new();
static STATE: OnceLock<Mutex<(bool, String)>> = OnceLock::new();

fn running() -> &'static Mutex<Option<tokio::sync::oneshot::Sender<()>>> {
    RUNNING.get_or_init(|| Mutex::new(None))
}
fn state() -> &'static Mutex<(bool, String)> {
    STATE.get_or_init(|| Mutex::new((false, String::new())))
}

/// Start or stop the server to match the settings. Called at start-up and after every change.
pub async fn apply(app: Arc<App>) {
    // One change at a time, so two quick saves can't start two servers.
    static ONE: OnceLock<tokio::sync::Mutex<()>> = OnceLock::new();
    let _one = ONE.get_or_init(|| tokio::sync::Mutex::new(())).lock().await;
    let stop = running().lock().unwrap().take();
    if let Some(stop) = stop {
        let _ = stop.send(());
        tokio::time::sleep(Duration::from_millis(2500)).await;
    }
    let s = app.settings.read(|s| s.ftp.clone());
    if !s.enabled || s.password_hash.is_empty() || s.username.is_empty() {
        *state().lock().unwrap() = (false, String::new());
        return;
    }
    let host = advertised(&app).await;
    let (crt, key) = match certificate(&app) {
        Ok(v) => v,
        Err(e) => {
            *state().lock().unwrap() = (false, format!("The encryption certificate couldn't be made: {e}"));
            return;
        }
    };
    let (tx, rx) = tokio::sync::oneshot::channel::<()>();
    let fs_app = app.clone();
    let mut b = libunftp::ServerBuilder::with_user_detail_provider(Box::new(move || Fs { app: fs_app.clone() }), Arc::new(Users))
        .authenticator(Arc::new(Auth { app: app.clone() }))
        .greeting("Roost File Manager")
        .passive_ports(PASSIVE)
        .idle_session_timeout(600)
        .ftps(crt, key)
        // Many phone and computer apps start a fresh encrypted session for each file. That stays safe here:
        // a file connection is only accepted from the same device that signed in.
        .ftps_session_reuse(libunftp::options::FtpsSessionReuse::Optional)
        .failed_logins_policy(libunftp::options::FailedLoginsPolicy::new(5, Duration::from_secs(900), libunftp::options::FailedLoginsBlock::IP))
        .shutdown_indicator(async move {
            let _ = rx.await;
            libunftp::options::Shutdown::new().grace_period(Duration::from_secs(2))
        });
    if let Some(ip) = host {
        b = b.passive_host(libunftp::options::PassiveHost::Ip(ip));
    }
    if s.encrypted_only {
        b = b.ftps_required(libunftp::options::FtpsRequired::All, libunftp::options::FtpsRequired::All);
    }
    let server = match b.build() {
        Ok(s) => s,
        Err(e) => {
            *state().lock().unwrap() = (false, format!("FTP couldn't start: {e}"));
            return;
        }
    };
    *running().lock().unwrap() = Some(tx);
    *state().lock().unwrap() = (true, String::new());
    tokio::spawn(async move {
        if let Err(e) = server.listen(format!("0.0.0.0:{}", port())).await {
            tracing::warn!("FTP stopped: {e}");
            *state().lock().unwrap() = (false, format!("FTP couldn't start: {e}"));
        }
    });
}

pub fn port() -> u16 {
    std::env::var("RFM_FTP_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(PORT)
}

/// The address devices should use: the one the admin typed, or the Home Assistant machine's own.
async fn advertised(app: &App) -> Option<std::net::Ipv4Addr> {
    let typed = app.settings.read(|s| s.ftp.address.trim().to_string());
    if let Ok(ip) = typed.parse() {
        return Some(ip);
    }
    host_ip(app).await
}

/// The Home Assistant machine's address on your network, asked from the Supervisor.
async fn host_ip(app: &App) -> Option<std::net::Ipv4Addr> {
    let token = app.cfg.supervisor_token.clone()?;
    let v: Value = reqwest::Client::new().get("http://supervisor/network/info").bearer_auth(token).timeout(Duration::from_secs(5)).send().await.ok()?.json().await.ok()?;
    let ifaces = v["data"]["interfaces"].as_array()?;
    let pick = ifaces.iter().find(|i| i["primary"].as_bool() == Some(true)).or_else(|| ifaces.first())?;
    let addr = pick["ipv4"]["address"].as_array()?.first()?.as_str()?;
    addr.split('/').next()?.parse().ok()
}

// ---------- the Settings card ----------

fn admin_only(user: &User) -> ApiResult<()> {
    if user.admin && user.id != "automation" { Ok(()) } else { Err(ApiError::forbidden("Only an admin can change this.")) }
}

pub async fn info(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    admin_only(&user)?;
    let s = app.settings.read(|s| s.ftp.clone());
    let (on, problem) = state().lock().unwrap().clone();
    let found = if s.address.trim().is_empty() { host_ip(&app).await.map(|i| i.to_string()).unwrap_or_default() } else { s.address.clone() };
    Ok(Json(json!({
        "enabled": s.enabled, "running": on, "problem": problem,
        "username": s.username, "has_password": !s.password_hash.is_empty(),
        "places": s.places, "encrypted_only": s.encrypted_only, "address": s.address, "found_address": found,
        "port": port(), "passive": [PASSIVE.start(), PASSIVE.end()],
        "fingerprint": fingerprint(&app),
    })))
}

#[derive(Deserialize)]
pub struct SaveQ {
    enabled: bool,
    username: String,
    places: HashMap<String, Level>,
    encrypted_only: bool,
    #[serde(default)]
    address: String,
    /// Only when changing it; left out keeps the one there is.
    #[serde(default)]
    password: Option<String>,
}

pub async fn save(State(app): State<Arc<App>>, user: User, Json(q): Json<SaveQ>) -> ApiResult<Json<Value>> {
    admin_only(&user)?;
    let username = q.username.trim().to_string();
    if username.is_empty() || username.len() > 40 || !username.chars().all(|c| c.is_ascii_alphanumeric() || "._-".contains(c)) {
        return Err(ApiError::bad("Use a name with letters, numbers, dots, dashes or underscores (up to 40)."));
    }
    let address = q.address.trim().to_string();
    if !address.is_empty() && address.parse::<std::net::Ipv4Addr>().is_err() {
        return Err(ApiError::bad("Type the address as four numbers, like 192.168.1.20, or leave it empty."));
    }
    // Only real places, never Certificates, and only Look only or Look and change.
    let mut places = HashMap::new();
    for (id, lvl) in q.places {
        if id != "ssl" && app.cfg.root(&id).is_some() && matches!(lvl, Level::View | Level::Edit) {
            let lvl = if id == "config" { Level::View } else { lvl };
            places.insert(id, lvl);
        }
    }
    let hash = match q.password {
        Some(p) => {
            if p.chars().count() < 10 {
                return Err(ApiError::bad("Use at least 10 letters or numbers for the FTP password."));
            }
            let h = tokio::task::spawn_blocking(move || Argon2::default().hash_password(p.as_bytes(), &SaltString::generate(&mut rand::rngs::OsRng)).map(|h| h.to_string()))
                .await
                .map_err(|_| ApiError::internal("Password"))?
                .map_err(|_| ApiError::internal("Password"))?;
            Some(h)
        }
        None => None,
    };
    let had = app.settings.read(|s| !s.ftp.password_hash.is_empty());
    if q.enabled && hash.is_none() && !had {
        return Err(ApiError::bad("Choose a password first."));
    }
    app.settings
        .update(|s| {
            s.ftp.enabled = q.enabled;
            s.ftp.username = username;
            s.ftp.places = places;
            s.ftp.encrypted_only = q.encrypted_only;
            s.ftp.address = address;
            if let Some(h) = hash {
                s.ftp.password_hash = h;
            }
        })
        .map_err(|_| ApiError::internal("Settings could not be saved."))?;
    app.log(&user, "Changed FTP settings", "", if q.enabled { "on" } else { "off" });
    apply(app.clone()).await;
    tokio::time::sleep(Duration::from_millis(400)).await;
    info(State(app), user).await
}
