#[path = "../src/session/bootstrap.rs"]
mod session_bootstrap;

use session_bootstrap::{
    detect_package_manager, execute_bootstrap_steps_with_timeout, load_bootstrap_plan,
    run_env_setup_wizard, BootstrapPlan, InstallStrategy,
};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

fn command_fail() -> String {
    if cfg!(windows) {
        "exit /b 3".to_string()
    } else {
        "exit 3".to_string()
    }
}

fn command_sleep_one_second() -> String {
    if cfg!(windows) {
        "powershell -NoProfile -Command \"Start-Sleep -Seconds 1\"".to_string()
    } else {
        "sleep 1".to_string()
    }
}

fn command_append(line: &str) -> String {
    if cfg!(windows) {
        format!("echo {line}>> order.txt")
    } else {
        format!("printf \"{line}\\n\" >> order.txt")
    }
}

fn read_trimmed_lines(path: &Path) -> Vec<String> {
    std::fs::read_to_string(path)
        .expect("read order file")
        .lines()
        .map(|line| line.trim().to_string())
        .filter(|line| !line.is_empty())
        .collect()
}

fn default_worktree_path(repo: &Path, session_id: &str) -> std::path::PathBuf {
    repo.parent()
        .expect("repo parent")
        .join(".nox-worktrees")
        .join(repo.file_name().expect("repo name"))
        .join(session_id)
        .join("worktree")
}

fn write_strategy_fixture(repo_root: &Path, strategy: &str, dependency_command: &str) {
    std::fs::create_dir_all(repo_root.join(".nox")).expect("create .nox");
    let config = format!(
        "dependency_install:\n  command: \"{}\"\ninstall_strategy: \"{}\"\n",
        dependency_command, strategy
    );
    std::fs::write(repo_root.join(".nox").join("session.yaml"), config).expect("write config");
}

#[test]
fn enforces_step_order_secrets_before_dependency() {
    let temp = tempfile::tempdir().expect("tempdir");
    let session_root = temp.path().join("session");
    let worktree = session_root.join("worktree");
    std::fs::create_dir_all(&worktree).expect("create worktree");

    let plan = BootstrapPlan {
        secrets_copy: Some(command_append("secrets_copy")),
        dependency_install: Some(command_append("dependency_install")),
        install_strategy: InstallStrategy::IfMissing,
    };

    let result = execute_bootstrap_steps_with_timeout(
        &session_root,
        &worktree,
        &plan,
        Duration::from_secs(5),
    )
    .expect("bootstrap executes");
    assert_eq!(result.steps.len(), 2);
    assert_eq!(result.steps[0].step_name, "secrets_copy");
    assert_eq!(result.steps[1].step_name, "dependency_install");

    let order = read_trimmed_lines(&worktree.join("order.txt"));
    assert_eq!(
        order,
        vec!["secrets_copy".to_string(), "dependency_install".to_string()]
    );
}

#[test]
fn blocks_non_worktree_execution_when_worktree_escapes_session_root() {
    let temp = tempfile::tempdir().expect("tempdir");
    let session_root = temp.path().join("session");
    let outside = temp.path().join("outside-worktree");
    std::fs::create_dir_all(&outside).expect("create outside path");

    let plan = BootstrapPlan {
        secrets_copy: Some(command_append("secrets_copy")),
        dependency_install: None,
        install_strategy: InstallStrategy::IfMissing,
    };

    let err = execute_bootstrap_steps_with_timeout(
        &session_root,
        &outside,
        &plan,
        Duration::from_secs(5),
    )
    .expect_err("expected cwd guard error");
    assert!(err.contains("escaped session root"), "err={err}");
}

