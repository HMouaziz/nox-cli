#[path = "../src/control_plane.rs"]
mod control_plane;

use control_plane::{
    cleanup_session, derive_session_paths, init_layout_from, resolve_repo_root_from,
    validate_session_paths, ControlPlaneError,
};

#[test]
fn resolve_repo_root() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path();
    std::fs::create_dir(root.join(".git")).expect("create .git dir");
    let nested = root.join("a").join("b");
    std::fs::create_dir_all(&nested).expect("create nested");

    let resolved = resolve_repo_root_from(&nested).expect("resolve repo root");
    let expected = std::fs::canonicalize(root).expect("canonicalize");
    assert_eq!(resolved, expected);
}

#[test]
fn resolve_repo_root_accepts_git_file() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path();
    std::fs::write(root.join(".git"), "gitdir: /tmp/does-not-matter")
        .expect("write .git file");

    let resolved = resolve_repo_root_from(root).expect("resolve repo root");
    let expected = std::fs::canonicalize(root).expect("canonicalize");
    assert_eq!(resolved, expected);
}

#[test]
fn resolve_repo_root_non_git_fails() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path();

    let err = resolve_repo_root_from(root).expect_err("should fail");
    assert!(matches!(err, ControlPlaneError::NotGitRepo));
}

#[test]
fn init_creates_layout() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path();
    std::fs::create_dir(root.join(".git")).expect("create .git dir");

    init_layout_from(root).expect("init layout");

    assert!(root.join(".nox").join("config").is_dir());
    assert!(root.join(".nox").join("config").join("pipelines").is_dir());
}

#[test]
fn sandbox_paths_deterministic() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path();
    std::fs::create_dir(root.join(".git")).expect("create .git dir");

    let session_id = "sess_123";
    let paths = derive_session_paths(root, session_id).expect("derive session paths");

    assert_eq!(
        paths.state_dir,
        root.join(".nox").join("state").join("sessions").join(session_id)
    );
    assert_eq!(
        paths.sandbox_dir,
        root.join(".nox").join("sandboxes").join("worktrees").join(session_id)
    );
}

#[test]
fn sandbox_path_rejects_escape() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path();
    std::fs::create_dir(root.join(".git")).expect("create .git dir");
    std::fs::create_dir_all(
        root.join(".nox")
            .join("state")
            .join("sessions"),
    )
    .expect("create state root");
    std::fs::create_dir_all(
        root.join(".nox")
            .join("sandboxes")
            .join("worktrees"),
    )
    .expect("create sandboxes root");

    let bad_ids = ["..", "a/..", "a\\b", "/abs", "c:drive", "../x"];
    for bad in bad_ids {
        let err = validate_session_paths(root, bad).expect_err("invalid session id");
        assert!(matches!(
            err,
            ControlPlaneError::InvalidSessionId | ControlPlaneError::PathEscape
        ));
    }
}

#[test]
fn cleanup_removes_session_paths() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path();
    std::fs::create_dir(root.join(".git")).expect("create .git dir");

    let session_id = "sess_123";
    let paths = derive_session_paths(root, session_id).expect("paths");

    std::fs::create_dir_all(paths.state_dir.join("nested")).expect("state dir");
    std::fs::create_dir_all(paths.sandbox_dir.join("nested")).expect("sandbox dir");
    std::fs::create_dir_all(root.join(".nox").join("state").join("other")).expect("other state");
    std::fs::create_dir_all(root.join(".nox").join("sandboxes").join("other")).expect("other sandbox");

    cleanup_session(root, session_id).expect("cleanup");

    assert!(!paths.state_dir.exists());
    assert!(!paths.sandbox_dir.exists());
    assert!(root.join(".nox").join("state").join("other").exists());
    assert!(root.join(".nox").join("sandboxes").join("other").exists());
}

#[test]
fn cleanup_rejects_escape() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path();
    std::fs::create_dir(root.join(".git")).expect("create .git dir");
    std::fs::create_dir_all(
        root.join(".nox")
            .join("state")
            .join("sessions"),
    )
    .expect("create state root");
    std::fs::create_dir_all(
        root.join(".nox")
            .join("sandboxes")
            .join("worktrees"),
    )
    .expect("create sandboxes root");

    let bad_ids = ["..", "a/..", "a\\b", "/abs", "c:drive", "../x"];
    for bad in bad_ids {
        let err = cleanup_session(root, bad).expect_err("invalid session id");
        assert!(matches!(
            err,
            ControlPlaneError::InvalidSessionId | ControlPlaneError::PathEscape
        ));
    }
}
