//! Home Assistant backups: what is in one (backup.json), and the files inside each part (homeassistant.tar.gz,
//! share.tar.gz, an app's tar.gz…), also when the backup is protected with its key ("SecureTar", versions 1–3).
//! Only read here; taking files out goes through the same safe writer as any archive.
use crate::app::{App, Resolved, User};
use crate::error::{ApiError, ApiResult};
use crate::jobs::Job;
use crate::settings::Level;
use anyhow::{anyhow, bail, Result};
use axum::extract::State;
use axum::Json;
use serde_json::{json, Value};
use std::fs::File;
use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::Arc;

const MAX_ENTRIES: usize = 200_000;

/// backup.json from the outer tar, read without unpacking anything else. None when this tar isn't a backup.
pub fn info(outer: &Path) -> Option<Value> {
    let mut a = tar::Archive::new(BufReader::new(File::open(outer).ok()?));
    let mut meta: Option<Value> = None;
    let mut parts = Vec::new();
    for e in a.entries().ok()?.take(1000) {
        let mut e = e.ok()?;
        let name = e.path().ok()?.to_string_lossy().trim_start_matches("./").to_string();
        if name == "backup.json" {
            let mut s = String::new();
            e.by_ref().take(2_000_000).read_to_string(&mut s).ok()?;
            meta = serde_json::from_str(&s).ok();
        } else if name.ends_with(".tar.gz") || name.ends_with(".tar") {
            parts.push((name, e.size()));
        }
    }
    let m = meta?;
    // A friendly name for each part: Home Assistant itself, a folder, or an app (by its name in backup.json).
    let addon_name = |slug: &str| {
        m["addons"].as_array().into_iter().flatten().find(|a| a["slug"] == slug).and_then(|a| a["name"].as_str().map(String::from))
    };
    let parts: Vec<Value> = parts
        .into_iter()
        .map(|(file, size)| {
            let stem = file.trim_end_matches(".gz").trim_end_matches(".tar");
            let (kind, label) = match stem {
                "homeassistant" => ("homeassistant", "Home Assistant".to_string()),
                "share" | "media" | "ssl" | "addons_local" | "addons" => ("folder", stem.to_string()),
                s => ("app", addon_name(s).unwrap_or_else(|| s.to_string())),
            };
            json!({"file": file, "size": size, "kind": kind, "label": label})
        })
        .collect();
    Some(json!({
        "name": m["name"], "date": m["date"], "protected": m["protected"] == true, "compressed": m["compressed"] != false,
        "version": m["homeassistant"]["version"].as_str().or(m["homeassistant"].as_str()), "parts": parts,
    }))
}

/// Where a part sits inside the outer tar (the outer tar is never compressed, so the part can be read in place).
fn locate(outer: &Path, part: &str) -> Result<(u64, u64)> {
    let mut a = tar::Archive::new(BufReader::new(File::open(outer)?));
    for e in a.entries()? {
        let e = e?;
        if e.path()?.to_string_lossy().trim_start_matches("./") == part {
            return Ok((e.raw_file_position(), e.size()));
        }
    }
    bail!("That part isn't in this backup.")
}

