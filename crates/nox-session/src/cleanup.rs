use crate::errors::SessionError;
use crate::{SessionInput, SessionOutput, SessionStatus};
use std::path::Path;
use std::process::Command;

pub fn run_session_cleanup(input: &SessionInput) -> Result<SessionOutput, SessionError> {
    let session_id = match input.session_id.as_deref() {
        Some(id) => validate_session_id(id)?,
        None => {
            return Err(SessionError::InvalidSessionId(
                "session_id required for cleanup".to_string(),
            ))
        }
    };

    let worktree_path = input.worktree_root.join(&session_id);
    let branch = format!("nox/{}", session_id);

    let mut did_work = false;

    if worktree_entry_exists(&input.repo_root, &worktree_path)? || worktree_path.exists() {
        run_git(
            &input.repo_root,
            &["worktree", "remove", "-f", worktree_path.to_string_lossy().as_ref()],
        )?;
        if worktree_path.exists() {
            std::fs::remove_dir_all(&worktree_path)
                .map_err(|err| SessionError::CleanupError(err.to_string()))?;
        }
        did_work = true;
    }

    if branch_exists(&input.repo_root, &branch)? {
        run_git(&input.repo_root, &["branch", "-D", &branch])?;
        did_work = true;
    }

    if !git_status_clean(&input.repo_root)? {
        return Err(SessionError::DirtyRepo(
            "main repo not clean after cleanup".to_string(),
        ));
    }

    Ok(SessionOutput {
        session_id,
        status: if did_work {
            SessionStatus::CleanedUp
        } else {
            SessionStatus::NoOp
        },
    })
}

fn validate_session_id(id: &str) -> Result<String, SessionError> {
    if id.is_empty() || id.contains('/') || id.contains('\\') {
        return Err(SessionError::InvalidSessionId(id.to_string()));
    }
    Ok(id.to_string())
}

fn worktree_entry_exists(repo_root: &Path, worktree_path: &Path) -> Result<bool, SessionError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .arg("worktree")
        .arg("list")
        .output()
        .map_err(|err| SessionError::CleanupError(err.to_string()))?;
    if !output.status.success() {
        return Err(SessionError::CleanupError(
            String::from_utf8_lossy(&output.stderr).to_string(),
        ));
    }
    let needle = worktree_path.to_string_lossy();
    Ok(String::from_utf8_lossy(&output.stdout).contains(needle.as_ref()))
}

fn branch_exists(repo_root: &Path, branch: &str) -> Result<bool, SessionError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .arg("branch")
        .arg("--list")
        .arg(branch)
        .output()
        .map_err(|err| SessionError::CleanupError(err.to_string()))?;
    if !output.status.success() {
        return Err(SessionError::CleanupError(
            String::from_utf8_lossy(&output.stderr).to_string(),
        ));
    }
    Ok(!output.stdout.is_empty())
}

fn git_status_clean(path: &Path) -> Result<bool, SessionError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(path)
        .arg("status")
        .arg("--porcelain")
        .output()
        .map_err(|err| SessionError::CleanupError(err.to_string()))?;
    if !output.status.success() {
        return Err(SessionError::CleanupError(
            String::from_utf8_lossy(&output.stderr).to_string(),
        ));
    }
    Ok(output.stdout.is_empty())
}

fn run_git(repo_root: &Path, args: &[&str]) -> Result<(), SessionError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .args(args)
        .output()
        .map_err(|err| SessionError::CleanupError(err.to_string()))?;
    if !output.status.success() {
        return Err(SessionError::CleanupError(
            String::from_utf8_lossy(&output.stderr).to_string(),
        ));
    }
    Ok(())
}
