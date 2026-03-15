#[path = "../src/session/state.rs"]
mod session_state;
#[path = "../src/session/start.rs"]
mod session_start;

use session_state::{read_state, write_state, PersistedSessionState};
use session_start::{
    evaluate_start_decision, worktree_plan, SessionStateClass, StartDecision, StartDecisionFacts,
    WorktreeAddMode, WorktreePlan,
};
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

#[test]
fn reads_legacy_state_without_version_field() {
    let temp = tempfile::tempdir().expect("tempdir");
    let state_path = temp.path().join("state.json");
    let legacy = "{\n  \"session_id\": \"ses-legacy\",\n  \"branch\": \"nox/ses-legacy\",\n  \"worktree_path\": \"C:/tmp/legacy\",\n  \"state\": \"active\",\n  \"message\": \"ok\",\n  \"bootstrap_steps\": []\n}\n";
    std::fs::write(&state_path, legacy).expect("write legacy");

    let state = read_state(&state_path).expect("read state");
    assert_eq!(state.version, None);
    assert_eq!(state.session_id, "ses-legacy");
    assert_eq!(state.branch, "nox/ses-legacy");
    assert_eq!(state.state, "active");
}

#[test]
fn round_trip_preserves_distinct_session_id_and_branch() {
    let temp = tempfile::tempdir().expect("tempdir");
    let state_path = temp.path().join("state.json");
    let to_write = PersistedSessionState {
        version: Some("v0.10".to_string()),
        session_id: "ses-identity-123".to_string(),
        branch: "feature/desktop-composer-surface".to_string(),
        worktree_path: "C:/tmp/worktree".to_string(),
        state: "active".to_string(),
        message: "ready".to_string(),
        config_path: Some("C:/tmp/repo/.nox/session.yaml".to_string()),
        bootstrap_steps: Vec::new(),
    };
    assert_ne!(to_write.session_id, to_write.branch);

    write_state(&state_path, &to_write).expect("write state");
    let raw = std::fs::read_to_string(&state_path).expect("read raw");
    assert!(raw.contains("\"session_id\": \"ses-identity-123\""));
    assert!(raw.contains("\"branch\": \"feature/desktop-composer-surface\""));

    let read_back = read_state(&state_path).expect("read back");
    assert_eq!(read_back.version.as_deref(), Some("v0.10"));
    assert_eq!(read_back.session_id, "ses-identity-123");
    assert_eq!(read_back.branch, "feature/desktop-composer-surface");
    assert_eq!(read_back.state, "active");
}

#[test]
fn session_start_accepts_valid_explicit_branch() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let repo = temp.path().to_str().expect("utf8 path").to_string();

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-branch-valid",
            "--repo",
            repo.as_str(),
            "--branch",
            "feature/desktop-composer-surface",
        ],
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
        .join("ses-branch-valid")
        .join("state.json");
    let state = read_state(&state_path).expect("read state");
    assert_eq!(state.branch, "feature/desktop-composer-surface");
}

#[test]
fn session_start_rejects_invalid_explicit_branch_deterministically() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let repo = temp.path().to_str().expect("utf8 path").to_string();

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-branch-invalid",
            "--repo",
            repo.as_str(),
            "--branch",
            "bad branch name",
        ],
    );
    assert!(!output.status.success(), "expected failure");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("invalid branch name 'bad branch name': branch must pass `git check-ref-format --branch`"),
        "stderr={stderr}"
    );
}

fn git(path: &Path, args: &[&str]) {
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
}

fn write_session_state(
    repo: &Path,
    session_id: &str,
    state: &str,
    branch: &str,
) {
    let state_path = repo
        .join(".nox")
        .join("sessions")
        .join(session_id)
        .join("state.json");
    let record = PersistedSessionState {
        version: Some("v0.10".to_string()),
        session_id: session_id.to_string(),
        branch: branch.to_string(),
        worktree_path: repo
            .join(".nox")
            .join("sessions")
            .join(session_id)
            .join("worktree")
            .display()
            .to_string(),
        state: state.to_string(),
        message: "fixture".to_string(),
        config_path: None,
        bootstrap_steps: Vec::new(),
    };
    write_state(&state_path, &record).expect("write state fixture");
}