/// The tar inside a part, decrypted and unpacked as it is read.
pub fn open_part(outer: &Path, part: &str, password: &str) -> Result<tar::Archive<Box<dyn Read>>> {
    let (pos, size) = locate(outer, part)?;
    let mut f = File::open(outer)?;
    f.seek(SeekFrom::Start(pos))?;
    let mut raw = BufReader::with_capacity(1 << 20, f.take(size));
    // Look at the start: "SecureTar" + version (2 or 3), plain gzip or tar, or else version 1 (a 16-byte salt).
    let mut head = vec![0u8; 512.min(size as usize)];
    raw.read_exact(&mut head)?;
    let gz = part.ends_with(".gz");
    let is_plain = head.starts_with(&[0x1f, 0x8b, 0x08]) || (head.len() >= 262 && &head[257..262] == b"ustar");
    let reader: Box<dyn Read> = if head.len() >= 48 && &head[..9] == b"SecureTar" {
        if password.is_empty() {
            bail!(NeedsKey);
        }
        let plain = u64::from_be_bytes(head[16..24].try_into().unwrap());
        match head[9] {
            2 => {
                let rest: Box<dyn Read> = Box::new(std::io::Cursor::new(head[48..].to_vec()).chain(raw));
                Box::new(AesCbcReader::new(rest, password, &head[32..48], Some(plain))?)
            }
            3 if head.len() >= 136 => {
                let init: [u8; 104] = head[32..136].try_into().unwrap();
                let rest: Box<dyn Read> = Box::new(std::io::Cursor::new(head[136..].to_vec()).chain(raw));
                Box::new(SecretStreamReader::new(rest, password, &init, plain)?)
            }
            v => bail!("This backup uses a kind of protection (version {v}) that can't be opened here yet."),
        }
    } else if is_plain {
        Box::new(std::io::Cursor::new(head).chain(raw))
    } else {
        if password.is_empty() {
            bail!(NeedsKey);
        }
        let rest: Box<dyn Read> = Box::new(std::io::Cursor::new(head[16..].to_vec()).chain(raw));
        Box::new(AesCbcReader::new(rest, password, &head[..16], None)?)
    };
    let reader: Box<dyn Read> = if gz { Box::new(flate2::read::MultiGzDecoder::new(reader)) } else { reader };
    Ok(tar::Archive::new(reader))
}

/// Raised when a protected backup is opened without its key, so the screen can ask for it.
#[derive(Debug)]
pub struct NeedsKey;
impl std::fmt::Display for NeedsKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "This backup is protected. Enter its key to look inside.")
    }
}
impl std::error::Error for NeedsKey {}

/// Raised when the key doesn't open it.
#[derive(Debug)]
pub struct WrongKey;
impl std::fmt::Display for WrongKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "That key doesn't open this backup.")
    }
}
impl std::error::Error for WrongKey {}

/// Names inside the part, without the "./" Home Assistant puts in front.
pub fn clean(name: &str) -> String {
    name.trim_start_matches("./").to_string()
}

pub fn list(outer: &Path, part: &str, password: &str) -> Result<Vec<crate::archive::ArcEntry>> {
    let mut a = open_part(outer, part, password)?;
    let mut out = Vec::new();
    for e in a.entries().map_err(wrap)?.take(MAX_ENTRIES) {
        let e = e.map_err(wrap)?;
        let name = clean(&e.path().map_err(wrap)?.to_string_lossy());
        if name.is_empty() {
            continue;
        }
        out.push(crate::archive::ArcEntry { name, size: e.size(), dir: e.header().entry_type().is_dir(), encrypted: false });
    }
    Ok(out)
}

/// A decryption failure deep inside the stream comes out as an I/O error: tell the person plainly.
fn wrap(e: std::io::Error) -> anyhow::Error {
    if e.get_ref().is_some_and(|x| x.is::<WrongKey>()) { anyhow!(WrongKey) } else { anyhow!(e) }
}

