#[path = "../src/session/state.rs"]
mod session_state;
#[path = "../src/session/start.rs"]
mod session_start;

use session_state::{read_state, write_state, PersistedSessionState};
use session_start::{
    canonical_session_worktree_path, evaluate_start_decision, resolve_worktree_root,
    validate_worktree_path_within_root, worktree_plan, SessionStateClass, StartDecision,
    StartDecisionFacts, WorktreeAddMode, WorktreePlan, WorktreeRootSource,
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

#[test]
fn session_start_rejects_recover_without_branch() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let output = run_nox(
        temp.path(),
        ["session", "start", "--id", "ses-recover-no-branch", "--recover"],
    );
    assert!(!output.status.success(), "expected recover contract failure");
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session start blocked: --recover requires explicit --branch."
    );
}

#[test]
fn session_start_rejects_recover_and_resume_together() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-flags-conflict",
            "--branch",
            "feature/flags-conflict",
            "--recover",
            "--resume",
        ],
    );
    assert!(!output.status.success(), "expected mutual exclusion failure");
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session start blocked: --recover and --resume are mutually exclusive."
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
            .parent()
            .expect("repo parent")
            .join(".nox-worktrees")
            .join(repo.file_name().expect("repo name"))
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

fn default_worktree_root(repo: &Path) -> std::path::PathBuf {
    repo.parent()
        .expect("repo parent")
        .join(".nox-worktrees")
        .join(repo.file_name().expect("repo name"))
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
        "session start blocked: explicit --resume required when --id 'ses-a2' is provided."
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
        "session start blocked: explicit --resume required when --id 'ses-a3' is provided."
    );
}

#[test]
fn resume_blocks_inactive_session_state() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let session_reuse = "ses-reuse";
    let branch_reuse = "feature/reuse";
    git(temp.path(), &["branch", branch_reuse]);
    let worktree_reuse = default_worktree_root(temp.path())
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
    assert!(!output_reuse.status.success(), "expected inactive resume to block");
    assert_eq!(output_reuse.status.code(), Some(1));
    let err_reuse = extract_custom_error(&output_reuse);
    assert_eq!(
        err_reuse,
        "session start blocked: session is not active; use --recover --branch <branch> or start a new session."
    );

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
        !output_recreate.status.success(),
        "expected inactive resume to block"
    );
    assert_eq!(output_recreate.status.code(), Some(1));
    let err_recreate = extract_custom_error(&output_recreate);
    assert_eq!(
        err_recreate,
        "session start blocked: session is not active; use --recover --branch <branch> or start a new session."
    );
}

#[test]
fn create_new_branch_uses_create_branch_mode() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let worktree = default_worktree_root(temp.path())
        .join("ses-mode")
        .join("worktree");
    let plan = worktree_plan(temp.path(), &worktree, StartDecision::CreateNewBranch)
        .expect("plan");
    assert_eq!(
        plan,
        WorktreePlan::Add(WorktreeAddMode::CreateBranch)
    );
}

#[test]
fn collision_a4_branch_exists_without_binding_creates() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    git(temp.path(), &["branch", "feature/a4"]);

    let output = run_nox(
        temp.path(),
        ["session", "start", "--id", "ses-a4", "--branch", "feature/a4"],
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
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
        "session start blocked: explicit --resume required when --id 'ses-a5' is provided."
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
        "session start blocked: explicit --resume required when --id 'ses-a5m' is provided."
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
        "session start blocked: branch 'feature/a6' has prior session state; rerun with --recover --branch <branch>."
    );
}

#[test]
fn collision_a6_branch_with_prior_inactive_state_recovers_with_flag() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    git(temp.path(), &["branch", "feature/a6-recover"]);
    write_session_state(temp.path(), "ses-a6-recover-existing", "failed", "feature/a6-recover");

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-a6-recover-new",
            "--branch",
            "feature/a6-recover",
            "--recover",
        ],
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn recover_blocks_when_branch_has_no_prior_state() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    git(temp.path(), &["branch", "feature/recover-no-prior"]);

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-recover-no-prior",
            "--branch",
            "feature/recover-no-prior",
            "--recover",
        ],
    );
    assert!(!output.status.success(), "expected block");
    assert_eq!(output.status.code(), Some(1));
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session start blocked: --recover is only valid when branch 'feature/recover-no-prior' has prior inactive session state."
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
        "session start blocked: branch is actively bound; use --resume --id ses-a7-existing or choose another branch."
    );
}

