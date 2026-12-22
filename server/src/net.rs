//! Network places: FTP, FTPS and SFTP servers, plus NAS shares added through Home Assistant's own
//! Network storage (those simply appear inside Media or Share and are listed here).
//! Saved passwords are encrypted with a key only this app holds. SFTP servers are remembered by their
//! key the first time, and a changed key is refused.
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::jobs::Job;
use crate::settings::Level;
use crate::util;
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use anyhow::{anyhow, bail, Result};
use axum::extract::{Path as AxPath, Query, State};
use axum::Json;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Place {
    pub id: String,
    pub name: String,
    /// "ftp", "ftps" or "sftp"
    pub kind: String,
    pub host: String,
    pub port: u16,
    pub folder: String,
    pub user: String,
    #[serde(default)]
    pub pass_enc: String,
    #[serde(default)]
    pub host_key: String,
}

#[derive(Serialize)]
pub struct RemoteEntry {
    pub name: String,
    pub dir: bool,
    pub size: u64,
    pub modified: i64,
    pub kind: &'static str,
}

fn key(app: &App) -> Result<[u8; 32]> {
    let p = app.data("secret.key");
    if let Ok(b) = std::fs::read(&p) {
        if b.len() == 32 {
            let mut k = [0u8; 32];
            k.copy_from_slice(&b);
            return Ok(k);
        }
    }
    let mut k = [0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut k);
    crate::store::write_private(&p, &k)?;
    Ok(k)
}

pub fn encrypt(app: &App, plain: &str) -> Result<String> {
    let cipher = Aes256Gcm::new_from_slice(&key(app)?).map_err(|_| anyhow!("key"))?;
    let mut nonce = [0u8; 12];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut nonce);
    let ct = cipher.encrypt(Nonce::from_slice(&nonce), plain.as_bytes()).map_err(|_| anyhow!("encrypt"))?;
    let mut all = nonce.to_vec();
    all.extend(ct);
    Ok(base64::engine::general_purpose::STANDARD.encode(all))
}

pub fn decrypt(app: &App, enc: &str) -> Result<String> {
    if enc.is_empty() {
        return Ok(String::new());
    }
    let all = base64::engine::general_purpose::STANDARD.decode(enc)?;
    if all.len() < 13 {
        bail!("bad secret");
    }
    let cipher = Aes256Gcm::new_from_slice(&key(app)?).map_err(|_| anyhow!("key"))?;
    let pt = cipher.decrypt(Nonce::from_slice(&all[..12]), &all[12..]).map_err(|_| anyhow!("decrypt"))?;
    Ok(String::from_utf8(pt)?)
}

/// A path on the server, kept inside the chosen folder.
fn remote_path(place: &Place, rel: &str) -> Result<String> {
    let mut parts: Vec<&str> = place.folder.split('/').filter(|p| !p.is_empty()).collect();
    for p in rel.split('/').filter(|p| !p.is_empty() && *p != ".") {
        if p == ".." {
            bail!(ApiError::bad("That path is not allowed."));
        }
        crate::app::check_name(p).map_err(|e| anyhow!(e))?;
        parts.push(p);
    }
    Ok(format!("/{}", parts.join("/")))
}

// ---------- one connection, FTP or SFTP, used from worker threads ----------

pub enum Conn {
    Ftp(suppaftp::FtpStream),
    Ftps(suppaftp::RustlsFtpStream),
    /// The SSH connection is kept with the SFTP session so it closes when the work is done
    /// (dropping it ends the connection; it is never read).
    #[allow(dead_code)]
    Sftp(Box<russh_sftp::client::SftpSession>, tokio::runtime::Handle, Box<russh::client::Handle<Trust>>),
    /// A Windows share or NAS drive, through the rfm-smb helper.
    Smb(Box<crate::smb::Smb>),
}

pub struct Trust {
    expected: String,
    seen: Arc<std::sync::Mutex<String>>,
}

impl russh::client::Handler for Trust {
    type Error = russh::Error;
    async fn check_server_key(&mut self, key: &russh::keys::PublicKeyOrCertificate) -> Result<bool, Self::Error> {
        let fp = key.public_key().fingerprint(russh::keys::HashAlg::Sha256).to_string();
        *self.seen.lock().unwrap() = fp.clone();
        Ok(self.expected.is_empty() || self.expected == fp)
    }
}

/// FTPS certificates: one from a public authority is accepted as usual. A home server's own
/// certificate (most NAS boxes make one themselves) is remembered the first time, like an SFTP
/// key, and the connection is refused if it ever changes.
#[derive(Debug)]
struct CertTrust {
    webpki: Arc<rustls::client::WebPkiServerVerifier>,
    expected: String,
    seen: Arc<std::sync::Mutex<String>>,
    provider: Arc<rustls::crypto::CryptoProvider>,
}

