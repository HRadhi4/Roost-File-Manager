//! Look inside, extract and make archives: ZIP, 7z, TAR (plain, .gz, .bz2), GZ and RAR (open only).
//! Extracting never writes outside the chosen folder, skips links, and stops before the drive fills.
use crate::app::{App, Resolved, User};
use crate::error::{ApiError, ApiResult};
use crate::jobs::Job;
use crate::settings::Level;
use crate::util;
use anyhow::{anyhow, bail, Result};
use axum::extract::State;
use axum::Json;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs::File;
use std::io::{BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

const MAX_ENTRIES: usize = 200_000;

#[derive(Serialize, Clone)]
pub struct ArcEntry {
    pub name: String,
    pub size: u64,
    pub dir: bool,
    pub encrypted: bool,
}

#[derive(PartialEq, Clone, Copy)]
enum Fmt {
    Zip,
    SevenZ,
    Rar,
    Tar,
    TarGz,
    TarBz2,
    Gz,
}

fn fmt_of(name: &str) -> Option<Fmt> {
    Some(match util::ext(name).as_str() {
        "zip" => Fmt::Zip,
        "7z" => Fmt::SevenZ,
        "rar" => Fmt::Rar,
        "tar" => Fmt::Tar,
        "tar.gz" | "tgz" => Fmt::TarGz,
        "tar.bz2" | "tbz2" => Fmt::TarBz2,
        "gz" => Fmt::Gz,
        _ => return None,
    })
}

/// A name from inside an archive, made safe: no leading slash, no "..", every part a plain name.
pub fn safe_rel(name: &str) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in name.replace('\\', "/").split('/') {
        match part {
            "" | "." => continue,
            ".." => return None,
            p => {
                crate::app::check_new_name(p).ok()?;
                out.push(p);
            }
        }
    }
    if out.as_os_str().is_empty() { None } else { Some(out) }
}

fn tar_reader(path: &Path, f: Fmt) -> Result<tar::Archive<Box<dyn Read>>> {
    let file = BufReader::new(File::open(path)?);
    let r: Box<dyn Read> = match f {
        Fmt::TarGz => Box::new(flate2::read::MultiGzDecoder::new(file)),
        Fmt::TarBz2 => Box::new(bzip2::read::MultiBzDecoder::new(file)),
        _ => Box::new(file),
    };
    Ok(tar::Archive::new(r))
}

pub fn list_entries(path: &Path, name: &str, password: &str) -> Result<Vec<ArcEntry>> {
    let f = fmt_of(name).ok_or_else(|| anyhow!("This kind of archive can't be opened."))?;
    let mut out = Vec::new();
    match f {
        Fmt::Zip => {
            let mut z = zip::ZipArchive::new(BufReader::new(File::open(path)?))?;
            for i in 0..z.len().min(MAX_ENTRIES) {
                let e = z.by_index_raw(i)?;
                let Ok(name) = e.name() else { continue }; // a name that can't be read is left out
                out.push(ArcEntry { name: name.into_owned(), size: e.size(), dir: e.is_dir(), encrypted: e.encrypted() });
            }
        }
        Fmt::SevenZ => {
            let pw = if password.is_empty() { sevenz_rust2::Password::empty() } else { sevenz_rust2::Password::from(password) };
            let r = sevenz_rust2::ArchiveReader::open(path, pw).map_err(|e| anyhow!("{e}"))?;
            for e in r.archive().files.iter().take(MAX_ENTRIES) {
                out.push(ArcEntry { name: e.name().to_string(), size: e.size(), dir: e.is_directory(), encrypted: false });
            }
        }
        Fmt::Rar => {
            let a = if password.is_empty() { unrar::Archive::new(path) } else { unrar::Archive::with_password(path, password) };
            for e in a.open_for_listing().map_err(|e| anyhow!("{e}"))?.take(MAX_ENTRIES) {
                let e = e.map_err(|e| anyhow!("{e}"))?;
                out.push(ArcEntry { name: e.filename.to_string_lossy().to_string(), size: e.unpacked_size, dir: e.is_directory(), encrypted: e.is_encrypted() });
            }
        }
        Fmt::Tar | Fmt::TarGz | Fmt::TarBz2 => {
            let mut a = tar_reader(path, f)?;
            for e in a.entries()?.take(MAX_ENTRIES) {
                let e = e?;
                let t = e.header().entry_type();
                out.push(ArcEntry { name: e.path()?.to_string_lossy().to_string(), size: e.size(), dir: t.is_dir(), encrypted: false });
            }
        }
        Fmt::Gz => {
            let stem = name.strip_suffix(".gz").or_else(|| name.strip_suffix(".GZ")).unwrap_or(name);
            out.push(ArcEntry { name: stem.to_string(), size: 0, dir: false, encrypted: false });
        }
    }
    Ok(out)
}