/// Take files out of one part (all of them, or the chosen ones) into a folder.
pub fn extract(job: &Job, outer: &Path, part: &str, password: &str, dest: &Resolved, only: Option<Vec<String>>) -> Result<u64> {
    let entries = list(outer, part, password)?;
    let only = only.map(|v| v.into_iter().map(|s| clean(&s)).collect::<Vec<_>>());
    let declared: u64 = entries
        .iter()
        .filter(|e| only.as_ref().is_none_or(|sel| sel.iter().any(|s| e.name == *s || e.name.starts_with(&format!("{}/", s.trim_end_matches('/'))))))
        .map(|e| e.size)
        .sum();
    let (free, _) = crate::util::disk_space(&dest.full);
    if free > 0 && declared > free {
        bail!(crate::error::ApiError::bad("There isn't enough free space to take these out."));
    }
    let mut budget = (declared + declared / 20 + 1_048_576).min(if free > 0 { free } else { u64::MAX });
    job.add_total(declared.max(1));
    // Home Assistant keeps a part's files under "data/": they come out without that extra folder.
    let prefix = {
        let first = entries.first().map(|e| e.name.split('/').next().unwrap_or("").to_string()).unwrap_or_default();
        if entries.len() > 1 && entries.iter().all(|e| e.name == first || e.name.starts_with(&format!("{first}/"))) { format!("{first}/") } else { String::new() }
    };
    let chosen = |name: &str| {
        only.as_ref().is_none_or(|sel| sel.iter().any(|s| { let s = s.trim_end_matches('/'); name == s || name.starts_with(&format!("{s}/")) }))
    };
    let mut a = open_part(outer, part, password)?;
    let mut count = 0;
    for e in a.entries().map_err(wrap)? {
        let mut e = e.map_err(wrap)?;
        let t = e.header().entry_type();
        let name = clean(&e.path().map_err(wrap)?.to_string_lossy());
        if name.is_empty() || !(t.is_file() || t.is_dir()) {
            continue; // links and devices are never unpacked
        }
        if !chosen(&name) {
            continue;
        }
        let short = name.strip_prefix(&prefix).unwrap_or(&name);
        if short.is_empty() {
            continue;
        }
        let Some(tg) = crate::archive::target_for(dest, short, &None) else { continue };
        if t.is_dir() {
            std::fs::create_dir_all(&tg)?;
            continue;
        }
        job.set_current(&name);
        let tg = crate::archive::prepare_file(&tg)?;
        crate::archive::write_limited(job, &mut budget, &mut e, &tg)?;
        count += 1;
    }
    Ok(count)
}

/// Take a single file out (to look at it, or to bring it back). Stops reading as soon as it is found.
pub fn take_one(job: &Job, outer: &Path, part: &str, password: &str, entry: &str, dest: &Resolved) -> Result<()> {
    let mut a = open_part(outer, part, password)?;
    for e in a.entries().map_err(wrap)? {
        job.checkpoint()?;
        let mut e = e.map_err(wrap)?;
        if !e.header().entry_type().is_file() || clean(&e.path().map_err(wrap)?.to_string_lossy()) != entry {
            continue;
        }
        crate::peek::size_ok(job, e.size())?;
        let short = entry.strip_prefix("data/").unwrap_or(entry);
        let Some(t) = crate::archive::target_for(dest, short, &None) else { break };
        let t = crate::archive::prepare_file(&t)?;
        let mut budget = e.size();
        return crate::archive::write_limited(job, &mut budget, &mut e, &t);
    }
    bail!(ApiError::not_found("That file isn't there any more."))
}

/// Files that change by themselves all the time and that Home Assistant leaves out of its backups:
/// comparing them would only hide the changes that matter.
fn passing(rel: &str) -> bool {
    let name = rel.rsplit('/').next().unwrap_or(rel);
    let l = name.to_lowercase();
    rel.split('/').any(|p| p == "__pycache__" || p == ".git")
        || rel.starts_with("tts/") || rel.starts_with("backups/") || rel.starts_with("tmp_backups/")
        || l.ends_with(".db") || l.ends_with(".db-wal") || l.ends_with(".db-shm")
        || l.ends_with(".log") || l.contains(".log.") || l.contains(".corrupt.") || l == ".ds_store" || l == ".ha_restore" || l == ".ha_version"
}

/// Is the file on disk exactly what `r` holds?
fn same(mut r: impl Read, path: &Path) -> std::io::Result<bool> {
    let mut f = File::open(path)?;
    let (mut a, mut b) = (vec![0u8; 128 * 1024], vec![0u8; 128 * 1024]);
    loop {
        let n = r.read(&mut a)?;
        if n == 0 {
            return Ok(f.read(&mut b[..1])? == 0);
        }
        if f.read_exact(&mut b[..n]).is_err() || a[..n] != b[..n] {
            return Ok(false);
        }
    }
}

