#[path = "../src/session/start.rs"]
mod session_start;
#[path = "../src/session/state.rs"]
mod session_state;

use session_start::{
    canonical_session_worktree_path, classify_existing_branch_checkout_state,
    evaluate_start_decision, parse_git_worktree_list_porcelain, projected_checkout_path_len,
    resolve_worktree_root, validate_worktree_path_within_root, worktree_plan,
    ExistingBranchCheckoutState, SessionStateClass, StartDecision, StartDecisionFacts,
    WorktreeAddMode, WorktreePlan, WorktreeRootSource,
};
use session_state::{read_state, write_state, PersistedSessionState};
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

#[test]
fn nox_version_reports_package_version() {
    let temp = tempfile::tempdir().expect("tempdir");
    let output = run_nox(temp.path(), ["--version"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        format!("nox {}", env!("CARGO_PKG_VERSION"))
    );

    let short_output = run_nox(temp.path(), ["-v"]);
    assert!(
        short_output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&short_output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&short_output.stdout).trim(),
        format!("nox {}", env!("CARGO_PKG_VERSION"))
    );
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
fn session_worktree_root_command_writes_repo_config_and_preserves_bootstrap_fields() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let config_path = temp.path().join(".nox").join("session.yaml");
    std::fs::create_dir_all(config_path.parent().expect("config parent"))
        .expect("create config parent");
    std::fs::write(
        &config_path,
        "secrets_copy:\n  command: \"copy-secrets.cmd\"\ndependency_install:\n  command: \"pnpm install\"\ninstall_strategy: \"if-missing\"\n",
    )
    .expect("seed bootstrap config");

    let configured_root = temp.path().join("custom-worktree-root");
    let output = run_nox(
        temp.path(),
        [
            "session",
            "worktree-root",
            "--path",
            configured_root.to_str().expect("utf8 configured root"),
        ],
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let raw = std::fs::read_to_string(&config_path).expect("read updated repo config");
    assert!(raw.contains("secrets_copy:"), "raw={raw}");
    assert!(raw.contains("dependency_install:"), "raw={raw}");
    assert!(
        raw.contains("install_strategy: \"if-missing\""),
        "raw={raw}"
    );
    assert!(
        raw.contains(&format!("worktree_root: \"{}\"", configured_root.display())),
        "raw={raw}"
    );

    let resolved = resolve_worktree_root(
        temp.path(),
        None,
        &config_path,
        &temp.path().join("config.toml"),
    )
    .expect("resolve repo-config worktree root");
    assert_eq!(resolved.source, WorktreeRootSource::RepoConfig);
    assert_eq!(resolved.root_path, configured_root);
}

#[test]
fn session_worktree_root_command_accepts_relative_path_and_can_reset() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let config_path = temp.path().join(".nox").join("session.yaml");
    let expected_root = temp.path().join("relative-worktrees");

    let configure = run_nox(
        temp.path(),
        ["session", "worktree-root", "--path", "relative-worktrees"],
    );
    assert!(
        configure.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&configure.stderr)
    );
    let raw = std::fs::read_to_string(&config_path).expect("read repo config");
    assert!(
        raw.contains(&format!("worktree_root: \"{}\"", expected_root.display())),
        "raw={raw}"
    );

    let reset = run_nox(temp.path(), ["session", "worktree-root", "--reset"]);
    assert!(
        reset.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&reset.stderr)
    );
    let raw = std::fs::read_to_string(&config_path).expect("read reset repo config");
    assert!(!raw.contains("worktree_root:"), "raw={raw}");
    let stdout = String::from_utf8_lossy(&reset.stdout);
    assert!(
        stdout.contains("reset_worktree_root=true"),
        "stdout={stdout}"
    );
    assert!(
        stdout.contains("worktree_root_source=default"),
        "stdout={stdout}"
    );
}

