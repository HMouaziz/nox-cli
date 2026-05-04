use std::io::{BufRead, Write};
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
    pub install_strategy: InstallStrategy,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstallStrategy {
    Never,
    IfMissing,
    Always,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvMarkerSnapshot {
    pub manager: String,
    pub lockfile_hash: String,
    pub toolchain_fingerprint: String,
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

pub fn run_env_setup_wizard<R: BufRead, W: Write>(
    repo_root: &Path,
    input: &mut R,
    output: &mut W,
) -> Result<PathBuf, String> {
    let manager = detect_package_manager(repo_root)?;
    let default_dependency_command = default_dependency_install_command(&manager);
    let config_path = repo_root.join(".nox").join("session.yaml");

    writeln!(output, "nox env setup wizard")
        .map_err(|err| format!("wizard failed: unable to write intro: {err}"))?;
    writeln!(output, "Scope: env/bootstrap setup only.")
        .map_err(|err| format!("wizard failed: unable to write scope note: {err}"))?;
    writeln!(
        output,
        "Secrets copy is optional. Use it for local-only files such as .env that must exist before dependency install runs."
    )
    .map_err(|err| format!("wizard failed: unable to write secrets note: {err}"))?;

    let secrets_copy = prompt_optional_command(
        input,
        output,
        "Optional secrets copy command (runs first inside each session worktree; blank to skip): ",
        None,
    )?;
    writeln!(
        output,
        "Dependency install runs after secrets copy inside each session worktree."
    )
    .map_err(|err| format!("wizard failed: unable to write dependency note: {err}"))?;
    let dependency_install = prompt_optional_command(
        input,
        output,
        &format!(
            "Dependency install command [default: {}] (blank to accept default): ",
            default_dependency_command
        ),
        Some(default_dependency_command.as_str()),
    )?;
    let install_strategy_raw = prompt_required_line(
        input,
        output,
        "Install strategy [if-missing|always|never] (blank for if-missing): ",
        Some("if-missing"),
    )?;
    let install_strategy = parse_install_strategy(&install_strategy_raw)?;

    let plan = BootstrapPlan {
        secrets_copy,
        dependency_install,
        install_strategy,
    };
    write_bootstrap_plan(&config_path, &plan)?;

    writeln!(output, "Wrote {}", config_path.display())
        .map_err(|err| format!("wizard failed: unable to write completion: {err}"))?;
    Ok(config_path)
}

pub fn detect_package_manager(repo_root: &Path) -> Result<String, String> {
    if repo_root.join("pnpm-workspace.yaml").exists() {
        return Ok("pnpm".to_string());
    }

    let package_json = repo_root.join("package.json");
    if package_json.exists() {
        let raw = std::fs::read_to_string(&package_json).map_err(|err| {
            format!(
                "workspace detection blocked: failed to read '{}': {err}",
                package_json.display()
            )
        })?;
        if let Some(package_manager) = parse_package_manager_field(&raw) {
            let trimmed = package_manager.trim();
            if trimmed.contains(',') || trimmed.split_whitespace().count() > 1 {
                return Err("workspace detection blocked: conflicting packageManager signals at same precedence level. Remediation: keep one packageManager value in package.json.".to_string());
            }
            let manager = trimmed.split('@').next().unwrap_or("").trim();
            return match manager {
                "pnpm" | "npm" | "yarn" => Ok(manager.to_string()),
                _ => Err(format!(
                    "workspace detection blocked: unsupported packageManager '{}'. Remediation: use one of pnpm|npm|yarn.",
                    trimmed
                )),
            };
        }
    }

    if repo_root.join("pnpm-lock.yaml").exists() {
        return Ok("pnpm".to_string());
    }
    if repo_root.join("package-lock.json").exists() {
        return Ok("npm".to_string());
    }
    if repo_root.join("yarn.lock").exists() {
        return Ok("yarn".to_string());
    }

    Ok("npm".to_string())
}

pub fn validate_toolchain_requirements(repo_root: &Path) -> Result<(), String> {
    if let Some(expected) = read_optional_file(repo_root, ".nvmrc")? {
        let detected = run_version_command("node", &["--version"])?;
        if !version_matches(&expected, &detected) {
            return Err(format!(
                "toolchain check failed: node version mismatch (expected '{}', found '{}'). Remediation: switch local Node to match .nvmrc and rerun `nox session start`.",
                expected, detected
            ));
        }
    } else if let Some(expected) = read_optional_file(repo_root, ".node-version")? {
        let detected = run_version_command("node", &["--version"])?;
        if !version_matches(&expected, &detected) {
            return Err(format!(
                "toolchain check failed: node version mismatch (expected '{}', found '{}'). Remediation: switch local Node to match .node-version and rerun `nox session start`.",
                expected, detected
            ));
        }
    }

    if let Some(expected) = read_optional_file(repo_root, ".python-version")? {
        let detected = run_python_version()?;
        if !version_matches(&expected, &detected) {
            return Err(format!(
                "toolchain check failed: python version mismatch (expected '{}', found '{}'). Remediation: switch local Python to match .python-version and rerun `nox session start`.",
                expected, detected
            ));
        }
    }

    if let Some(expected) = read_optional_file(repo_root, "rust-toolchain.toml")? {
        let expected_channel = parse_rust_toolchain_channel(&expected);
        let detected = run_version_command("rustc", &["--version"])?;
        if !version_matches(&expected_channel, &detected) {
            return Err(format!(
                "toolchain check failed: rust version mismatch (expected '{}', found '{}'). Remediation: switch local Rust toolchain to match rust-toolchain.toml and rerun `nox session start`.",
                expected_channel, detected
            ));
        }
    }

    Ok(())
}

pub fn compute_env_state_marker(
    repo_root: &Path,
    manager: &str,
) -> Result<EnvMarkerSnapshot, String> {
    Ok(EnvMarkerSnapshot {
        manager: manager.to_string(),
        lockfile_hash: compute_lockfile_hash(repo_root, manager)?,
        toolchain_fingerprint: compute_toolchain_fingerprint(repo_root, manager)?,
    })
}

pub fn should_rerun_dependency_install_on_resume(
    install_strategy: InstallStrategy,
    previous: Option<&EnvMarkerSnapshot>,
    current: &EnvMarkerSnapshot,
) -> bool {
    match install_strategy {
        InstallStrategy::Always => true,
        InstallStrategy::Never => false,
        InstallStrategy::IfMissing => match previous {
            None => true,
            Some(prev) => {
                prev.lockfile_hash != current.lockfile_hash
                    || prev.toolchain_fingerprint != current.toolchain_fingerprint
            }
        },
    }
}

pub fn load_bootstrap_plan(config_path: &Path) -> Result<BootstrapPlan, String> {
    if !config_path.exists() {
        return Ok(BootstrapPlan {
            secrets_copy: None,
            dependency_install: None,
            install_strategy: InstallStrategy::IfMissing,
        });
    }
    let raw = std::fs::read_to_string(config_path)
        .map_err(|err| format!("failed to read config '{}': {err}", config_path.display()))?;

    let mut plan = BootstrapPlan {
        secrets_copy: None,
        dependency_install: None,
        install_strategy: InstallStrategy::IfMissing,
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
        if let Some(value) = parse_inline_value(trimmed, "install_strategy") {
            plan.install_strategy = parse_install_strategy(&value)?;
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

pub fn write_bootstrap_plan(config_path: &Path, plan: &BootstrapPlan) -> Result<(), String> {
    if let Some(parent) = config_path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| {
            format!(
                "failed to create bootstrap config directory '{}': {err}",
                parent.display()
            )
        })?;
    }
    std::fs::write(config_path, render_bootstrap_plan(plan)).map_err(|err| {
        format!(
            "failed to write bootstrap config '{}': {err}",
            config_path.display()
        )
    })
}

pub fn render_bootstrap_plan(plan: &BootstrapPlan) -> String {
    let mut lines = Vec::new();
    if let Some(command) = &plan.secrets_copy {
        lines.push("secrets_copy:".to_string());
        lines.push(format!(
            "  command: \"{}\"",
            escape_yaml_double_quoted(command)
        ));
    }
    if let Some(command) = &plan.dependency_install {
        lines.push("dependency_install:".to_string());
        lines.push(format!(
            "  command: \"{}\"",
            escape_yaml_double_quoted(command)
        ));
    }
    lines.push(format!(
        "install_strategy: \"{}\"",
        install_strategy_as_str(plan.install_strategy)
    ));
    lines.join("\n") + "\n"
}

fn parse_install_strategy(raw: &str) -> Result<InstallStrategy, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "never" => Ok(InstallStrategy::Never),
        "if-missing" => Ok(InstallStrategy::IfMissing),
        "always" => Ok(InstallStrategy::Always),
        other => Err(format!(
            "invalid install_strategy '{}': expected one of never|if-missing|always",
            other
        )),
    }
}

fn install_strategy_as_str(strategy: InstallStrategy) -> &'static str {
    match strategy {
        InstallStrategy::Never => "never",
        InstallStrategy::IfMissing => "if-missing",
        InstallStrategy::Always => "always",
    }
}

