use nox_core::engine::build_tool_context_with_worktree;
use std::path::PathBuf;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use tempfile::TempDir;

fn unique_run_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("time")
        .as_nanos();
    format!("test-{nanos}")
}

fn init_git_repo() -> TempDir {
    let temp = TempDir::new().expect("tempdir");
    let root = temp.path();

    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("init")
        .status()
        .expect("git init");
    assert!(status.success());

    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("-c")
        .arg("user.name=test")
        .arg("-c")
        .arg("user.email=test@example.com")
        .arg("commit")
        .arg("--allow-empty")
        .arg("-m")
        .arg("init")
        .status()
        .expect("git commit");
    assert!(status.success());

    temp
}

#[test]
fn worktree_default_uses_worktree_root() {
    let temp = init_git_repo();
    let root = temp.path().to_path_buf();
    let run_id = unique_run_id();

    let ctx = build_tool_context_with_worktree(&root, &run_id).expect("context created");

    let expected_suffix = PathBuf::from(".nox")
        .join("runs")
        .join(&run_id)
        .join("worktree");

    assert!(ctx.worktree_path.ends_with(&expected_suffix));
    assert!(ctx.worktree_path.exists());
    assert_ne!(ctx.worktree_path, root);
}