const MAX_SHOWN: usize = 5000;

/// What is different between a part of a backup and the same folder now. `see` says which files may be shown.
pub fn compare(job: &Job, outer: &Path, part: &str, password: &str, now: &Resolved, see: &dyn Fn(&str) -> bool) -> Result<Value> {
    let ha = part.starts_with("homeassistant.");
    let mut a = open_part(outer, part, password)?;
    let total = locate(outer, part)?.1;
    job.add_total(total.max(1));
    let (mut changed, mut gone, mut added, mut equal) = (Vec::new(), Vec::new(), Vec::new(), 0u64);
    let mut known = std::collections::HashSet::new();
    let mut more = false;
    for e in a.entries().map_err(wrap)?.take(MAX_ENTRIES) {
        job.checkpoint()?;
        let mut e = e.map_err(wrap)?;
        let name = clean(&e.path().map_err(wrap)?.to_string_lossy());
        if !e.header().entry_type().is_file() {
            continue;
        }
        // Home Assistant's own part keeps its files under "data/".
        let rel = match name.strip_prefix("data/") {
            Some(r) => r.to_string(),
            None if ha => continue,
            None => name.clone(),
        };
        if passing(&rel) || crate::archive::safe_rel(&rel).is_none() {
            continue;
        }
        known.insert(rel.clone());
        job.add_done(e.size() / 4 + 512);
        if !see(&rel) {
            continue;
        }
        job.set_current(&rel);
        let p = now.full.join(&rel);
        let size = e.size();
        let meta = std::fs::symlink_metadata(&p);
        let row = |now_size: Option<u64>, when: i64| json!({"name": rel, "entry": name, "size": size, "now": now_size, "modified": when});
        match meta {
            Ok(m) if m.is_file() => {
                if m.len() == size && same(&mut e, &p).unwrap_or(false) {
                    equal += 1;
                } else if changed.len() < MAX_SHOWN {
                    changed.push(row(Some(m.len()), crate::util::mtime(&m)));
                } else {
                    more = true;
                }
            }
            Ok(_) => {}
            Err(_) if gone.len() < MAX_SHOWN => gone.push(row(None, 0)),
            Err(_) => more = true,
        }
    }
    for e in walkdir::WalkDir::new(&now.full).follow_links(false).into_iter().filter_entry(|e| !matches!(e.file_name().to_str(), Some("__pycache__" | ".git"))).flatten().take(MAX_ENTRIES) {
        if !e.file_type().is_file() {
            continue;
        }
        let rel = e.path().strip_prefix(&now.full)?.to_string_lossy().to_string();
        if known.contains(&rel) || passing(&rel) || !see(&rel) {
            continue;
        }
        let Ok(m) = e.metadata() else { continue };
        if added.len() < MAX_SHOWN {
            added.push(json!({"name": rel, "now": m.len(), "modified": crate::util::mtime(&m)}));
        } else {
            more = true;
        }
    }
    for l in [&mut changed, &mut gone, &mut added] {
        l.sort_by(|a, b| a["name"].as_str().map(str::to_lowercase).cmp(&b["name"].as_str().map(str::to_lowercase)));
    }
    Ok(json!({"changed": changed, "gone": gone, "added": added, "same": equal, "root": now.vpath(), "more": more}))
}

#[derive(serde::Deserialize)]
pub struct CompareQ {
    path: String,
    part: String,
    #[serde(default)]
    password: String,
    /// The file to bring back (restore only).
    #[serde(default)]
    entry: String,
}

/// A wrong or missing key, told in the words the screens know.
fn plain(e: anyhow::Error) -> anyhow::Error {
    if e.is::<NeedsKey>() || e.is::<WrongKey>() { anyhow!(ApiError::bad(e.to_string())) } else { e }
}

