use std::path::PathBuf;

/// Unified error type for the launcher backend.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),
    #[error("invalid data: {0}")]
    Json(#[from] serde_json::Error),
    #[error("http error: {0}")]
    Http(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("unsafe path: {0}")]
    UnsafePath(String),
    #[error("not found: {0}")]
    NotFound(String),
    #[error("already exists: {0}")]
    Conflict(String),
    #[error("integrity check failed: {0}")]
    Integrity(String),
    #[error("operation cancelled")]
    Cancelled,
    #[error("archive rejected: {0}")]
    Archive(String),
    #[error("unsupported: {0}")]
    Unsupported(String),
    #[error("process failed: {0}")]
    Process(String),
    #[error("{0}")]
    Other(String),
}

impl Error {
    pub fn invalid(msg: impl Into<String>) -> Self {
        Self::InvalidInput(msg.into())
    }
    pub fn http(msg: impl Into<String>) -> Self {
        Self::Http(msg.into())
    }
    pub fn other(msg: impl Into<String>) -> Self {
        Self::Other(msg.into())
    }
    /// Stable machine-readable code used by IPC/CLI layers.
    pub fn code(&self) -> &'static str {
        match self {
            Self::Io(_) => "io",
            Self::Database(_) => "database",
            Self::Json(_) => "json",
            Self::Http(_) => "http",
            Self::InvalidInput(_) => "invalid_input",
            Self::UnsafePath(_) => "unsafe_path",
            Self::NotFound(_) => "not_found",
            Self::Conflict(_) => "conflict",
            Self::Integrity(_) => "integrity",
            Self::Cancelled => "cancelled",
            Self::Archive(_) => "archive",
            Self::Unsupported(_) => "unsupported",
            Self::Process(_) => "process",
            Self::Other(_) => "other",
        }
    }
}

impl From<reqwest::Error> for Error {
    fn from(value: reqwest::Error) -> Self {
        Self::Http(value.to_string())
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(value: zip::result::ZipError) -> Self {
        Self::Archive(value.to_string())
    }
}

impl From<tokio::task::JoinError> for Error {
    fn from(value: tokio::task::JoinError) -> Self {
        Self::Other(format!("background task failed: {value}"))
    }
}

impl From<PathBuf> for Error {
    fn from(value: PathBuf) -> Self {
        Self::NotFound(value.display().to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
