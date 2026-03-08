use nox_session::create::{run_session_create, SessionContext, StepExecutor};
use nox_session::{PipelineStep, SessionInput, SessionStatus};
use std::fs;
use std::path::Path;
use std::process::Command;

struct TestExecutor {
    pub log: std::sync::Mutex<Vec<String>>,
}

impl TestExecutor {
    fn new() -> Self {
        Self {
            log: std::sync::Mutex::new(Vec::new()),
        }
    }
}

impl StepExecutor for TestExecutor {
    fn execute(&self, step: &PipelineStep, ctx: &SessionContext) -> Result<(), nox_session::errors::SessionError> {
        self.log.lock().unwrap().push(step.module.clone());
        if step.module == "worktree" {
            fs::create_dir_all(&ctx.worktree_path).expect("create worktree path");
            git_init(&ctx.worktree_path);
        }
        Ok(())
    }
}

fn git_init(path: &Path) {
    let status = Command::new("git")
        .arg("-C")
        .arg(path)
        .arg("init")
        .status()
        .expect("git init");
    assert!(status.success());
}

fn git_status_clean(path: &Path) -> bool {
    let output = Command::new("git")
        .arg("-C")
        .arg(path)
        .arg("status")
        .arg("--porcelain")
        .output()
        .expect("git status");
    output.status.success() && output.stdout.is_empty()
}

#[test]
fn session_create_runs() {
    let temp = tempfile::tempdir().expect("temp dir");
    let repo = temp.path().join("repo");
    let worktree_root = temp.path().join("worktrees");
    fs::create_dir_all(&repo).expect("repo dir");
    fs::create_dir_all(&worktree_root).expect("worktree root");

    git_init(&repo);

    let steps = vec![
        PipelineStep {
            module: "worktree".to_string(),
            action: "create".to_string(),
            params: serde_json::json!({}),
        },
        PipelineStep {
            module: "prepare".to_string(),
            action: "run".to_string(),
            params: serde_json::json!({}),
        },
    ];

    let input = SessionInput {
        session_id: Some("abc123".to_string()),
        repo_root: repo.clone(),
        worktree_root: worktree_root.clone(),
        steps,
    };

    let executor = TestExecutor::new();
    let output = run_session_create(&input, &executor).expect("create");
    assert_eq!(output.status, SessionStatus::Created);

    let worktree_path = worktree_root.join("abc123");
    assert!(worktree_path.exists());
    assert!(git_status_clean(&worktree_path));

    let log = executor.log.lock().unwrap().clone();
    assert_eq!(log, vec!["worktree".to_string(), "prepare".to_string()]);
}

#[test]
fn session_create_idempotent() {
    let temp = tempfile::tempdir().expect("temp dir");
    let repo = temp.path().join("repo");
    let worktree_root = temp.path().join("worktrees");
    fs::create_dir_all(&repo).expect("repo dir");
    fs::create_dir_all(&worktree_root).expect("worktree root");

    git_init(&repo);

    let steps = vec![
        PipelineStep {
            module: "worktree".to_string(),
            action: "create".to_string(),
            params: serde_json::json!({}),
        },
        PipelineStep {
            module: "prepare".to_string(),
            action: "run".to_string(),
            params: serde_json::json!({}),
        },
    ];

    let input = SessionInput {
        session_id: Some("abc123".to_string()),
        repo_root: repo.clone(),
        worktree_root: worktree_root.clone(),
        steps,
    };

    let executor = TestExecutor::new();
    let output = run_session_create(&input, &executor).expect("create");
    assert_eq!(output.status, SessionStatus::Created);
    let log_first = executor.log.lock().unwrap().clone();
    assert_eq!(log_first, vec!["worktree".to_string(), "prepare".to_string()]);

    let entries_before = fs::read_dir(&worktree_root)
        .expect("read worktree root")
        .map(|entry| entry.expect("entry").path())
        .collect::<Vec<_>>();

    let output_second = run_session_create(&input, &executor).expect("create second");
    assert_eq!(output_second.status, SessionStatus::AlreadyExists);
    let log_second = executor.log.lock().unwrap().clone();
    assert_eq!(log_second, log_first);

    let entries_after = fs::read_dir(&worktree_root)
        .expect("read worktree root")
        .map(|entry| entry.expect("entry").path())
        .collect::<Vec<_>>();
    assert_eq!(entries_before, entries_after);
}