pub async fn compare_job(State(app): State<Arc<App>>, user: User, Json(q): Json<CompareQ>) -> ApiResult<Json<Value>> {
    let src = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &src)?;
    let root = crate::peek::part_root(&app, &q.part).ok_or_else(|| ApiError::bad("This part can't be compared, because its folder isn't in Roost File Manager."))?;
    let now = app.check(&user, &root, Level::View)?;
    let (app2, admin) = (app.clone(), user.admin);
    let job = app.jobs.start("compare", &user.id, &format!("Comparing {}", src.name()), move |job| {
        // People who aren't admins never see protected files, not even their names.
        let see = |rel: &str| admin || !app2.path_is_protected(&format!("{root}/{rel}"));
        compare(job, &src.full, &q.part, &q.password, &now, &see).map(Some).map_err(plain)
    });
    Ok(Json(json!({"job": job.id})))
}

/// Bring one file back from a backup. What is there now goes to the recycle bin first.
pub async fn restore_job(State(app): State<Arc<App>>, user: User, Json(q): Json<CompareQ>) -> ApiResult<Json<Value>> {
    let src = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &src)?;
    let root = crate::peek::part_root(&app, &q.part).ok_or_else(|| ApiError::bad("This part can't be compared, because its folder isn't in Roost File Manager."))?;
    let rel = q.entry.strip_prefix("data/").unwrap_or(&q.entry).to_string();
    if crate::archive::safe_rel(&rel).is_none() {
        return Err(ApiError::bad("That path is not allowed."));
    }
    let to = app.check(&user, &format!("{root}/{rel}"), Level::Edit)?;
    app.require_open(&user, &to)?;
    let (app2, who, entry) = (app.clone(), user.clone(), q.entry.clone());
    let job = app.jobs.start("restore", &user.id, &format!("Bringing back {}", to.name()), move |job| {
        let (t, f) = crate::peek::fill(&app2, &who, |t| take_one(job, &src.full, &q.part, &q.password, &entry, t)).map_err(plain)?;
        let res = (|| -> Result<()> {
            let parent = to.full.parent().ok_or_else(|| anyhow!("bad path"))?;
            std::fs::create_dir_all(parent)?;
            crate::app::check_inside(&to.root.path, parent).map_err(|e| anyhow!(e))?;
            let old = std::fs::symlink_metadata(&to.full).ok();
            if old.as_ref().is_some_and(|m| m.is_dir()) {
                bail!(ApiError::bad("There is a folder with that name now, so the file can't come back."));
            }
            // Ready beside its place first, so the old file only leaves when the new one is complete.
            let tmp = to.full.with_file_name(format!(".rfm-part-{}", crate::util::random_id(6)));
            std::fs::copy(&f, &tmp)?;
            let put = (|| -> Result<()> {
                if let Some(m) = &old {
                    std::fs::set_permissions(&tmp, m.permissions())?;
                    crate::bin::trash(&app2, &who, &to).map_err(|e| anyhow!(e))?;
                }
                std::fs::rename(&tmp, &to.full)?;
                Ok(())
            })();
            if put.is_err() {
                let _ = std::fs::remove_file(&tmp);
            }
            put
        })();
        let _ = std::fs::remove_dir_all(&t.full);
        res?;
        Ok(Some(json!({"path": to.vpath()})))
    });
    app.log(&user, "bring back", &format!("{root}/{rel}"), &q.path);
    Ok(Json(json!({"job": job.id})))
}

// ---------- SecureTar versions 1 and 2: AES-128-CBC, key from 100 rounds of SHA-256 ----------
struct AesCbcReader {
    src: Box<dyn Read>,
    dec: cbc::Decryptor<aes::Aes128>,
    out: Vec<u8>,
    pos: usize,
    /// One block is held back until the end, to remove the padding from the very last one.
    held: Vec<u8>,
    left: Option<u64>,
    done: bool,
    checked: bool,
}