#[derive(Deserialize)]
pub struct ListQ {
    path: String,
    #[serde(default)]
    password: String,
    /// A part inside a Home Assistant backup (e.g. "homeassistant.tar.gz").
    #[serde(default)]
    part: String,
}

pub async fn list(State(app): State<Arc<App>>, user: User, Json(q): Json<ListQ>) -> ApiResult<Json<Value>> {
    let r = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &r)?;
    let (full, name, pw, part) = (r.full.clone(), r.name(), q.password.clone(), q.part.clone());
    let res = tokio::task::spawn_blocking(move || -> Result<(Vec<ArcEntry>, Option<Value>)> {
        if !part.is_empty() {
            return Ok((crate::backup::list(&full, &part, &pw)?, None));
        }
        // A Home Assistant backup shows its parts first, with names people know.
        let backup = if util::ext(&name) == "tar" { crate::backup::info(&full) } else { None };
        Ok((list_entries(&full, &name, &pw)?, backup))
    })
    .await
    .map_err(|_| ApiError::internal("Reading stopped."))?;
    let (entries, backup) = res.map_err(|e| {
        let s = e.to_string().to_lowercase();
        if e.is::<crate::backup::NeedsKey>() {
            ApiError::bad("This backup is protected. Enter its key to look inside.").with(json!({"needs_password": true, "backup": true}))
        } else if e.is::<crate::backup::WrongKey>() {
            ApiError::bad("That key doesn't open this backup.").with(json!({"needs_password": true, "backup": true}))
        } else if e.to_string().contains("can't be opened here") {
            ApiError::bad(e.to_string())
        } else if s.contains("password") || s.contains("encrypt") {
            ApiError::bad("This archive needs a password.").with(json!({"needs_password": true}))
        } else {
            ApiError::bad("This archive can't be read. It may be damaged.")
        }
    })?;
    let total: u64 = entries.iter().map(|e| e.size).sum();
    let files = entries.iter().filter(|e| !e.dir).count();
    let (free, _) = util::disk_space(r.full.parent().unwrap_or(&r.full));
    let has_links = false;
    Ok(Json(json!({
        "entries": entries, "total": total, "files": files, "free": free,
        "fits": free == 0 || total < free, "encrypted": entries.iter().any(|e| e.encrypted), "links": has_links,
        "truncated": entries.len() >= MAX_ENTRIES, "backup": backup,
    })))
}

/// Writes, but never more than the archive said it holds (a defence against "zip bombs") and
/// never more than the free space.
struct Limited<'a> {
    job: &'a Job,
    left: &'a mut u64,
}

pub(crate) fn write_limited(job: &Job, budget: &mut u64, mut r: impl Read, dst: &Path) -> Result<()> {
    let tmp = dst.with_file_name(format!(".rfm-part-{}", util::random_id(6)));
    let res = (|| -> Result<()> {
        let mut w = File::create(&tmp)?;
        let mut buf = vec![0u8; 256 * 1024];
        let lim = Limited { job, left: budget };
        loop {
            lim.job.checkpoint()?;
            let n = r.read(&mut buf)?;
            if n == 0 {
                break;
            }
            if n as u64 > *lim.left {
                bail!(crate::error::ApiError::bad("This archive unpacks to far more than it claims, so it was stopped for safety."));
            }
            *lim.left -= n as u64;
            w.write_all(&buf[..n])?;
            lim.job.add_done(n as u64);
        }
        w.sync_all()?;
        std::fs::rename(&tmp, dst)?;
        Ok(())
    })();
    if res.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    res
}