impl rustls::client::danger::ServerCertVerifier for CertTrust {
    fn verify_server_cert(
        &self,
        end: &rustls::pki_types::CertificateDer<'_>,
        inter: &[rustls::pki_types::CertificateDer<'_>],
        name: &rustls::pki_types::ServerName<'_>,
        ocsp: &[u8],
        now: rustls::pki_types::UnixTime,
    ) -> Result<rustls::client::danger::ServerCertVerified, rustls::Error> {
        let fp = format!("SHA256:{}", blake3::hash(end.as_ref()).to_hex());
        *self.seen.lock().unwrap() = fp.clone();
        if !self.expected.is_empty() {
            return if self.expected == fp { Ok(rustls::client::danger::ServerCertVerified::assertion()) } else {
                Err(rustls::Error::General("the server's certificate changed".into()))
            };
        }
        // First use: a publicly valid certificate, or a home server's own one (remembered now).
        match self.webpki.verify_server_cert(end, inter, name, ocsp, now) {
            Ok(v) => Ok(v),
            Err(_) => Ok(rustls::client::danger::ServerCertVerified::assertion()),
        }
    }
    fn verify_tls12_signature(&self, msg: &[u8], cert: &rustls::pki_types::CertificateDer<'_>, dss: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(msg, cert, dss, &self.provider.signature_verification_algorithms)
    }
    fn verify_tls13_signature(&self, msg: &[u8], cert: &rustls::pki_types::CertificateDer<'_>, dss: &rustls::DigitallySignedStruct) -> Result<rustls::client::danger::HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(msg, cert, dss, &self.provider.signature_verification_algorithms)
    }
    fn supported_verify_schemes(&self) -> Vec<rustls::SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

#[allow(deprecated)]
fn tls(expected: &str, seen: Arc<std::sync::Mutex<String>>) -> suppaftp::RustlsConnector {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let webpki = rustls::client::WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone()).build().expect("tls roots");
    let verifier = Arc::new(CertTrust { webpki, expected: expected.to_string(), seen, provider: provider.clone() });
    let cfg = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .expect("tls")
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    suppaftp::RustlsConnector::from(Arc::new(cfg))
}

impl Conn {
    /// Connect and sign in. Returns the SFTP key fingerprint seen (for remembering it).
    pub fn open(place: &Place, password: &str, rt: &tokio::runtime::Handle) -> Result<(Conn, String)> {
        let addr = format!("{}:{}", place.host, place.port);
        match place.kind.as_str() {
            "ftp" | "ftps" => {
                let sock = std::net::ToSocketAddrs::to_socket_addrs(&addr)?.next().ok_or_else(|| anyhow!("Can't find {}", place.host))?;
                if place.kind == "ftp" {
                    let mut s = suppaftp::FtpStream::connect_timeout(sock, Duration::from_secs(10)).map_err(|e| anyhow!("Can't reach the server: {e}"))?;
                    // Data always goes to the server's own address, never to one the server names.
                    s.set_passive_nat_workaround(true);
                    s.login(place.user.as_str(), password).map_err(|_| anyhow!(ApiError::forbidden("The server refused the user name or password.")))?;
                    s.transfer_type(suppaftp::types::FileType::Binary)?;
                    Ok((Conn::Ftp(s), String::new()))
                } else {
                    let s = suppaftp::RustlsFtpStream::connect_timeout(sock, Duration::from_secs(10)).map_err(|e| anyhow!("Can't reach the server: {e}"))?;
                    let seen = Arc::new(std::sync::Mutex::new(String::new()));
                    let mut s = s.into_secure(tls(&place.host_key, seen.clone()), &place.host).map_err(|e| {
                        if e.to_string().contains("certificate changed") {
                            anyhow!(ApiError::bad("The server's certificate changed, so the connection was refused to keep you safe. If you changed it yourself, remove and add the place again."))
                        } else {
                            anyhow!("The secure connection failed: {e}")
                        }
                    })?;
                    s.set_passive_nat_workaround(true);
                    s.login(place.user.as_str(), password).map_err(|_| anyhow!(ApiError::forbidden("The server refused the user name or password.")))?;
                    s.transfer_type(suppaftp::types::FileType::Binary)?;
                    let fp = seen.lock().unwrap().clone();
                    Ok((Conn::Ftps(s), fp))
                }
            }
            "sftp" => {
                let seen = Arc::new(std::sync::Mutex::new(String::new()));
                let handler = Trust { expected: place.host_key.clone(), seen: seen.clone() };
                let user = place.user.clone();
                let pw = password.to_string();
                let sess = rt.block_on(async move {
                    let cfg = Arc::new(russh::client::Config { inactivity_timeout: Some(Duration::from_secs(120)), ..Default::default() });
                    let mut h = tokio::time::timeout(Duration::from_secs(10), russh::client::connect(cfg, addr, handler))
                        .await
                        .map_err(|_| anyhow!("The server did not answer."))?
                        .map_err(|e| {
                            if e.to_string().contains("Unknown server key") {
                                anyhow!(ApiError::bad("The server's key changed, so the connection was refused to keep you safe. If you changed it yourself, remove and add the place again."))
                            } else {
                                anyhow!("Couldn't connect: {e}")
                            }
                        })?;
                    let auth = h.authenticate_password(user, pw).await?;
                    if !auth.success() {
                        bail!(ApiError::forbidden("The server refused the user name or password."));
                    }
                    let ch = h.channel_open_session().await?;
                    ch.request_subsystem(true, "sftp").await?;
                    let s = russh_sftp::client::SftpSession::new(ch.into_stream()).await?;
                    Ok::<_, anyhow::Error>((s, h))
                })?;
                let fp = seen.lock().unwrap().clone();
                Ok((Conn::Sftp(Box::new(sess.0), rt.clone(), Box::new(sess.1)), fp))
            }
            "smb" => Ok((Conn::Smb(Box::new(crate::smb::Smb::open(&place.host, place.port, &place.folder, &place.user, password)?)), String::new())),
            _ => bail!("Unknown kind of place."),
        }
    }

