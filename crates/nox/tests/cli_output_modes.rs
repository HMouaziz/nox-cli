#[path = "../src/output/mode.rs"]
mod output_mode;
#[path = "../src/session/start.rs"]
mod session_start;
#[path = "../src/session/state.rs"]
mod session_state;

use std::path::Path;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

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

#[test]
fn resolver_truth_table_matches_spec() {
    use output_mode::OutputMode::{HumanRich, PlainDeterministic};

    // (is_tty, plain, no_color, expected)
    let cases = [
        (true, false, false, HumanRich),
        (true, true, false, PlainDeterministic),
        (true, false, true, PlainDeterministic),
        (true, true, true, PlainDeterministic),
        (false, false, false, PlainDeterministic),
        (false, true, false, PlainDeterministic),
        (false, false, true, PlainDeterministic),
        (false, true, true, PlainDeterministic),
    ];

    for (is_tty, plain, no_color, expected) in cases {
        let actual = output_mode::resolve_mode(is_tty, plain, no_color);
        assert_eq!(
            actual, expected,
            "mismatch for is_tty={is_tty} plain={plain} no_color={no_color}"
        );
    }
}

#[test]
fn no_color_mode_emits_no_ansi_sequences() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let output = run_nox(temp.path(), ["--no-color", "session", "status"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        !stdout.contains('\u{1b}'),
        "stdout contained ANSI escape: {stdout}"
    );
    assert!(
        !stderr.contains('\u{1b}'),
        "stderr contained ANSI escape: {stderr}"
    );
}

#[test]
fn shell_launch_gating_requires_flag_and_interactive_mode() {
    let cases = [
        (false, false, false),
        (false, true, false),
        (true, false, false),
        (true, true, true),
    ];

    for (enabled, interactive, expected) in cases {
        assert_eq!(
            session_start::should_launch_shell(enabled, interactive),
            expected
        );
    }
}

#[test]
fn shell_program_selection_matches_platform_contract() {
    let selected = session_start::resolve_shell_program();
    #[cfg(windows)]
    {
        assert_eq!(selected, session_start::ShellProgram::Pwsh);
    }
    #[cfg(not(windows))]
    {
        match selected {
            session_start::ShellProgram::Posix(value) => {
                assert!(!value.trim().is_empty(), "empty shell program");
            }
            _ => panic!("expected POSIX shell program"),
        }
    }
}

struct FakeLauncher {
    calls: AtomicUsize,
    should_fail: bool,
}

impl session_start::ShellLauncher for FakeLauncher {
    fn launch(&self, _cwd: &Path) -> Result<(), session_start::LaunchError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        if self.should_fail {
            Err(session_start::LaunchError(
                "simulated-launch-failure".to_string(),
            ))
        } else {
            Ok(())
        }
    }
}

#[test]
fn shell_launch_failure_is_non_fatal_and_emits_deterministic_fallback_shapes() {
    let temp = tempfile::tempdir().expect("tempdir");
    let launcher = FakeLauncher {
        calls: AtomicUsize::new(0),
        should_fail: true,
    };

    let outcome = session_start::launch_shell_if_enabled(true, true, temp.path(), &launcher);
    assert_eq!(
        outcome,
        session_start::ShellLaunchOutcome::Failed("simulated-launch-failure".to_string())
    );
    assert_eq!(launcher.calls.load(Ordering::SeqCst), 1);

    let warning = session_start::shell_launch_warning("simulated-launch-failure");
    assert_eq!(
        warning,
        "warning: shell launch failed: simulated-launch-failure"
    );

    let fallback = session_start::shell_launch_fallback_line(temp.path());
    assert!(
        fallback.starts_with("fallback_worktree_path="),
        "fallback={fallback}"
    );
}

#[test]
fn navigation_helper_line_matches_locked_contract() {
    let temp = tempfile::tempdir().expect("tempdir");
    let helper = session_start::navigation_helper_line(temp.path());
    assert_eq!(helper, format!("cd {}", temp.path().display()));
}

#[test]
fn non_interactive_or_plain_equivalent_gates_never_invoke_launcher() {
    let temp = tempfile::tempdir().expect("tempdir");

    let launcher_non_interactive = FakeLauncher {
        calls: AtomicUsize::new(0),
        should_fail: false,
    };
    let outcome_non_interactive =
        session_start::launch_shell_if_enabled(true, false, temp.path(), &launcher_non_interactive);
    assert_eq!(
        outcome_non_interactive,
        session_start::ShellLaunchOutcome::Skipped
    );
    assert_eq!(launcher_non_interactive.calls.load(Ordering::SeqCst), 0);

    let launcher_not_enabled = FakeLauncher {
        calls: AtomicUsize::new(0),
        should_fail: false,
    };
    let outcome_not_enabled =
        session_start::launch_shell_if_enabled(false, true, temp.path(), &launcher_not_enabled);
    assert_eq!(
        outcome_not_enabled,
        session_start::ShellLaunchOutcome::Skipped
    );
    assert_eq!(launcher_not_enabled.calls.load(Ordering::SeqCst), 0);
}

#[test]
fn plain_mode_session_start_emits_no_navigation_helper_line() {
    let temp = tempfile::tempdir().expect("tempdir");
    init_git_repo(temp.path());

    let output = run_nox(
        temp.path(),
        ["--plain", "session", "start", "--id", "ses-plain-nav"],
    );
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    let expected_helper = format!(
        "cd {}",
        temp.path()
            .parent()
            .expect("repo parent")
            .join(".nox-worktrees")
            .join(temp.path().file_name().expect("repo name"))
            .join("ses-plain-nav")
            .join("worktree")
            .display()
    );
    assert!(
        !stdout.contains(&expected_helper),
        "plain mode must not emit navigation helper line: {stdout}"
    );
    assert!(
        !stdout.contains("fallback_worktree_path="),
        "plain mode must not emit shell-launch fallback line: {stdout}"
    );
    assert!(
        !String::from_utf8_lossy(&output.stderr).contains("warning: shell launch failed:"),
        "plain mode must not emit shell-launch warning"
    );
}