#[test]
fn collision_a1_session_missing_branch_missing_creates() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let output = run_nox(
        temp.path(),
        ["session", "start", "--id", "ses-a1", "--branch", "feature/a1"],
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn collision_a2_session_exists_active_blocks() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    git(temp.path(), &["branch", "feature/a2"]);
    write_session_state(temp.path(), "ses-a2", "active", "feature/a2");

    let output = run_nox(
        temp.path(),
        ["session", "start", "--id", "ses-a2", "--branch", "feature/a2"],
    );
    assert!(!output.status.success(), "expected block");
    assert_eq!(output.status.code(), Some(1));
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session start blocked: session 'ses-a2' is already active. Remediation: use a different --id or run `nox session status --id ses-a2`."
    );
}

#[test]
fn collision_a3_session_exists_inactive_blocks_without_resume() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    write_session_state(temp.path(), "ses-a3", "closed", "feature/a3");

    let output = run_nox(
        temp.path(),
        ["session", "start", "--id", "ses-a3", "--branch", "feature/a3"],
    );
    assert!(!output.status.success(), "expected block");
    assert_eq!(output.status.code(), Some(1));
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session start blocked: session 'ses-a3' exists in state 'closed'. Remediation: rerun with `--resume` or choose a different --id."
    );
}

#[test]
fn resume_reopen_reuse_and_recreate() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let session_reuse = "ses-reuse";
    let branch_reuse = "feature/reuse";
    git(temp.path(), &["branch", branch_reuse]);
    let worktree_reuse = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join(session_reuse)
        .join("worktree");
    std::fs::create_dir_all(worktree_reuse.parent().expect("worktree parent"))
        .expect("create session dir");
    let worktree_reuse_str = worktree_reuse.to_string_lossy().to_string();
    git(temp.path(), &["worktree", "add", &worktree_reuse_str, branch_reuse]);
    write_session_state(temp.path(), session_reuse, "closed", branch_reuse);

    let output_reuse = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            session_reuse,
            "--branch",
            branch_reuse,
            "--resume",
        ],
    );
    assert!(
        output_reuse.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output_reuse.stderr)
    );

    let listed = Command::new("git")
        .current_dir(temp.path())
        .args(["worktree", "list", "--porcelain"])
        .output()
        .expect("worktree list");
    assert!(listed.status.success(), "worktree list failed");
    let worktree_lines = String::from_utf8_lossy(&listed.stdout)
        .lines()
        .filter(|line| line.starts_with("worktree "))
        .filter(|line| {
            line[9..]
                .replace('\\', "/")
                .eq_ignore_ascii_case(&worktree_reuse_str.replace('\\', "/"))
        })
        .count();
    assert_eq!(worktree_lines, 1, "expected canonical worktree reuse");

    let session_recreate = "ses-recreate";
    let branch_recreate = "feature/recreate";
    git(temp.path(), &["branch", branch_recreate]);
    write_session_state(temp.path(), session_recreate, "closed", branch_recreate);

    let output_recreate = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            session_recreate,
            "--branch",
            branch_recreate,
            "--resume",
        ],
    );
    assert!(
        output_recreate.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output_recreate.stderr)
    );

    let worktree_recreate = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join(session_recreate)
        .join("worktree");
    assert!(worktree_recreate.exists(), "expected recreated canonical worktree");
}

#[test]
fn recreate_rebind_uses_create_branch_mode() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let worktree = temp.path().join(".nox").join("sessions").join("ses-mode").join("worktree");
    let plan = worktree_plan(temp.path(), &worktree, StartDecision::RecreateRebind)
        .expect("plan");
    assert_eq!(
        plan,
        WorktreePlan::Add(WorktreeAddMode::CreateBranch)
    );
}

#[test]
fn collision_a4_branch_exists_without_binding_blocks() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    git(temp.path(), &["branch", "feature/a4"]);

    let output = run_nox(
        temp.path(),
        ["session", "start", "--id", "ses-a4", "--branch", "feature/a4"],
    );
    assert!(!output.status.success(), "expected block");
    assert_eq!(output.status.code(), Some(1));
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session start blocked: branch 'feature/a4' already exists without an active session binding. Remediation: use explicit recover flow or choose a different branch."
    );
}