fn default_dependency_install_command(manager: &str) -> String {
    match manager {
        "pnpm" => "pnpm install".to_string(),
        "yarn" => "yarn install".to_string(),
        _ => "npm install".to_string(),
    }
}

fn prompt_optional_command<R: BufRead, W: Write>(
    input: &mut R,
    output: &mut W,
    prompt: &str,
    blank_default: Option<&str>,
) -> Result<Option<String>, String> {
    let raw = prompt_required_line(input, output, prompt, blank_default)?;
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        Ok(None)
    } else {
        Ok(Some(trimmed.to_string()))
    }
}

fn prompt_required_line<R: BufRead, W: Write>(
    input: &mut R,
    output: &mut W,
    prompt: &str,
    blank_default: Option<&str>,
) -> Result<String, String> {
    write!(output, "{prompt}")
        .map_err(|err| format!("wizard failed: unable to write prompt: {err}"))?;
    output
        .flush()
        .map_err(|err| format!("wizard failed: unable to flush prompt: {err}"))?;

    let mut line = String::new();
    input
        .read_line(&mut line)
        .map_err(|err| format!("wizard failed: unable to read input: {err}"))?;
    let trimmed = line.trim().to_string();
    if trimmed.is_empty() {
        Ok(blank_default.unwrap_or("").to_string())
    } else {
        Ok(trimmed)
    }
}

