#[path = "../src/session/reconcile.rs"]
mod session_reconcile;
#[path = "../src/session/state.rs"]
mod session_state;

use session_state::{write_state, PersistedSessionState};
use std::path::Path;
use std::process::Command;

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

fn extract_custom_error(output: &std::process::Output) -> String {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let marker = "error: \"";
    if let Some(start) = stderr.find(marker) {
        let rest = &stderr[start + marker.len()..];
        if let Some(end) = rest.find('"') {
            return rest[..end].to_string();
        }
    }
    stderr.trim().to_string()
}

fn normalize_path_text(value: &str) -> String {
    let mut normalized = String::with_capacity(value.len());
    let mut last_was_sep = false;
    for ch in value.chars() {
        if ch == '\\' || ch == '/' {
            if !last_was_sep {
                normalized.push('/');
                last_was_sep = true;
            }
        } else {
            normalized.push(ch);
            last_was_sep = false;
        }
    }
    normalized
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

fn git(repo: &Path, args: &[&str]) {
    let output = Command::new("git")
        .current_dir(repo)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
}

fn git_stdout(repo: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .current_dir(repo)
        .args(args)
        .output()
        .expect("run git");
    assert!(
        output.status.success(),
        "git {:?} failed: {}",
        args,
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn write_fixture_state(
    repo: &Path,
    session_id: &str,
    state: &str,
    branch: &str,
    worktree_path: &Path,
) {
    let state_path = repo
        .join(".nox")
        .join("sessions")
        .join(session_id)
        .join("state.json");
    let fixture = PersistedSessionState {
        version: Some("v0.10".to_string()),
        session_id: session_id.to_string(),
        branch: branch.to_string(),
        worktree_path: worktree_path.display().to_string(),
        state: state.to_string(),
        message: "fixture".to_string(),
        config_path: None,
        bootstrap_steps: Vec::new(),
    };
    write_state(&state_path, &fixture).expect("write fixture state");
}

fn default_worktree_root(repo: &Path) -> std::path::PathBuf {
    repo.parent()
        .expect("repo parent")
        .join(".nox-worktrees")
        .join(repo.file_name().expect("repo name"))
}

fn create_active_session(repo: &Path, session_id: &str, branch: &str) -> std::path::PathBuf {
    git(repo, &["branch", branch]);
    let worktree_path = default_worktree_root(repo)
        .join(session_id)
        .join("worktree");
    std::fs::create_dir_all(worktree_path.parent().expect("session parent"))
        .expect("create session parent");
    let worktree_path_arg = worktree_path.to_string_lossy().to_string();
    git(repo, &["worktree", "add", &worktree_path_arg, branch]);
    write_fixture_state(repo, session_id, "active", branch, &worktree_path);
    worktree_path
}

#[test]
fn resume_without_id_is_rejected_deterministically() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let output = run_nox(temp.path(), ["session", "start", "--resume"]);
    assert!(!output.status.success(), "expected failure");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("--resume requires explicit --id"),
        "stderr={stderr}"
    );
}

#[test]
fn explicit_resume_with_id_blocks_inactive_state() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let branch = "feature/r3";
    let worktree_path = default_worktree_root(temp.path())
        .join("ses-resume-ok")
        .join("worktree");
    std::fs::create_dir_all(&worktree_path).expect("create worktree");
    git(temp.path(), &["branch", branch]);
    write_fixture_state(
        temp.path(),
        "ses-resume-ok",
        "closed",
        branch,
        &worktree_path,
    );

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-resume-ok",
            "--branch",
            branch,
            "--resume",
        ],
    );
    assert!(
        !output.status.success(),
        "expected inactive resume to block"
    );
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session start blocked: session is not active; use --recover --branch <branch> or start a new session."
    );
}

