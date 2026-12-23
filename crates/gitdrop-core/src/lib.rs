// SPDX-License-Identifier: Apache-2.0
//! GitDrop core: workspace path confinement, safe file operations, project
//! detection and the local SQLite store.

pub mod fsops;
pub mod paths;
pub mod project;
pub mod store;

pub use paths::Workspace;

use serde::Serialize;

/// Error type shared by the core crate. Serialized as a plain message so it
/// can cross the Tauri boundary.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("path escapes the workspace: {0}")]
    PathEscape(String),
    #[error("invalid name: {0}")]
    InvalidName(String),
    #[error("already exists: {0}")]
    AlreadyExists(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("file changed on disk since it was opened: {0}")]
    Conflict(String),
    #[error("{0}")]
    Other(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Db(#[from] rusqlite::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
}

impl Serialize for Error {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&gitdrop_security::redact(&self.to_string()))
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Milliseconds since the Unix epoch.
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}
