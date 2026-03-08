use crate::errors::SessionError;
use crate::{PipelineStep, SessionInput, SessionOutput, SessionStatus};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct SessionContext {
    pub session_id: String,
    pub repo_root: PathBuf,
    pub worktree_root: PathBuf,
    pub worktree_path: PathBuf,
}

pub trait StepExecutor {
    fn execute(&self, step: &PipelineStep, ctx: &SessionContext) -> Result<(), SessionError>;
}

pub fn run_session_create(
    input: &SessionInput,
    executor: &dyn StepExecutor,
) -> Result<SessionOutput, SessionError> {
    let session_id = match input.session_id.as_deref() {
        Some(id) => validate_session_id(id)?,
        None => generate_session_id(),
    };

    if !git_status_clean(&input.repo_root)? {
        return Err(SessionError::DirtyRepo(
            "main repo not clean".to_string(),
        ));
    }

    let worktree_path = input.worktree_root.join(&session_id);
    let ctx = SessionContext {
        session_id: session_id.clone(),
        repo_root: input.repo_root.clone(),
        worktree_root: input.worktree_root.clone(),
        worktree_path: worktree_path.clone(),
    };

    if worktree_path.exists() {
        return Ok(SessionOutput {
            session_id,
            status: SessionStatus::AlreadyExists,
        });
    }

    for step in &input.steps {
        executor.execute(step, &ctx)?;
    }

    if !worktree_path.exists() {
        return Err(SessionError::WorktreeError(
            "worktree path missing after create".to_string(),
        ));
    }

    if !git_status_clean(&worktree_path)? {
        return Err(SessionError::WorktreeError(
            "worktree not clean after create".to_string(),
        ));
    }

    Ok(SessionOutput {
        session_id,
        status: SessionStatus::Created,
    })
}

fn validate_session_id(id: &str) -> Result<String, SessionError> {
    if id.is_empty() || id.contains('/') || id.contains('\\') {
        return Err(SessionError::InvalidSessionId(id.to_string()));
    }
    Ok(id.to_string())
}

fn generate_session_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let mut bytes = (nanos as u128).to_le_bytes();
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    format_uuid_v4(&bytes)
}

fn format_uuid_v4(bytes: &[u8; 16]) -> String {
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        bytes[0],
        bytes[1],
        bytes[2],
        bytes[3],
        bytes[4],
        bytes[5],
        bytes[6],
        bytes[7],
        bytes[8],
        bytes[9],
        bytes[10],
        bytes[11],
        bytes[12],
        bytes[13],
        bytes[14],
        bytes[15],
    )
}

fn git_status_clean(path: &Path) -> Result<bool, SessionError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(path)
        .arg("status")
        .arg("--porcelain")
        .output()
        .map_err(|err| SessionError::WorktreeError(err.to_string()))?;
    if !output.status.success() {
        return Err(SessionError::WorktreeError(
            String::from_utf8_lossy(&output.stderr).to_string(),
        ));
    }
    Ok(output.stdout.is_empty())
}