fn escape_yaml_double_quoted(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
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

fn parse_package_manager_field(package_json: &str) -> Option<String> {
    let key = "\"packageManager\"";
    let key_idx = package_json.find(key)?;
    let after_key = &package_json[key_idx + key.len()..];
    let colon_idx = after_key.find(':')?;
    let value_candidate = after_key[colon_idx + 1..].trim_start();
    if !value_candidate.starts_with('"') {
        return None;
    }

    let rest = &value_candidate[1..];
    let end_quote = rest.find('"')?;
    Some(rest[..end_quote].to_string())
}

fn compute_lockfile_hash(repo_root: &Path, manager: &str) -> Result<String, String> {
    let lockfile = match manager {
        "pnpm" => repo_root.join("pnpm-lock.yaml"),
        "yarn" => repo_root.join("yarn.lock"),
        _ => repo_root.join("package-lock.json"),
    };
    if !lockfile.exists() {
        return Ok("none".to_string());
    }
    let bytes = std::fs::read(&lockfile)
        .map_err(|err| format!("failed to read lockfile '{}': {err}", lockfile.display()))?;
    Ok(stable_hash_hex(&bytes))
}

fn compute_toolchain_fingerprint(repo_root: &Path, manager: &str) -> Result<String, String> {
    let (node_source, node_value) = read_first_tool_file(
        repo_root,
        &[(".nvmrc", "nvmrc"), (".node-version", "node-version")],
    )?;
    let (python_source, python_value) =
        read_first_tool_file(repo_root, &[(".python-version", "python-version")])?;
    let (rust_source, rust_value) =
        read_first_tool_file(repo_root, &[("rust-toolchain.toml", "rust-toolchain.toml")])?;

    let canonical = format!(
        "v=1\nnode={}:{}\npython={}:{}\nrust={}:{}\nmanager={}\n",
        node_source, node_value, python_source, python_value, rust_source, rust_value, manager
    );
    Ok(stable_hash_hex(canonical.as_bytes()))
}

fn read_optional_file(repo_root: &Path, filename: &str) -> Result<Option<String>, String> {
    let path = repo_root.join(filename);
    if !path.exists() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(&path)
        .map_err(|err| format!("failed to read toolchain file '{}': {err}", path.display()))?;
    Ok(Some(raw.trim().to_string()))
}

fn run_version_command(program: &str, args: &[&str]) -> Result<String, String> {
    let output = Command::new(program)
        .args(args)
        .output()
        .map_err(|_| {
            format!(
                "toolchain check failed: '{}' is not available. Remediation: install required toolchain and rerun `nox session start`.",
                program
            )
        })?;
    if !output.status.success() {
        return Err(format!(
            "toolchain check failed: unable to resolve '{}' version. Remediation: fix local toolchain setup and rerun `nox session start`.",
            program
        ));
    }
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if !stdout.is_empty() {
        return Ok(stdout);
    }
    Ok(String::from_utf8_lossy(&output.stderr).trim().to_string())
}

fn run_python_version() -> Result<String, String> {
    match run_version_command("python", &["--version"]) {
        Ok(value) => Ok(value),
        Err(_) => run_version_command("python3", &["--version"]),
    }
}

fn parse_rust_toolchain_channel(raw: &str) -> String {
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("channel") {
            let value = trimmed
                .split_once('=')
                .map(|(_, rhs)| rhs.trim().trim_matches('"').trim_matches('\''))
                .unwrap_or(trimmed);
            return value.to_string();
        }
    }
    raw.to_string()
}