#[test]
fn reconcile_r1_marks_failed_when_active_branch_missing() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let worktree_path = default_worktree_root(temp.path())
        .join("ses-r1")
        .join("worktree");
    std::fs::create_dir_all(&worktree_path).expect("create worktree");
    write_fixture_state(
        temp.path(),
        "ses-r1",
        "active",
        "feature/r1",
        &worktree_path,
    );

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-r1",
            "--branch",
            "feature/r1",
            "--resume",
        ],
    );
    assert!(!output.status.success(), "expected R1 block");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("reconcile R1"), "stderr={stderr}");

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-r1")
        .join("state.json");
    let state = std::fs::read_to_string(state_path).expect("read state");
    assert!(state.contains("\"state\": \"failed\""));
}

#[test]
fn reconcile_r2_marks_failed_when_active_worktree_missing() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let worktree_path = default_worktree_root(temp.path())
        .join("ses-r2")
        .join("worktree");
    git(temp.path(), &["branch", "feature/r2"]);
    write_fixture_state(
        temp.path(),
        "ses-r2",
        "active",
        "feature/r2",
        &worktree_path,
    );

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-r2",
            "--branch",
            "feature/r2",
            "--resume",
        ],
    );
    assert!(!output.status.success(), "expected R2 block");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("reconcile R2"), "stderr={stderr}");
}

#[test]
fn reconcile_r4_blocks_corrupted_state() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-r4")
        .join("state.json");
    std::fs::create_dir_all(state_path.parent().expect("parent")).expect("create parent");
    std::fs::write(
        &state_path,
        "{\n  \"session_id\": \"ses-r4\",\n  \"state\": \"active\"\n}\n",
    )
    .expect("write corrupt state");

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-r4",
            "--branch",
            "feature/r4",
            "--resume",
        ],
    );
    assert!(!output.status.success(), "expected R4 block");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("reconcile R4"), "stderr={stderr}");
}

#[test]
fn reconcile_r5_blocks_branch_mismatch() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let worktree_path = default_worktree_root(temp.path())
        .join("ses-r5")
        .join("worktree");
    std::fs::create_dir_all(&worktree_path).expect("create worktree");
    git(temp.path(), &["branch", "feature/r5-persisted"]);
    write_fixture_state(
        temp.path(),
        "ses-r5",
        "closed",
        "feature/r5-persisted",
        &worktree_path,
    );

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-r5",
            "--branch",
            "feature/r5-requested",
            "--resume",
        ],
    );
    assert!(!output.status.success(), "expected R5 block");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("reconcile R5"), "stderr={stderr}");
}

#[test]
fn idempotency_repeated_resume_on_blocked_state_keeps_terminal_state_stable() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let worktree_path = default_worktree_root(temp.path())
        .join("ses-idem-block")
        .join("worktree");
    std::fs::create_dir_all(&worktree_path).expect("create worktree");
    write_fixture_state(
        temp.path(),
        "ses-idem-block",
        "active",
        "feature/idem-block",
        &worktree_path,
    );

    let first = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-idem-block",
            "--branch",
            "feature/idem-block",
            "--resume",
        ],
    );
    assert!(!first.status.success(), "expected initial block");

    let second = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-idem-block",
            "--branch",
            "feature/idem-block",
            "--resume",
        ],
    );
    assert!(!second.status.success(), "expected repeated block");

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-idem-block")
        .join("state.json");
    let state = std::fs::read_to_string(state_path).expect("read state");
    assert!(state.contains("\"state\": \"failed\""));
    assert!(state.contains("\"branch\": \"feature/idem-block\""));
}