#[test]
fn session_start_uses_worktree_root_configured_via_supported_ux_path() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let configured_root = temp.path().join("team-worktrees");

    let configure = run_nox(
        temp.path(),
        [
            "session",
            "worktree-root",
            "--path",
            configured_root.to_str().expect("utf8 configured root"),
        ],
    );
    assert!(
        configure.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&configure.stderr)
    );

    let start = run_nox(
        temp.path(),
        ["session", "start", "--id", "ses-configured-root"],
    );
    assert!(
        start.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&start.stderr)
    );

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-configured-root")
        .join("state.json");
    let expected = configured_root.join("ses-configured-root").join("worktree");
    let raw = std::fs::read_to_string(&state_path).expect("read configured-root raw state");
    assert!(
        raw.contains(&expected.display().to_string().replace('\\', "\\\\")),
        "raw={raw}"
    );
    assert!(
        expected.exists(),
        "configured worktree path should exist: {}",
        expected.display()
    );
}

#[test]
fn cli_worktree_root_still_overrides_root_configured_via_supported_ux_path() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let configured_root = temp.path().join("repo-configured-root");
    let cli_root = temp.path().join("cli-override-root");

    let configure = run_nox(
        temp.path(),
        [
            "session",
            "worktree-root",
            "--path",
            configured_root.to_str().expect("utf8 configured root"),
        ],
    );
    assert!(
        configure.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&configure.stderr)
    );

    let start = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-cli-override-root",
            "--worktree-root",
            cli_root.to_str().expect("utf8 cli root"),
        ],
    );
    assert!(
        start.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&start.stderr)
    );

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-cli-override-root")
        .join("state.json");
    let raw = std::fs::read_to_string(&state_path).expect("read cli-override raw state");
    let expected = cli_root.join("ses-cli-override-root").join("worktree");
    assert!(
        raw.contains(&expected.display().to_string().replace('\\', "\\\\")),
        "raw={raw}"
    );
    assert!(expected.exists(), "cli override worktree should exist");
}

#[test]
fn session_start_rejects_recover_without_branch() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-recover-no-branch",
            "--recover",
        ],
    );
    assert!(
        !output.status.success(),
        "expected recover contract failure"
    );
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
    assert!(
        !output.status.success(),
        "expected mutual exclusion failure"
    );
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

