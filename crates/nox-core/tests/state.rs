use std::path::PathBuf;

use nox_core::state::RunState;
use nox_core::events::Event;
use nox_core::allowlist::Allowlist;
use nox_core::runner::run_command_and_log;
use nox_core::diff::get_diff;
use tempfile::tempdir;

#[test]
fn writes_and_reads_state() {
    let dir = tempdir().expect("temp dir");
    let root = dir.path();

    let state = RunState {
        run_id: "run-1".to_string(),
        spec_name: "example".to_string(),
        status: "running".to_string(),
        workspace_path: PathBuf::from("worktree"),
    };

    state.write_to(root).expect("write state");
    let loaded = RunState::read_from(root, "run-1").expect("read state");
    assert_eq!(state, loaded);
}

#[test]
fn durability_is_best_effort_only() {
    let dir = tempdir().expect("temp dir");
    let root = dir.path();

    let state = RunState {
        run_id: "run-best-effort".to_string(),
        spec_name: "example".to_string(),
        status: "queued".to_string(),
        workspace_path: PathBuf::from("worktree"),
    };

    state.write_to(root).expect("write state");
    let path = RunState::path_for_run(root, "run-best-effort");
    assert!(path.exists(), "state file exists");
    // No recovery logic is exercised in v0 (best-effort only).
}

#[test]
fn appends_events_jsonl() {
    let dir = tempdir().expect("temp dir");
    let root = dir.path();

    let e1 = Event {
        run_id: "run-1".to_string(),
        kind: "start".to_string(),
        message: "step 1".to_string(),
    };
    let e2 = Event {
        run_id: "run-1".to_string(),
        kind: "finish".to_string(),
        message: "step 1".to_string(),
    };

    e1.append_to(root).expect("append event 1");
    e2.append_to(root).expect("append event 2");

    let path = Event::path_for_run(root, "run-1");
    let contents = std::fs::read_to_string(path).expect("read events");
    let lines: Vec<&str> = contents.lines().collect();
    assert_eq!(lines.len(), 2);
}

#[test]
fn logs_written_under_runs_dir() {
    let dir = tempdir().expect("temp dir");
    let root = dir.path();
    let worktree_path = root;
    let run_id = "run-logs";
    let log_path = root
        .join(".nox")
        .join("runs")
        .join(run_id)
        .join("logs")
        .join("step.log");

    let allowlist = Allowlist::default();
    let cmd = vec!["cmd".to_string(), "/C".to_string(), "echo".to_string(), "log".to_string()];

    run_command_and_log(worktree_path, &cmd, &allowlist, &log_path)
        .expect("command runs");

    assert!(log_path.exists());
}

#[test]
fn retrieves_git_diff() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let repo_root = manifest_dir
        .parent()
        .expect("crate dir")
        .parent()
        .expect("repo root");
    let run_id = format!("diff-{}", std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("time")
        .as_nanos());

    let worktree = nox_core::worktree::create_worktree(&repo_root, &run_id)
        .expect("worktree created");
    let file_path = worktree.path.join("diff-test.txt");
    std::fs::write(&file_path, "changed").expect("write file");

    let _ = std::process::Command::new("git")
        .arg("-C")
        .arg(&worktree.path)
        .arg("add")
        .arg("-N")
        .arg("diff-test.txt")
        .status();

    let status = std::process::Command::new("git")
        .arg("-C")
        .arg(&worktree.path)
        .arg("status")
        .arg("--porcelain")
        .output()
        .expect("git status");
    assert!(
        !status.stdout.is_empty(),
        "expected dirty worktree for diff test"
    );

    let diff = get_diff(&worktree.path).expect("diff");
    assert!(diff.contains("diff-test.txt"));
}
