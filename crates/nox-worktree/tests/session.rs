use nox_worktree::{branch_exists, branch_name, cleanup_session, create_worktree, run_path, worktree_path};
use std::fs;
use std::path::Path;
use std::process::Command;

fn init_repo(root: &Path) {
    let status = Command::new("git")
        .arg("init")
        .arg(root)
        .status()
        .expect("git init");
    assert!(status.success(), "git init failed");

    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("config")
        .arg("user.email")
        .arg("nox@example.com")
        .status()
        .expect("git config email");
    assert!(status.success());

    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("config")
        .arg("user.name")
        .arg("nox")
        .status()
        .expect("git config name");
    assert!(status.success());

    fs::write(root.join("README.md"), "ok").expect("write file");
    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("add")
        .arg(".")
        .status()
        .expect("git add");
    assert!(status.success());

    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("commit")
        .arg("-m")
        .arg("init")
        .status()
        .expect("git commit");
    assert!(status.success());
}

fn worktree_count(repo_root: &Path) -> usize {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .arg("worktree")
        .arg("list")
        .arg("--porcelain")
        .output()
        .expect("git worktree list");
    let listing = String::from_utf8_lossy(&output.stdout);
    listing
        .lines()
        .filter(|line| line.starts_with("worktree "))
        .count()
}

#[test]
fn create_worktree_path() {
    let temp = tempfile::tempdir().expect("temp dir");
    let repo = temp.path().to_path_buf();
    init_repo(&repo);
    let session_id = "session-create";

    let path = create_worktree(&repo, session_id).expect("create worktree");
    let expected = worktree_path(&repo, session_id);
    assert_eq!(path, expected);
    assert!(path.exists(), "worktree path exists");

    let branch = branch_name(session_id);
    assert!(branch_exists(&repo, session_id).expect("branch exists"));
    assert!(!branch.is_empty());
}

#[test]
fn create_idempotent() {
    let temp = tempfile::tempdir().expect("temp dir");
    let repo = temp.path().to_path_buf();
    init_repo(&repo);

    let session_id = "session-idempotent";
    let first = create_worktree(&repo, session_id).expect("first create");
    assert!(first.exists());
    assert_eq!(worktree_count(&repo), 2);

    let second = create_worktree(&repo, session_id).expect("second create");
    assert_eq!(first, second);
    assert_eq!(worktree_count(&repo), 2);
}

#[test]
fn cleanup_removes_state() {
    let temp = tempfile::tempdir().expect("temp dir");
    let repo = temp.path().to_path_buf();
    init_repo(&repo);

    let session_id = "session-cleanup";
    let path = create_worktree(&repo, session_id).expect("create worktree");
    assert!(path.exists());

    let run_dir = run_path(&repo, session_id);
    fs::create_dir_all(&run_dir).expect("create run dir");
    fs::write(run_dir.join("report.json"), "{}").expect("write report");

    cleanup_session(&repo, session_id).expect("cleanup");

    assert!(!path.exists(), "worktree removed");
    assert!(!run_dir.exists(), "run dir removed");
    assert!(
        !branch_exists(&repo, session_id).expect("branch exists check"),
        "branch removed"
    );

    cleanup_session(&repo, session_id).expect("cleanup idempotent");
}