fn write_session_state(repo: &Path, session_id: &str, state: &str, branch: &str) {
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

#[derive(Debug, Clone, PartialEq, Eq)]
enum StartFixtureExpected {
    Decision(StartDecision),
    PreflightBlock {
        code: &'static str,
        mutates_worktree: bool,
        mutates_state: bool,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct StartFixtureCase {
    name: &'static str,
    facts: Option<StartDecisionFacts>,
    windows_only: bool,
    git_longpaths_enabled: Option<bool>,
    projected_checkout_depth: Option<usize>,
    expected: StartFixtureExpected,
}

fn start_failure_matrix_cases() -> Vec<StartFixtureCase> {
    vec![
        StartFixtureCase {
            name: "a2_existing_active_session_requires_explicit_resume",
            facts: Some(StartDecisionFacts {
                requested_session_exists: true,
                requested_session_state: Some(SessionStateClass::Active),
                requested_session_branch_matches: true,
                branch_exists: true,
                prior_inactive_branch_state_exists: false,
                branch_bound_to_other_active_session: false,
                resume_requested: false,
                recover_requested: false,
            }),
            windows_only: false,
            git_longpaths_enabled: None,
            projected_checkout_depth: None,
            expected: StartFixtureExpected::Decision(StartDecision::Block {
                code: "EXPLICIT_RESUME_REQUIRED",
            }),
        },
        StartFixtureCase {
            name: "a6_prior_inactive_branch_requires_recover",
            facts: Some(StartDecisionFacts {
                requested_session_exists: false,
                requested_session_state: None,
                requested_session_branch_matches: true,
                branch_exists: true,
                prior_inactive_branch_state_exists: true,
                branch_bound_to_other_active_session: false,
                resume_requested: false,
                recover_requested: false,
            }),
            windows_only: false,
            git_longpaths_enabled: None,
            projected_checkout_depth: None,
            expected: StartFixtureExpected::Decision(StartDecision::Block {
                code: "PRIOR_STATE_REQUIRES_RECOVER",
            }),
        },
        StartFixtureCase {
            name: "a6_prior_inactive_branch_recovers_with_flag",
            facts: Some(StartDecisionFacts {
                requested_session_exists: false,
                requested_session_state: None,
                requested_session_branch_matches: true,
                branch_exists: true,
                prior_inactive_branch_state_exists: true,
                branch_bound_to_other_active_session: false,
                resume_requested: false,
                recover_requested: true,
            }),
            windows_only: false,
            git_longpaths_enabled: None,
            projected_checkout_depth: None,
            expected: StartFixtureExpected::Decision(StartDecision::Recover),
        },
        StartFixtureCase {
            name: "windows_long_path_without_git_longpaths_blocks_before_mutation",
            facts: None,
            windows_only: true,
            git_longpaths_enabled: Some(false),
            projected_checkout_depth: Some(320),
            expected: StartFixtureExpected::PreflightBlock {
                code: "LONG_PATH_GIT_CONFIG_REQUIRED",
                mutates_worktree: false,
                mutates_state: false,
            },
        },
        StartFixtureCase {
            name: "windows_long_path_with_git_longpaths_enabled_can_proceed",
            facts: None,
            windows_only: true,
            git_longpaths_enabled: Some(true),
            projected_checkout_depth: Some(320),
            expected: StartFixtureExpected::PreflightBlock {
                code: "PRECHECK_ONLY_SUCCESS_PATH",
                mutates_worktree: false,
                mutates_state: false,
            },
        },
    ]
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExistingBranchCandidateState {
    UnownedClean,
    ActiveBinding,
    PriorInactiveState,
    DirtyWorktree,
    DetachedHead,
    AlreadyCheckedOutElsewhere,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ExistingBranchFixtureCase {
    name: &'static str,
    candidate_state: ExistingBranchCandidateState,
    facts: Option<StartDecisionFacts>,
    expected: StartDecision,
    expected_message: Option<&'static str>,
}

fn existing_branch_matrix_cases() -> Vec<ExistingBranchFixtureCase> {
    vec![
        ExistingBranchFixtureCase {
            name: "existing_branch_unowned_clean_attaches",
            candidate_state: ExistingBranchCandidateState::UnownedClean,
            facts: Some(StartDecisionFacts {
                requested_session_exists: false,
                requested_session_state: None,
                requested_session_branch_matches: true,
                branch_exists: true,
                prior_inactive_branch_state_exists: false,
                branch_bound_to_other_active_session: false,
                resume_requested: false,
                recover_requested: false,
            }),
            expected: StartDecision::CreateAttachExistingBranch,
            expected_message: None,
        },
        ExistingBranchFixtureCase {
            name: "existing_branch_active_binding_blocks_for_resume",
            candidate_state: ExistingBranchCandidateState::ActiveBinding,
            facts: Some(StartDecisionFacts {
                requested_session_exists: false,
                requested_session_state: None,
                requested_session_branch_matches: true,
                branch_exists: true,
                prior_inactive_branch_state_exists: false,
                branch_bound_to_other_active_session: true,
                resume_requested: false,
                recover_requested: false,
            }),
            expected: StartDecision::Block {
                code: "ACTIVE_BINDING_REQUIRES_RESUME",
            },
            expected_message: Some(
                "session start blocked: branch is actively bound; use --resume --id <session_id> or choose another branch.",
            ),
        },
        ExistingBranchFixtureCase {
            name: "existing_branch_prior_inactive_state_requires_recover",
            candidate_state: ExistingBranchCandidateState::PriorInactiveState,
            facts: Some(StartDecisionFacts {
                requested_session_exists: false,
                requested_session_state: None,
                requested_session_branch_matches: true,
                branch_exists: true,
                prior_inactive_branch_state_exists: true,
                branch_bound_to_other_active_session: false,
                resume_requested: false,
                recover_requested: false,
            }),
            expected: StartDecision::Block {
                code: "PRIOR_STATE_REQUIRES_RECOVER",
            },
            expected_message: Some(
                "session start blocked: branch '<branch>' has prior session state; rerun with --recover --branch <branch>.",
            ),
        },
        ExistingBranchFixtureCase {
            name: "existing_branch_dirty_worktree_blocks",
            candidate_state: ExistingBranchCandidateState::DirtyWorktree,
            facts: None,
            expected: StartDecision::Block {
                code: "EXISTING_BRANCH_DIRTY",
            },
            expected_message: Some(
                "session start blocked: branch worktree has uncommitted changes. Remediation: commit, stash, or clean the branch worktree before starting a session on that branch.",
            ),
        },
        ExistingBranchFixtureCase {
            name: "existing_branch_detached_head_blocks",
            candidate_state: ExistingBranchCandidateState::DetachedHead,
            facts: None,
            expected: StartDecision::Block {
                code: "EXISTING_BRANCH_DETACHED",
            },
            expected_message: Some(
                "session start blocked: candidate branch worktree is detached HEAD. Remediation: reattach the branch or choose a different branch before starting a session.",
            ),
        },
        ExistingBranchFixtureCase {
            name: "existing_branch_checked_out_elsewhere_blocks",
            candidate_state: ExistingBranchCandidateState::AlreadyCheckedOutElsewhere,
            facts: None,
            expected: StartDecision::Block {
                code: "EXISTING_BRANCH_CHECKED_OUT_ELSEWHERE",
            },
            expected_message: Some(
                "session start blocked: branch is already checked out in another worktree. Remediation: quit/resume the owning session or switch that worktree away from the branch before retrying.",
            ),
        },
    ]
}

#[test]
fn collision_a1_session_missing_branch_missing_creates() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-a1",
            "--branch",
            "feature/a1",
        ],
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
        [
            "session",
            "start",
            "--id",
            "ses-a2",
            "--branch",
            "feature/a2",
        ],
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
        [
            "session",
            "start",
            "--id",
            "ses-a3",
            "--branch",
            "feature/a3",
        ],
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
    git(
        temp.path(),
        &["worktree", "add", &worktree_reuse_str, branch_reuse],
    );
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
        !output_reuse.status.success(),
        "expected inactive resume to block"
    );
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
    let plan = worktree_plan(temp.path(), &worktree, StartDecision::CreateNewBranch).expect("plan");
    assert_eq!(plan, WorktreePlan::Add(WorktreeAddMode::CreateBranch));
}

#[test]
fn collision_a4_branch_exists_without_binding_creates() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    git(temp.path(), &["branch", "feature/a4"]);

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-a4",
            "--branch",
            "feature/a4",
        ],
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
        [
            "session",
            "start",
            "--id",
            "ses-a5",
            "--branch",
            "feature/new",
        ],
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
        [
            "session",
            "start",
            "--id",
            "ses-a5m",
            "--branch",
            "feature/a5m",
        ],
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
    write_session_state(
        temp.path(),
        "ses-a6-recover-existing",
        "failed",
        "feature/a6-recover",
    );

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
        assert_eq!(evaluate_start_decision(facts), expected, "facts={facts:?}");
    }
}

