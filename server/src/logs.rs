//! The log viewer: the end of a log first, then new lines as they are written, and older ones when asked.
use crate::app::{App, User};
use crate::error::ApiResult;
use crate::settings::Level;
use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{Read, Seek, SeekFrom};
use std::sync::Arc;

const PIECE: u64 = 512 * 1024;
const NEW_PIECE: u64 = 2 * 1024 * 1024;

#[derive(Deserialize)]
pub struct LogQ {
    path: String,
    /// New lines after this place in the file.
    from: Option<u64>,
    /// Older lines, ending at this place.
    before: Option<u64>,
}

/// Which bytes to read, and whether the file began again (a log that was rolled over).
fn window(size: u64, from: Option<u64>, before: Option<u64>) -> (u64, u64, bool) {
    if let Some(b) = before {
        let b = b.min(size);
        return (b.saturating_sub(PIECE), b, false);
    }
    match from {
        Some(f) if f <= size => (f, size.min(f + NEW_PIECE), false),
        Some(_) => (size.saturating_sub(PIECE), size, true),
        None => (size.saturating_sub(PIECE), size, false),
    }
}

/// Whole lines only: a cut first line goes (unless it is the file's own start or a continuation),
/// and a cut last line waits for the next piece.
fn trim(bytes: &[u8], start: u64, end: u64, size: u64, continues: bool) -> (usize, usize) {
    let a = if start == 0 || continues { 0 } else { bytes.iter().position(|b| *b == b'\n').map(|i| i + 1).unwrap_or(0) };
    let z = if end >= size { bytes.len() } else { bytes.iter().rposition(|b| *b == b'\n').map(|i| i + 1).unwrap_or(bytes.len()) };
    (a, z.max(a))
}

pub async fn read(State(app): State<Arc<App>>, user: User, Query(q): Query<LogQ>) -> ApiResult<Json<Value>> {
    let r = app.check(&user, &q.path, Level::View)?;
    app.require_open(&user, &r)?;
    let v = tokio::task::spawn_blocking(move || -> std::io::Result<Value> {
        let mut f = std::fs::File::open(&r.full)?;
        let size = f.metadata()?.len();
        let (start, end, again) = window(size, q.from, q.before);
        let mut buf = Vec::new();
        f.seek(SeekFrom::Start(start))?;
        f.take(end - start).read_to_end(&mut buf)?;
        let end = start + buf.len() as u64;
        let (a, z) = trim(&buf, start, end, size, q.from.is_some() && !again);
        Ok(json!({
            "text": String::from_utf8_lossy(&buf[a..z]).replace('\0', ""),
            "start": start + a as u64, "end": start + z as u64, "size": size, "again": again,
        }))
    })
    .await
    .map_err(|_| crate::error::ApiError::internal("Reading stopped."))??;
    Ok(Json(v))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pieces_hold_whole_lines() {
        assert_eq!(window(100, None, None), (0, 100, false));
        assert_eq!(window(PIECE + 10, None, None), (10, PIECE + 10, false));
        assert_eq!(window(50, Some(80), None), (0, 50, true), "a log that began again");
        assert_eq!(window(100, Some(100), None), (100, 100, false));
        assert_eq!(window(100, None, Some(40)), (0, 40, false));
        assert_eq!(trim(b"cut\nwhole\n", 5, 15, 15, false), (4, 10));
        assert_eq!(trim(b"whole\ncu", 0, 8, 20, false), (0, 6));
        assert_eq!(trim(b"last line", 0, 9, 9, false), (0, 9));
    }
}
