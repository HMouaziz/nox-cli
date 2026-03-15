#[path = "../src/session/bootstrap.rs"]
mod session_bootstrap;

use session_bootstrap::{execute_bootstrap_steps_with_timeout, BootstrapPlan};
use std::path::Path;
use std::process::Command;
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

#[test]
fn enforces_step_order_secrets_before_dependency() {
    let temp = tempfile::tempdir().expect("tempdir");
    let session_root = temp.path().join("session");
    let worktree = session_root.join("worktree");
    std::fs::create_dir_all(&worktree).expect("create worktree");

    let plan = BootstrapPlan {
        secrets_copy: Some(command_append("secrets_copy")),
        dependency_install: Some(command_append("dependency_install")),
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
        vec![
            "secrets_copy".to_string(),
            "dependency_install".to_string()
        ]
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