#[test]
fn timeout_marks_step_failed_and_stops_remaining_required_steps() {
    let temp = tempfile::tempdir().expect("tempdir");
    let session_root = temp.path().join("session");
    let worktree = session_root.join("worktree");
    std::fs::create_dir_all(&worktree).expect("create worktree");

    let plan = BootstrapPlan {
        secrets_copy: Some(command_sleep_one_second()),
        dependency_install: Some(command_append("dependency_should_not_run")),
        install_strategy: InstallStrategy::IfMissing,
    };

    let result = execute_bootstrap_steps_with_timeout(
        &session_root,
        &worktree,
        &plan,
        Duration::from_millis(100),
    )
    .expect("bootstrap result");

    assert_eq!(result.steps.len(), 1);
    assert_eq!(result.steps[0].step_name, "secrets_copy");
    assert_eq!(result.steps[0].exit_code, 124);
    assert!(
        !worktree.join("order.txt").exists(),
        "dependency step should not run after timeout"
    );
}

#[test]
fn first_failing_required_step_stops_following_step() {
    let temp = tempfile::tempdir().expect("tempdir");
    let session_root = temp.path().join("session");
    let worktree = session_root.join("worktree");
    std::fs::create_dir_all(&worktree).expect("create worktree");

    let plan = BootstrapPlan {
        secrets_copy: Some(command_fail()),
        dependency_install: Some(command_append("dependency_should_not_run")),
        install_strategy: InstallStrategy::IfMissing,
    };

    let result = execute_bootstrap_steps_with_timeout(
        &session_root,
        &worktree,
        &plan,
        Duration::from_secs(5),
    )
    .expect("bootstrap result");

    assert_eq!(result.steps.len(), 1);
    assert_eq!(result.steps[0].step_name, "secrets_copy");
    assert_ne!(result.steps[0].exit_code, 0);
    assert!(
        !worktree.join("order.txt").exists(),
        "dependency step should not run after failure"
    );
}

fn run_nox<I, S>(cwd: &Path, args: I) -> std::process::Output
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    Command::new(env!("CARGO_BIN_EXE_nox"))
        .current_dir(cwd)
        .args(args)
        .output()
        .expect("run nox")
}

fn run_nox_with_stdin<I, S>(cwd: &Path, args: I, stdin_text: &str) -> std::process::Output
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    let mut child = Command::new(env!("CARGO_BIN_EXE_nox"))
        .current_dir(cwd)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn nox");
    {
        use std::io::Write;

        let mut stdin = child.stdin.take().expect("child stdin");
        stdin
            .write_all(stdin_text.as_bytes())
            .expect("write child stdin");
    }
    child.wait_with_output().expect("wait nox")
}

fn init_git_repo(path: &Path) {
    let run = |args: &[&str]| {
        let output = Command::new("git")
            .current_dir(path)
            .args(args)
            .output()
            .expect("run git");
        assert!(
            output.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&output.stderr)
        );
    };

    run(&["init"]);
    run(&["config", "user.email", "nox@example.com"]);
    run(&["config", "user.name", "nox test"]);
    std::fs::write(path.join("README.md"), "seed\n").expect("write seed");
    run(&["add", "README.md"]);
    run(&["commit", "-m", "seed"]);
}

fn command_true() -> &'static str {
    if cfg!(windows) {
        "echo ok"
    } else {
        "true"
    }
}

fn fixture_template(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("bootstrap")
        .join(name)
        .join("session.yaml");
    std::fs::read_to_string(path).expect("read fixture template")
}

fn materialize_fixture(repo_root: &Path, fixture_name: &str) {
    std::fs::create_dir_all(repo_root.join(".nox")).expect("create .nox");
    let rendered = fixture_template(fixture_name)
        .replace("__SUCCESS_CMD__", command_true())
        .replace("__FAIL_CMD__", &command_fail());
    std::fs::write(repo_root.join(".nox").join("session.yaml"), rendered)
        .expect("write rendered fixture");
}