impl AesCbcReader {
    fn new(src: Box<dyn Read>, password: &str, salt: &[u8], plain: Option<u64>) -> Result<Self> {
        use aes::cipher::KeyIvInit;
        use sha2::{Digest, Sha256};
        let mut key = password.as_bytes().to_vec();
        for _ in 0..100 {
            key = Sha256::digest(&key).to_vec();
        }
        key.truncate(16);
        let mut iv = [key.as_slice(), salt].concat();
        for _ in 0..100 {
            iv = Sha256::digest(&iv).to_vec();
        }
        let dec = cbc::Decryptor::<aes::Aes128>::new_from_slices(&key, &iv[..16]).map_err(|_| anyhow!("bad key"))?;
        Ok(Self { src, dec, out: Vec::new(), pos: 0, held: Vec::new(), left: plain, done: false, checked: false })
    }

    fn fill(&mut self) -> std::io::Result<()> {
        use aes::cipher::{generic_array::GenericArray, BlockDecryptMut};
        let mut buf = vec![0u8; 256 * 1024];
        let mut n = 0;
        while n < buf.len() {
            let r = self.src.read(&mut buf[n..])?;
            if r == 0 {
                break;
            }
            n += r;
        }
        let eof = n < buf.len();
        let mut data = std::mem::take(&mut self.held);
        data.extend_from_slice(&buf[..n]);
        let whole = data.len() / 16 * 16;
        // Keep the last block back unless this is the end.
        let keep = if eof { 0 } else { 16.min(whole) };
        let take = whole - keep;
        self.held = data[take..].to_vec();
        let mut plain = data[..take].to_vec();
        for chunk in plain.chunks_mut(16) {
            self.dec.decrypt_block_mut(GenericArray::from_mut_slice(chunk));
        }
        if eof {
            self.done = true;
            // PKCS7 padding on the last block.
            if let Some(&p) = plain.last() {
                if (1..=16).contains(&p) && plain.len() >= p as usize {
                    plain.truncate(plain.len() - p as usize);
                }
            }
        }
        if !self.checked && !plain.is_empty() {
            self.checked = true;
            // A wrong key gives noise: the start must look like gzip or tar.
            let tar = plain.len() >= 262 && &plain[257..262] == b"ustar";
            if !(plain.starts_with(&[0x1f, 0x8b, 0x08]) || tar) {
                return Err(std::io::Error::other(WrongKey));
            }
        }
        if let Some(left) = self.left.as_mut() {
            let n = (plain.len() as u64).min(*left) as usize;
            plain.truncate(n);
            *left -= n as u64;
        }
        self.out = plain;
        self.pos = 0;
        Ok(())
    }
}

