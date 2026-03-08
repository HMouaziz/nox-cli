#[derive(Debug, thiserror::Error)]
pub enum SecretsError {
    #[error("config file not found: {0}")]
    MissingConfig(String),
    #[error("invalid config: {0}")]
    InvalidConfig(String),
    #[error("absolute path rejected: {0}")]
    AbsolutePathRejected(String),
    #[error("path escapes repo root: {0}")]
    PathEscape(String),
    #[error("non-utf8 path rejected: {0}")]
    NonUtf8Path(String),
    #[error("symlink detected: {0}")]
    SymlinkDetected(String),
    #[error("conflict detected: {0}")]
    ConflictDetected(String),
}