#[test]
fn existing_branch_matrix_encodes_runtime_decision_cases() {
    let cases = existing_branch_matrix_cases();
    let runtime_cases: Vec<_> = cases
        .into_iter()
        .filter(|case| case.facts.is_some())
        .collect();
    assert!(
        runtime_cases.len() >= 3,
        "expected representative runtime-backed existing-branch matrix cases"
    );

    for case in runtime_cases {
        let actual = evaluate_start_decision(case.facts.expect("runtime facts"));
        assert_eq!(actual, case.expected, "case={}", case.name);
    }
}

#[test]
fn existing_branch_matrix_encodes_supported_allow_and_block_states() {
    let cases = existing_branch_matrix_cases();

    let unowned = cases
        .iter()
        .find(|case| case.candidate_state == ExistingBranchCandidateState::UnownedClean)
        .expect("unowned clean branch case");
    assert_eq!(unowned.expected, StartDecision::CreateAttachExistingBranch);

    let active = cases
        .iter()
        .find(|case| case.candidate_state == ExistingBranchCandidateState::ActiveBinding)
        .expect("active binding case");
    assert_eq!(
        active.expected,
        StartDecision::Block {
            code: "ACTIVE_BINDING_REQUIRES_RESUME",
        }
    );

    let prior = cases
        .iter()
        .find(|case| case.candidate_state == ExistingBranchCandidateState::PriorInactiveState)
        .expect("prior inactive state case");
    assert_eq!(
        prior.expected,
        StartDecision::Block {
            code: "PRIOR_STATE_REQUIRES_RECOVER",
        }
    );

    let dirty = cases
        .iter()
        .find(|case| case.candidate_state == ExistingBranchCandidateState::DirtyWorktree)
        .expect("dirty worktree case");
    assert_eq!(
        dirty.expected,
        StartDecision::Block {
            code: "EXISTING_BRANCH_DIRTY",
        }
    );
    assert!(
        dirty
            .expected_message
            .expect("dirty message")
            .contains("uncommitted changes"),
        "dirty existing-branch case should lock remediation intent"
    );

    let detached = cases
        .iter()
        .find(|case| case.candidate_state == ExistingBranchCandidateState::DetachedHead)
        .expect("detached head case");
    assert_eq!(
        detached.expected,
        StartDecision::Block {
            code: "EXISTING_BRANCH_DETACHED",
        }
    );
    assert!(
        detached
            .expected_message
            .expect("detached message")
            .contains("detached HEAD"),
        "detached existing-branch case should lock remediation intent"
    );

    let checked_out = cases
        .iter()
        .find(|case| {
            case.candidate_state == ExistingBranchCandidateState::AlreadyCheckedOutElsewhere
        })
        .expect("already checked out case");
    assert_eq!(
        checked_out.expected,
        StartDecision::Block {
            code: "EXISTING_BRANCH_CHECKED_OUT_ELSEWHERE",
        }
    );
    assert!(
        checked_out
            .expected_message
            .expect("checked-out message")
            .contains("already checked out in another worktree"),
        "already-checked-out case should lock remediation intent"
    );
}

