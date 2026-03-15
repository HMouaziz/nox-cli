use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "worktree_hooks.rs"]
mod worktree_hooks;

pub use worktree_hooks::{WorktreeHookRequest, WorktreeOp};

#[derive(Debug, Clone)]
pub struct Worktree {
    pub repo_root: PathBuf,
    pub path: PathBuf,
}

#[derive(Debug)]
pub struct WorktreeError {
    pub message: String,
}

impl WorktreeError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for WorktreeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for WorktreeError {}

pub fn create_worktree(repo_root: &Path, run_id: &str) -> Result<Worktree, WorktreeError> {
    // v0 cleanup is manual: worktrees are not removed automatically.
    let git_dir = repo_root.join(".git");
    if !git_dir.exists() {
        return Err(WorktreeError::new("not a git repository"));
    }

    let worktree_path = repo_root
        .join(".nox")
        .join("runs")
        .join(run_id)
        .join("worktree");

    if let Some(parent) = worktree_path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| {
            WorktreeError::new(format!("failed to create worktree directory: {err}"))
        })?;
    }

    let status = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .arg("worktree")
        .arg("add")
        .arg("--detach")
        .arg(&worktree_path)
        .status()
        .map_err(|err| WorktreeError::new(format!("failed to run git worktree add: {err}")))?;

    if !status.success() {
        return Err(WorktreeError::new(format!(
            "git worktree add failed with status: {}",
            status
        )));
    }

    Ok(Worktree {
        repo_root: repo_root.to_path_buf(),
        path: worktree_path,
    })
}

pub fn session_worktree_path(repo_root: &Path, session_id: &str) -> PathBuf {
    session_root_path(repo_root, session_id).join("worktree")
}

pub fn session_root_path(repo_root: &Path, session_id: &str) -> PathBuf {
    repo_root
        .join(".nox")
        .join("sessions")
        .join(session_id)
}

pub fn session_branch_name(session_id: &str) -> String {
    format!("nox/{}", session_id)
}

pub fn validate_session_id(session_id: &str) -> Result<(), WorktreeError> {
    if session_id.is_empty() {
        return Err(WorktreeError::new("session id cannot be empty"));
    }
    if !session_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(WorktreeError::new(
            "invalid session id: expected [a-zA-Z0-9._-]+",
        ));
    }
    Ok(())
}

pub fn validate_session_paths(repo_root: &Path, session_id: &str) -> Result<(), WorktreeError> {
    validate_session_id(session_id)?;
    let canonical_repo_root = repo_root.canonicalize().map_err(|err| {
        WorktreeError::new(format!(
            "failed to canonicalize repo root '{}': {err}",
            repo_root.display()
        ))
    })?;
    let expected_session_root = canonical_repo_root
        .join(".nox")
        .join("sessions")
        .join(session_id);
    let expected_worktree = expected_session_root.join("worktree");
    if !expected_worktree.starts_with(&expected_session_root) {
        return Err(WorktreeError::new(
            "path guard failed: worktree path escaped session root",
        ));
    }
    if !expected_session_root.starts_with(&canonical_repo_root.join(".nox").join("sessions")) {
        return Err(WorktreeError::new(
            "path guard failed: session root escaped repo .nox/sessions",
        ));
    }
    Ok(())
}

pub fn session_branch_exists(
    repo_root: &Path,
    session_id: &str,
) -> Result<bool, WorktreeError> {
    let branch = session_branch_name(session_id);
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .arg("branch")
        .arg("--list")
        .arg(&branch)
        .output()
        .map_err(|err| WorktreeError::new(format!("failed to run git branch: {err}")))?;
    let listing = String::from_utf8_lossy(&output.stdout);
    Ok(listing.lines().any(|line| line.trim_end().ends_with(&branch)))
}

pub fn create_session_worktree(
    repo_root: &Path,
    session_id: &str,
) -> Result<Worktree, WorktreeError> {
    validate_session_paths(repo_root, session_id)?;
    let git_dir = repo_root.join(".git");
    if !git_dir.exists() {
        return Err(WorktreeError::new("not a git repository"));
    }

    let worktree_path = session_worktree_path(repo_root, session_id);
    if worktree_path.exists() {
        return Err(WorktreeError::new(format!(
            "session worktree already exists at {}",
            worktree_path.display()
        )));
    }
    if session_branch_exists(repo_root, session_id)? {
        return Err(WorktreeError::new(format!(
            "session branch already exists: {}",
            session_branch_name(session_id)
        )));
    }
    if let Some(parent) = worktree_path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| {
            WorktreeError::new(format!("failed to create worktree directory: {err}"))
        })?;
    }

    let branch = session_branch_name(session_id);
    let status = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .arg("worktree")
        .arg("add")
        .arg("-b")
        .arg(branch)
        .arg(&worktree_path)
        .output()
        .map_err(|err| WorktreeError::new(format!("failed to run git worktree add: {err}")))?;

    if !status.status.success() {
        let stderr = String::from_utf8_lossy(&status.stderr).trim().to_string();
        return Err(WorktreeError::new(format!(
            "git worktree add failed with status: {}: {}",
            status.status,
            stderr
        )));
    }

    Ok(Worktree {
        repo_root: repo_root.to_path_buf(),
        path: worktree_path,
    })
}

pub fn remove_session_worktree(repo_root: &Path, session_id: &str) -> Result<(), WorktreeError> {
    remove_session_worktree_with_policy(repo_root, session_id, true)
}

