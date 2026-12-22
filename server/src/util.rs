//! Little helpers used everywhere.
use rand::RngCore;
use std::path::{Path, PathBuf};

/// "12.5 MB" style sizes for messages.
pub fn human(n: u64) -> String {
    let u = ["bytes", "KB", "MB", "GB", "TB"];
    let mut f = n as f64;
    let mut i = 0;
    while f >= 1000.0 && i < 4 {
        f /= 1000.0;
        i += 1;
    }
    if i == 0 { format!("{n} bytes") } else { format!("{f:.1} {}", u[i]) }
}

pub fn random_id(bytes: usize) -> String {
    use base64::Engine;
    let mut b = vec![0u8; bytes];
    rand::rngs::OsRng.fill_bytes(&mut b);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(b)
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub fn mtime(m: &std::fs::Metadata) -> i64 {
    m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub fn ext(name: &str) -> String {
    let lower = name.to_lowercase();
    for multi in ["tar.gz", "tar.bz2", "tar.xz", "tar.zst"] {
        if lower.ends_with(&format!(".{multi}")) {
            return multi.into();
        }
    }
    Path::new(&lower).extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default()
}

/// What kind of file this is, for its icon and which viewer opens it.
pub fn kind_of(name: &str, is_dir: bool) -> &'static str {
    if is_dir {
        return "folder";
    }
    match ext(name).as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "avif" | "heic" | "ico" => "image",
        "svg" => "svg",
        "mp4" | "m4v" | "mov" | "mkv" | "webm" | "avi" | "mpg" | "mpeg" | "3gp" | "wmv" | "flv" | "m2ts" | "mts" | "vob" | "ogv" | "asf" | "divx" | "rmvb" | "f4v" => "video",
        "mp3" | "wav" | "ogg" | "oga" | "flac" | "m4a" | "aac" | "opus" | "wma" => "sound",
        "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "tar.gz" | "bz2" | "tar.bz2" | "xz" | "tar.xz" | "zst" | "tar.zst" => "zip",
        "pdf" => "pdf",
        "docx" | "docm" | "xlsx" | "xlsm" | "pptx" | "pptm" | "csv" | "tsv" => "office",
        "dwg" | "dxf" | "dwf" => "drawing",
        "yaml" | "yml" | "json" | "js" | "mjs" | "ts" | "py" | "sh" | "bash" | "conf" | "cfg" | "ini" | "toml" | "xml" | "html"
        | "htm" | "css" | "scss" | "jinja" | "j2" | "sql" | "rs" | "go" | "c" | "h" | "cpp" | "java" | "kt" | "lua" | "php"
        | "rb" | "dockerfile" | "env" | "properties" => "code",
        _ => "file",
    }
}

/// Files that open in the text editor.
pub fn is_text(name: &str) -> bool {
    let k = kind_of(name, false);
    if k == "code" || k == "svg" {
        return true;
    }
    matches!(
        ext(name).as_str(),
        "txt" | "md" | "markdown" | "csv" | "tsv" | "log" | "rst" | "gitignore" | "service" | "rules" | "list" | "srt" | "vtt" | "nfo" | ""
    )
}

/// "Report.pdf" → "Report (2).pdf" until the name is free.
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if std::fs::symlink_metadata(&first).is_err() {
        return first;
    }
    let (stem, ext) = match name.rfind('.') {
        Some(i) if i > 0 => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    for n in 2..10_000 {
        let p = dir.join(format!("{stem} ({n}){ext}"));
        if std::fs::symlink_metadata(&p).is_err() {
            return p;
        }
    }
    dir.join(format!("{stem} ({}){ext}", random_id(4)))
}

/// Free and total space of the drive holding a path.
pub fn disk_space(p: &Path) -> (u64, u64) {
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    let Ok(c) = CString::new(p.as_os_str().as_bytes()) else { return (0, 0) };
    let mut s: libc::statvfs = unsafe { std::mem::zeroed() };
    if unsafe { libc::statvfs(c.as_ptr(), &mut s) } != 0 {
        return (0, 0);
    }
    let bs = s.f_frsize as u64;
    (s.f_bavail as u64 * bs, s.f_blocks as u64 * bs)
}

/// Size of a file, or of everything inside a folder (links are not followed).
pub fn tree_size(p: &Path) -> (u64, u64) {
    let mut bytes = 0;
    let mut files = 0;
    for e in walkdir::WalkDir::new(p).follow_links(false).into_iter().flatten() {
        if e.file_type().is_file() {
            bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
            files += 1;
        }
    }
    (bytes, files)
}

/// "2026-12-20" for a time in seconds (UTC), without a date library.
pub fn ymd(secs: i64) -> String {
    // Days to a civil date (Howard Hinnant's method).
    let z = secs.div_euclid(86400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{y:04}-{m:02}-{d:02}")
}

#[cfg(test)]
mod date_tests {
    #[test]
    fn ymd() {
        assert_eq!(super::ymd(0), "1970-01-01");
        assert_eq!(super::ymd(951_782_400), "2000-02-29");
        assert_eq!(super::ymd(1_797_763_669), "2026-12-20");
    }
}
