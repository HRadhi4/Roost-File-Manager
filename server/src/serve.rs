//! Sending a file to the browser: whole or in parts (so videos can jump), safely labelled.
use crate::error::ApiResult;
use axum::body::Body;
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::Response;
use std::io::SeekFrom;
use std::path::Path;
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio_util::io::ReaderStream;

/// The type the browser is told. Anything that could run code on our page is sent as plain text,
/// except SVG pictures, which are locked in a sandbox so their scripts can never run.
pub fn safe_type(name: &str) -> (String, bool) {
    let e = crate::util::ext(name);
    match e.as_str() {
        "html" | "htm" | "xhtml" | "xml" | "js" | "mjs" | "css" | "php" | "shtml" | "xht" | "mht" | "mhtml" => ("text/plain; charset=utf-8".into(), false),
        "svg" => ("image/svg+xml".into(), true),
        _ => {
            let m = mime_guess::from_path(name).first_or_octet_stream();
            let s = m.essence_str().to_string();
            if s.starts_with("text/") {
                ("text/plain; charset=utf-8".into(), false)
            } else {
                (s, false)
            }
        }
    }
}

pub fn disposition(name: &str, attachment: bool) -> String {
    let ascii: String = name.chars().map(|c| if c.is_ascii_graphic() || c == ' ' { if c == '"' || c == '\\' { '_' } else { c } } else { '_' }).collect();
    format!(
        "{}; filename=\"{}\"; filename*=UTF-8''{}",
        if attachment { "attachment" } else { "inline" },
        ascii,
        urlencoding::encode(name)
    )
}

pub async fn file(path: &Path, name: &str, attachment: bool, req: &HeaderMap) -> ApiResult<Response> {
    let mut f = tokio::fs::File::open(path).await?;
    let len = f.metadata().await?.len();
    let (ctype, sandbox) = safe_type(name);
    let mut status = StatusCode::OK;
    let (mut start, mut end) = (0u64, len.saturating_sub(1));
    if let Some(r) = req.get(header::RANGE).and_then(|v| v.to_str().ok()).and_then(|v| v.strip_prefix("bytes=")) {
        if let Some((a, b)) = r.split(',').next().and_then(|x| x.split_once('-')) {
            let (s, e) = match (a.trim().parse::<u64>().ok(), b.trim().parse::<u64>().ok()) {
                (Some(s), Some(e)) => (s, e.min(end)),
                (Some(s), None) => (s, end),
                (None, Some(n)) => (len.saturating_sub(n), end),
                _ => (0, end),
            };
            if s > e || s >= len {
                let mut res = Response::new(Body::empty());
                *res.status_mut() = StatusCode::RANGE_NOT_SATISFIABLE;
                res.headers_mut().insert(header::CONTENT_RANGE, format!("bytes */{len}").parse().unwrap());
                return Ok(res);
            }
            start = s;
            end = e;
            status = StatusCode::PARTIAL_CONTENT;
        }
    }
    f.seek(SeekFrom::Start(start)).await?;
    let take = if len == 0 { 0 } else { end - start + 1 };
    let body = Body::from_stream(ReaderStream::with_capacity(f.take(take), 256 * 1024));
    let mut res = Response::new(body);
    *res.status_mut() = status;
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_str(&ctype).unwrap());
    h.insert(header::CONTENT_LENGTH, take.into());
    h.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("private, no-cache"));
    if let Ok(v) = HeaderValue::from_str(&disposition(name, attachment)) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    if status == StatusCode::PARTIAL_CONTENT {
        h.insert(header::CONTENT_RANGE, format!("bytes {start}-{end}/{len}").parse().unwrap());
    }
    // A file never runs as part of our page.
    let csp = if sandbox {
        "sandbox; default-src 'none'; style-src 'unsafe-inline'; img-src data:"
    } else {
        "sandbox; default-src 'none'"
    };
    h.insert("content-security-policy", HeaderValue::from_static(csp));
    Ok(res)
}

#[cfg(test)]
mod tests {
    use super::safe_type;
    #[test]
    fn nothing_runs_on_our_page() {
        for n in ["a.html", "a.htm", "a.xhtml", "a.js", "a.xml", "a.css", "a.mht"] {
            assert!(safe_type(n).0.starts_with("text/plain"), "{n}");
        }
        assert_eq!(safe_type("logo.svg"), ("image/svg+xml".to_string(), true));
        assert_eq!(safe_type("a.png").0, "image/png");
    }
}