pub fn remove_session_worktree_with_policy(
    repo_root: &Path,
    session_id: &str,
    delete_branch: bool,
) -> Result<(), WorktreeError> {
    validate_session_paths(repo_root, session_id)?;
    let worktree_path = session_worktree_path(repo_root, session_id);
    if worktree_path.exists() {
        let status = Command::new("git")
            .arg("-C")
            .arg(repo_root)
            .arg("worktree")
            .arg("remove")
            .arg("--force")
            .arg(&worktree_path)
            .status()
            .map_err(|err| WorktreeError::new(format!("failed to run git worktree remove: {err}")))?;

        if !status.success() {
            return Err(WorktreeError::new(format!(
                "git worktree remove failed with status: {}",
                status
            )));
        }
    }

    if delete_branch && session_branch_exists(repo_root, session_id)? {
        let branch = session_branch_name(session_id);
        let status = Command::new("git")
            .arg("-C")
            .arg(repo_root)
            .arg("branch")
            .arg("-D")
            .arg(&branch)
            .status()
            .map_err(|err| WorktreeError::new(format!("failed to run git branch -D: {err}")))?;

        if !status.success() {
            return Err(WorktreeError::new(format!(
                "git branch -D failed with status: {}",
                status
            )));
        }
    }

    Ok(())
}

#[derive(Debug, Clone)]
pub struct WorktreeExecutionLog {
    pub ordered_targets: Vec<PathBuf>,
    pub executed_targets: Vec<PathBuf>,
}

pub fn execute_worktree_ops(ops: &[WorktreeOp]) -> Result<WorktreeExecutionLog, WorktreeError> {
    let mut sortable: Vec<(String, PathBuf, WorktreeOp)> = Vec::with_capacity(ops.len());
    for op in ops.iter() {
        let target = match op {
            WorktreeOp::Copy { to, .. } => to,
            WorktreeOp::Link { to, .. } => to,
        };
        let normalized = normalize_target_path(target)?;
        let key = normalized.to_string_lossy().to_string();
        sortable.push((key, normalized, op.clone()));
    }

    sortable.sort_by(|a, b| a.0.cmp(&b.0));

    for window in sortable.windows(2) {
        if let [left, right] = window {
            if left.0 == right.0 {
                return Err(WorktreeError::new(format!(
                    "WorktreeHookConflictError: duplicate target path {}",
                    right.1.display()
                )));
            }
        }
    }

    let mut ordered_targets = Vec::with_capacity(sortable.len());
    let mut executed_targets = Vec::new();

    for (_, normalized, op) in sortable.into_iter() {
        ordered_targets.push(normalized.clone());
        let executed = match op {
            WorktreeOp::Copy { from, to } => copy_if_needed(&from, &to)?,
            WorktreeOp::Link { from, to } => link_if_needed(&from, &to)?,
        };
        if executed {
            executed_targets.push(normalized);
        }
    }

    Ok(WorktreeExecutionLog {
        ordered_targets,
        executed_targets,
    })
}

fn normalize_target_path(target: &Path) -> Result<PathBuf, WorktreeError> {
    if target.exists() {
        return target
            .canonicalize()
            .map_err(|err| WorktreeError::new(format!("failed to canonicalize target: {err}")));
    }

    let parent = target.parent().ok_or_else(|| {
        WorktreeError::new("target path must have a parent directory for canonicalization")
    })?;
    let parent = parent.canonicalize().map_err(|err| {
        WorktreeError::new(format!("failed to canonicalize target parent: {err}"))
    })?;
    let name = target
        .file_name()
        .ok_or_else(|| WorktreeError::new("target path missing filename"))?;
    Ok(parent.join(name))
}

fn copy_if_needed(from: &Path, to: &Path) -> Result<bool, WorktreeError> {
    if !from.exists() {
        return Err(WorktreeError::new("copy source does not exist"));
    }
    if from.is_dir() {
        return Err(WorktreeError::new("copy source must be a file"));
    }

    if to.exists() {
        let existing = std::fs::read(to)
            .map_err(|err| WorktreeError::new(format!("failed to read target: {err}")))?;
        let source = std::fs::read(from)
            .map_err(|err| WorktreeError::new(format!("failed to read source: {err}")))?;
        if existing == source {
            return Ok(false);
        }
        return Err(WorktreeError::new(
            "copy target exists with different content",
        ));
    }

    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(|err| {
            WorktreeError::new(format!("failed to create target directory: {err}"))
        })?;
    }

    std::fs::copy(from, to)
        .map_err(|err| WorktreeError::new(format!("copy failed: {err}")))?;
    Ok(true)
}

fn link_if_needed(from: &Path, to: &Path) -> Result<bool, WorktreeError> {
    if !from.exists() {
        return Err(WorktreeError::new("link source does not exist"));
    }
    if from.is_dir() {
        return Err(WorktreeError::new("link source must be a file"));
    }

    if to.exists() {
        let existing = std::fs::read(to)
            .map_err(|err| WorktreeError::new(format!("failed to read target: {err}")))?;
        let source = std::fs::read(from)
            .map_err(|err| WorktreeError::new(format!("failed to read source: {err}")))?;
        if existing == source {
            return Ok(false);
        }
        return Err(WorktreeError::new(
            "link target exists with different content",
        ));
    }

    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent).map_err(|err| {
            WorktreeError::new(format!("failed to create target directory: {err}"))
        })?;
    }

    std::fs::hard_link(from, to)
        .map_err(|err| WorktreeError::new(format!("link failed: {err}")))?;
    Ok(true)
}
