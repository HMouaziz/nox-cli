use nox_session::cleanup::run_session_cleanup;
use nox_session::{PipelineStep, SessionInput, SessionStatus};
use std::fs;
use std::path::Path;
use std::process::Command;

fn git_init(path: &Path) {
    let status = Command::new("git")
        .arg("-C")
        .arg(path)
        .arg("init")
        .status()
        .expect("git init");
    assert!(status.success());
}

fn git_worktree_add(repo: &Path, worktree: &Path, branch: &str) {
    let status = Command::new("git")
        .arg("-C")
        .arg(repo)
        .arg("worktree")
        .arg("add")
        .arg("-b")
        .arg(branch)
        .arg(worktree)
        .status()
        .expect("git worktree add");
    assert!(status.success());
}

fn git_worktree_list(repo: &Path) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .arg("worktree")
        .arg("list")
        .output()
        .expect("git worktree list");
    assert!(output.status.success());
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn git_branch_list(repo: &Path, branch: &str) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .arg("branch")
        .arg("--list")
        .arg(branch)
        .output()
        .expect("git branch");
    assert!(output.status.success());
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn git_status_clean(repo: &Path) -> bool {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .arg("status")
        .arg("--porcelain")
        .output()
        .expect("git status");
    output.status.success() && output.stdout.is_empty()
}

#[test]
fn session_cleanup_removes_worktree() {
    let temp = tempfile::tempdir().expect("temp dir");
    let repo = temp.path().join("repo");
    let worktree_root = temp.path().join("worktrees");
    fs::create_dir_all(&repo).expect("repo dir");
    fs::create_dir_all(&worktree_root).expect("worktree root");

    git_init(&repo);

    let session_id = "abc123";
    let worktree_path = worktree_root.join(session_id);
    let branch = format!("nox/{}", session_id);
    git_worktree_add(&repo, &worktree_path, &branch);

    let input = SessionInput {
        session_id: Some(session_id.to_string()),
        repo_root: repo.clone(),
        worktree_root: worktree_root.clone(),
        steps: vec![PipelineStep {
            module: "worktree".to_string(),
            action: "cleanup".to_string(),
            params: serde_json::json!({}),
        }],
    };

    let output = run_session_cleanup(&input).expect("cleanup");
    assert_eq!(output.status, SessionStatus::CleanedUp);

    let list = git_worktree_list(&repo);
    assert!(!list.contains(worktree_path.to_string_lossy().as_ref()));
    let branch_list = git_branch_list(&repo, &branch);
    assert!(branch_list.trim().is_empty());
    assert!(!worktree_path.exists());
    assert!(git_status_clean(&repo));
}

#[test]
fn session_cleanup_idempotent() {
    let temp = tempfile::tempdir().expect("temp dir");
    let repo = temp.path().join("repo");
    let worktree_root = temp.path().join("worktrees");
    fs::create_dir_all(&repo).expect("repo dir");
    fs::create_dir_all(&worktree_root).expect("worktree root");

    git_init(&repo);

    let session_id = "abc123";
    let worktree_path = worktree_root.join(session_id);
    let branch = format!("nox/{}", session_id);
    git_worktree_add(&repo, &worktree_path, &branch);

    let input = SessionInput {
        session_id: Some(session_id.to_string()),
        repo_root: repo.clone(),
        worktree_root: worktree_root.clone(),
        steps: vec![PipelineStep {
            module: "worktree".to_string(),
            action: "cleanup".to_string(),
            params: serde_json::json!({}),
        }],
    };

    let first = run_session_cleanup(&input).expect("cleanup");
    assert_eq!(first.status, SessionStatus::CleanedUp);

    let entries_before = fs::read_dir(&worktree_root)
        .expect("read worktree root")
        .map(|entry| entry.expect("entry").path())
        .collect::<Vec<_>>();

    let second = run_session_cleanup(&input).expect("cleanup second");
    assert_eq!(second.status, SessionStatus::NoOp);

    let entries_after = fs::read_dir(&worktree_root)
        .expect("read worktree root")
        .map(|entry| entry.expect("entry").path())
        .collect::<Vec<_>>();
    assert_eq!(entries_before, entries_after);
    assert!(git_status_clean(&repo));
    assert!(!worktree_path.exists());
    assert!(git_branch_list(&repo, &branch).trim().is_empty());
    assert!(!git_worktree_list(&repo).contains(worktree_path.to_string_lossy().as_ref()));
}