#[test]
fn wizard_happy_path_writes_bounded_bootstrap_config() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    std::fs::write(
        temp.path().join("package.json"),
        "{\n  \"name\": \"demo\",\n  \"packageManager\": \"pnpm@9.0.0\"\n}\n",
    )
    .expect("write package json");

    let mut input = std::io::Cursor::new("copy-secrets.cmd\n\nalways\n");
    let mut output = Vec::new();
    let config_path =
        run_env_setup_wizard(temp.path(), &mut input, &mut output).expect("wizard should succeed");

    assert_eq!(config_path, temp.path().join(".nox").join("session.yaml"));
    let raw = std::fs::read_to_string(&config_path).expect("read wizard config");
    assert!(raw.contains("secrets_copy:"), "raw={raw}");
    assert!(raw.contains("command: \"copy-secrets.cmd\""), "raw={raw}");
    assert!(raw.contains("dependency_install:"), "raw={raw}");
    assert!(raw.contains("command: \"pnpm install\""), "raw={raw}");
    assert!(raw.contains("install_strategy: \"always\""), "raw={raw}");
    assert!(
        !raw.contains("worktree_root"),
        "wizard checkpoint-1 must stay bounded to env/bootstrap config: {raw}"
    );

    let rendered_output = String::from_utf8(output).expect("utf8 wizard output");
    assert!(
        rendered_output.contains("Scope: env/bootstrap setup only."),
        "output={rendered_output}"
    );
    assert!(
        rendered_output.contains("Secrets copy is optional."),
        "output={rendered_output}"
    );
    assert!(
        rendered_output.contains("runs first inside each session worktree"),
        "output={rendered_output}"
    );
    assert!(
        rendered_output.contains("Dependency install runs after secrets copy"),
        "output={rendered_output}"
    );
}

#[test]
fn session_wizard_cli_entrypoint_accepts_happy_path_input() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let output = run_nox_with_stdin(temp.path(), ["session", "wizard"], "\nnpm ci\nif-missing\n");
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let config_path = temp.path().join(".nox").join("session.yaml");
    let raw = std::fs::read_to_string(&config_path).expect("read wizard config");
    assert!(!raw.contains("secrets_copy:"), "raw={raw}");
    assert!(raw.contains("dependency_install:"), "raw={raw}");
    assert!(raw.contains("command: \"npm ci\""), "raw={raw}");
    assert!(
        raw.contains("install_strategy: \"if-missing\""),
        "raw={raw}"
    );
}

#[test]
fn wizard_updates_existing_supported_config_deterministically() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    std::fs::create_dir_all(temp.path().join(".nox")).expect("create .nox");
    std::fs::write(
        temp.path().join(".nox").join("session.yaml"),
        "secrets_copy:\n  command: \"old-secrets\"\ndependency_install:\n  command: \"old-install\"\ninstall_strategy: \"never\"\n",
    )
    .expect("seed existing config");

    let mut input = std::io::Cursor::new("\nyarn install\nalways\n");
    let mut output = Vec::new();
    let config_path = run_env_setup_wizard(temp.path(), &mut input, &mut output)
        .expect("wizard should update config");

    let raw = std::fs::read_to_string(&config_path).expect("read updated config");
    assert_eq!(
        raw,
        "dependency_install:\n  command: \"yarn install\"\ninstall_strategy: \"always\"\n"
    );

    let plan = load_bootstrap_plan(&config_path).expect("load updated plan");
    assert_eq!(plan.secrets_copy, None);
    assert_eq!(plan.dependency_install.as_deref(), Some("yarn install"));
    assert_eq!(plan.install_strategy, InstallStrategy::Always);
}