#[test]
fn existing_branch_dirty_current_worktree_blocks_start() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    git(temp.path(), &["checkout", "-b", "feature/existing-dirty"]);
    std::fs::write(temp.path().join("README.md"), "dirty change\n").expect("dirty readme");

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-existing-dirty",
            "--branch",
            "feature/existing-dirty",
        ],
    );
    assert!(!output.status.success(), "expected dirty branch block");
    assert_eq!(output.status.code(), Some(1));
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session start blocked: branch worktree has uncommitted changes. Remediation: commit, stash, or clean the branch worktree before starting a session on that branch."
    );
}

#[test]
fn existing_branch_checked_out_elsewhere_blocks_start() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    git(temp.path(), &["branch", "feature/existing-checked-out"]);

    let other_worktree = default_worktree_root(temp.path())
        .join("foreign-existing-checked-out")
        .join("worktree");
    std::fs::create_dir_all(other_worktree.parent().expect("other worktree parent"))
        .expect("create other worktree parent");
    git(
        temp.path(),
        &[
            "worktree",
            "add",
            other_worktree.to_str().expect("utf8 worktree"),
            "feature/existing-checked-out",
        ],
    );

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-existing-checked-out",
            "--branch",
            "feature/existing-checked-out",
        ],
    );
    assert!(!output.status.success(), "expected checked-out block");
    assert_eq!(output.status.code(), Some(1));
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session start blocked: branch is already checked out in another worktree. Remediation: quit/resume the owning session or switch that worktree away from the branch before retrying."
    );
}