impl Read for AesCbcReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        while self.pos >= self.out.len() {
            if self.done {
                return Ok(0);
            }
            self.fill()?;
        }
        let n = buf.len().min(self.out.len() - self.pos);
        buf[..n].copy_from_slice(&self.out[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

// ---------- SecureTar version 3: Argon2id key, XChaCha20-Poly1305 secret stream in 1 MiB chunks ----------
const CHUNK: usize = 1024 * 1024;
const ABYTES: usize = 17;

struct SecretStreamReader {
    src: Box<dyn Read>,
    stream: crypto_secretstream::PullStream,
    out: Vec<u8>,
    pos: usize,
    left: u64,
    done: bool,
}

fn blake(key: &[u8], salt: &[u8]) -> Result<[u8; 32]> {
    use blake2::digest::{consts::U32, Mac};
    let mut persona = [0u8; 16];
    persona[..11].copy_from_slice(b"SecureTarv3");
    let m = blake2::Blake2bMac::<U32>::new_with_salt_and_personal(key, salt, &persona).map_err(|_| anyhow!("bad key"))?;
    Ok(m.finalize().into_bytes().into())
}

impl SecretStreamReader {
    fn new(src: Box<dyn Read>, password: &str, init: &[u8; 104], plain: u64) -> Result<Self> {
        let (root_salt, val_salt, stored, derive_salt, header) = (&init[0..16], &init[16..32], &init[32..64], &init[64..80], &init[80..104]);
        // Argon2id with libsodium's settings for this format: 8 passes, 16 MiB.
        let params = argon2::Params::new(16 * 1024, 8, 1, Some(32)).map_err(|e| anyhow!("{e}"))?;
        let mut root = [0u8; 32];
        argon2::Argon2::new(argon2::Algorithm::Argon2id, argon2::Version::V0x13, params)
            .hash_password_into(password.as_bytes(), root_salt, &mut root)
            .map_err(|e| anyhow!("{e}"))?;
        // The header keeps a check value made from the key: compare first, so a wrong key is told at once.
        let check = blake(&root, val_salt)?;
        if !constant_eq(&check, stored) {
            bail!(WrongKey);
        }
        if derive_salt == val_salt {
            bail!("This backup's protection header is damaged.");
        }
        let key = crypto_secretstream::Key::from(blake(&root, derive_salt)?);
        let header = crypto_secretstream::Header::try_from(header).map_err(|_| anyhow!("bad header"))?;
        Ok(Self { src, stream: crypto_secretstream::PullStream::init(header, &key), out: Vec::new(), pos: 0, left: plain, done: false })
    }
}

fn constant_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

impl Read for SecretStreamReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        while self.pos >= self.out.len() {
            if self.done {
                return Ok(0);
            }
            let want = (self.left.min(CHUNK as u64) as usize) + ABYTES;
            let mut chunk = vec![0u8; want];
            self.src.read_exact(&mut chunk)?;
            let tag = self.stream.pull(&mut chunk, &[]).map_err(|_| std::io::Error::other(WrongKey))?;
            self.left -= chunk.len() as u64;
            if tag == crypto_secretstream::Tag::Final || self.left == 0 {
                if (tag == crypto_secretstream::Tag::Final) != (self.left == 0) {
                    return Err(std::io::Error::other("This backup part is cut short or damaged."));
                }
                self.done = true;
            }
            self.out = chunk;
            self.pos = 0;
        }
        let n = buf.len().min(self.out.len() - self.pos);
        buf[..n].copy_from_slice(&self.out[self.pos..self.pos + n]);
        self.pos += n;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    // Made by Home Assistant's own securetar library (see tools/make-test-backups.py); skipped when absent.
    fn names(file: &str, part: &str, pw: &str) -> anyhow::Result<Vec<String>> {
        Ok(super::list(Path::new(file), part, pw)?.into_iter().map(|e| e.name).collect())
    }
    #[test]
    fn reads_every_kind_of_backup() {
        if !Path::new("/tmp/rfm/backups/plain.tar").exists() {
            return;
        }
        let info = super::info(Path::new("/tmp/rfm/backups/protected_v3.tar")).unwrap();
        assert_eq!(info["protected"], true);
        assert!(info["parts"].as_array().unwrap().iter().any(|p| p["label"] == "Mosquitto broker"));
        assert!(names("/tmp/rfm/backups/plain.tar", "homeassistant.tar.gz", "").unwrap().contains(&"data/configuration.yaml".to_string()));
        for f in ["/tmp/rfm/backups/protected_v2.tar", "/tmp/rfm/backups/protected_v3.tar"] {
            assert!(names(f, "homeassistant.tar.gz", "").unwrap_err().is::<super::NeedsKey>(), "{f} asks for the key");
            let wrong = names(f, "homeassistant.tar.gz", "nope");
            assert!(wrong.as_ref().is_err_and(|e| e.is::<super::WrongKey>()), "{f} wrong key: {:?}", wrong.as_ref().err().map(|e| e.to_string()));
            let got = names(f, "homeassistant.tar.gz", "ABCD-1234-EFGH").unwrap();
            assert!(got.contains(&"data/automations.yaml".to_string()), "{f}: {got:?}");
            assert_eq!(names(f, "share.tar.gz", "ABCD-1234-EFGH").unwrap(), vec!["notes.txt"]);
        }
    }
}