#[test]
fn persisted_state_contains_required_bootstrap_reporting_fields() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    materialize_fixture(temp.path(), "dependency-heavy");

    let output = run_nox(
        temp.path(),
        ["session", "start", "--id", "ses-bootstrap-schema"],
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-bootstrap-schema")
        .join("state.json");
    let raw = std::fs::read_to_string(state_path).expect("read state");
    assert!(raw.contains("\"step_name\": \"secrets_copy\""));
    assert!(raw.contains("\"command\": \""));
    assert!(raw.contains("\"exit_code\": 0"));
    assert!(raw.contains("\"started_at_epoch_ms\": "));
    assert!(raw.contains("\"finished_at_epoch_ms\": "));
    assert!(raw.contains("\"duration_ms\": "));
    assert!(raw.contains("\"timed_out\": false"));
    assert!(raw.contains("\"stdout_log_path\": \""));
    assert!(raw.contains("\"stderr_log_path\": \""));
}

#[test]
fn fixture_minimal_bootstrap_is_deterministic() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    materialize_fixture(temp.path(), "minimal");

    let output = run_nox(temp.path(), ["session", "start", "--id", "ses-minimal"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-minimal")
        .join("state.json");
    let raw = std::fs::read_to_string(state_path).expect("read state");
    assert_eq!(raw.matches("\"step_name\"").count(), 1);
    assert!(raw.contains("\"state\": \"active\""));
}

#[test]
fn fixture_dependency_heavy_bootstrap_records_two_steps() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    materialize_fixture(temp.path(), "dependency-heavy");

    let output = run_nox(temp.path(), ["session", "start", "--id", "ses-heavy"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-heavy")
        .join("state.json");
    let raw = std::fs::read_to_string(state_path).expect("read state");
    assert_eq!(raw.matches("\"step_name\"").count(), 2);
    assert!(raw.contains("\"step_name\": \"secrets_copy\""));
    assert!(raw.contains("\"step_name\": \"dependency_install\""));
}

#[test]
fn fixture_failure_injected_bootstrap_stops_and_marks_failed() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    materialize_fixture(temp.path(), "failure-injected");

    let output = run_nox(temp.path(), ["session", "start", "--id", "ses-failure"]);
    assert!(!output.status.success(), "expected bootstrap failure");

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-failure")
        .join("state.json");
    let raw = std::fs::read_to_string(state_path).expect("read state");
    assert_eq!(raw.matches("\"step_name\"").count(), 1);
    assert!(raw.contains("\"step_name\": \"secrets_copy\""));
    assert!(raw.contains("\"state\": \"failed\""));

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("session start failed: bootstrap step 'secrets_copy' exited"),
        "stderr should include deterministic fail-fast failure shape: {stderr}"
    );
}

#[test]
fn absent_config_runs_zero_bootstrap_steps_and_emits_skipped_contract() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let output = run_nox(temp.path(), ["session", "start", "--id", "ses-no-config"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("bootstrap_status=skipped"),
        "stdout should include skipped status: {stdout}"
    );
    assert!(
        stdout.contains("bootstrap_steps=0"),
        "stdout should include zero steps: {stdout}"
    );

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-no-config")
        .join("state.json");
    let raw = std::fs::read_to_string(state_path).expect("read state");
    assert!(raw.contains("\"state\": \"active\""));
    assert!(raw.contains("bootstrap skipped: no configured steps"));
    assert_eq!(raw.matches("\"step_name\"").count(), 0);
}

#[test]
fn manager_detection_precedence_prefers_workspace_over_package_manager() {
    let temp = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        temp.path().join("pnpm-workspace.yaml"),
        "packages:\n  - apps/*\n",
    )
    .expect("write workspace");
    std::fs::write(
        temp.path().join("package.json"),
        "{\n  \"name\": \"demo\",\n  \"packageManager\": \"npm@10.5.0\"\n}\n",
    )
    .expect("write package json");

    let manager = detect_package_manager(temp.path()).expect("detect manager");
    assert_eq!(manager, "pnpm");
}

#[test]
fn manager_detection_precedence_prefers_package_manager_over_lockfile() {
    let temp = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        temp.path().join("package.json"),
        "{\n  \"name\": \"demo\",\n  \"packageManager\": \"pnpm@9.0.0\"\n}\n",
    )
    .expect("write package json");
    std::fs::write(temp.path().join("package-lock.json"), "{}\n").expect("write lockfile");

    let manager = detect_package_manager(temp.path()).expect("detect manager");
    assert_eq!(manager, "pnpm");
}

