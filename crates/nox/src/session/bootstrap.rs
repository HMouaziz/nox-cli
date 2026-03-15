use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(not(test))]
mod progress_bridge {
    pub(super) fn start(scope: &str, unit: &str) {
        crate::output::progress::start(scope, unit);
    }

    pub(super) fn end(scope: &str, unit: &str, status: &str, duration_ms: u128) {
        crate::output::progress::end(scope, unit, status, duration_ms);
    }
}

#[cfg(test)]
mod progress_bridge {
    pub(super) fn start(_scope: &str, _unit: &str) {}

    pub(super) fn end(_scope: &str, _unit: &str, _status: &str, _duration_ms: u128) {}
}

const STEP_TIMEOUT: Duration = Duration::from_secs(20 * 60);

#[derive(Debug)]
pub struct BootstrapPlan {
    pub secrets_copy: Option<String>,
    pub dependency_install: Option<String>,
}

#[derive(Debug)]
pub struct BootstrapRunResult {
    pub steps: Vec<BootstrapStepResult>,
}

#[derive(Debug)]
pub struct BootstrapStepResult {
    pub step_name: &'static str,
    pub command: String,
    pub started_at_epoch_ms: u128,
    pub finished_at_epoch_ms: u128,
    pub duration_ms: u128,
    pub timed_out: bool,
    pub exit_code: i32,
    pub message: String,
    pub stdout_log_path: PathBuf,
    pub stderr_log_path: PathBuf,
}

pub fn load_bootstrap_plan(config_path: &Path) -> Result<BootstrapPlan, String> {
    if !config_path.exists() {
        return Ok(BootstrapPlan {
            secrets_copy: None,
            dependency_install: None,
        });
    }
    let raw = std::fs::read_to_string(config_path)
        .map_err(|err| format!("failed to read config '{}': {err}", config_path.display()))?;

    let mut plan = BootstrapPlan {
        secrets_copy: None,
        dependency_install: None,
    };
    let mut current_section: Option<&str> = None;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if trimmed == "secrets_copy:" {
            current_section = Some("secrets_copy");
            continue;
        }
        if trimmed == "dependency_install:" {
            current_section = Some("dependency_install");
            continue;
        }
        if let Some(value) = parse_inline_value(trimmed, "secrets_copy") {
            plan.secrets_copy = Some(value);
            current_section = None;
            continue;
        }
        if let Some(value) = parse_inline_value(trimmed, "dependency_install") {
            plan.dependency_install = Some(value);
            current_section = None;
            continue;
        }
        if let Some(command_value) = parse_nested_command(trimmed) {
            match current_section {
                Some("secrets_copy") => plan.secrets_copy = Some(command_value),
                Some("dependency_install") => plan.dependency_install = Some(command_value),
                _ => {}
            }
        }
    }

    Ok(plan)
}

fn parse_inline_value(line: &str, key: &str) -> Option<String> {
    let prefix = format!("{key}:");
    if !line.starts_with(&prefix) {
        return None;
    }
    let raw = line[prefix.len()..].trim();
    if raw.is_empty() {
        return None;
    }
    Some(unquote(raw))
}

fn parse_nested_command(line: &str) -> Option<String> {
    let prefix = "command:";
    if !line.starts_with(prefix) {
        return None;
    }
    let raw = line[prefix.len()..].trim();
    if raw.is_empty() {
        return None;
    }
    Some(unquote(raw))
}

fn unquote(input: &str) -> String {
    let bytes = input.as_bytes();
    if bytes.len() >= 2
        && ((bytes[0] == b'"' && bytes[bytes.len() - 1] == b'"')
            || (bytes[0] == b'\'' && bytes[bytes.len() - 1] == b'\''))
    {
        input[1..input.len() - 1].to_string()
    } else {
        input.to_string()
    }
}

pub fn execute_bootstrap_steps(
    session_root: &Path,
    worktree_path: &Path,
    plan: &BootstrapPlan,
) -> Result<BootstrapRunResult, String> {
    execute_bootstrap_steps_with_timeout(session_root, worktree_path, plan, STEP_TIMEOUT)
}

pub fn execute_bootstrap_steps_with_timeout(
    session_root: &Path,
    worktree_path: &Path,
    plan: &BootstrapPlan,
    timeout: Duration,
) -> Result<BootstrapRunResult, String> {
    let mut steps = Vec::new();
    if let Some(command) = &plan.secrets_copy {
        let step = run_bootstrap_step(
            session_root,
            worktree_path,
            "secrets_copy",
            command,
            timeout,
        )?;
        let should_stop = step.exit_code != 0;
        steps.push(step);
        if should_stop {
            return Ok(BootstrapRunResult { steps });
        }
    }
    if let Some(command) = &plan.dependency_install {
        let step = run_bootstrap_step(
            session_root,
            worktree_path,
            "dependency_install",
            command,
            timeout,
        )?;
        let should_stop = step.exit_code != 0;
        steps.push(step);
        if should_stop {
            return Ok(BootstrapRunResult { steps });
        }
    }
    Ok(BootstrapRunResult { steps })
}