fn version_matches(expected: &str, detected: &str) -> bool {
    let expected_norm = expected.trim().trim_start_matches('v').to_ascii_lowercase();
    let detected_norm = detected.trim().trim_start_matches('v').to_ascii_lowercase();
    detected_norm.contains(&expected_norm)
}

fn read_first_tool_file(
    repo_root: &Path,
    candidates: &[(&str, &str)],
) -> Result<(String, String), String> {
    for (filename, source) in candidates {
        let path = repo_root.join(filename);
        if path.exists() {
            let raw = std::fs::read_to_string(&path).map_err(|err| {
                format!("failed to read toolchain file '{}': {err}", path.display())
            })?;
            return Ok(((*source).to_string(), raw.trim().to_string()));
        }
    }
    Ok(("none".to_string(), "none".to_string()))
}

fn stable_hash_hex(bytes: &[u8]) -> String {
    const FNV_OFFSET: u64 = 0xcbf29ce484222325;
    const FNV_PRIME: u64 = 0x100000001b3;
    let mut hash = FNV_OFFSET;
    for byte in bytes {
        hash ^= *byte as u64;
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    format!("{hash:016x}")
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
        if should_run_dependency_install(worktree_path, plan.install_strategy) {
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
    }
    Ok(BootstrapRunResult { steps })
}

fn should_run_dependency_install(worktree_path: &Path, strategy: InstallStrategy) -> bool {
    match strategy {
        InstallStrategy::Never => false,
        InstallStrategy::Always => true,
        InstallStrategy::IfMissing => !worktree_path.join("node_modules").exists(),
    }
}

pub fn will_run_dependency_install(worktree_path: &Path, plan: &BootstrapPlan) -> bool {
    plan.dependency_install.is_some()
        && should_run_dependency_install(worktree_path, plan.install_strategy)
}

fn run_bootstrap_step(
    session_root: &Path,
    worktree_path: &Path,
    step_name: &'static str,
    command_str: &str,
    timeout: Duration,
) -> Result<BootstrapStepResult, String> {
    let session_id = session_root
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    let session_shaped = worktree_path
        .file_name()
        .and_then(|value| value.to_str())
        .map(|value| value == "worktree")
        .unwrap_or(false)
        && worktree_path
            .parent()
            .and_then(|value| value.file_name())
            .and_then(|value| value.to_str())
            .map(|value| value == session_id)
            .unwrap_or(false);

    if !(worktree_path.starts_with(session_root) || session_shaped) {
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
                session_root
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(""),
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
                session_root
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(""),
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
