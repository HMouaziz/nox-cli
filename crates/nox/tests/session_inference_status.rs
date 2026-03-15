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
        .join(".nox")
        .join("sessions")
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
    assert!(state_path.exists(), "state file missing: {}", state_path.display());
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

    let invalid_dir = temp.path().join(".nox").join("sessions").join("ses-invalid");
    std::fs::create_dir_all(&invalid_dir).expect("create invalid dir");
    std::fs::write(invalid_dir.join("state.json"), "{not-json").expect("write invalid");

    let output = run_nox(temp.path(), ["session", "status"]);
    assert!(output.status.success(), "expected success");
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        stdout.contains("session_id=ses-good state=active branch=nox/ses-good worktree_path=C:/tmp/good"),
        "stdout={stdout}"
    );

    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("warning: skipped session file"),
        "stderr={stderr}"
    );
    assert!(stderr.contains("folder/session_id mismatch"), "stderr={stderr}");
    assert!(stderr.contains("missing required field session_id"), "stderr={stderr}");
}

#[test]
fn session_status_without_id_returns_empty_message_when_missing_sessions_dir() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let output = run_nox(temp.path(), ["session", "status"]);
    assert!(output.status.success(), "expected success");
    let stdout = String::from_utf8_lossy(&output.stdout);
    let expected = format!("inferred_repo={}\nno sessions found\n", slash_path(temp.path()));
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

    let output = run_nox(
        temp.path(),
        ["session", "quit", "--id", "ses-explicit-a"],
    );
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
