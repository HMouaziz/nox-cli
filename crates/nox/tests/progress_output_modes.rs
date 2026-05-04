use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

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

fn command_sleep_one() -> &'static str {
    if cfg!(windows) {
        "ping -n 2 127.0.0.1 >nul"
    } else {
        "sleep 1"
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

fn write_bootstrap_heavy_config(path: &Path) {
    let config = format!(
        "secrets_copy:\n  command: \"{}\"\ndependency_install:\n  command: \"{}\"\n",
        command_sleep_one(),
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
        assert!(
            !stdout.contains(frame),
            "stdout contained spinner frame {frame}"
        );
        assert!(
            !stderr.contains(frame),
            "stderr contained spinner frame {frame}"
        );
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
        assert!(
            fields[0].starts_with("scope=bootstrap"),
            "bad scope: {line}"
        );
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

#[test]
fn plain_mode_session_start_emits_all_stage_activity_transitions_in_order() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    write_bootstrap_config(temp.path());

    let output = run_nox(
        temp.path(),
        ["--plain", "session", "start", "--id", "ses-stage-order"],
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stage_lines: Vec<&str> = stdout
        .lines()
        .filter(|line| line.starts_with("stage="))
        .collect();
    assert!(
        !stage_lines.is_empty(),
        "expected stage activity lines, stdout:\n{stdout}"
    );

    let expected = [
        ("resolver", "running"),
        ("resolver", "done"),
        ("worktree", "running"),
        ("worktree", "done"),
        ("bootstrap_plan", "running"),
        ("bootstrap_plan", "done"),
        ("bootstrap_run", "running"),
        ("bootstrap_run", "done"),
    ];

    assert_eq!(
        stage_lines.len(),
        expected.len(),
        "unexpected stage line count: {:?}",
        stage_lines
    );

    for (index, line) in stage_lines.iter().enumerate() {
        let fields: Vec<&str> = line.split(' ').collect();
        assert_eq!(fields.len(), 3, "unexpected stage line shape: {line}");
        assert_eq!(fields[0], format!("stage={}", expected[index].0));
        assert_eq!(fields[1], format!("status={}", expected[index].1));
        assert!(
            fields[2].starts_with("duration_ms="),
            "duration field missing: {line}"
        );
        if expected[index].1 == "running" {
            assert_eq!(fields[2], "duration_ms=0", "running duration must be 0");
        }
    }

    let expected_running_lines = [
        "stage=resolver status=running duration_ms=0",
        "stage=worktree status=running duration_ms=0",
        "stage=bootstrap_plan status=running duration_ms=0",
        "stage=bootstrap_run status=running duration_ms=0",
    ];
    for (idx, expected_line) in expected_running_lines.iter().enumerate() {
        let line_index = idx * 2;
        assert_eq!(
            stage_lines[line_index], *expected_line,
            "running line mismatch at index {line_index}"
        );
    }
}

#[test]
fn plain_mode_first_stage_signal_is_emitted_quickly_on_heavy_start() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());
    write_bootstrap_heavy_config(temp.path());

    let mut child = Command::new(env!("CARGO_BIN_EXE_nox"))
        .current_dir(temp.path())
        .args(["--plain", "session", "start", "--id", "ses-first-signal"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn nox");

    let stdout = child.stdout.take().expect("child stdout");
    let (tx, rx) = mpsc::channel::<String>();
    thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut sent = false;
        let mut line = String::new();
        loop {
            line.clear();
            let read = reader.read_line(&mut line).unwrap_or(0);
            if read == 0 {
                break;
            }
            if !sent {
                let _ = tx.send(line.trim_end().to_string());
                sent = true;
            }
        }
    });

    let started = Instant::now();
    let first_line = rx
        .recv_timeout(Duration::from_millis(500))
        .expect("first stage signal should emit promptly");
    let first_latency_ms = started.elapsed().as_millis() as u64;
    assert!(
        first_latency_ms < 500,
        "first stage signal latency too high: {first_latency_ms}ms"
    );
    assert_eq!(
        first_line, "stage=resolver status=running duration_ms=0",
        "unexpected first activity line"
    );

    let status = child.wait().expect("wait for nox");
    assert!(status.success(), "session start should complete");
}
