use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, thiserror::Error)]
pub enum WorktreeOpsError {
    #[error("not a git repository")]
    NotGitRepo,
    #[error("inconsistent session state: {0}")]
    InconsistentState(String),
    #[error("git command failed: {0}")]
    GitFailed(String),
}

pub fn worktree_path(repo_root: &Path, session_id: &str) -> PathBuf {
    repo_root
        .join(".nox")
        .join("worktrees")
        .join(session_id)
}

pub fn run_path(repo_root: &Path, session_id: &str) -> PathBuf {
    repo_root.join(".nox").join("runs").join(session_id)
}

pub fn branch_name(session_id: &str) -> String {
    format!("nox/{}", session_id)
}

pub fn create_worktree(repo_root: &Path, session_id: &str) -> Result<PathBuf, WorktreeOpsError> {
    if !repo_root.join(".git").exists() {
        return Err(WorktreeOpsError::NotGitRepo);
    }

    let path = worktree_path(repo_root, session_id);
    let worktree_exists = path.exists();
    let branch_exists = branch_exists(repo_root, session_id)?;

    if worktree_exists && branch_exists {
        return Ok(path);
    }

    if worktree_exists ^ branch_exists {
        return Err(WorktreeOpsError::InconsistentState(
            "partial state detected".to_string(),
        ));
    }

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| {
            WorktreeOpsError::GitFailed(format!("failed to create worktree directory: {err}"))
        })?;
    }

    let branch = branch_name(session_id);
    let status = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .arg("worktree")
        .arg("add")
        .arg("-b")
        .arg(branch)
        .arg(&path)
        .status()
        .map_err(|err| WorktreeOpsError::GitFailed(err.to_string()))?;

    if !status.success() {
        return Err(WorktreeOpsError::GitFailed(format!(
            "git worktree add failed with status: {}",
            status
        )));
    }

    Ok(path)
}

pub fn branch_exists(repo_root: &Path, session_id: &str) -> Result<bool, WorktreeOpsError> {
    let branch = branch_name(session_id);
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .arg("branch")
        .arg("--list")
        .arg(&branch)
        .output()
        .map_err(|err| WorktreeOpsError::GitFailed(err.to_string()))?;
    let listing = String::from_utf8_lossy(&output.stdout);
    Ok(listing.lines().any(|line| line.trim_end().ends_with(&branch)))
}

pub fn cleanup_session(repo_root: &Path, session_id: &str) -> Result<(), WorktreeOpsError> {
    let path = worktree_path(repo_root, session_id);
    if path.exists() {
        let status = Command::new("git")
            .arg("-C")
            .arg(repo_root)
            .arg("worktree")
            .arg("remove")
            .arg("--force")
            .arg(&path)
            .status()
            .map_err(|err| WorktreeOpsError::GitFailed(err.to_string()))?;
        if !status.success() {
            return Err(WorktreeOpsError::GitFailed(format!(
                "git worktree remove failed with status: {}",
                status
            )));
        }
    }

    let run_dir = run_path(repo_root, session_id);
    if run_dir.exists() {
        std::fs::remove_dir_all(&run_dir).map_err(|err| {
            WorktreeOpsError::GitFailed(format!("failed to remove run dir: {err}"))
        })?;
    }

    if branch_exists(repo_root, session_id)? {
        let branch = branch_name(session_id);
        let status = Command::new("git")
            .arg("-C")
            .arg(repo_root)
            .arg("branch")
            .arg("-D")
            .arg(&branch)
            .status()
            .map_err(|err| WorktreeOpsError::GitFailed(err.to_string()))?;
        if !status.success() {
            return Err(WorktreeOpsError::GitFailed(format!(
                "git branch -D failed with status: {}",
                status
            )));
        }
    }

    Ok(())
}