#[test]
fn idempotency_repeated_resume_after_success_keeps_active_binding() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let branch = "feature/idem-success";
    let worktree_path = default_worktree_root(temp.path())
        .join("ses-idem-success")
        .join("worktree");
    std::fs::create_dir_all(&worktree_path).expect("create worktree");
    git(temp.path(), &["branch", branch]);
    write_fixture_state(
        temp.path(),
        "ses-idem-success",
        "closed",
        branch,
        &worktree_path,
    );

    let first = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-idem-success",
            "--branch",
            branch,
            "--resume",
        ],
    );
    assert!(
        !first.status.success(),
        "first resume should be blocked (inactive state)"
    );
    let first_err = extract_custom_error(&first);
    assert_eq!(
        first_err,
        "session start blocked: session is not active; use --recover --branch <branch> or start a new session."
    );

    let second = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-idem-success",
            "--branch",
            branch,
            "--resume",
        ],
    );
    assert!(
        !second.status.success(),
        "second resume should remain blocked for same inactive state"
    );
    let second_err = extract_custom_error(&second);
    assert_eq!(
        second_err,
        "session start blocked: session is not active; use --recover --branch <branch> or start a new session."
    );

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-idem-success")
        .join("state.json");
    let state = std::fs::read_to_string(state_path).expect("read state");
    assert!(state.contains("\"state\": \"closed\""));
    assert!(state.contains(&format!("\"branch\": \"{branch}\"")));
}

#[test]
fn quit_inference_precedence_prefers_cwd_worktree_candidate() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let worktree_a = create_active_session(temp.path(), "ses-quit-a", "feature/quit-a");
    let _worktree_b = create_active_session(temp.path(), "ses-quit-b", "feature/quit-b");

    let output = run_nox(worktree_a.as_path(), ["session", "quit"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("id=ses-quit-a"), "stdout={stdout}");
}

#[test]
fn quit_inference_falls_back_to_single_active_session_scan() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let _worktree = create_active_session(temp.path(), "ses-quit-single", "feature/quit-single");

    let output = run_nox(temp.path(), ["session", "quit"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("id=ses-quit-single"), "stdout={stdout}");
}

#[test]
fn quit_inference_none_blocks_with_deterministic_remediation() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let output = run_nox(temp.path(), ["session", "quit"]);
    assert!(!output.status.success(), "expected block");
    assert_eq!(output.status.code(), Some(1));
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session quit blocked: no active session candidates found. Remediation: use `nox session status` or pass `--id <session_id>`."
    );
}

#[test]
fn quit_inference_ambiguous_blocks_with_deterministic_remediation() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let _a = create_active_session(temp.path(), "ses-quit-a", "feature/quit-a");
    let _b = create_active_session(temp.path(), "ses-quit-b", "feature/quit-b");

    let output = run_nox(temp.path(), ["session", "quit"]);
    assert!(!output.status.success(), "expected block");
    assert_eq!(output.status.code(), Some(1));
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session quit blocked: ambiguous active session candidates (2): ses-quit-a,ses-quit-b. Remediation: rerun with `--id <session_id>`."
    );
}

#[test]
fn handoff_planner_applies_allowlist_and_denylist() {
    let temp = tempfile::tempdir().expect("tempdir");
    let clone_root = temp.path().join("clone");
    let worktree_root = temp.path().join("worktree");
    std::fs::create_dir_all(&clone_root).expect("clone root");
    std::fs::create_dir_all(&worktree_root).expect("worktree root");

    std::fs::write(worktree_root.join(".env"), "API_KEY=abc\n").expect("write env");
    std::fs::create_dir_all(worktree_root.join("node_modules")).expect("node_modules dir");
    std::fs::write(worktree_root.join("node_modules").join("cache.txt"), "x")
        .expect("write denylisted file");
    std::fs::create_dir_all(worktree_root.join(".next")).expect(".next dir");
    std::fs::write(worktree_root.join(".next").join("trace"), "x").expect("write .next file");

    let allowlist = vec![
        ".env".to_string(),
        "node_modules/cache.txt".to_string(),
        ".next/trace".to_string(),
    ];
    let plan = session_reconcile::plan_handoff(
        &worktree_root,
        &clone_root,
        &allowlist,
        session_reconcile::default_handoff_denylist(),
    )
    .expect("plan handoff");

    assert_eq!(plan.files.len(), 1);
    assert_eq!(plan.files[0].relative_path, ".env");
}