#[test]
fn existing_branch_detached_candidate_classifies_from_worktree_inventory() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    git(temp.path(), &["branch", "feature/existing-detached"]);

    let detached_worktree = default_worktree_root(temp.path())
        .join("foreign-existing-detached")
        .join("worktree");
    std::fs::create_dir_all(
        detached_worktree
            .parent()
            .expect("detached worktree parent"),
    )
    .expect("create detached worktree parent");
    git(
        temp.path(),
        &[
            "worktree",
            "add",
            detached_worktree.to_str().expect("utf8 detached worktree"),
            "feature/existing-detached",
        ],
    );
    let branch_tip = {
        let output = Command::new("git")
            .current_dir(temp.path())
            .args(["rev-parse", "refs/heads/feature/existing-detached"])
            .output()
            .expect("rev-parse branch tip");
        assert!(output.status.success(), "rev-parse should succeed");
        String::from_utf8_lossy(&output.stdout).trim().to_string()
    };
    let porcelain = format!(
        "worktree {}\nHEAD {}\ndetached\n\n",
        detached_worktree.display(),
        branch_tip
    );
    let parsed = parse_git_worktree_list_porcelain(&porcelain);
    assert_eq!(parsed.len(), 1, "expected one detached parsed entry");

    let state =
        classify_existing_branch_checkout_state(temp.path(), "feature/existing-detached", &parsed)
            .expect("classify detached candidate");
    assert_eq!(state, ExistingBranchCheckoutState::Detached);
}

#[test]
fn existing_branch_detached_candidate_blocks_start_with_deterministic_remediation() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    git(
        temp.path(),
        &["branch", "feature/existing-detached-runtime"],
    );

    let detached_worktree = default_worktree_root(temp.path())
        .join("foreign-existing-detached-runtime")
        .join("worktree");
    std::fs::create_dir_all(
        detached_worktree
            .parent()
            .expect("detached worktree parent"),
    )
    .expect("create detached worktree parent");
    git(
        temp.path(),
        &[
            "worktree",
            "add",
            detached_worktree.to_str().expect("utf8 detached worktree"),
            "feature/existing-detached-runtime",
        ],
    );
    let head_output = Command::new("git")
        .current_dir(&detached_worktree)
        .args(["rev-parse", "HEAD"])
        .output()
        .expect("read detached head");
    assert!(
        head_output.status.success(),
        "rev-parse HEAD should succeed"
    );
    let head_sha = String::from_utf8_lossy(&head_output.stdout)
        .trim()
        .to_string();
    git(
        &detached_worktree,
        &["checkout", "--detach", head_sha.as_str()],
    );

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-existing-detached-runtime",
            "--branch",
            "feature/existing-detached-runtime",
        ],
    );
    assert!(
        !output.status.success(),
        "expected detached candidate block"
    );
    assert_eq!(output.status.code(), Some(1));
    let err = extract_custom_error(&output);
    assert_eq!(
        err,
        "session start blocked: candidate branch worktree is detached HEAD. Remediation: reattach the branch or choose a different branch before starting a session."
    );
}

#[test]
fn start_failure_matrix_encodes_runtime_decision_cases() {
    let cases = start_failure_matrix_cases();
    let runtime_cases: Vec<_> = cases
        .into_iter()
        .filter(|case| case.facts.is_some())
        .collect();
    assert!(
        runtime_cases.len() >= 3,
        "expected representative runtime-backed start matrix cases"
    );

    for case in runtime_cases {
        let actual = evaluate_start_decision(case.facts.expect("runtime facts"));
        match case.expected {
            StartFixtureExpected::Decision(expected) => {
                assert_eq!(actual, expected, "case={}", case.name);
            }
            StartFixtureExpected::PreflightBlock { .. } => {
                panic!(
                    "runtime fixture '{}' used preflight-only expectation",
                    case.name
                );
            }
        }
    }
}

