use std::path::Path;
use std::process::{Command, Output};

#[path = "../src/output/table.rs"]
mod output_table;

fn run_nox<I, S>(cwd: &Path, args: I) -> Output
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

fn write_state(
    repo: &Path,
    folder: &str,
    session_id: &str,
    state: &str,
    branch: &str,
    worktree_path: &str,
) {
    let dir = repo.join(".nox").join("sessions").join(folder);
    std::fs::create_dir_all(&dir).expect("create state dir");
    let body = format!(
        "{{\n  \"session_id\": \"{session_id}\",\n  \"state\": \"{state}\",\n  \"branch\": \"{branch}\",\n  \"worktree_path\": \"{worktree_path}\"\n}}\n"
    );
    std::fs::write(dir.join("state.json"), body).expect("write state");
}

fn create_active_session(repo: &Path, session_id: &str, branch: &str) -> std::path::PathBuf {
    let worktree = repo
        .parent()
        .expect("repo parent")
        .join(".nox-worktrees")
        .join(repo.file_name().expect("repo name"))
        .join(session_id)
        .join("worktree");
    let worktree_arg = worktree.display().to_string();
    let output = Command::new("git")
        .current_dir(repo)
        .args(["worktree", "add", "-b", branch, &worktree_arg])
        .output()
        .expect("create worktree");
    assert!(
        output.status.success(),
        "git worktree add failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    write_state(
        repo,
        session_id,
        session_id,
        "active",
        branch,
        &slash_path(&worktree),
    );
    worktree
}

fn slash_path(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

fn shell_path(path: &Path) -> String {
    #[cfg(windows)]
    {
        path.display().to_string().replace('/', "\\")
    }
    #[cfg(not(windows))]
    {
        path.display().to_string()
    }
}

#[test]
fn session_path_resolves_single_active_session_without_id() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let worktree = create_active_session(temp.path(), "ses-path-single", "feature/path-single");

    let output = run_nox(temp.path(), ["session", "path"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        shell_path(&worktree)
    );
}

#[test]
fn session_path_resolves_active_session_by_branch() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let worktree = create_active_session(temp.path(), "ses-path-branch", "feature/path-branch");

    let output = run_nox(
        temp.path(),
        ["session", "path", "--branch", "feature/path-branch"],
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        shell_path(&worktree)
    );
}

#[test]
fn session_path_blocks_stale_missing_worktree_before_shell_cd() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let missing = temp.path().join("missing-worktree");
    write_state(
        temp.path(),
        "ses-path-stale",
        "ses-path-stale",
        "active",
        "feature/path-stale",
        &slash_path(&missing),
    );

    let output = run_nox(temp.path(), ["session", "path", "--id", "ses-path-stale"]);
    assert!(!output.status.success(), "expected stale path block");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("session path blocked: worktree path"),
        "stderr={stderr}"
    );
    assert!(
        stderr.contains("does not exist"),
        "stderr={stderr}"
    );
    assert!(
        stderr.contains("nox session doctor --id ses-path-stale"),
        "stderr={stderr}"
    );
}

#[test]
fn session_path_blocks_ambiguous_branch_matches() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    write_state(
        temp.path(),
        "ses-path-a",
        "ses-path-a",
        "active",
        "feature/shared",
        "C:/tmp/a",
    );
    write_state(
        temp.path(),
        "ses-path-b",
        "ses-path-b",
        "active",
        "feature/shared",
        "C:/tmp/b",
    );

    let output = run_nox(
        temp.path(),
        ["session", "path", "--branch", "feature/shared"],
    );
    assert!(!output.status.success(), "expected ambiguity block");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("ambiguous active session candidates (2): ses-path-a:feature/shared:C:/tmp/a,ses-path-b:feature/shared:C:/tmp/b"),
        "stderr={stderr}"
    );
}

#[test]
fn session_start_without_repo_or_id_infers_and_generates() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let output = run_nox(temp.path(), ["session", "start"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("inferred_repo="), "stdout={stdout}");
    let generated_line = stdout
        .lines()
        .find(|line| line.starts_with("generated_session_id="))
        .expect("generated session id line");
    let generated_id = generated_line
        .strip_prefix("generated_session_id=")
        .expect("prefix")
        .trim();

    assert!(
        generated_id.starts_with("ses-"),
        "unexpected id format: {generated_id}"
    );
    assert_eq!(
        generated_id.chars().filter(|ch| *ch == '-').count(),
        3,
        "unexpected id format: {generated_id}"
    );

    let state_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join(generated_id)
        .join("state.json");
    assert!(
        state_path.exists(),
        "state file missing: {}",
        state_path.display()
    );
}