#[test]
fn recover_blocks_when_branch_has_active_binding() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    git(temp.path(), &["branch", "feature/recover-active"]);
    write_session_state(
        temp.path(),
        "ses-recover-active-existing",
        "active",
        "feature/recover-active",
    );

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-recover-active-new",
            "--branch",
            "feature/recover-active",
            "--recover",
        ],
    );
    assert!(!output.status.success(), "expected block");
    assert_eq!(output.status.code(), Some(1));
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session start blocked: cannot recover active binding; use --resume --id <session_id>."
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
                prior_inactive_branch_state_exists: false,
                branch_bound_to_other_active_session: false,
                resume_requested: false,
                recover_requested: false,
            },
            StartDecision::CreateNewBranch,
        ),
        (
            StartDecisionFacts {
                requested_session_exists: true,
                requested_session_state: Some(SessionStateClass::Active),
                requested_session_branch_matches: true,
                branch_exists: true,
                prior_inactive_branch_state_exists: false,
                branch_bound_to_other_active_session: false,
                resume_requested: false,
                recover_requested: false,
            },
            StartDecision::Block {
                code: "EXPLICIT_RESUME_REQUIRED",
            },
        ),
        (
            StartDecisionFacts {
                requested_session_exists: true,
                requested_session_state: Some(SessionStateClass::FailedOrClosed),
                requested_session_branch_matches: true,
                branch_exists: true,
                prior_inactive_branch_state_exists: false,
                branch_bound_to_other_active_session: false,
                resume_requested: true,
                recover_requested: false,
            },
            StartDecision::Block {
                code: "RESUME_INACTIVE",
            },
        ),
        (
            StartDecisionFacts {
                requested_session_exists: false,
                requested_session_state: None,
                requested_session_branch_matches: true,
                branch_exists: true,
                prior_inactive_branch_state_exists: false,
                branch_bound_to_other_active_session: false,
                resume_requested: false,
                recover_requested: false,
            },
            StartDecision::CreateAttachExistingBranch,
        ),
        (
            StartDecisionFacts {
                requested_session_exists: true,
                requested_session_state: Some(SessionStateClass::Active),
                requested_session_branch_matches: true,
                branch_exists: false,
                prior_inactive_branch_state_exists: false,
                branch_bound_to_other_active_session: false,
                resume_requested: true,
                recover_requested: false,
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
                prior_inactive_branch_state_exists: false,
                branch_bound_to_other_active_session: false,
                resume_requested: true,
                recover_requested: false,
            },
            StartDecision::Block {
                code: "RESUME_INACTIVE",
            },
        ),
        (
            StartDecisionFacts {
                requested_session_exists: false,
                requested_session_state: None,
                requested_session_branch_matches: true,
                branch_exists: true,
                prior_inactive_branch_state_exists: false,
                branch_bound_to_other_active_session: true,
                resume_requested: false,
                recover_requested: false,
            },
            StartDecision::Block {
                code: "ACTIVE_BINDING_REQUIRES_RESUME",
            },
        ),
        (
            StartDecisionFacts {
                requested_session_exists: false,
                requested_session_state: None,
                requested_session_branch_matches: true,
                branch_exists: true,
                prior_inactive_branch_state_exists: true,
                branch_bound_to_other_active_session: false,
                resume_requested: false,
                recover_requested: false,
            },
            StartDecision::Block {
                code: "PRIOR_STATE_REQUIRES_RECOVER",
            },
        ),
        (
            StartDecisionFacts {
                requested_session_exists: false,
                requested_session_state: None,
                requested_session_branch_matches: true,
                branch_exists: true,
                prior_inactive_branch_state_exists: true,
                branch_bound_to_other_active_session: false,
                resume_requested: false,
                recover_requested: true,
            },
            StartDecision::Recover,
        ),
        (
            StartDecisionFacts {
                requested_session_exists: false,
                requested_session_state: None,
                requested_session_branch_matches: true,
                branch_exists: true,
                prior_inactive_branch_state_exists: false,
                branch_bound_to_other_active_session: false,
                resume_requested: false,
                recover_requested: true,
            },
            StartDecision::Block {
                code: "RECOVER_REQUIRES_PRIOR_STATE",
            },
        ),
        (
            StartDecisionFacts {
                requested_session_exists: true,
                requested_session_state: Some(SessionStateClass::Active),
                requested_session_branch_matches: true,
                branch_exists: true,
                prior_inactive_branch_state_exists: false,
                branch_bound_to_other_active_session: false,
                resume_requested: true,
                recover_requested: false,
            },
            StartDecision::Resume,
        ),
        (
            StartDecisionFacts {
                requested_session_exists: true,
                requested_session_state: Some(SessionStateClass::Active),
                requested_session_branch_matches: false,
                branch_exists: true,
                prior_inactive_branch_state_exists: false,
                branch_bound_to_other_active_session: false,
                resume_requested: true,
                recover_requested: false,
            },
            StartDecision::Block {
                code: "RESUME_NOT_RESUMABLE",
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

#[test]
fn worktree_root_precedence_prefers_cli_then_repo_then_global_then_default() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let cli_root = temp.path().join("cli-root");
    let repo_cfg_root = temp.path().join("repo-config-root");
    let global_cfg_root = temp.path().join("global-config-root");
    let repo_config = temp.path().join(".nox").join("session.yaml");
    std::fs::create_dir_all(repo_config.parent().expect("repo config parent"))
        .expect("create repo config parent");
    std::fs::write(
        &repo_config,
        format!("worktree_root: \"{}\"\n", repo_cfg_root.display()),
    )
    .expect("write repo config");
    let global_config = temp.path().join("config.toml");
    std::fs::write(
        &global_config,
        format!("worktree_root = \"{}\"\n", global_cfg_root.display()),
    )
    .expect("write global config");

    let resolved_cli = resolve_worktree_root(
        temp.path(),
        Some(&cli_root),
        &repo_config,
        &global_config,
    )
    .expect("resolve cli");
    assert_eq!(resolved_cli.source, WorktreeRootSource::Cli);
    assert_eq!(resolved_cli.root_path, cli_root);

    let resolved_repo = resolve_worktree_root(temp.path(), None, &repo_config, &global_config)
        .expect("resolve repo");
    assert_eq!(resolved_repo.source, WorktreeRootSource::RepoConfig);
    assert_eq!(resolved_repo.root_path, repo_cfg_root);

    std::fs::write(&repo_config, "bootstrap: true\n").expect("overwrite repo config");
    let resolved_global = resolve_worktree_root(temp.path(), None, &repo_config, &global_config)
        .expect("resolve global");
    assert_eq!(resolved_global.source, WorktreeRootSource::GlobalConfig);
    assert_eq!(resolved_global.root_path, global_cfg_root);

    std::fs::remove_file(&global_config).expect("remove global config");
    let resolved_default = resolve_worktree_root(temp.path(), None, &repo_config, &global_config)
        .expect("resolve default");
    assert_eq!(resolved_default.source, WorktreeRootSource::Default);
    assert_eq!(
        resolved_default.root_path,
        temp.path()
            .parent()
            .expect("repo parent")
            .join(".nox-worktrees")
            .join(temp.path().file_name().expect("repo name"))
    );
}

#[test]
fn canonical_session_worktree_path_uses_root_session_id_and_worktree_suffix() {
    let temp = tempfile::tempdir().expect("tempdir");
    let resolved_root = temp.path().join("external-worktrees");
    let canonical = canonical_session_worktree_path(&resolved_root, "ses-demo")
        .expect("canonical worktree path");
    assert_eq!(
        canonical,
        resolved_root.join("ses-demo").join("worktree")
    );
}

#[test]
fn canonical_session_worktree_path_rejects_relative_root_and_empty_session_id() {
    let err_relative = canonical_session_worktree_path(Path::new("relative/root"), "ses-a")
        .expect_err("relative root must fail");
    assert!(
        err_relative.contains("worktree root must be absolute"),
        "err={err_relative}"
    );

    let temp = tempfile::tempdir().expect("tempdir");
    let err_empty = canonical_session_worktree_path(temp.path(), "   ")
        .expect_err("empty session id must fail");
    assert!(
        err_empty.contains("session id cannot be empty"),
        "err={err_empty}"
    );
}

#[test]
fn worktree_path_validation_accepts_child_path_under_root() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("root");
    let candidate = root.join("ses-valid").join("worktree");
    std::fs::create_dir_all(&root).expect("create root");

    validate_worktree_path_within_root(&root, &candidate).expect("candidate under root");
}

#[test]
fn worktree_path_validation_blocks_escape_outside_root() {
    let temp = tempfile::tempdir().expect("tempdir");
    let root = temp.path().join("root");
    let outside = temp.path().join("outside").join("ses-x").join("worktree");
    std::fs::create_dir_all(&root).expect("create root");

    let err = validate_worktree_path_within_root(&root, &outside)
        .expect_err("outside path must be blocked");
    assert!(
        err.contains("escaped resolved worktree root"),
        "err={err}"
    );
}
