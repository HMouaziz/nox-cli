use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub enum PrepareOp {
    Copy { from: PathBuf, to: PathBuf },
    Link { from: PathBuf, to: PathBuf },
}

#[derive(Debug, Clone)]
pub struct PrepareExecution {
    pub ordered_targets: Vec<PathBuf>,
    pub executed_targets: Vec<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
pub enum PrepareError {
    #[error("prepare failed: {0}")]
    Failed(String),
}

pub fn execute_prepare_ops(ops: &[PrepareOp]) -> Result<PrepareExecution, PrepareError> {
    let mut sortable: Vec<(String, PathBuf, PrepareOp)> = Vec::with_capacity(ops.len());
    for op in ops.iter() {
        let target = match op {
            PrepareOp::Copy { to, .. } => to,
            PrepareOp::Link { to, .. } => to,
        };
        let normalized = normalize_target_path(target)?;
        let key = normalized.to_string_lossy().to_string();
        sortable.push((key, normalized, op.clone()));
    }

    sortable.sort_by(|a, b| a.0.cmp(&b.0));

    for window in sortable.windows(2) {
        if let [left, right] = window {
            if left.0 == right.0 {
                return Err(PrepareError::Failed(format!(
                    "PrepareConflictError: duplicate target path {}",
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
            PrepareOp::Copy { from, to } => copy_if_needed(&from, &to)?,
            PrepareOp::Link { from, to } => link_if_needed(&from, &to)?,
        };
        if executed {
            executed_targets.push(normalized);
        }
    }

    Ok(PrepareExecution {
        ordered_targets,
        executed_targets,
    })
}

pub fn run_validate_command(worktree_root: &Path, cmd: &[String]) -> Result<(), PrepareError> {
    if cmd.is_empty() {
        return Err(PrepareError::Failed(
            "validate_command must not be empty".to_string(),
        ));
    }

    if !git_status_clean(worktree_root)? {
        return Err(PrepareError::Failed(
            "validate_command requires clean worktree before execution".to_string(),
        ));
    }

    let status = std::process::Command::new(&cmd[0])
        .args(&cmd[1..])
        .current_dir(worktree_root)
        .status()
        .map_err(|err| PrepareError::Failed(err.to_string()))?;

    if !status.success() {
        return Err(PrepareError::Failed(format!(
            "validate_command failed with status: {}",
            status
        )));
    }

    if !git_status_clean(worktree_root)? {
        return Err(PrepareError::Failed(
            "validate_command modified tracked files".to_string(),
        ));
    }

    Ok(())
}

fn normalize_target_path(target: &Path) -> Result<PathBuf, PrepareError> {
    if target.exists() {
        return target
            .canonicalize()
            .map_err(|err| PrepareError::Failed(format!("canonicalize failed: {err}")));
    }

    let parent = target.parent().ok_or_else(|| {
        PrepareError::Failed("target path must have a parent directory".to_string())
    })?;
    let parent = parent
        .canonicalize()
        .map_err(|err| PrepareError::Failed(format!("canonicalize parent failed: {err}")))?;
    let name = target
        .file_name()
        .ok_or_else(|| PrepareError::Failed("target path missing filename".to_string()))?;
    Ok(parent.join(name))
}

fn copy_if_needed(from: &Path, to: &Path) -> Result<bool, PrepareError> {
    if !from.exists() {
        return Err(PrepareError::Failed("copy source does not exist".to_string()));
    }
    if from.is_dir() {
        return Err(PrepareError::Failed("copy source must be a file".to_string()));
    }

    if to.exists() {
        let existing =
            std::fs::read(to).map_err(|err| PrepareError::Failed(err.to_string()))?;
        let source =
            std::fs::read(from).map_err(|err| PrepareError::Failed(err.to_string()))?;
        if existing == source {
            return Ok(false);
        }
        return Err(PrepareError::Failed(
            "copy target exists with different content".to_string(),
        ));
    }

    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| PrepareError::Failed(err.to_string()))?;
    }

    std::fs::copy(from, to).map_err(|err| PrepareError::Failed(err.to_string()))?;
    Ok(true)
}

fn link_if_needed(from: &Path, to: &Path) -> Result<bool, PrepareError> {
    if !from.exists() {
        return Err(PrepareError::Failed("link source does not exist".to_string()));
    }
    if from.is_dir() {
        return Err(PrepareError::Failed("link source must be a file".to_string()));
    }

    if to.exists() {
        let existing =
            std::fs::read(to).map_err(|err| PrepareError::Failed(err.to_string()))?;
        let source =
            std::fs::read(from).map_err(|err| PrepareError::Failed(err.to_string()))?;
        if existing == source {
            return Ok(false);
        }
        return Err(PrepareError::Failed(
            "link target exists with different content".to_string(),
        ));
    }

    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|err| PrepareError::Failed(err.to_string()))?;
    }

    std::fs::hard_link(from, to).map_err(|err| PrepareError::Failed(err.to_string()))?;
    Ok(true)
}

fn git_status_clean(worktree_root: &Path) -> Result<bool, PrepareError> {
    let output = std::process::Command::new("git")
        .arg("-C")
        .arg(worktree_root)
        .arg("status")
        .arg("--porcelain")
        .output()
        .map_err(|err| PrepareError::Failed(err.to_string()))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(stdout.trim().is_empty())
}