fn run_bootstrap_step(
    session_root: &Path,
    worktree_path: &Path,
    step_name: &'static str,
    command_str: &str,
    timeout: Duration,
) -> Result<BootstrapStepResult, String> {
    if !worktree_path.starts_with(session_root) {
        return Err(format!(
            "bootstrap step '{}' blocked: worktree path '{}' escaped session root '{}'",
            step_name,
            worktree_path.display(),
            session_root.display()
        ));
    }
    progress_bridge::start("bootstrap", step_name);
    let started_at_epoch_ms = now_epoch_ms()?;
    let mut child = if cfg!(windows) {
        Command::new("cmd")
            .arg("/C")
            .arg(command_str)
            .current_dir(worktree_path)
            .env(
                "NOX_SESSION_ID",
                session_root.file_name().and_then(|s| s.to_str()).unwrap_or(""),
            )
            .env("NOX_WORKTREE_PATH", worktree_path)
            .spawn()
    } else {
        Command::new("sh")
            .arg("-c")
            .arg(command_str)
            .current_dir(worktree_path)
            .env(
                "NOX_SESSION_ID",
                session_root.file_name().and_then(|s| s.to_str()).unwrap_or(""),
            )
            .env("NOX_WORKTREE_PATH", worktree_path)
            .spawn()
    }
    .map_err(|err| format!("failed to execute bootstrap step '{step_name}': {err}"))?;

    let timed_out = wait_with_timeout(&mut child, timeout, step_name)?;
    if timed_out {
        let _ = child.kill();
    }
    let output = child
        .wait_with_output()
        .map_err(|err| format!("failed collecting bootstrap step output '{step_name}': {err}"))?;
    let finished_at_epoch_ms = now_epoch_ms()?;

    let logs_dir = session_root.join("bootstrap");
    std::fs::create_dir_all(&logs_dir).map_err(|err| {
        format!(
            "failed to create bootstrap logs directory '{}': {err}",
            logs_dir.display()
        )
    })?;
    let stdout_log_path = logs_dir.join(format!("{step_name}.stdout.log"));
    let stderr_log_path = logs_dir.join(format!("{step_name}.stderr.log"));
    std::fs::write(&stdout_log_path, &output.stdout).map_err(|err| {
        format!(
            "failed writing stdout log '{}': {err}",
            stdout_log_path.display()
        )
    })?;
    std::fs::write(&stderr_log_path, &output.stderr).map_err(|err| {
        format!(
            "failed writing stderr log '{}': {err}",
            stderr_log_path.display()
        )
    })?;

    let exit_code = if timed_out {
        124
    } else {
        output.status.code().unwrap_or(-1)
    };
    let message = if timed_out {
        format!(
            "step timed out after {}s; see stderr log {}",
            timeout.as_secs(),
            stderr_log_path.display()
        )
    } else if output.status.success() {
        "ok".to_string()
    } else {
        format!("step failed; see stderr log {}", stderr_log_path.display())
    };

    let progress_status = if timed_out {
        "timed_out"
    } else if output.status.success() {
        "done"
    } else {
        "failed"
    };
    progress_bridge::end(
        "bootstrap",
        step_name,
        progress_status,
        finished_at_epoch_ms.saturating_sub(started_at_epoch_ms),
    );

    Ok(BootstrapStepResult {
        step_name,
        command: command_str.to_string(),
        started_at_epoch_ms,
        finished_at_epoch_ms,
        duration_ms: finished_at_epoch_ms.saturating_sub(started_at_epoch_ms),
        timed_out,
        exit_code,
        message,
        stdout_log_path,
        stderr_log_path,
    })
}

fn wait_with_timeout(
    child: &mut std::process::Child,
    timeout: Duration,
    step_name: &str,
) -> Result<bool, String> {
    let start = Instant::now();
    loop {
        if child
            .try_wait()
            .map_err(|err| format!("failed waiting on bootstrap step '{step_name}': {err}"))?
            .is_some()
        {
            return Ok(false);
        }
        if start.elapsed() >= timeout {
            return Ok(true);
        }
        thread::sleep(Duration::from_millis(25));
    }
}

fn now_epoch_ms() -> Result<u128, String> {
    let duration = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|err| format!("system clock error: {err}"))?;
    Ok(duration.as_millis())
}
