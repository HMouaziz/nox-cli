use std::path::PathBuf;
use std::time::Duration;

use nox_core::allowlist::Allowlist;
use nox_core::runner::{
    run_command, run_command_and_log, run_command_and_log_with_timeout, RunnerErrorKind,
};
use tempfile::tempdir;

#[test]
fn rejects_disallowed_command() {
    let allowlist = Allowlist::default();
    let worktree_path = PathBuf::from(".");
    let cmd = vec!["definitely-not-allowed".to_string()];

    let err = run_command(&worktree_path, &cmd, &allowlist).expect_err("should reject");
    assert_eq!(err.kind, RunnerErrorKind::DisallowedCommand);
}

#[test]
fn allowed_command_writes_log() {
    let allowlist = Allowlist::default();
    let tmp = tempdir().expect("temp dir");
    let worktree_path = tmp.path();
    let log_path = tmp.path().join(".nox").join("runs").join("test-run").join("logs").join("step.log");

    let cmd = vec!["cmd".to_string(), "/C".to_string(), "echo".to_string(), "hello".to_string()];

    run_command_and_log(worktree_path, &cmd, &allowlist, &log_path)
        .expect("allowed command runs");

    let contents = std::fs::read_to_string(&log_path).expect("log file exists");
    assert!(contents.contains("hello"));
}

#[test]
fn times_out_long_command() {
    let allowlist = Allowlist::default();
    let tmp = tempdir().expect("temp dir");
    let worktree_path = tmp.path();
    let log_path = tmp.path().join(".nox").join("runs").join("test-run").join("logs").join("timeout.log");

    let cmd = vec![
        "powershell".to_string(),
        "-Command".to_string(),
        "Start-Sleep".to_string(),
        "-Seconds".to_string(),
        "5".to_string(),
    ];

    let err = run_command_and_log_with_timeout(
        worktree_path,
        &cmd,
        &allowlist,
        &log_path,
        Some(Duration::from_millis(100)),
    )
    .expect_err("should time out");

    assert_eq!(err.kind, RunnerErrorKind::Timeout);
}

#[test]
fn rules_enforce_command_allowlist() {
    let allowlist = Allowlist::from_rules(&vec!["git".to_string()]);
    let worktree_path = PathBuf::from(".");
    let cmd = vec!["powershell".to_string(), "-Command".to_string(), "Get-Date".to_string()];

    let err = run_command(&worktree_path, &cmd, &allowlist).expect_err("should reject");
    assert_eq!(err.kind, RunnerErrorKind::DisallowedCommand);
}