#[test]
fn manager_detection_lockfile_precedence_prefers_pnpm_lock() {
    let temp = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        temp.path().join("pnpm-lock.yaml"),
        "lockfileVersion: '9.0'\n",
    )
    .expect("write pnpm lock");
    std::fs::write(temp.path().join("package-lock.json"), "{}\n").expect("write npm lock");

    let manager = detect_package_manager(temp.path()).expect("detect manager");
    assert_eq!(manager, "pnpm");
}

#[test]
fn manager_detection_defaults_to_npm_when_no_signals_exist() {
    let temp = tempfile::tempdir().expect("tempdir");
    let manager = detect_package_manager(temp.path()).expect("detect manager");
    assert_eq!(manager, "npm");
}

#[test]
fn manager_detection_blocks_conflicting_package_manager_value() {
    let temp = tempfile::tempdir().expect("tempdir");
    std::fs::write(
        temp.path().join("package.json"),
        "{\n  \"name\": \"demo\",\n  \"packageManager\": \"npm@10.0.0, pnpm@9.0.0\"\n}\n",
    )
    .expect("write package json");

    let err = detect_package_manager(temp.path()).expect_err("expected conflict block");
    assert!(
        err.contains("conflicting packageManager signals at same precedence level"),
        "err={err}"
    );
}

#[test]
fn install_strategy_never_skips_dependency_install() {
    let temp = tempfile::tempdir().expect("tempdir");
    let session_root = temp.path().join("session");
    let worktree = session_root.join("worktree");
    std::fs::create_dir_all(&worktree).expect("create worktree");

    let plan = BootstrapPlan {
        secrets_copy: Some(command_append("secrets_copy")),
        dependency_install: Some(command_append("dependency_install")),
        install_strategy: InstallStrategy::Never,
    };

    let result = execute_bootstrap_steps_with_timeout(
        &session_root,
        &worktree,
        &plan,
        Duration::from_secs(5),
    )
    .expect("bootstrap executes");
    assert_eq!(result.steps.len(), 1);
    assert_eq!(result.steps[0].step_name, "secrets_copy");
}

#[test]
fn install_strategy_if_missing_runs_only_when_node_modules_missing() {
    let temp = tempfile::tempdir().expect("tempdir");
    let session_root = temp.path().join("session");
    let worktree = session_root.join("worktree");
    std::fs::create_dir_all(&worktree).expect("create worktree");

    let plan = BootstrapPlan {
        secrets_copy: None,
        dependency_install: Some(command_append("dependency_install")),
        install_strategy: InstallStrategy::IfMissing,
    };

    let first = execute_bootstrap_steps_with_timeout(
        &session_root,
        &worktree,
        &plan,
        Duration::from_secs(5),
    )
    .expect("first run");
    assert_eq!(first.steps.len(), 1);
    assert_eq!(first.steps[0].step_name, "dependency_install");

    std::fs::create_dir_all(worktree.join("node_modules")).expect("create node_modules");
    let second = execute_bootstrap_steps_with_timeout(
        &session_root,
        &worktree,
        &plan,
        Duration::from_secs(5),
    )
    .expect("second run");
    assert_eq!(second.steps.len(), 0);
}

#[test]
fn install_strategy_always_runs_even_when_node_modules_present() {
    let temp = tempfile::tempdir().expect("tempdir");
    let session_root = temp.path().join("session");
    let worktree = session_root.join("worktree");
    std::fs::create_dir_all(worktree.join("node_modules")).expect("create node_modules");

    let plan = BootstrapPlan {
        secrets_copy: None,
        dependency_install: Some(command_append("dependency_install")),
        install_strategy: InstallStrategy::Always,
    };

    let result = execute_bootstrap_steps_with_timeout(
        &session_root,
        &worktree,
        &plan,
        Duration::from_secs(5),
    )
    .expect("bootstrap executes");
    assert_eq!(result.steps.len(), 1);
    assert_eq!(result.steps[0].step_name, "dependency_install");
}

