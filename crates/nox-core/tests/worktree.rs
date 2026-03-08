use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use nox_core::worktree::create_worktree;
use tempfile::tempdir;

static GIT_LOCK: Mutex<()> = Mutex::new(());

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crate dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn unique_run_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("time")
        .as_nanos();
    format!("test-{nanos}")
}

#[test]
fn creates_worktree_for_run_id() {
    let _lock = GIT_LOCK.lock().unwrap();
    let repo_root = repo_root();
    let run_id = unique_run_id();

    let worktree = create_worktree(&repo_root, &run_id).expect("worktree created");

    let expected_suffix = PathBuf::from(".nox")
        .join("runs")
        .join(&run_id)
        .join("worktree");

    assert!(worktree.path.ends_with(&expected_suffix));
    assert_ne!(worktree.path, repo_root);
    assert!(worktree.path.starts_with(&repo_root));
    assert!(worktree.path.exists());
}

#[test]
fn worktree_is_not_auto_removed() {
    let _lock = GIT_LOCK.lock().unwrap();
    let repo_root = repo_root();
    let run_id = unique_run_id();

    let worktree = create_worktree(&repo_root, &run_id).expect("worktree created");

    assert!(worktree.path.exists(), "worktree should remain on disk");
}

#[test]
fn fails_when_not_git_repo() {
    let dir = tempdir().expect("temp dir");
    let run_id = unique_run_id();

    let err = create_worktree(dir.path(), &run_id).expect_err("not a git repo");
    assert!(err.to_string().contains("not a git repository"));
}