#[test]
fn handoff_executor_blocks_on_conflict_with_typed_result() {
    let temp = tempfile::tempdir().expect("tempdir");
    let clone_root = temp.path().join("clone");
    let worktree_root = temp.path().join("worktree");
    std::fs::create_dir_all(&clone_root).expect("clone root");
    std::fs::create_dir_all(&worktree_root).expect("worktree root");

    std::fs::write(worktree_root.join(".env"), "FROM_WORKTREE=1\n").expect("write worktree env");
    std::fs::write(clone_root.join(".env"), "FROM_CLONE=1\n").expect("write clone env");

    let allowlist = vec![".env".to_string()];
    let plan = session_reconcile::plan_handoff(
        &worktree_root,
        &clone_root,
        &allowlist,
        session_reconcile::default_handoff_denylist(),
    )
    .expect("plan handoff");
    let execution = session_reconcile::execute_handoff_copy_only(&plan);

    assert!(execution.blocked);
    assert_eq!(execution.files.len(), 1);
    assert_eq!(
        execution.files[0].status,
        session_reconcile::HandoffStatus::Blocked
    );
    assert!(
        execution.files[0]
            .message
            .contains("destination already exists"),
        "message={}",
        execution.files[0].message
    );
}

#[test]
fn quit_handoff_conflict_aborts_cleanup_and_marks_failed() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let worktree_path = create_active_session(
        temp.path(),
        "ses-quit-handoff-conflict",
        "feature/quit-handoff-conflict",
    );

    std::fs::write(worktree_path.join(".env"), "FROM_WORKTREE=1\n").expect("write worktree env");
    std::fs::write(temp.path().join(".env"), "FROM_CLONE=1\n").expect("write clone env");

    let output = run_nox(
        temp.path(),
        ["session", "quit", "--id", "ses-quit-handoff-conflict"],
    );
    assert!(!output.status.success(), "expected handoff block");
    assert_eq!(output.status.code(), Some(1));
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session quit failed: handoff blocked before cleanup: .env (Blocked): conflict at '.env': destination already exists. Remediation: resolve handoff conflicts and rerun `nox session quit --id ses-quit-handoff-conflict`."
    );

    assert!(
        worktree_path.exists(),
        "cleanup must not run when handoff blocks"
    );
    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-quit-handoff-conflict")
        .join("state.json");
    let state = std::fs::read_to_string(state_path).expect("read state");
    assert!(state.contains("\"state\": \"failed\""), "state={state}");
}

#[test]
fn quit_handoff_success_then_cleanup_marks_closed() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let worktree_path = create_active_session(
        temp.path(),
        "ses-quit-handoff-ok",
        "feature/quit-handoff-ok",
    );
    std::fs::write(worktree_path.join(".env"), "FROM_WORKTREE=1\n").expect("write worktree env");

    let output = run_nox(
        temp.path(),
        ["session", "quit", "--id", "ses-quit-handoff-ok"],
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    assert!(!worktree_path.exists(), "worktree should be removed");
    let cloned_env = std::fs::read_to_string(temp.path().join(".env")).expect("read cloned env");
    assert_eq!(cloned_env, "FROM_WORKTREE=1\n");

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-quit-handoff-ok")
        .join("state.json");
    let state = std::fs::read_to_string(state_path).expect("read state");
    assert!(state.contains("\"state\": \"closed\""), "state={state}");
}

#[test]
fn quit_missing_cleanup_target_marks_closed_without_removal() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    git(temp.path(), &["branch", "feature/quit-missing-target"]);
    let missing_worktree_path = temp.path().join("missing-worktree");
    write_fixture_state(
        temp.path(),
        "ses-quit-missing-target",
        "active",
        "feature/quit-missing-target",
        &missing_worktree_path,
    );

    let output = run_nox(
        temp.path(),
        ["session", "quit", "--id", "ses-quit-missing-target"],
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("session_quit"),
        "stdout should contain quit summary: {stdout}"
    );
    assert!(
        stdout.contains("removed_worktree=false"),
        "stdout should record missing-target cleanup outcome: {stdout}"
    );
    assert!(
        !missing_worktree_path.exists(),
        "missing worktree path should remain absent"
    );

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-quit-missing-target")
        .join("state.json");
    let state = std::fs::read_to_string(state_path).expect("read state");
    assert!(state.contains("\"state\": \"closed\""), "state={state}");
    assert!(
        state.contains("session closed; worktree cleaned and branch preserved"),
        "state message should preserve closed semantics: {state}"
    );

    let branches = git_stdout(
        temp.path(),
        &["branch", "--list", "feature/quit-missing-target"],
    );
    assert!(
        branches
            .lines()
            .any(|line| line.trim_end().ends_with("feature/quit-missing-target")),
        "branch should remain because delete-branch was not requested: {branches}"
    );
}