#[test]
fn collision_a5_session_exists_with_different_branch_blocks() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    write_session_state(temp.path(), "ses-a5", "failed", "feature/old");

    let output = run_nox(
        temp.path(),
        ["session", "start", "--id", "ses-a5", "--branch", "feature/new"],
    );
    assert!(!output.status.success(), "expected block");
    assert_eq!(output.status.code(), Some(1));
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session start blocked: session 'ses-a5' is bound to branch 'feature/old', requested 'feature/new'. Remediation: use matching --branch or a different --id."
    );
}

#[test]
fn collision_a5_active_session_with_missing_branch_blocks_with_reconcile_remediation() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    write_session_state(temp.path(), "ses-a5m", "active", "feature/a5m");

    let output = run_nox(
        temp.path(),
        ["session", "start", "--id", "ses-a5m", "--branch", "feature/a5m"],
    );
    assert!(!output.status.success(), "expected block");
    assert_eq!(output.status.code(), Some(1));
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session start blocked: session 'ses-a5m' is active but branch 'feature/a5m' is missing. Remediation: run reconcile/resume workflow before retrying start."
    );
}

#[test]
fn collision_a6_branch_bound_to_other_session_blocks() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    git(temp.path(), &["branch", "feature/a6"]);
    write_session_state(temp.path(), "ses-a6-existing", "failed", "feature/a6");

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-a6-new",
            "--branch",
            "feature/a6",
        ],
    );
    assert!(!output.status.success(), "expected block");
    assert_eq!(output.status.code(), Some(1));
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session start blocked: branch 'feature/a6' already exists without an active session binding. Remediation: use explicit recover flow or choose a different branch."
    );
}

#[test]
fn collision_a7_branch_bound_to_other_active_session_blocks() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    git(temp.path(), &["branch", "feature/a7"]);
    write_session_state(temp.path(), "ses-a7-existing", "active", "feature/a7");

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-a7-new",
            "--branch",
            "feature/a7",
        ],
    );
    assert!(!output.status.success(), "expected block");
    assert_eq!(output.status.code(), Some(1));
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session start blocked: branch 'feature/a7' is already bound to active session 'ses-a7-existing'. Remediation: resume that session or choose a different branch."
    );
}

#[test]
fn matrix_a1_a7_cases() {
    let cases = [
        (
            StartDecisionFacts {
                requested_session_exists: false,
                requested_session_state: None,
                requested_session_branch_matches: true,
                branch_exists: false,
                branch_bound_to_other_active_session: false,
            },
            StartDecision::Create,
        ),
        (
            StartDecisionFacts {
                requested_session_exists: true,
                requested_session_state: Some(SessionStateClass::Active),
                requested_session_branch_matches: true,
                branch_exists: true,
                branch_bound_to_other_active_session: false,
            },
            StartDecision::Block { code: "A2_ACTIVE" },
        ),
        (
            StartDecisionFacts {
                requested_session_exists: true,
                requested_session_state: Some(SessionStateClass::FailedOrClosed),
                requested_session_branch_matches: true,
                branch_exists: true,
                branch_bound_to_other_active_session: false,
            },
            StartDecision::ReopenResume,
        ),
        (
            StartDecisionFacts {
                requested_session_exists: false,
                requested_session_state: None,
                requested_session_branch_matches: true,
                branch_exists: true,
                branch_bound_to_other_active_session: false,
            },
            StartDecision::AttachRecover,
        ),
        (
            StartDecisionFacts {
                requested_session_exists: true,
                requested_session_state: Some(SessionStateClass::Active),
                requested_session_branch_matches: true,
                branch_exists: false,
                branch_bound_to_other_active_session: false,
            },
            StartDecision::Block {
                code: "A5_RECONCILE_REQUIRED",
            },
        ),
        (
            StartDecisionFacts {
                requested_session_exists: true,
                requested_session_state: Some(SessionStateClass::FailedOrClosed),
                requested_session_branch_matches: true,
                branch_exists: false,
                branch_bound_to_other_active_session: false,
            },
            StartDecision::RecreateRebind,
        ),
        (
            StartDecisionFacts {
                requested_session_exists: false,
                requested_session_state: None,
                requested_session_branch_matches: true,
                branch_exists: true,
                branch_bound_to_other_active_session: true,
            },
            StartDecision::Block {
                code: "A7_BRANCH_BOUND_ACTIVE_OTHER",
            },
        ),
    ];

    for (facts, expected) in cases {
        assert_eq!(
            evaluate_start_decision(facts),
            expected,
            "facts={facts:?}"
        );
    }
}
