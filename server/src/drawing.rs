//! Full DWG drawings: GNU LibreDWG's `dwg2dxf` turns them into DXF, which the viewer shows with
//! layers and measuring. The converter is a separate program (GPL), run with tight limits: its own
//! empty folder, no other files, a time, memory and size cap, and, when started as root, as nobody.
//! Results are kept so a drawing is converted only once per change.
use crate::app::{App, User};
use crate::error::{ApiError, ApiResult};
use crate::settings::Level;
use crate::util;
use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{header, StatusCode};
use axum::response::Response;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

const MAX_DWG: u64 = 100_000_000;
const MAX_DXF: u64 = 400_000_000;

fn converter() -> Option<PathBuf> {
    let p = std::env::var("RFM_DWG2DXF").map(PathBuf::from).unwrap_or_else(|_| PathBuf::from("/usr/local/bin/dwg2dxf"));
    p.is_file().then_some(p)
}

/// The DXF text of a DWG drawing.
pub async fn dwg_dxf(State(app): State<Arc<App>>, user: User, Query(q): Query<crate::fsops::PathQ>) -> ApiResult<Response> {
    let r = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &r)?;
    let Some(bin) = converter() else {
        return Err(ApiError::new(StatusCode::NOT_IMPLEMENTED, "Full DWG drawings can't be shown here."));
    };
    let meta = std::fs::metadata(&r.full)?;
    if !meta.is_file() {
        return Err(ApiError::bad("That is a folder."));
    }
    if meta.len() > MAX_DWG {
        return Err(ApiError::bad("Too big for a preview."));
    }
    // One converted copy per file and change.
    let key = blake3::hash(format!("{}|{}|{}", r.vpath(), meta.len(), util::mtime(&meta)).as_bytes()).to_hex().to_string();
    let cache = app.data("drawings");
    let out = cache.join(format!("{}.dxf", &key[..32]));
    if !out.is_file() {
        // One conversion at a time (held until it ends); whoever waited finds the result ready.
        static ONE: std::sync::OnceLock<tokio::sync::Semaphore> = std::sync::OnceLock::new();
        let _turn = ONE.get_or_init(|| tokio::sync::Semaphore::new(1)).acquire().await.map_err(|_| ApiError::internal("Reading stopped."))?;
        if !out.is_file() {
            let (src, out2, cache2) = (r.full.clone(), out.clone(), cache.clone());
            tokio::task::spawn_blocking(move || convert(&bin, &src, &out2, &cache2))
                .await
                .map_err(|_| ApiError::internal("Reading stopped."))??;
        }
    }
    let file = tokio::fs::File::open(&out).await?;
    let len = file.metadata().await?.len();
    let mut res = Response::new(Body::from_stream(tokio_util::io::ReaderStream::new(file)));
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, "text/plain; charset=utf-8".parse().unwrap());
    h.insert(header::CONTENT_LENGTH, len.into());
    Ok(res)
}

fn convert(bin: &Path, src: &Path, out: &Path, cache: &Path) -> ApiResult<()> {
    std::fs::create_dir_all(cache)?;
    // Keep the cache small: drop conversions older than 30 days.
    if let Ok(rd) = std::fs::read_dir(cache) {
        for e in rd.flatten() {
            if e.metadata().and_then(|m| m.modified()).map(|t| t.elapsed().unwrap_or_default() > Duration::from_secs(30 * 86400)).unwrap_or(false) {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
    // A work folder with only a copy of the drawing in it, in the system's temporary folder so the
    // converter can reach it without reaching the App's own storage.
    let work = std::env::temp_dir().join(format!("rfm-dwg-{}", util::random_id(8)));
    std::fs::create_dir(&work)?;
    let result = (|| -> ApiResult<()> {
        use std::os::unix::fs::PermissionsExt;
        let input = work.join("in.dwg");
        std::fs::copy(src, &input)?;
        std::fs::set_permissions(&input, std::fs::Permissions::from_mode(0o644))?;
        std::fs::set_permissions(&work, std::fs::Permissions::from_mode(0o777))?;
        let output = work.join("out.dxf");
        let mut cmd = Command::new(bin);
        cmd.arg("-y").arg("-o").arg(&output).arg(&input).current_dir(&work).env_clear().env("PATH", "/usr/bin:/bin");
        cmd.stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        unsafe {
            use std::os::unix::process::CommandExt;
            cmd.pre_exec(|| {
                let lim = |res, v: u64| {
                    let l = libc::rlimit { rlim_cur: v as libc::rlim_t, rlim_max: v as libc::rlim_t };
                    libc::setrlimit(res, &l);
                };
                lim(libc::RLIMIT_CPU, 60);
                lim(libc::RLIMIT_AS, 2_000_000_000);
                lim(libc::RLIMIT_FSIZE, MAX_DXF);
                lim(libc::RLIMIT_NOFILE, 32);
                lim(libc::RLIMIT_NPROC, 64);
                lim(libc::RLIMIT_CORE, 0);
                // Started as root (as in the App's container): drop to nobody.
                if libc::geteuid() == 0 {
                    libc::setgroups(0, std::ptr::null());
                    if libc::setgid(65534) != 0 || libc::setuid(65534) != 0 {
                        return Err(std::io::Error::last_os_error());
                    }
                }
                Ok(())
            });
        }
        let mut child = cmd.spawn().map_err(|_| ApiError::internal("Full DWG drawings can't be shown here."))?;
        let started = Instant::now();
        let status = loop {
            if let Some(s) = child.try_wait()? {
                break Some(s);
            }
            if started.elapsed() > Duration::from_secs(90) {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            std::thread::sleep(Duration::from_millis(100));
        };
        // dwg2dxf can report small problems yet still write a good file, so the file decides.
        let ok = std::fs::metadata(&output).map(|m| m.len() > 0).unwrap_or(false);
        if status.is_none() || !ok {
            return Err(ApiError::bad("This drawing can't be read. It may be damaged or from a newer AutoCAD."));
        }
        std::fs::rename(&output, out).or_else(|_| std::fs::copy(&output, out).map(|_| ()))?;
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}
