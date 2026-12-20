//! Errors that reach the screen in plain words.
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub msg: String,
    pub extra: Option<serde_json::Value>,
}

pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    pub fn new(status: StatusCode, msg: impl Into<String>) -> Self {
        ApiError { status, msg: msg.into(), extra: None }
    }
    pub fn bad(msg: impl Into<String>) -> Self { Self::new(StatusCode::BAD_REQUEST, msg) }
    pub fn forbidden(msg: impl Into<String>) -> Self { Self::new(StatusCode::FORBIDDEN, msg) }
    pub fn not_found(msg: impl Into<String>) -> Self { Self::new(StatusCode::NOT_FOUND, msg) }
    pub fn conflict(msg: impl Into<String>) -> Self { Self::new(StatusCode::CONFLICT, msg) }
    pub fn locked(msg: impl Into<String>) -> Self { Self::new(StatusCode::LOCKED, msg) }
    pub fn internal(msg: impl Into<String>) -> Self { Self::new(StatusCode::INTERNAL_SERVER_ERROR, msg) }
    pub fn with(mut self, extra: serde_json::Value) -> Self { self.extra = Some(extra); self }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let mut body = serde_json::json!({ "error": self.msg });
        if let (Some(extra), Some(obj)) = (self.extra, body.as_object_mut()) {
            obj.insert("details".into(), extra);
        }
        (self.status, Json(body)).into_response()
    }
}

impl From<std::io::Error> for ApiError {
    fn from(e: std::io::Error) -> Self {
        use std::io::ErrorKind::*;
        match e.kind() {
            NotFound => Self::not_found("That file or folder is no longer there."),
            PermissionDenied => Self::forbidden("The system does not allow changing this."),
            AlreadyExists => Self::conflict("Something with that name is already there."),
            StorageFull => Self::internal("The drive is full."),
            ReadOnlyFilesystem => Self::forbidden("This place is read-only."),
            DirectoryNotEmpty => Self::conflict("That folder is not empty."),
            _ => {
                tracing::warn!("io error: {e}");
                Self::internal("Something went wrong while working with the file.")
            }
        }
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        if let Some(io) = e.downcast_ref::<std::io::Error>() {
            return std::io::Error::new(io.kind(), io.to_string()).into();
        }
        if let Some(api) = e.downcast_ref::<ApiError>() {
            return ApiError { status: api.status, msg: api.msg.clone(), extra: api.extra.clone() };
        }
        tracing::warn!("error: {e:#}");
        Self::internal(e.to_string())
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { f.write_str(&self.msg) }
}
impl std::error::Error for ApiError {}
