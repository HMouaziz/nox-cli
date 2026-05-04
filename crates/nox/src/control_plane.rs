use std::path::{Path, PathBuf};
use std::{error::Error, fmt};

#[derive(Debug)]
pub enum ControlPlaneError {
    NotGitRepo,
    InvalidSessionId,
    PathEscape,
    SessionAlreadyExists,
    IoError {
        source: std::io::Error,
        path: PathBuf,
    },
}

impl fmt::Display for ControlPlaneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ControlPlaneError::NotGitRepo => write!(f, "not a git repo"),
            ControlPlaneError::InvalidSessionId => write!(f, "invalid session id"),
            ControlPlaneError::PathEscape => write!(f, "path escapes expected root"),
            ControlPlaneError::SessionAlreadyExists => write!(f, "session already exists"),
            ControlPlaneError::IoError { source, path } => {
                write!(f, "io error at {}: {}", path.display(), source)
            }
        }
    }
}

impl Error for ControlPlaneError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            ControlPlaneError::IoError { source, .. } => Some(source),
            _ => None,
        }
    }
}

pub fn resolve_repo_root() -> Result<PathBuf, ControlPlaneError> {
    let cwd = std::env::current_dir().map_err(|err| io_error(err, PathBuf::from("<cwd>")))?;
    resolve_repo_root_from(&cwd)
}

pub fn resolve_repo_root_from(start: &Path) -> Result<PathBuf, ControlPlaneError> {
    let mut current = start.to_path_buf();
    loop {
        if git_marker_exists(&current) {
            return std::fs::canonicalize(&current).map_err(|err| io_error(err, current.clone()));
        }
        if !current.pop() {
            break;
        }
    }
    Err(ControlPlaneError::NotGitRepo)
}

fn git_marker_exists(dir: &Path) -> bool {
    let marker = dir.join(".git");
    match std::fs::metadata(&marker) {
        Ok(meta) => meta.is_dir() || meta.is_file(),
        Err(_) => false,
    }
}

pub fn init_layout_from(repo_root: &Path) -> Result<(), ControlPlaneError> {
    let nox_root = repo_root.join(".nox");
    let pipelines = nox_root.join("config").join("pipelines");
    std::fs::create_dir_all(&pipelines).map_err(|err| io_error(err, pipelines))?;
    Ok(())
}

pub fn init_layout_from_cwd() -> Result<(), ControlPlaneError> {
    let repo_root = resolve_repo_root()?;
    init_layout_from(&repo_root)
}

fn io_error(source: std::io::Error, path: PathBuf) -> ControlPlaneError {
    ControlPlaneError::IoError { source, path }
}

#[derive(Debug)]
pub struct SessionPaths {
    pub state_dir: PathBuf,
    pub sandbox_dir: PathBuf,
}

pub fn derive_session_paths(
    repo_root: &Path,
    session_id: &str,
) -> Result<SessionPaths, ControlPlaneError> {
    validate_session_id(session_id)?;
    let nox_root = repo_root.join(".nox");
    let state_dir = nox_root.join("state").join("sessions").join(session_id);
    let sandbox_dir = nox_root
        .join("sandboxes")
        .join("worktrees")
        .join(session_id);
    Ok(SessionPaths {
        state_dir,
        sandbox_dir,
    })
}

fn validate_session_id(session_id: &str) -> Result<(), ControlPlaneError> {
    let len = session_id.len();
    if len < 3 || len > 64 {
        return Err(ControlPlaneError::InvalidSessionId);
    }
    for ch in session_id.chars() {
        let ok = ch.is_ascii_alphanumeric() || ch == '_' || ch == '-';
        if !ok {
            return Err(ControlPlaneError::InvalidSessionId);
        }
    }
    Ok(())
}

pub fn validate_session_paths(
    repo_root: &Path,
    session_id: &str,
) -> Result<SessionPaths, ControlPlaneError> {
    let repo_root_canon =
        std::fs::canonicalize(repo_root).map_err(|err| io_error(err, repo_root.to_path_buf()))?;
    let paths = derive_session_paths(repo_root, session_id)?;

    let state_parent = paths
        .state_dir
        .parent()
        .ok_or(ControlPlaneError::PathEscape)?;
    let sandbox_parent = paths
        .sandbox_dir
        .parent()
        .ok_or(ControlPlaneError::PathEscape)?;

    let state_parent_canon = std::fs::canonicalize(state_parent)
        .map_err(|err| io_error(err, state_parent.to_path_buf()))?;
    let sandbox_parent_canon = std::fs::canonicalize(sandbox_parent)
        .map_err(|err| io_error(err, sandbox_parent.to_path_buf()))?;

    if !state_parent_canon.starts_with(&repo_root_canon) {
        return Err(ControlPlaneError::PathEscape);
    }
    if !sandbox_parent_canon.starts_with(&repo_root_canon) {
        return Err(ControlPlaneError::PathEscape);
    }

    Ok(paths)
}

pub fn cleanup_session(repo_root: &Path, session_id: &str) -> Result<(), ControlPlaneError> {
    let paths = validate_session_paths(repo_root, session_id)?;

    if paths.state_dir.exists() {
        std::fs::remove_dir_all(&paths.state_dir)
            .map_err(|err| io_error(err, paths.state_dir.clone()))?;
    }
    if paths.sandbox_dir.exists() {
        std::fs::remove_dir_all(&paths.sandbox_dir)
            .map_err(|err| io_error(err, paths.sandbox_dir.clone()))?;
    }

    Ok(())
}
