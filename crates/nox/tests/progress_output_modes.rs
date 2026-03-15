use std::path::Path;
use std::process::{Command, Output};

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

fn command_true() -> &'static str {
    if cfg!(windows) {
        "echo ok"
    } else {
        "true"
    }
}

fn write_bootstrap_config(path: &Path) {
    let config = format!(
        "secrets_copy:\n  command: \"{}\"\ndependency_install:\n  command: \"{}\"\n",
        command_true(),
        command_true()
    );
    std::fs::create_dir_all(path.join(".nox")).expect("create .nox");
    std::fs::write(path.join(".nox").join("session.yaml"), config).expect("write config");
}

fn contains_carriage_not_newline(text: &str) -> bool {
    let bytes = text.as_bytes();
    for (idx, byte) in bytes.iter().enumerate() {
        if *byte == b'\r' && bytes.get(idx + 1) != Some(&b'\n') {
            return true;
        }
    }
    false
}

#[test]
fn plain_mode_progress_lines_are_contract_shaped_and_spinner_free() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    write_bootstrap_config(temp.path());

    let output = run_nox(
        temp.path(),
        ["--plain", "session", "start", "--id", "ses-progress"],
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !contains_carriage_not_newline(&stdout),
        "stdout contained carriage-return frame artifacts"
    );
    assert!(
        !contains_carriage_not_newline(&stderr),
        "stderr contained carriage-return frame artifacts"
    );

    for frame in ['⠋', '⠙', '⠹', '⠸', '⠼', '⠴', '⠦', '⠧', '⠇', '⠏'] {
        assert!(!stdout.contains(frame), "stdout contained spinner frame {frame}");
        assert!(!stderr.contains(frame), "stderr contained spinner frame {frame}");
    }

    let progress_lines: Vec<&str> = stdout
        .lines()
        .filter(|line| line.starts_with("scope=bootstrap "))
        .collect();
    assert!(
        !progress_lines.is_empty(),
        "expected bootstrap progress lines in stdout:\n{stdout}"
    );

    let mut saw_running = false;
    let mut saw_done = false;
    for line in progress_lines {
        let fields: Vec<&str> = line.split(' ').collect();
        assert_eq!(fields.len(), 4, "unexpected progress shape: {line}");
        assert!(fields[0].starts_with("scope=bootstrap"), "bad scope: {line}");
        assert!(fields[1].starts_with("unit="), "missing unit: {line}");
        assert!(
            fields[2].starts_with("status="),
            "missing status field: {line}"
        );
        assert!(
            fields[3].starts_with("duration_ms="),
            "missing duration_ms field: {line}"
        );
        if fields[2] == "status=running" {
            saw_running = true;
            assert_eq!(fields[3], "duration_ms=0", "running duration must be 0");
        }
        if fields[2] == "status=done" {
            saw_done = true;
        }
    }
    assert!(saw_running, "expected running progress line");
    assert!(saw_done, "expected done progress line");
}