#[test]
fn session_start_outside_git_repo_fails_with_locked_message() {
    let temp = tempfile::tempdir().expect("tempdir");
    let output = run_nox(temp.path(), ["session", "start"]);
    assert!(!output.status.success(), "expected failure");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("not inside a git repository; provide --repo or run inside repo"),
        "stderr={stderr}"
    );
}

#[test]
fn session_start_with_explicit_id_and_repo_does_not_print_inference_banners() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let repo = temp.path().to_str().expect("utf8 path").to_string();

    let output = run_nox(
        temp.path(),
        [
            "session",
            "start",
            "--id",
            "ses-explicit",
            "--repo",
            repo.as_str(),
        ],
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !stdout.contains("inferred_repo="),
        "unexpected inferred repo banner: {stdout}"
    );
    assert!(
        !stdout.contains("generated_session_id="),
        "unexpected generated id banner: {stdout}"
    );
}

#[test]
fn session_status_without_id_lists_active_sessions_with_stable_format() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    write_state(
        temp.path(),
        "ses-20260312-120001-aaaa",
        "ses-20260312-120001-aaaa",
        "active",
        "nox/ses-20260312-120001-aaaa",
        "C:/tmp/a",
    );
    write_state(
        temp.path(),
        "ses-20260312-120002-bbbb",
        "ses-20260312-120002-bbbb",
        "failed",
        "nox/ses-20260312-120002-bbbb",
        "C:/tmp/b",
    );
    write_state(
        temp.path(),
        "ses-20260312-120000-9999",
        "ses-20260312-120000-9999",
        "active",
        "nox/ses-20260312-120000-9999",
        "C:/tmp/z",
    );

    let output = run_nox(temp.path(), ["session", "status"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let expected = format!(
        "inferred_repo={}\nsession_id=ses-20260312-120000-9999 state=active branch=nox/ses-20260312-120000-9999 worktree_path=C:/tmp/z\nsession_id=ses-20260312-120001-aaaa state=active branch=nox/ses-20260312-120001-aaaa worktree_path=C:/tmp/a\n",
        slash_path(temp.path())
    );
    assert_eq!(stdout, expected);
}

#[test]
fn session_status_without_id_skips_corrupted_entries_with_warning() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    write_state(
        temp.path(),
        "ses-good",
        "ses-good",
        "active",
        "nox/ses-good",
        "C:/tmp/good",
    );

    write_state(
        temp.path(),
        "ses-mismatch",
        "different",
        "active",
        "nox/different",
        "C:/tmp/diff",
    );

    let invalid_dir = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-invalid");
    std::fs::create_dir_all(&invalid_dir).expect("create invalid dir");
    std::fs::write(invalid_dir.join("state.json"), "{not-json").expect("write invalid");

    let output = run_nox(temp.path(), ["session", "status"]);
    assert!(output.status.success(), "expected success");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains(
            "session_id=ses-good state=active branch=nox/ses-good worktree_path=C:/tmp/good"
        ),
        "stdout={stdout}"
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("warning: skipped session file"),
        "stderr={stderr}"
    );
    assert!(
        stderr.contains("folder/session_id mismatch"),
        "stderr={stderr}"
    );
    assert!(
        stderr.contains("missing required field session_id"),
        "stderr={stderr}"
    );
}

#[test]
fn session_status_without_id_returns_empty_message_when_missing_sessions_dir() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let output = run_nox(temp.path(), ["session", "status"]);
    assert!(output.status.success(), "expected success");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let expected = format!(
        "inferred_repo={}\nno sessions found\n",
        slash_path(temp.path())
    );
    assert_eq!(stdout, expected);
}

#[test]
fn human_table_headers_are_locked() {
    let rendered = output_table::render_session_status_table(&[output_table::SessionStatusRow {
        session_id: "ses-1".to_string(),
        state: "active".to_string(),
        branch: "feature/x".to_string(),
        worktree_path: "C:/tmp/w".to_string(),
    }]);

    let header = rendered.lines().next().expect("header");
    assert!(header.contains("session_id"), "header={header}");
    assert!(header.contains("state"), "header={header}");
    assert!(header.contains("branch"), "header={header}");
    assert!(header.contains("worktree_path"), "header={header}");

    let order = ["session_id", "state", "branch", "worktree_path"];
    let mut positions = Vec::new();
    for col in order {
        positions.push(header.find(col).expect("column present"));
    }
    assert!(positions.windows(2).all(|w| w[0] < w[1]), "header={header}");
}

#[test]
fn session_quit_with_explicit_id_bypasses_inference_when_multiple_active_sessions_exist() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let _a = create_active_session(temp.path(), "ses-explicit-a", "feature/explicit-a");
    let _b = create_active_session(temp.path(), "ses-explicit-b", "feature/explicit-b");

    let output = run_nox(temp.path(), ["session", "quit", "--id", "ses-explicit-a"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("session_quit id=ses-explicit-a"),
        "stdout={stdout}"
    );
    assert!(
        !stdout.contains("ambiguous active session candidates"),
        "stdout={stdout}"
    );
}