#[test]
fn env_marker_is_persisted_with_required_fields() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    write_strategy_fixture(temp.path(), "if-missing", &command_append("install"));

    let output = run_nox(temp.path(), ["session", "start", "--id", "ses-marker"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let marker_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-marker")
        .join("env-state.json");
    let raw = std::fs::read_to_string(&marker_path).expect("read env marker");
    assert!(raw.contains("\"manager\": "));
    assert!(raw.contains("\"lockfile_hash\": "));
    assert!(raw.contains("\"toolchain_fingerprint\": "));
}

#[test]
fn resume_rerun_triggers_only_on_lockfile_change_or_strategy_always() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    write_strategy_fixture(temp.path(), "if-missing", &command_append("install"));

    let first = run_nox(temp.path(), ["session", "start", "--id", "ses-trigger"]);
    assert!(
        first.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&first.stderr)
    );

    let install_log = default_worktree_path(temp.path(), "ses-trigger").join("order.txt");
    assert_eq!(read_trimmed_lines(&install_log).len(), 1);

    let resume_no_change = run_nox(
        temp.path(),
        ["session", "start", "--id", "ses-trigger", "--resume"],
    );
    assert!(
        resume_no_change.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&resume_no_change.stderr)
    );
    assert_eq!(read_trimmed_lines(&install_log).len(), 1);

    std::fs::write(
        temp.path().join("package-lock.json"),
        "{\n  \"lockfileVersion\": 3\n}\n",
    )
    .expect("write lockfile");
    let resume_lock_change = run_nox(
        temp.path(),
        ["session", "start", "--id", "ses-trigger", "--resume"],
    );
    assert!(
        resume_lock_change.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&resume_lock_change.stderr)
    );
    assert_eq!(read_trimmed_lines(&install_log).len(), 2);

    write_strategy_fixture(temp.path(), "always", &command_append("install"));
    let resume_always = run_nox(
        temp.path(),
        ["session", "start", "--id", "ses-trigger", "--resume"],
    );
    assert!(
        resume_always.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&resume_always.stderr)
    );
    assert_eq!(read_trimmed_lines(&install_log).len(), 3);
}

#[test]
fn toolchain_rust_mismatch_blocks_session_start_with_deterministic_remediation() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    std::fs::write(
        temp.path().join("rust-toolchain.toml"),
        "[toolchain]\nchannel = \"0.0.0\"\n",
    )
    .expect("write rust toolchain");

    let output = run_nox(
        temp.path(),
        ["session", "start", "--id", "ses-rust-mismatch"],
    );
    assert!(!output.status.success(), "expected mismatch failure");

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("toolchain check failed: rust version mismatch"),
        "stderr={stderr}"
    );
    assert!(
        stderr.contains("Remediation: switch local Rust toolchain to match rust-toolchain.toml"),
        "stderr={stderr}"
    );
}

#[test]
fn toolchain_mismatch_blocks_before_dependency_install_runs() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    write_strategy_fixture(temp.path(), "always", &command_append("dependency_install"));
    std::fs::write(
        temp.path().join("rust-toolchain.toml"),
        "[toolchain]\nchannel = \"0.0.0\"\n",
    )
    .expect("write rust toolchain");

    let output = run_nox(temp.path(), ["session", "start", "--id", "ses-rust-gate"]);
    assert!(!output.status.success(), "expected mismatch failure");

    let install_log = default_worktree_path(temp.path(), "ses-rust-gate").join("order.txt");
    assert!(
        !install_log.exists(),
        "dependency install should not run on toolchain mismatch"
    );
}