#[test]
fn quit_state_write_failure_preserves_previous_state_after_cleanup() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    git(temp.path(), &["branch", "feature/quit-state-write-failure"]);
    let missing_worktree_path = temp.path().join("missing-worktree");
    write_fixture_state(
        temp.path(),
        "ses-quit-state-write-failure",
        "active",
        "feature/quit-state-write-failure",
        &missing_worktree_path,
    );

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-quit-state-write-failure")
        .join("state.json");
    let mut permissions = std::fs::metadata(&state_path)
        .expect("state metadata")
        .permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(&state_path, permissions).expect("set readonly");

    let output = run_nox(
        temp.path(),
        ["session", "quit", "--id", "ses-quit-state-write-failure"],
    );

    let mut reset_permissions = std::fs::metadata(&state_path)
        .expect("state metadata after quit")
        .permissions();
    reset_permissions.set_readonly(false);
    std::fs::set_permissions(&state_path, reset_permissions).expect("clear readonly");

    assert!(!output.status.success(), "expected state write failure");
    let err = extract_custom_error(&output);
    assert!(
        err.starts_with(
            "session quit failed: unable to persist cleanup state for session 'ses-quit-state-write-failure': failed to write state file '"
        ),
        "error should use deterministic state-write failure prefix, got: {err}"
    );
    let err_normalized = normalize_path_text(&err);
    let state_path_normalized = normalize_path_text(&state_path.display().to_string());
    assert!(
        err_normalized.contains(&state_path_normalized),
        "error should include failing state path, got: {err}"
    );
    assert!(
        err_normalized.ends_with(&format!(
            "Remediation: fix permissions for '{}' and rerun `nox session quit --id ses-quit-state-write-failure`.",
            state_path_normalized
        )),
        "error should include deterministic remediation, got: {err}"
    );

    let state = std::fs::read_to_string(&state_path).expect("read state");
    assert!(
        state.contains("\"state\": \"active\""),
        "previous persisted state should remain when final state write fails: {state}"
    );
    assert!(
        !missing_worktree_path.exists(),
        "cleanup target should remain absent during state write failure path"
    );
}

#[test]
fn quit_delete_branch_failure_marks_failed_after_cleanup() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    git(
        temp.path(),
        &["checkout", "-b", "feature/quit-delete-branch-failure"],
    );
    let missing_worktree_path = temp.path().join("missing-worktree");
    write_fixture_state(
        temp.path(),
        "ses-quit-delete-branch-failure",
        "active",
        "feature/quit-delete-branch-failure",
        &missing_worktree_path,
    );

    let output = run_nox(
        temp.path(),
        [
            "session",
            "quit",
            "--id",
            "ses-quit-delete-branch-failure",
            "--delete-branch",
        ],
    );
    assert!(!output.status.success(), "expected branch delete failure");
    assert_eq!(output.status.code(), Some(1));
    let err = extract_custom_error(&output);
    assert!(
        err.starts_with("session quit failed: git branch -D returned exit code: 1. error:")
            || err
                .starts_with("session quit failed: git branch -D returned exit status: 1. error:"),
        "error should use deterministic branch-delete failure prefix, got: {err}"
    );
    assert!(
        err.contains("feature/quit-delete-branch-failure"),
        "error should mention the branch name, got: {err}"
    );
    assert!(
        err.ends_with(
            "Remediation: switch off branch 'feature/quit-delete-branch-failure' in the repository and rerun `nox session quit --id ses-quit-delete-branch-failure`."
        ),
        "error should include deterministic remediation, got: {err}"
    );

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-quit-delete-branch-failure")
        .join("state.json");
    let state = std::fs::read_to_string(state_path).expect("read state");
    assert!(state.contains("\"state\": \"failed\""), "state={state}");
    assert!(
        state.contains("session quit failed during cleanup: git branch -D returned"),
        "state message should preserve branch deletion failure context: {state}"
    );

    let branches = git_stdout(
        temp.path(),
        &["branch", "--list", "feature/quit-delete-branch-failure"],
    );
    assert!(
        branches.lines().any(|line| line
            .trim_end()
            .ends_with("feature/quit-delete-branch-failure")),
        "branch should still exist after failed delete: {branches}"
    );
}