/// Where an entry goes. None = skip it (outside the folder, a link, or not chosen).
pub(crate) fn target_for(dest: &Resolved, name: &str, only: &Option<Vec<String>>) -> Option<PathBuf> {
    if let Some(sel) = only {
        let n = name.trim_end_matches('/');
        if !sel.iter().any(|s| {
            let s = s.trim_end_matches('/');
            n == s || n.starts_with(&format!("{s}/"))
        }) {
            return None;
        }
    }
    let rel = safe_rel(name)?;
    let t = dest.full.join(rel);
    crate::app::check_inside(&dest.root.path, &t).ok()?;
    Some(t)
}

pub(crate) fn prepare_file(t: &Path) -> Result<PathBuf> {
    let parent = t.parent().ok_or_else(|| anyhow!("bad path"))?;
    std::fs::create_dir_all(parent)?;
    let name = t.file_name().unwrap().to_string_lossy().to_string();
    Ok(if std::fs::symlink_metadata(t).is_ok() { util::free_name(parent, &name) } else { t.to_path_buf() })
}

pub fn extract(job: &Job, src: &Path, name: &str, dest: &Resolved, password: &str, only: Option<Vec<String>>) -> Result<u64> {
    let f = fmt_of(name).ok_or_else(|| anyhow!("This kind of archive can't be opened."))?;
    let entries = list_entries(src, name, password)?;
    let declared: u64 = entries.iter().map(|e| e.size).sum();
    let (free, _) = util::disk_space(&dest.full);
    if free > 0 && declared > free {
        bail!(crate::error::ApiError::bad("There isn't enough free space to unpack this."));
    }
    // Some formats don't state sizes (gz); allow up to the free space then.
    let mut budget = if declared == 0 || f == Fmt::Gz { free.max(1) } else { declared + declared / 20 + 1_048_576 };
    if free > 0 {
        budget = budget.min(free);
    }
    job.add_total(declared.max(1));
    let mut count = 0u64;
    match f {
        Fmt::Zip => {
            let mut z = zip::ZipArchive::new(BufReader::new(File::open(src)?))?;
            for i in 0..z.len().min(MAX_ENTRIES) {
                let mut e = if password.is_empty() { z.by_index(i)? } else { z.by_index_decrypt(i, password.as_bytes())? };
                if e.is_symlink() {
                    continue;
                }
                let Ok(ename) = e.name().map(|n| n.into_owned()) else { continue };
                let Some(t) = target_for(dest, &ename, &only) else { continue };
                if e.is_dir() {
                    std::fs::create_dir_all(&t)?;
                    continue;
                }
                job.set_current(&ename);
                let t = prepare_file(&t)?;
                write_limited(job, &mut budget, &mut e, &t)?;
                count += 1;
            }
        }
        Fmt::SevenZ => {
            let pw = if password.is_empty() { sevenz_rust2::Password::empty() } else { sevenz_rust2::Password::from(password) };
            let mut r = sevenz_rust2::ArchiveReader::open(src, pw).map_err(|e| anyhow!("{e}"))?;
            let mut err: Option<anyhow::Error> = None;
            r.for_each_entries(|e, rd| {
                if err.is_some() {
                    return Ok(false);
                }
                let Some(t) = target_for(dest, e.name(), &only) else { return Ok(true) };
                if e.is_directory() {
                    let _ = std::fs::create_dir_all(&t);
                    return Ok(true);
                }
                job.set_current(e.name());
                let res = prepare_file(&t).and_then(|t| write_limited(job, &mut budget, rd, &t));
                match res {
                    Ok(()) => count += 1,
                    Err(x) => {
                        err = Some(x);
                        return Ok(false);
                    }
                }
                Ok(true)
            })
            .map_err(|e| anyhow!("{e}"))?;
            if let Some(e) = err {
                return Err(e);
            }
        }
        Fmt::Rar => {
            let a = if password.is_empty() { unrar::Archive::new(src) } else { unrar::Archive::with_password(src, password) };
            let mut open = a.open_for_processing().map_err(|e| anyhow!("{e}"))?;
            while let Some(h) = open.read_header().map_err(|e| anyhow!("{e}"))? {
                job.checkpoint()?;
                let e = h.entry();
                let name = e.filename.to_string_lossy().to_string();
                let tgt = if e.is_directory() { None } else { target_for(dest, &name, &only) };
                if e.is_directory() {
                    if let Some(t) = target_for(dest, &name, &only) {
                        std::fs::create_dir_all(&t)?;
                    }
                }
                open = match tgt {
                    Some(t) if e.unpacked_size <= budget => {
                        job.set_current(&name);
                        let t = prepare_file(&t)?;
                        let next = h.extract_to(&t).map_err(|e| anyhow!("{e}"))?;
                        // The RAR library can make links and hard links itself; like the other
                        // formats, links are never unpacked, so anything that isn't a plain new file goes.
                        if let Ok(m) = std::fs::symlink_metadata(&t) {
                            if !m.file_type().is_file() || std::os::unix::fs::MetadataExt::nlink(&m) > 1 {
                                let _ = std::fs::remove_file(&t);
                                open = next;
                                continue;
                            }
                        }
                        let got = std::fs::metadata(&t).map(|m| m.len()).unwrap_or(0);
                        if got > budget {
                            let _ = std::fs::remove_file(&t);
                            bail!(crate::error::ApiError::bad("This archive unpacks to far more than it claims, so it was stopped for safety."));
                        }
                        budget -= got;
                        job.add_done(got);
                        count += 1;
                        next
                    }
                    Some(_) => bail!(crate::error::ApiError::bad("There isn't enough free space to unpack this.")),
                    None => h.skip().map_err(|e| anyhow!("{e}"))?,
                };
            }
        }
        Fmt::Tar | Fmt::TarGz | Fmt::TarBz2 => {
            let mut a = tar_reader(src, f)?;
            for e in a.entries()? {
                let mut e = e?;
                let t = e.header().entry_type();
                let name = e.path()?.to_string_lossy().to_string();
                if !(t.is_file() || t.is_dir()) {
                    continue; // links and devices are never unpacked
                }
                let Some(tg) = target_for(dest, &name, &only) else { continue };
                if t.is_dir() {
                    std::fs::create_dir_all(&tg)?;
                    continue;
                }
                job.set_current(&name);
                let tg = prepare_file(&tg)?;
                write_limited(job, &mut budget, &mut e, &tg)?;
                count += 1;
            }
        }
        Fmt::Gz => {
            let stem = name.strip_suffix(".gz").or_else(|| name.strip_suffix(".GZ")).unwrap_or(name).to_string();
            let Some(t) = target_for(dest, &stem, &None) else { bail!("bad name") };
            let t = prepare_file(&t)?;
            write_limited(job, &mut budget, flate2::read::MultiGzDecoder::new(BufReader::new(File::open(src)?)), &t)?;
            count = 1;
        }
    }
    Ok(count)
}

