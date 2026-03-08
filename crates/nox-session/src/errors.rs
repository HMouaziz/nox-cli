use thiserror::Error;

#[derive(Debug, Error)]
pub enum SessionError {
    #[error("missing config: {0}")]
    MissingConfig(String),
    #[error("invalid config: {0}")]
    InvalidConfig(String),
    #[error("invalid session id: {0}")]
    InvalidSessionId(String),
    #[error("dirty repo: {0}")]
    DirtyRepo(String),
    #[error("worktree error: {0}")]
    WorktreeError(String),
    #[error("secrets error: {0}")]
    SecretsError(String),
    #[error("cleanup error: {0}")]
    CleanupError(String),
}