fn check_lines(stdout: &str) -> Vec<&str> {
    stdout
        .lines()
        .filter(|line| line.starts_with("check="))
        .collect()
}

#[test]
fn session_doctor_plain_report_shape_and_order_are_deterministic() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let start = run_nox(temp.path(), ["session", "start", "--id", "ses-doctor-pass"]);
    assert!(
        start.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&start.stderr)
    );

    let output = run_nox(
        temp.path(),
        ["--plain", "session", "doctor", "--id", "ses-doctor-pass"],
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("doctor_schema_version=1"),
        "stdout={stdout}"
    );
    assert!(
        stdout.contains("session_id=ses-doctor-pass"),
        "stdout={stdout}"
    );

    let checks = check_lines(&stdout);
    assert_eq!(checks.len(), 7, "stdout={stdout}");
    assert!(checks[0].starts_with("check=session_binding status="));
    assert!(checks[1].starts_with("check=worktree_path status="));
    assert!(checks[2].starts_with("check=git_worktree_integrity status="));
    assert!(checks[3].starts_with("check=toolchain status="));
    assert!(checks[4].starts_with("check=env_source_of_truth status="));
    assert!(checks[5].starts_with("check=env_marker status="));
    assert!(checks[6].starts_with("check=state_integrity status="));
}

#[test]
fn session_doctor_warn_only_returns_zero_exit() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let start = run_nox(temp.path(), ["session", "start", "--id", "ses-doctor-warn"]);
    assert!(
        start.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&start.stderr)
    );
    let marker_path = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-doctor-warn")
        .join("env-state.json");
    std::fs::remove_file(&marker_path).expect("remove env marker");

    let output = run_nox(
        temp.path(),
        ["--plain", "session", "doctor", "--id", "ses-doctor-warn"],
    );
    assert!(
        output.status.success(),
        "warn-only doctor should exit zero: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("check=env_marker status=warn"),
        "stdout={stdout}"
    );
}

#[test]
fn session_doctor_fail_returns_non_zero_exit() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let start = run_nox(temp.path(), ["session", "start", "--id", "ses-doctor-fail"]);
    assert!(
        start.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&start.stderr)
    );

    let worktree = temp
        .path()
        .parent()
        .expect("repo parent")
        .join(".nox-worktrees")
        .join(temp.path().file_name().expect("repo name"))
        .join("ses-doctor-fail")
        .join("worktree");
    let remove = Command::new("git")
        .current_dir(temp.path())
        .args(["worktree", "remove", "--force", &slash_path(&worktree)])
        .output()
        .expect("remove worktree");
    assert!(
        remove.status.success(),
        "git worktree remove failed: {}",
        String::from_utf8_lossy(&remove.stderr)
    );

    let output = run_nox(
        temp.path(),
        ["--plain", "session", "doctor", "--id", "ses-doctor-fail"],
    );
    assert!(!output.status.success(), "expected fail exit");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("check=worktree_path status=fail"),
        "stdout={stdout}"
    );
    assert!(
        stdout.contains("check=git_worktree_integrity status=fail"),
        "stdout={stdout}"
    );
}

#[test]
fn session_doctor_reports_state_integrity_failure_for_corrupt_state() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let state_dir = temp
        .path()
        .join(".nox")
        .join("sessions")
        .join("ses-corrupt");
    std::fs::create_dir_all(&state_dir).expect("create state dir");
    std::fs::write(state_dir.join("state.json"), "{not-json").expect("write corrupt state");

    let output = run_nox(
        temp.path(),
        ["--plain", "session", "doctor", "--id", "ses-corrupt"],
    );
    assert!(!output.status.success(), "expected fail exit");

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("check=state_integrity status=fail"),
        "stdout={stdout}"
    );
}

#[test]
fn session_doctor_toolchain_mismatch_is_failed_check() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    let start = run_nox(
        temp.path(),
        ["session", "start", "--id", "ses-doctor-toolchain"],
    );
    assert!(
        start.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&start.stderr)
    );
    std::fs::write(
        temp.path().join("rust-toolchain.toml"),
        "[toolchain]\nchannel = \"0.0.0\"\n",
    )
    .expect("write rust-toolchain");

    let output = run_nox(
        temp.path(),
        [
            "--plain",
            "session",
            "doctor",
            "--id",
            "ses-doctor-toolchain",
        ],
    );
    assert!(!output.status.success(), "expected fail exit");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("check=toolchain status=fail"),
        "stdout={stdout}"
    );
}