/// Take a single file out, to look at it.
pub fn take_one(job: &Job, src: &Path, name: &str, dest: &Resolved, password: &str, entry: &str) -> Result<()> {
    let size = list_entries(src, name, password)?.iter().find(|e| e.name == entry && !e.dir).map(|e| e.size);
    let Some(size) = size else { bail!(ApiError::not_found("That file isn't there any more.")) };
    if size > crate::peek::MAX {
        bail!(ApiError::bad("This file is too big to open from here. Copy it to a folder first."));
    }
    extract(job, src, name, dest, password, Some(vec![entry.to_string()]))?;
    Ok(())
}

#[derive(Deserialize)]
pub struct ExtractQ {
    path: String,
    dest: String,
    #[serde(default)]
    password: String,
    #[serde(default)]
    entries: Option<Vec<String>>,
    #[serde(default)]
    part: String,
    /// Put everything in a new folder named after the archive.
    #[serde(default)]
    new_folder: bool,
}

pub async fn extract_job(State(app): State<Arc<App>>, user: User, Json(q): Json<ExtractQ>) -> ApiResult<Json<Value>> {
    let src = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &src)?;
    let mut dest = app.check(&user, &q.dest, Level::Upload)?;
    if q.new_folder {
        let base = src.name();
        let stem = ["tar.gz", "tar.bz2", "tgz", "zip", "7z", "rar", "tar", "gz"]
            .iter()
            .find_map(|e| base.to_lowercase().strip_suffix(&format!(".{e}")).map(|s| base[..s.len()].to_string()))
            .unwrap_or(base.clone());
        let folder = util::free_name(&dest.full, &stem);
        std::fs::create_dir(&folder)?;
        let fname = folder.file_name().unwrap().to_string_lossy().to_string();
        dest = app.check(&user, &format!("{}/{}", dest.vpath(), fname), Level::Upload)?;
    }
    let title = format!("Extracting {}", src.name());
    let (pw, only, d2, part) = (q.password.clone(), q.entries.clone(), dest.clone(), q.part.clone());
    let job = app.jobs.start("extract", &user.id, &title, move |job| {
        let n = if part.is_empty() { extract(job, &src.full, &src.name(), &d2, &pw, only)? } else { crate::backup::extract(job, &src.full, &part, &pw, &d2, only)? };
        Ok(Some(json!({"files": n, "dest": d2.vpath()})))
    });
    app.log(&user, "extract", &q.path, &dest.vpath());
    Ok(Json(json!({"job": job.id, "dest": dest.vpath()})))
}