#[test]
fn start_failure_matrix_encodes_windows_long_path_git_config_edge_case() {
    let cases = start_failure_matrix_cases();
    let blocking_case = cases
        .iter()
        .find(|case| case.name == "windows_long_path_without_git_longpaths_blocks_before_mutation")
        .expect("long-path blocking case");
    assert!(blocking_case.windows_only, "case should be windows-scoped");
    assert_eq!(blocking_case.git_longpaths_enabled, Some(false));
    assert!(
        blocking_case
            .projected_checkout_depth
            .expect("projected depth")
            > 260,
        "long-path fixture should encode path-depth risk"
    );
    assert_eq!(
        blocking_case.expected,
        StartFixtureExpected::PreflightBlock {
            code: "LONG_PATH_GIT_CONFIG_REQUIRED",
            mutates_worktree: false,
            mutates_state: false,
        }
    );

    let success_case = cases
        .iter()
        .find(|case| case.name == "windows_long_path_with_git_longpaths_enabled_can_proceed")
        .expect("long-path success case");
    assert!(success_case.windows_only, "case should be windows-scoped");
    assert_eq!(success_case.git_longpaths_enabled, Some(true));
    assert!(
        success_case
            .projected_checkout_depth
            .expect("projected depth")
            > 260,
        "success fixture should still encode the same path-depth risk"
    );
    assert_eq!(
        success_case.expected,
        StartFixtureExpected::PreflightBlock {
            code: "PRECHECK_ONLY_SUCCESS_PATH",
            mutates_worktree: false,
            mutates_state: false,
        }
    );
}

#[cfg(windows)]
#[test]
fn session_start_blocks_long_path_risk_before_creating_state_or_worktree() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let deep_rel_dir = [
        "planningsegmentalpha",
        "phasebeta1234567890",
        "gammacheckpointnode",
        "deltaworktreetarget",
        "epsilonverydeepnest",
        "zetalongpathnameleaf",
    ]
    .join("/");
    let tracked_file = format!("{deep_rel_dir}/tracked.txt");
    let tracked_path = temp.path().join(tracked_file.replace('/', "\\"));
    std::fs::create_dir_all(tracked_path.parent().expect("tracked parent"))
        .expect("create tracked parent");
    std::fs::write(&tracked_path, "seed\n").expect("write tracked file");
    git(temp.path(), &["add", "."]);
    git(temp.path(), &["commit", "-m", "deep fixture"]);
    git(temp.path(), &["config", "core.longpaths", "false"]);

    let worktree_root = temp
        .path()
        .join("very-deep-worktree-root-segment-alpha")
        .join("very-deep-worktree-root-segment-beta")
        .join("very-deep-worktree-root-segment-gamma")
        .join("very-deep-worktree-root-segment-delta");
    std::fs::create_dir_all(&worktree_root).expect("create worktree root");

    let projected_worktree = canonical_session_worktree_path(&worktree_root, "ses-longpath-block")
        .expect("canonical worktree");
    let projected_len =
        projected_checkout_path_len(temp.path(), &projected_worktree).expect("projected len");
    assert!(
        projected_len > 260,
        "fixture should exceed Windows-safe path threshold, got {projected_len}"
    );

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-longpath-block",
            "--branch",
            "feature/longpath-block",
            "--worktree-root",
            worktree_root.to_str().expect("utf8 worktree root"),
        ],
    );
    assert!(
        !output.status.success(),
        "expected long-path preflight block"
    );
    let err = extract_custom_error(&output);
    let err_normalized = normalize_path_text(&err);
    let expected_normalized = normalize_path_text(&format!(
        "session start blocked: projected checkout path length {} exceeds Windows-safe threshold 260 for worktree '{}', and git core.longpaths is disabled or unset in repo '{}'. Remediation: run `git -C {} config core.longpaths true` or choose a shorter `--worktree-root`, then rerun `nox session start --id {}`.",
        projected_len,
        projected_worktree.display(),
        temp.path().display(),
        temp.path().display(),
        "ses-longpath-block",
    ));
    assert_eq!(
        err_normalized, expected_normalized,
        "blocked-start remediation should stay deterministic"
    );

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-longpath-block")
        .join("state.json");
    assert!(
        !state_path.exists(),
        "blocked preflight should not create session state: {}",
        state_path.display()
    );
    assert!(
        !projected_worktree.exists(),
        "blocked preflight should not create worktree path: {}",
        projected_worktree.display()
    );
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

    let resolved_cli =
        resolve_worktree_root(temp.path(), Some(&cli_root), &repo_config, &global_config)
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
    assert_eq!(canonical, resolved_root.join("ses-demo").join("worktree"));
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
    assert!(err.contains("escaped resolved worktree root"), "err={err}");
}