#[test]
fn quit_cleanup_failure_marks_failed_with_deterministic_remediation() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    git(temp.path(), &["branch", "feature/quit-cleanup-failure"]);
    let worktree_path = temp.path().join("bogus-worktree");
    std::fs::create_dir_all(&worktree_path).expect("create bogus worktree");
    std::fs::write(worktree_path.join("marker.txt"), "not a real worktree").expect("write marker");
    write_fixture_state(
        temp.path(),
        "ses-quit-cleanup-failure",
        "active",
        "feature/quit-cleanup-failure",
        &worktree_path,
    );

    let output = run_nox(
        temp.path(),
        ["session", "quit", "--id", "ses-quit-cleanup-failure"],
    );
    assert!(!output.status.success(), "expected cleanup failure");
    assert_eq!(output.status.code(), Some(1));
    let err = extract_custom_error(&output);
    assert!(
        err.starts_with("session quit failed: git worktree remove returned exit code: 128. fatal:")
            || err.starts_with(
                "session quit failed: git worktree remove returned exit status: 128. fatal:"
            ),
        "error should use deterministic cleanup-failure prefix, got: {err}"
    );
    let err_normalized = normalize_path_text(&err);
    let worktree_path_normalized = normalize_path_text(&worktree_path.display().to_string());
    assert!(
        err_normalized.contains(&worktree_path_normalized),
        "error should include the failing worktree path, got: {err}"
    );
    assert!(
        err_normalized.ends_with(&format!(
            "Remediation: close processes/editors holding files under '{}' and rerun `nox session quit --id ses-quit-cleanup-failure`.",
            worktree_path_normalized
        )),
        "error should include deterministic remediation, got: {err}"
    );

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-quit-cleanup-failure")
        .join("state.json");
    let state = std::fs::read_to_string(state_path).expect("read state");
    assert!(state.contains("\"state\": \"failed\""), "state={state}");
    assert!(
        state.contains("session quit failed during cleanup"),
        "state message should preserve cleanup failure context: {state}"
    );
}

#[test]
fn quit_stale_canonical_worktree_path_falls_back_to_filesystem_cleanup() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let session_id = "ses-quit-stale-canonical";
    git(temp.path(), &["branch", "feature/quit-stale-canonical"]);
    let worktree_path = temp
        .path()
        .join(".test-root")
        .join(session_id)
        .join("worktree");
    std::fs::create_dir_all(&worktree_path).expect("create stale canonical worktree path");
    std::fs::write(worktree_path.join("marker.txt"), "not registered with git")
        .expect("write marker");
    write_fixture_state(
        temp.path(),
        session_id,
        "active",
        "feature/quit-stale-canonical",
        &worktree_path,
    );

    let output = run_nox(temp.path(), ["session", "quit", "--id", session_id]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        !worktree_path.exists(),
        "fallback should remove stale canonical worktree path; stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("removed_worktree=true"), "stdout={stdout}");

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join(session_id)
        .join("state.json");
    let state = std::fs::read_to_string(state_path).expect("read state");
    assert!(state.contains("\"state\": \"closed\""), "state={state}");
}