    pub fn list(&mut self, path: &str) -> Result<Vec<RemoteEntry>> {
        let mut out = Vec::new();
        match self {
            Conn::Ftp(_) | Conn::Ftps(_) => {
                let lines = match self {
                    Conn::Ftp(s) => s.list(Some(path))?,
                    Conn::Ftps(s) => s.list(Some(path))?,
                    _ => unreachable!(),
                };
                for l in lines {
                    if let Ok(f) = l.parse::<suppaftp::list::File>() {
                        let n = f.name().to_string();
                        if n == "." || n == ".." {
                            continue;
                        }
                        let modified = f.modified().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
                        out.push(RemoteEntry { kind: util::kind_of(&n, f.is_directory()), dir: f.is_directory(), size: f.size() as u64, modified, name: n });
                    }
                }
            }
            Conn::Smb(s) => {
                for e in s.list(path)? {
                    let n = e["name"].as_str().unwrap_or_default().to_string();
                    let dir = e["dir"] == true;
                    out.push(RemoteEntry { kind: util::kind_of(&n, dir), dir, size: e["size"].as_u64().unwrap_or(0), modified: e["modified"].as_i64().unwrap_or(0), name: n });
                }
            }
            Conn::Sftp(s, rt, _) => {
                let rd = rt.block_on(s.read_dir(path))?;
                for e in rd {
                    let n = e.file_name().to_string();
                    if n == "." || n == ".." {
                        continue;
                    }
                    let m = e.metadata();
                    out.push(RemoteEntry { kind: util::kind_of(&n, m.is_dir()), dir: m.is_dir(), size: m.size.unwrap_or(0), modified: m.mtime.unwrap_or(0) as i64, name: n });
                }
            }
        }
        out.sort_by(|a, b| b.dir.cmp(&a.dir).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        Ok(out)
    }

    fn get(&mut self, path: &str, dst: &Path, job: &Job) -> Result<()> {
        if let Conn::Smb(s) = self {
            return s.get(path, dst, job);
        }
        let mut w = std::fs::File::create(dst)?;
        let mut buf = vec![0u8; 256 * 1024];
        match self {
            Conn::Ftp(s) => {
                let mut r = s.retr_as_stream(path)?;
                loop {
                    job.checkpoint()?;
                    let n = r.read(&mut buf)?;
                    if n == 0 { break; }
                    w.write_all(&buf[..n])?;
                    job.add_done(n as u64);
                }
                r.finish()?;
            }
            Conn::Ftps(s) => {
                let mut r = s.retr_as_stream(path)?;
                loop {
                    job.checkpoint()?;
                    let n = r.read(&mut buf)?;
                    if n == 0 { break; }
                    w.write_all(&buf[..n])?;
                    job.add_done(n as u64);
                }
                r.finish()?;
            }
            Conn::Sftp(s, rt, _) => {
                use tokio::io::AsyncReadExt;
                let mut f = rt.block_on(s.open(path))?;
                loop {
                    job.checkpoint()?;
                    let n = rt.block_on(f.read(&mut buf))?;
                    if n == 0 { break; }
                    w.write_all(&buf[..n])?;
                    job.add_done(n as u64);
                }
            }
            Conn::Smb(_) => unreachable!("handled above"),
        }
        w.sync_all()?;
        Ok(())
    }

    fn put(&mut self, src: &Path, path: &str, job: &Job) -> Result<()> {
        if let Conn::Smb(s) = self {
            return s.put(src, path, job);
        }
        let mut r = std::fs::File::open(src)?;
        let mut buf = vec![0u8; 256 * 1024];
        match self {
            Conn::Ftp(s) => {
                let mut w = s.put_with_stream(path)?;
                loop {
                    job.checkpoint()?;
                    let n = r.read(&mut buf)?;
                    if n == 0 { break; }
                    w.write_all(&buf[..n])?;
                    job.add_done(n as u64);
                }
                w.finish()?;
            }
            Conn::Ftps(s) => {
                let mut w = s.put_with_stream(path)?;
                loop {
                    job.checkpoint()?;
                    let n = r.read(&mut buf)?;
                    if n == 0 { break; }
                    w.write_all(&buf[..n])?;
                    job.add_done(n as u64);
                }
                w.finish()?;
            }
            Conn::Sftp(s, rt, _) => {
                use tokio::io::AsyncWriteExt;
                let mut f = rt.block_on(s.create(path))?;
                loop {
                    job.checkpoint()?;
                    let n = r.read(&mut buf)?;
                    if n == 0 { break; }
                    rt.block_on(f.write_all(&buf[..n]))?;
                    job.add_done(n as u64);
                }
                rt.block_on(f.shutdown())?;
            }
            Conn::Smb(_) => unreachable!("handled above"),
        }
        Ok(())
    }

    fn mkdir(&mut self, path: &str) -> Result<()> {
        match self {
            Conn::Ftp(s) => s.mkdir(path)?,
            Conn::Ftps(s) => s.mkdir(path)?,
            Conn::Sftp(s, rt, _) => rt.block_on(s.create_dir(path))?,
            Conn::Smb(s) => s.mkdir(path)?,
        }
        Ok(())
    }

    fn remove(&mut self, path: &str, dir: bool) -> Result<()> {
        match (self, dir) {
            (Conn::Ftp(s), false) => s.rm(path)?,
            (Conn::Ftp(s), true) => s.rmdir(path)?,
            (Conn::Ftps(s), false) => s.rm(path)?,
            (Conn::Ftps(s), true) => s.rmdir(path)?,
            (Conn::Sftp(s, rt, _), false) => rt.block_on(s.remove_file(path))?,
            (Conn::Sftp(s, rt, _), true) => rt.block_on(s.remove_dir(path))?,
            (Conn::Smb(s), d) => s.remove(path, d)?,
        }
        Ok(())
    }

    fn rename(&mut self, from: &str, to: &str) -> Result<()> {
        match self {
            Conn::Ftp(s) => s.rename(from, to)?,
            Conn::Ftps(s) => s.rename(from, to)?,
            Conn::Sftp(s, rt, _) => rt.block_on(s.rename(from, to))?,
            Conn::Smb(s) => s.rename(from, to)?,
        }
        Ok(())
    }

    /// How many bytes a remote folder holds (stops looking 12 folders deep).
    fn tree_bytes(&mut self, path: &str, depth: u32) -> u64 {
        if depth > 12 {
            return 0;
        }
        let Ok(list) = self.list(path) else { return 0 };
        list.iter().map(|e| if e.dir { self.tree_bytes(&format!("{}/{}", path.trim_end_matches('/'), e.name), depth + 1) } else { e.size }).sum()
    }

    /// The folder an SFTP user starts in (their home folder).
    fn home(&mut self) -> Option<String> {
        match self {
            Conn::Sftp(s, rt, _) => rt.block_on(s.canonicalize(".")).ok().filter(|h| h.starts_with('/')),
            _ => None,
        }
    }

    /// Copy a remote file or folder to a local folder.
    fn get_tree(&mut self, rpath: &str, local: &Path, job: &Job) -> Result<()> {
        self.get_tree_at(rpath, local, job, 0)
    }

    /// A server folder that leads back into itself (a link to its own parent) would copy forever
    /// and fill the disk, so copying stops 40 folders deep.
    fn get_tree_at(&mut self, rpath: &str, local: &Path, job: &Job, depth: usize) -> Result<()> {
        if depth > 40 {
            return Err(anyhow!("The folders on that server go too deep (more than 40 inside each other). Copy a smaller part."));
        }
        job.checkpoint()?;
        let name = rpath.rsplit('/').next().unwrap_or("download");
        crate::app::check_new_name(name).map_err(|e| anyhow!(e))?;
        // Is it a folder? Listing a file's parent tells us.
        let parent = rpath.rsplit_once('/').map(|(p, _)| if p.is_empty() { "/" } else { p }).unwrap_or("/");
        let me = self.list(parent)?.into_iter().find(|e| e.name == name).ok_or_else(|| anyhow!("Not found on the server."))?;
        if me.dir {
            let d = util::free_name(local, name);
            std::fs::create_dir(&d)?;
            for e in self.list(rpath)? {
                self.get_tree_at(&format!("{rpath}/{}", e.name), &d, job, depth + 1)?;
            }
        } else {
            job.set_current(name);
            let dst = util::free_name(local, name);
            let tmp = dst.with_file_name(format!(".rfm-part-{}", util::random_id(6)));
            if let Err(e) = self.get(rpath, &tmp, job) {
                let _ = std::fs::remove_file(&tmp);
                return Err(e);
            }
            std::fs::rename(&tmp, &dst)?;
        }
        Ok(())
    }

    fn put_tree(&mut self, local: &Path, rdir: &str, job: &Job, keep: &dyn Fn(&Path) -> bool) -> Result<()> {
        let name = local.file_name().unwrap().to_string_lossy().to_string();
        let target = format!("{}/{}", rdir.trim_end_matches('/'), name);
        let m = std::fs::symlink_metadata(local)?;
        if m.is_dir() {
            let _ = self.mkdir(&target);
            for e in std::fs::read_dir(local)? {
                self.put_tree(&e?.path(), &target, job, keep)?;
            }
        } else if m.is_file() && keep(local) {
            job.set_current(&name);
            self.put(local, &target, job)?;
        }
        Ok(())
    }
}

// ---------- endpoints (admins only: these reach outside the house) ----------

fn admin(user: &User) -> ApiResult<()> {
    if user.admin { Ok(()) } else { Err(ApiError::forbidden("Only an admin can use network places.")) }
}

fn public(p: &Place) -> Value {
    json!({"id": p.id, "name": p.name, "kind": p.kind, "host": p.host, "port": p.port, "folder": p.folder, "user": p.user,
           "remembered": !p.pass_enc.is_empty(), "trusted_key": p.host_key})
}

/// NAS shares mounted by Home Assistant's Network storage, found inside the folders we can see.
fn mounted_shares(app: &App, user: &User) -> Vec<Value> {
    let mounts = std::fs::read_to_string("/proc/mounts").unwrap_or_default();
    let mut out = Vec::new();
    for l in mounts.lines() {
        let f: Vec<&str> = l.split_whitespace().collect();
        if f.len() < 3 || !matches!(f[2], "cifs" | "smb3" | "nfs" | "nfs4") {
            continue;
        }
        let mp = f[1].replace("\\040", " ");
        for r in &app.cfg.roots {
            let rp = r.path.to_string_lossy();
            if let Some(rest) = mp.strip_prefix(rp.as_ref()) {
                if app.level(user, &r.id) >= Level::View {
                    let rest = rest.trim_start_matches('/');
                    out.push(json!({"name": rest.rsplit('/').next().unwrap_or(rest), "path": format!("{}/{}", r.id, rest), "kind": if f[2].starts_with("nfs") {"nfs"} else {"smb"}, "source": f[0]}));
                }
            }
        }
    }
    out
}

pub async fn list_places(State(app): State<Arc<App>>, user: User) -> ApiResult<Json<Value>> {
    let places: Vec<Value> = if user.admin { app.places.get().iter().map(public).collect() } else { vec![] };
    Ok(Json(json!({"places": places, "shared": mounted_shares(&app, &user), "admin": user.admin})))
}

#[derive(Deserialize)]
pub struct PlaceQ {
    #[serde(default)]
    id: String,
    name: String,
    kind: String,
    host: String,
    #[serde(default)]
    port: u16,
    #[serde(default)]
    folder: String,
    #[serde(default)]
    user: String,
    #[serde(default)]
    password: String,
    #[serde(default = "yes")]
    remember: bool,
}
fn yes() -> bool { true }

fn validate(q: &PlaceQ) -> ApiResult<Place> {
    if !["ftp", "ftps", "sftp", "smb"].contains(&q.kind.as_str()) {
        return Err(ApiError::bad("Choose a Windows or NAS shared folder, FTP, FTPS or SFTP."));
    }
    if q.kind == "smb" && q.folder.split('/').all(|p| p.trim().is_empty()) {
        return Err(ApiError::bad("Type the shared folder's name, like Photos."));
    }
    let host = q.host.trim();
    if host.is_empty() || host.len() > 253 || !host.chars().all(|c| c.is_ascii_alphanumeric() || ".-:[]".contains(c)) {
        return Err(ApiError::bad("Type the server address, like 192.168.1.20 or nas.local."));
    }
    let port = if q.port == 0 { match q.kind.as_str() { "sftp" => 22, "smb" => 445, _ => 21 } } else { q.port };
    Ok(Place { id: q.id.clone(), name: q.name.trim().chars().take(60).collect(), kind: q.kind.clone(), host: host.into(), port, folder: q.folder.trim().into(), user: q.user.clone(), pass_enc: String::new(), host_key: String::new() })
}

pub async fn test_place(State(app): State<Arc<App>>, user: User, Json(q): Json<PlaceQ>) -> ApiResult<Json<Value>> {
    admin(&user)?;
    let mut p = validate(&q)?;
    let mut pw = q.password.clone();
    if !q.id.is_empty() {
        if let Some(old) = app.places.get().into_iter().find(|x| x.id == q.id) {
            p.host_key = if old.host == p.host && old.port == p.port { old.host_key.clone() } else { String::new() };
            if pw.is_empty() {
                pw = decrypt(&app, &old.pass_enc).unwrap_or_default();
            }
        }
    }
    let rt = tokio::runtime::Handle::current();
    let folder = remote_path(&p, "").map_err(ApiError::from)?;
    let res = tokio::task::spawn_blocking(move || -> Result<(usize, String)> {
        let (mut c, fp) = Conn::open(&p, &pw, &rt)?;
        let folder = if p.kind == "sftp" && p.folder.trim().is_empty() { c.home().unwrap_or(folder) } else { folder };
        let n = c.list(&folder)?.len();
        Ok((n, fp))
    })
    .await
    .map_err(|_| ApiError::internal("Test stopped."))?;
    match res {
        Ok((n, fp)) => Ok(Json(json!({"ok": true, "items": n, "key": fp}))),
        Err(e) => Ok(Json(json!({"ok": false, "error": e.downcast_ref::<ApiError>().map(|a| a.msg.clone()).unwrap_or_else(|| e.to_string())}))),
    }
}

pub async fn save_place(State(app): State<Arc<App>>, user: User, Json(q): Json<PlaceQ>) -> ApiResult<Json<Value>> {
    admin(&user)?;
    let mut p = validate(&q)?;
    let old = app.places.get().into_iter().find(|x| x.id == q.id && !q.id.is_empty());
    if p.id.is_empty() {
        p.id = util::random_id(8);
    }
    p.pass_enc = if !q.remember {
        String::new()
    } else if !q.password.is_empty() {
        encrypt(&app, &q.password)?
    } else {
        old.as_ref().map(|o| o.pass_enc.clone()).unwrap_or_default()
    };
    // Trust the server key seen when testing; keep the old one if the address didn't change.
    if let Some(o) = &old {
        if o.host == p.host && o.port == p.port {
            p.host_key = o.host_key.clone();
        }
    }
    let saved = p.clone();
    app.places.update(|list| {
        list.retain(|x| x.id != saved.id);
        list.push(saved);
    })?;
    app.log(&user, "save network place", &p.name, &format!("{}://{}", p.kind, p.host));
    Ok(Json(public(&p)))
}

pub async fn delete_place(State(app): State<Arc<App>>, user: User, AxPath(id): AxPath<String>) -> ApiResult<Json<Value>> {
    admin(&user)?;
    app.places.update(|l| l.retain(|p| p.id != id))?;
    Ok(Json(json!({"ok": true})))
}

/// Open a connection for a saved place; remember the SFTP key on first use.
fn connect(app: &App, id: &str, password: &str, rt: &tokio::runtime::Handle) -> Result<(Place, Conn)> {
    let p = app.places.get().into_iter().find(|p| p.id == id).ok_or_else(|| anyhow!(ApiError::not_found("That network place is gone.")))?;
    let pw = if password.is_empty() { decrypt(app, &p.pass_enc).unwrap_or_default() } else { password.to_string() };
    let (mut c, fp) = Conn::open(&p, &pw, rt)?;
    let mut p = p;
    // An SFTP place with no folder starts in the user's home folder, as SFTP programs do.
    if p.kind == "sftp" && p.folder.trim().is_empty() {
        if let Some(home) = c.home() {
            p.folder = home.clone();
            let id = p.id.clone();
            let _ = app.places.update(|l| if let Some(x) = l.iter_mut().find(|x| x.id == id) { x.folder = home; });
        }
    }
    if (p.kind == "sftp" || p.kind == "ftps") && p.host_key.is_empty() && !fp.is_empty() {
        let id = p.id.clone();
        let _ = app.places.update(|l| {
            if let Some(x) = l.iter_mut().find(|x| x.id == id) {
                x.host_key = fp.clone();
            }
        });
    }
    Ok((p, c))
}

#[derive(Deserialize)]
pub struct RListQ {
    #[serde(default)]
    path: String,
    #[serde(default)]
    password: String,
}

pub async fn remote_list(State(app): State<Arc<App>>, user: User, AxPath(id): AxPath<String>, Query(q): Query<RListQ>) -> ApiResult<Json<Value>> {
    admin(&user)?;
    let rt = tokio::runtime::Handle::current();
    let app2 = app.clone();
    let res = tokio::task::spawn_blocking(move || -> Result<Vec<RemoteEntry>> {
        let (p, mut c) = connect(&app2, &id, &q.password, &rt)?;
        c.list(&remote_path(&p, &q.path)?)
    })
    .await
    .map_err(|_| ApiError::internal("Listing stopped."))?
    .map_err(|e| e.downcast::<ApiError>().unwrap_or_else(|e| ApiError::bad(format!("The server said: {e}"))))?;
    Ok(Json(json!({"entries": res})))
}

#[derive(Deserialize)]
pub struct GetQ {
    paths: Vec<String>,
    dest: String,
    #[serde(default)]
    password: String,
}

pub async fn remote_get(State(app): State<Arc<App>>, user: User, AxPath(id): AxPath<String>, Json(q): Json<GetQ>) -> ApiResult<Json<Value>> {
    admin(&user)?;
    let dest = app.check(&user, &q.dest, Level::Upload)?;
    let rt = tokio::runtime::Handle::current();
    let app2 = app.clone();
    let n = q.paths.len();
    let what = q.paths.join(", ");
    let dest_v = q.dest.clone();
    let job = app.jobs.start("download", &user.id, &format!("Copying {n} from the network"), move |job| {
        let (p, mut c) = connect(&app2, &id, &q.password, &rt)?;
        for rp in &q.paths {
            let full = remote_path(&p, rp)?;
            if let Ok(list) = c.list(full.rsplit_once('/').map(|(a, _)| if a.is_empty() { "/" } else { a }).unwrap_or("/")) {
                if let Some(e) = list.iter().find(|e| full.ends_with(&format!("/{}", e.name))) {
                    let size = if e.dir { c.tree_bytes(&full, 0) } else { e.size };
                    job.add_total(size.max(1));
                }
            }
            c.get_tree(&full, &dest.full, job)?;
        }
        Ok(None)
    });
    app.log(&user, "network copy in", &what, &dest_v);
    Ok(Json(json!({"job": job.id})))
}

/// Fetch a single file, to look at it.
pub fn take_one(app: &App, id: &str, password: &str, path: &str, dst: &Path, job: &Job, rt: &tokio::runtime::Handle) -> Result<(u64, i64)> {
    let (p, mut c) = connect(app, id, password, rt)?;
    let full = remote_path(&p, path)?;
    let (dir, name) = full.rsplit_once('/').ok_or_else(|| anyhow!("bad path"))?;
    let list = c.list(if dir.is_empty() { "/" } else { dir })?;
    let e = list.iter().find(|e| e.name == name && !e.dir).ok_or_else(|| anyhow!(ApiError::not_found("That file isn't there any more.")))?;
    crate::peek::size_ok(job, e.size)?;
    c.get(&full, dst, job)?;
    Ok((e.size, e.modified))
}

/// Replace a file on a server with a changed copy. The new one is sent complete under another name first, so a lost
/// connection never leaves half a file; only then do they swap. Gives the file's new size and date.
pub fn put_back(app: &App, o: &crate::peek::Origin, src: &Path, force: bool, job: &Job, rt: &tokio::runtime::Handle) -> Result<(u64, i64)> {
    let (p, mut c) = connect(app, &o.net, &o.password, rt)?;
    let full = remote_path(&p, &o.path)?;
    let (dir, name) = full.rsplit_once('/').map(|(a, b)| (if a.is_empty() { "/" } else { a }.to_string(), b.to_string())).ok_or_else(|| anyhow!("bad path"))?;
    let find = |c: &mut Conn| -> Result<Option<(u64, i64)>> { Ok(c.list(&dir)?.into_iter().find(|e| e.name == name && !e.dir).map(|e| (e.size, e.modified))) };
    let now = find(&mut c)?;
    if !force && now != Some((o.size, o.modified)) {
        bail!(ApiError::conflict("This file changed somewhere else after you opened it.").with(json!({"changed": true})));
    }
    let base = dir.trim_end_matches('/');
    let id = util::random_id(6);
    let (new, old) = (format!("{base}/.rfm-new-{id}"), format!("{base}/.rfm-old-{id}"));
    if let Err(e) = c.put(src, &new, job) {
        let _ = c.remove(&new, false);
        return Err(e);
    }
    let want = std::fs::metadata(src)?.len();
    let got = c.list(&dir)?.into_iter().find(|e| new.ends_with(&format!("/{}", e.name))).map(|e| e.size);
    // Some servers hide names that start with a dot; then the size can't be compared here.
    if got.is_some_and(|g| g != want) {
        let _ = c.remove(&new, false);
        bail!(ApiError::bad("The server didn't keep the whole file, so the old one was left as it was. Try again."));
    }
    if now.is_some() {
        if let Err(e) = c.rename(&full, &old) {
            let _ = c.remove(&new, false);
            return Err(e);
        }
    }
    if let Err(e) = c.rename(&new, &full) {
        if now.is_some() {
            let _ = c.rename(&old, &full);
        }
        let _ = c.remove(&new, false);
        return Err(e);
    }
    if now.is_some() {
        let _ = c.remove(&old, false);
    }
    find(&mut c)?.ok_or_else(|| anyhow!(ApiError::bad("The file was saved, but the server doesn't show it yet.")))
}

#[derive(Deserialize)]
pub struct PutQ {
    sources: Vec<String>,
    dest: String,
    #[serde(default)]
    password: String,
}

pub async fn remote_put(State(app): State<Arc<App>>, user: User, AxPath(id): AxPath<String>, Json(q): Json<PutQ>) -> ApiResult<Json<Value>> {
    admin(&user)?;
    let mut srcs = Vec::new();
    for s in &q.sources {
        let r = app.check(&user, s, Level::View)?;
        app.require_open(&user, &r)?;
        srcs.push(r);
    }
    let rt = tokio::runtime::Handle::current();
    let (app2, uid) = (app.clone(), user.id.clone());
    let (what, dest_v) = (q.sources.join(", "), q.dest.clone());
    let job = app.jobs.start("upload", &user.id, &format!("Copying {} to the network", srcs.len()), move |job| {
        for s in &srcs {
            job.add_total(util::tree_size(&s.full).0.max(1));
        }
        let (p, mut c) = connect(&app2, &id, &q.password, &rt)?;
        let dest = remote_path(&p, &q.dest)?;
        // Protected files never leave the house unless opened by the admin just now.
        for s in &srcs {
            let base = s.full.clone();
            let root_v = s.vpath();
            let keep = |l: &Path| {
                let rel = l.strip_prefix(&base).map(|r| r.to_string_lossy().to_string()).unwrap_or_default();
                let v = if rel.is_empty() { root_v.clone() } else { format!("{root_v}/{rel}") };
                !app2.path_is_protected(&v) || app2.is_unlocked(&User { id: uid.clone(), name: String::new(), admin: true, token: None, username: None }, &v)
            };
            c.put_tree(&s.full, &dest, job, &keep)?;
        }
        Ok(None)
    });
    app.log(&user, "network copy out", &what, &dest_v);
    Ok(Json(json!({"job": job.id})))
}

#[derive(Deserialize)]
pub struct RActQ {
    /// "mkdir", "delete" or "rename"
    action: String,
    path: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    dir: bool,
    #[serde(default)]
    password: String,
}

pub async fn remote_act(State(app): State<Arc<App>>, user: User, AxPath(id): AxPath<String>, Json(q): Json<RActQ>) -> ApiResult<Json<Value>> {
    admin(&user)?;
    let rt = tokio::runtime::Handle::current();
    let app2 = app.clone();
    let act = q.action.clone();
    tokio::task::spawn_blocking(move || -> Result<()> {
        let (p, mut c) = connect(&app2, &id, &q.password, &rt)?;
        let full = remote_path(&p, &q.path)?;
        match q.action.as_str() {
            "mkdir" => {
                crate::app::check_new_name(&q.name).map_err(|e| anyhow!(e))?;
                c.mkdir(&format!("{}/{}", full.trim_end_matches('/'), q.name))
            }
            "delete" => c.remove(&full, q.dir),
            "rename" => {
                crate::app::check_new_name(&q.name).map_err(|e| anyhow!(e))?;
                let parent = full.rsplit_once('/').map(|(a, _)| a).unwrap_or("");
                c.rename(&full, &format!("{parent}/{}", q.name))
            }
            _ => bail!("Unknown action."),
        }
    })
    .await
    .map_err(|_| ApiError::internal("Stopped."))?
    .map_err(|e| ApiError::bad(format!("The server said: {e}")))?;
    app.log(&user, &format!("network {act}"), "", "");
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct CopyQ {
    /// The server the files are on, and the one they go to.
    from: String,
    to: String,
    paths: Vec<String>,
    dest: String,
}

/// Copy between two servers: each file passes through the App (a private folder in its own storage,
/// emptied as soon as the copy ends, also when it fails).
pub async fn remote_copy(State(app): State<Arc<App>>, user: User, Json(q): Json<CopyQ>) -> ApiResult<Json<Value>> {
    admin(&user)?;
    if q.paths.is_empty() {
        return Err(ApiError::bad("Choose what to copy."));
    }
    let places = app.places.get();
    for id in [&q.from, &q.to] {
        if !places.iter().any(|p| &p.id == id) {
            return Err(ApiError::not_found("That network place is gone."));
        }
    }
    let rt = tokio::runtime::Handle::current();
    let app2 = app.clone();
    let n = q.paths.len();
    let (what, dest_v) = (q.paths.join(", "), q.dest.clone());
    let job = app.jobs.start("upload", &user.id, &format!("Copying {n} between servers"), move |job| {
        let tmp = app2.data("tmp").join(format!("net-{}", util::random_id(10)));
        std::fs::create_dir_all(&tmp)?;
        let res = (|| -> Result<()> {
            let (pa, mut a) = connect(&app2, &q.from, "", &rt)?;
            for rp in &q.paths {
                let full = remote_path(&pa, rp)?;
                let parent = full.rsplit_once('/').map(|(p, _)| if p.is_empty() { "/" } else { p }).unwrap_or("/");
                if let Ok(list) = a.list(parent) {
                    if let Some(e) = list.iter().find(|e| full.ends_with(&format!("/{}", e.name))) {
                        // Each byte is moved twice: down from one server, up to the other.
                        let size = if e.dir { a.tree_bytes(&full, 0) } else { e.size };
                        job.add_total(size.max(1) * 2);
                    }
                }
                a.get_tree(&full, &tmp, job)?;
            }
            drop(a);
            let (pb, mut b) = connect(&app2, &q.to, "", &rt)?;
            let dest = remote_path(&pb, &q.dest)?;
            for e in std::fs::read_dir(&tmp)? {
                b.put_tree(&e?.path(), &dest, job, &|_| true)?;
            }
            Ok(())
        })();
        let _ = std::fs::remove_dir_all(&tmp);
        res.map(|_| None)
    });
    app.log(&user, "network copy between", &what, &dest_v);
    Ok(Json(json!({"job": job.id})))
}

/// Send local files to a server folder, making the folders they sit in. Used by copy rules.
pub fn send_files(app: &App, place: &str, remote_folder: &str, files: &[(std::path::PathBuf, String, u64)], job: &Job, rt: &tokio::runtime::Handle) -> Result<(u64, u64)> {
    let (p, mut c) = connect(app, place, "", rt)?;
    let base = remote_path(&p, remote_folder)?;
    let base = base.trim_end_matches('/').to_string();
    let mut made = std::collections::HashSet::new();
    // Make the folder on the server (and the ones above it) if it isn't there yet.
    let mut partial = String::new();
    for d in remote_folder.split('/').filter(|d| !d.is_empty()) {
        partial = if partial.is_empty() { d.to_string() } else { format!("{partial}/{d}") };
        let full = remote_path(&p, &partial)?;
        if made.insert(full.trim_end_matches('/').to_string()) {
            let _ = c.mkdir(&full);
        }
    }
    let (mut n, mut size) = (0u64, 0u64);
    for (local, rel, len) in files {
        job.checkpoint()?;
        for part in rel.split('/') {
            crate::app::check_name(part).map_err(|e| anyhow!(e))?;
        }
        // Make each folder on the way once (it may already be there).
        let mut dir = base.clone();
        let parts: Vec<&str> = rel.split('/').collect();
        for d in &parts[..parts.len() - 1] {
            dir = format!("{dir}/{d}");
            if made.insert(dir.clone()) {
                let _ = c.mkdir(&dir);
            }
        }
        job.set_current(parts.last().unwrap_or(&""));
        c.put(local, &format!("{base}/{rel}"), job)?;
        n += 1;
        size += len;
    }
    Ok((n, size))
}