/// Add a file or folder tree into a ZIP. `keep` decides on each file by its path.
pub fn zip_tree(app: &App, src: &Resolved, out: &Path, password: Option<&str>, keep: &dyn Fn(&str) -> bool) -> Result<()> {
    let _ = app;
    let mut z = zip::ZipWriter::new(File::create(out)?);
    add_to_zip(&mut z, src, password, keep, None)?;
    z.finish()?;
    Ok(())
}

fn add_to_zip(z: &mut zip::ZipWriter<File>, src: &Resolved, password: Option<&str>, keep: &dyn Fn(&str) -> bool, job: Option<&Job>) -> Result<()> {
    let base = src.full.parent().map(Path::to_path_buf).unwrap_or_default();
    fn opts(pw: Option<&str>) -> zip::write::FileOptions<'_, '_, ()> {
        let o = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
        match pw {
            Some(p) if !p.is_empty() => o.with_aes_encryption(zip::AesMode::Aes256, p),
            _ => o,
        }
    }
    for e in walkdir::WalkDir::new(&src.full).follow_links(false) {
        let e = e?;
        if let Some(j) = job {
            j.checkpoint()?;
        }
        let rel = e.path().strip_prefix(&base)?.to_string_lossy().replace('\\', "/");
        let vpath = format!("{}/{}", src.parent_vpath().unwrap_or_else(|| src.root.id.clone()), rel);
        if e.file_type().is_dir() {
            z.add_directory(format!("{rel}/"), opts(password))?;
        } else if e.file_type().is_file() {
            if !keep(&vpath) {
                continue;
            }
            if let Some(j) = job {
                j.set_current(&rel);
            }
            z.start_file(rel, opts(password))?;
            let mut f = File::open(e.path())?;
            let n = std::io::copy(&mut f, z)?;
            if let Some(j) = job {
                j.add_done(n);
            }
        }
    }
    Ok(())
}

#[derive(Deserialize)]
pub struct CreateQ {
    paths: Vec<String>,
    dest: String,
    name: String,
    /// "zip", "7z" or "tar.gz"
    #[serde(default = "zipf")]
    format: String,
    #[serde(default)]
    password: String,
}
fn zipf() -> String { "zip".into() }

