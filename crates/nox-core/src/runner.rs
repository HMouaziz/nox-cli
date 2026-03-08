use std::path::Path;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use crate::allowlist::Allowlist;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunnerErrorKind {
    DisallowedCommand,
    InvalidCommand,
    Timeout,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunnerError {
    pub kind: RunnerErrorKind,
    pub message: String,
}

impl RunnerError {
    pub fn new(kind: RunnerErrorKind, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

impl std::fmt::Display for RunnerError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}: {}", self.kind, self.message)
    }
}

impl std::error::Error for RunnerError {}

pub fn run_command(
    _worktree_path: &Path,
    cmd: &[String],
    allowlist: &Allowlist,
) -> Result<(), RunnerError> {
    let command = cmd.first().ok_or_else(|| {
        RunnerError::new(RunnerErrorKind::InvalidCommand, "empty command")
    })?;

    if !allowlist.is_allowed(command) {
        return Err(RunnerError::new(
            RunnerErrorKind::DisallowedCommand,
            format!("disallowed command: {command}"),
        ));
    }

    Ok(())
}

pub fn run_command_and_log(
    worktree_path: &Path,
    cmd: &[String],
    allowlist: &Allowlist,
    log_path: &Path,
) -> Result<(), RunnerError> {
    run_command_and_log_with_timeout(worktree_path, cmd, allowlist, log_path, None)
}

pub fn run_command_and_log_with_timeout(
    worktree_path: &Path,
    cmd: &[String],
    allowlist: &Allowlist,
    log_path: &Path,
    timeout: Option<Duration>,
) -> Result<(), RunnerError> {
    run_command(worktree_path, cmd, allowlist)?;

    let command = cmd.first().ok_or_else(|| {
        RunnerError::new(RunnerErrorKind::InvalidCommand, "empty command")
    })?;

    let mut child = Command::new(command)
        .args(&cmd[1..])
        .current_dir(worktree_path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| RunnerError::new(RunnerErrorKind::InvalidCommand, err.to_string()))?;

    let start = Instant::now();
    let mut timed_out = false;

    loop {
        if let Some(_status) = child
            .try_wait()
            .map_err(|err| RunnerError::new(RunnerErrorKind::InvalidCommand, err.to_string()))?
        {
            break;
        }

        if let Some(limit) = timeout {
            if start.elapsed() >= limit {
                timed_out = true;
                let _ = child.kill();
                break;
            }
        }

        sleep(Duration::from_millis(10));
    }

    let output = child
        .wait_with_output()
        .map_err(|err| RunnerError::new(RunnerErrorKind::InvalidCommand, err.to_string()))?;

    let mut combined = Vec::new();
    combined.extend_from_slice(&output.stdout);
    combined.extend_from_slice(&output.stderr);

    if let Some(parent) = log_path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| {
            RunnerError::new(RunnerErrorKind::InvalidCommand, err.to_string())
        })?;
    }

    std::fs::write(log_path, combined)
        .map_err(|err| RunnerError::new(RunnerErrorKind::InvalidCommand, err.to_string()))?;

    if timed_out {
        return Err(RunnerError::new(
            RunnerErrorKind::Timeout,
            "command timed out",
        ));
    }

    if !output.status.success() {
        return Err(RunnerError::new(
            RunnerErrorKind::InvalidCommand,
            format!("command failed with status: {}", output.status),
        ));
    }

    Ok(())
}
