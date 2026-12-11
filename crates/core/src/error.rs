use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("database error: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("XML error: {0}")]
    Xml(String),
    #[error("not a Rockbox device: {0}")]
    NotRockbox(String),
    #[error("{} folder(s) or file(s) couldn't be read, so nothing was changed. Check that the drive is connected and awake, then try again. First: {}", .0.len(), .0.first().map(String::as_str).unwrap_or(""))]
    Unreadable(Vec<String>),
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;