pub async fn create_job(State(app): State<Arc<App>>, user: User, Json(q): Json<CreateQ>) -> ApiResult<Json<Value>> {
    let ext = match q.format.as_str() {
        "zip" => "zip",
        "7z" => "7z",
        "tar.gz" => "tar.gz",
        _ => return Err(ApiError::bad("Choose ZIP, 7z or TAR.GZ.")),
    };
    let mut name = q.name.trim().to_string();
    if !name.to_lowercase().ends_with(&format!(".{ext}")) {
        name = format!("{name}.{ext}");
    }
    crate::app::check_new_name(&name)?;
    let dest = app.check(&user, &q.dest, Level::Upload)?;
    let mut srcs = Vec::new();
    for p in &q.paths {
        let r = app.check(&user, p, Level::View)?;
        app.require_open(&user, &r)?;
        srcs.push(r);
    }
    if srcs.is_empty() {
        return Err(ApiError::bad("Choose what to put in the archive."));
    }
    let out = util::free_name(&dest.full, &name);
    let out_v = format!("{}/{}", dest.vpath(), out.file_name().unwrap().to_string_lossy());
    let (pw, fmt, app2, out2, who) = (q.password.clone(), q.format.clone(), app.clone(), out.clone(), user.clone());
    let job = app.jobs.start("archive", &user.id, &format!("Making {name}"), move |job| {
        for s in &srcs {
            job.add_total(util::tree_size(&s.full).0.max(1));
        }
        // Inside an archive a protected file would lose its protection, so it goes in only when
        // this person opened it just now (as with downloads). Automations never.
        let keep = |v: &str| !app2.path_is_protected(v) || (who.id != "automation" && app2.is_unlocked(&who, v));
        let tmp = out2.with_file_name(format!(".rfm-part-{}", util::random_id(6)));
        let res = (|| -> Result<()> {
            match fmt.as_str() {
                "zip" => {
                    let mut z = zip::ZipWriter::new(File::create(&tmp)?);
                    for s in &srcs {
                        add_to_zip(&mut z, s, Some(&pw), &keep, Some(job))?;
                    }
                    z.finish()?;
                }
                "7z" => {
                    let mut w = sevenz_rust2::ArchiveWriter::create(&tmp).map_err(|e| anyhow!("{e}"))?;
                    if !pw.is_empty() {
                        w.set_content_methods(vec![
                            sevenz_rust2::encoder_options::AesEncoderOptions::new(sevenz_rust2::Password::from(pw.as_str())).into(),
                            sevenz_rust2::EncoderMethod::LZMA2.into(),
                        ]);
                        w.set_encrypt_header(true);
                    }
                    for s in &srcs {
                        let base = s.full.parent().unwrap().to_path_buf();
                        for e in walkdir::WalkDir::new(&s.full).follow_links(false) {
                            let e = e?;
                            job.checkpoint()?;
                            let rel = e.path().strip_prefix(&base)?.to_string_lossy().to_string();
                            let v = format!("{}/{}", s.parent_vpath().unwrap_or_default(), rel);
                            if e.file_type().is_dir() {
                                w.push_archive_entry::<File>(sevenz_rust2::ArchiveEntry::new_directory(&rel), None).map_err(|e| anyhow!("{e}"))?;
                            } else if e.file_type().is_file() && keep(&v) {
                                job.set_current(&rel);
                                let size = e.metadata()?.len();
                                w.push_archive_entry(sevenz_rust2::ArchiveEntry::from_path(e.path(), rel), Some(File::open(e.path())?)).map_err(|e| anyhow!("{e}"))?;
                                job.add_done(size);
                            }
                        }
                    }
                    w.finish()?;
                }
                _ => {
                    let gz = flate2::write::GzEncoder::new(File::create(&tmp)?, flate2::Compression::default());
                    let mut t = tar::Builder::new(gz);
                    t.follow_symlinks(false);
                    for s in &srcs {
                        let base = s.full.parent().unwrap().to_path_buf();
                        for e in walkdir::WalkDir::new(&s.full).follow_links(false) {
                            let e = e?;
                            job.checkpoint()?;
                            let rel = e.path().strip_prefix(&base)?.to_path_buf();
                            let v = format!("{}/{}", s.parent_vpath().unwrap_or_default(), rel.to_string_lossy());
                            if e.file_type().is_dir() {
                                t.append_dir(&rel, e.path())?;
                            } else if e.file_type().is_file() && keep(&v) {
                                job.set_current(&rel.to_string_lossy());
                                t.append_path_with_name(e.path(), &rel)?;
                                job.add_done(e.metadata()?.len());
                            }
                        }
                    }
                    t.into_inner()?.finish()?;
                }
            }
            std::fs::rename(&tmp, &out2)?;
            Ok(())
        })();
        if res.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        res?;
        Ok(Some(json!({"path": out_v})))
    });
    app.log(&user, "make archive", &q.paths.join(", "), &name);
    Ok(Json(json!({"job": job.id})))
}

#[cfg(test)]
mod tests {
    use super::safe_rel;
    #[test]
    fn archive_names_stay_inside() {
        assert!(safe_rel("../evil.txt").is_none());
        assert!(safe_rel("a/../../evil.txt").is_none());
        assert!(safe_rel("..\\evil.txt").is_none());
        assert_eq!(safe_rel("/etc/passwd").unwrap(), std::path::PathBuf::from("etc/passwd"));
        assert_eq!(safe_rel("./config/a.yaml").unwrap(), std::path::PathBuf::from("config/a.yaml"));
        assert!(safe_rel("").is_none());
    }
}
