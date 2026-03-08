use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use nox_core::module_runner::{run_module, ModuleRunResult, ModuleRunStatus};
use nox_core::pipeline_v03::{validate_v03, PipelineConfigV03};
use nox_core::registry::{load_registry, resolve_pipeline_steps};
use nox_core::worktree::{
    create_session_worktree, remove_session_worktree, session_branch_exists, session_worktree_path,
};
use serde::Serialize;
use uuid::Uuid;

#[path = "report_writer.rs"]
mod report_writer;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RunState {
    Queued,
    Running,
    Succeeded,
    Failed,
    Stopped,
}

#[derive(Debug, Clone, Serialize)]
pub struct RunStatus {
    pub run_id: String,
    pub state: RunState,
    pub started_at: String,
    pub finished_at: Option<String>,
    #[serde(skip)]
    pub config_path: String,
    #[serde(skip)]
    pub step_results: Vec<StepResult>,
}

#[derive(Debug, Clone)]
pub struct StepResult {
    pub id: String,
    pub uses: String,
    pub result: ModuleRunResult,
}

#[derive(Debug, Clone)]
pub struct SessionRequest {
    pub session_id: String,
    pub repo_root: std::path::PathBuf,
}

#[derive(Debug, Clone)]
pub struct SessionResult {
    pub session_id: String,
    pub worktree_path: std::path::PathBuf,
}

#[derive(Debug)]
pub struct SessionHookError {
    pub message: String,
}

impl SessionHookError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl std::fmt::Display for SessionHookError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.message)
    }
}

impl std::error::Error for SessionHookError {}

#[derive(Debug, Clone, Default)]
pub struct RunManager {
    runs: Arc<Mutex<HashMap<String, RunStatus>>>,
}

impl RunManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn start_run(&self, config_path: String) -> String {
        let run_id = Uuid::new_v4().to_string();
        let started_at = now_secs();

        {
            let mut runs = self.runs.lock().expect("run manager lock");
            runs.insert(
                run_id.clone(),
                RunStatus {
                    run_id: run_id.clone(),
                    state: RunState::Queued,
                    started_at,
                    finished_at: None,
                    config_path: config_path.clone(),
                    step_results: Vec::new(),
                },
            );
        }

        let manager = self.clone();
        let id = run_id.clone();
        tokio::spawn(async move {
            manager.set_state(&id, RunState::Running);
            let run_state = manager.execute_pipeline(&id);
            manager.finish_if_running(&id, run_state);
        });

        run_id
    }

    pub fn get_run(&self, run_id: &str) -> Option<RunStatus> {
        let runs = self.runs.lock().expect("run manager lock");
        runs.get(run_id).cloned()
    }

    pub fn session_create(&self, request: SessionRequest) -> Result<SessionResult, SessionHookError> {
        let session_id = if request.session_id.trim().is_empty() {
            Uuid::new_v4().to_string()
        } else {
            request.session_id
        };

        let worktree_path = session_worktree_path(&request.repo_root, &session_id);
        let worktree_exists = worktree_path.exists();
        let branch_exists = session_branch_exists(&request.repo_root, &session_id)
            .map_err(|err| SessionHookError::new(err.to_string()))?;

        if worktree_exists && branch_exists {
            return Ok(SessionResult {
                session_id,
                worktree_path,
            });
        }

        if worktree_exists ^ branch_exists {
            remove_session_worktree(&request.repo_root, &session_id)
                .map_err(|err| SessionHookError::new(format!("rollback failed: {err}")))?;
            return Err(SessionHookError::new(
                "partial session state detected; rolled back",
            ));
        }

        let worktree = create_session_worktree(&request.repo_root, &session_id)
            .map_err(|err| SessionHookError::new(err.to_string()))?;

        if should_inject_failure_after_worktree() {
            remove_session_worktree(&request.repo_root, &session_id)
                .map_err(|err| SessionHookError::new(format!("rollback failed: {err}")))?;
            return Err(SessionHookError::new(
                "injected failure after worktree creation",
            ));
        }

        Ok(SessionResult {
            session_id,
            worktree_path: worktree.path,
        })
    }

    pub fn session_cleanup(&self, request: SessionRequest) -> Result<(), SessionHookError> {
        if request.session_id.trim().is_empty() {
            return Err(SessionHookError::new("session_id is required"));
        }

        remove_session_worktree(&request.repo_root, &request.session_id)
            .map_err(|err| SessionHookError::new(err.to_string()))?;
        Ok(())
    }

    pub fn stop_run(&self, run_id: &str) -> Option<RunStatus> {
        let mut runs = self.runs.lock().expect("run manager lock");
        let run = runs.get_mut(run_id)?;
        if matches!(run.state, RunState::Queued | RunState::Running) {
            run.state = RunState::Stopped;
            run.finished_at = Some(now_secs());
            write_report_for_run(run);
        }
        Some(run.clone())
    }

    fn set_state(&self, run_id: &str, state: RunState) {
        let mut runs = self.runs.lock().expect("run manager lock");
        if let Some(run) = runs.get_mut(run_id) {
            if matches!(run.state, RunState::Stopped) {
                return;
            }
            run.state = state;
        }
    }

    fn finish_if_running(&self, run_id: &str, terminal: RunState) {
        let mut runs = self.runs.lock().expect("run manager lock");
        if let Some(run) = runs.get_mut(run_id) {
            if run.state == RunState::Running {
                run.state = terminal;
                run.finished_at = Some(now_secs());
                write_report_for_run(run);
            }
        }
    }

    fn execute_pipeline(&self, run_id: &str) -> RunState {
        let (config_path, steps) = {
            let runs = self.runs.lock().expect("run manager lock");
            let run = match runs.get(run_id) {
                Some(run) => run,
                None => return RunState::Failed,
            };

            if run.config_path.trim().is_empty() {
                return RunState::Failed;
            }
        let config = match load_pipeline(&run.config_path) {
            Ok(config) => config,
            Err(err) => {
                eprintln!("pipeline: load failed: {}", err);
                return RunState::Failed;
            }
        };
            (run.config_path.clone(), config.steps)
        };

        let repo_root = match config_path_parent(&config_path) {
            Some(root) => root,
            None => {
                eprintln!("pipeline: repo root not found for {}", config_path);
                return RunState::Failed;
            }
        };
        let registry = match load_registry(&repo_root, &global_modules_root()) {
            Ok(registry) => registry,
            Err(err) => {
                eprintln!("pipeline: registry load failed: {}", err.message);
                return RunState::Failed;
            }
        };
        let resolved = match resolve_pipeline_steps(&registry, &steps) {
            Ok(resolved) => resolved,
            Err(err) => {
                eprintln!("pipeline: resolve failed: {}", err.message);
                return RunState::Failed;
            }
        };

        {
            let mut runs = self.runs.lock().expect("run manager lock");
            if let Some(run) = runs.get_mut(run_id) {
                run.step_results.clear();
            }
        }

        {
            let mut runs = self.runs.lock().expect("run manager lock");
            if let Some(run) = runs.get_mut(run_id) {
                run.step_results = steps
                    .iter()
                    .map(|step| StepResult {
                        id: step.id.clone(),
                        uses: step.uses.clone(),
                        result: ModuleRunResult {
                            status: ModuleRunStatus::Failed,
                            outputs: serde_json::json!({}),
                            error: None,
                        },
                    })
                    .collect();
            }
        }

        for (index, (step, entry)) in steps.into_iter().zip(resolved.into_iter()).enumerate() {
            let inputs = step.with.clone();
            let result = match run_module(&entry.manifest, &inputs) {
                Ok(result) => result,
                Err(err) => ModuleRunResult {
                    status: ModuleRunStatus::Failed,
                    outputs: serde_json::json!({}),
                    error: Some(err),
                },
            };

            {
                let mut runs = self.runs.lock().expect("run manager lock");
                if let Some(run) = runs.get_mut(run_id) {
                    if let Some(existing) = run.step_results.get_mut(index) {
                        existing.result = result.clone();
                    }
                }
            }

            if result.status == ModuleRunStatus::Failed {
                return RunState::Failed;
            }
        }

        RunState::Succeeded
    }
}

fn should_inject_failure_after_worktree() -> bool {
    if cfg!(test) {
        return matches!(
            std::env::var("NOX_SESSION_FAIL_AFTER_WORKTREE").as_deref(),
            Ok("1")
        );
    }
    false
}

fn write_report_for_run(run: &RunStatus) {
    let ended_at = run
        .finished_at
        .as_deref()
        .unwrap_or_else(|| run.started_at.as_str());
    if let Err(err) = report_writer::write_report_for_run(
        &run.run_id,
        run.state,
        &run.started_at,
        ended_at,
        &run.config_path,
        &run.step_results,
    ) {
        eprintln!("report: failed to write report for {}: {:?}", run.run_id, err);
    }
}

fn load_pipeline(config_path: &str) -> Result<PipelineConfigV03, String> {
    let contents = std::fs::read_to_string(config_path).map_err(|err| err.to_string())?;
    let config: PipelineConfigV03 =
        serde_yaml::from_str(&contents).map_err(|err| err.to_string())?;
    validate_v03(&config)?;
    Ok(config)
}

fn config_path_parent(path: &str) -> Option<std::path::PathBuf> {
    let path = std::path::Path::new(path);
    if path.is_absolute() {
        path.parent().map(|p| p.to_path_buf())
    } else {
        std::env::current_dir()
            .ok()
            .and_then(|cwd| cwd.join(path).parent().map(|p| p.to_path_buf()))
    }
}

fn global_modules_root() -> std::path::PathBuf {
    if let Ok(root) = std::env::var("NOX_GLOBAL_MODULES") {
        return std::path::PathBuf::from(root);
    }
    if let Ok(home) = std::env::var("USERPROFILE") {
        return std::path::PathBuf::from(home).join(".nox").join("modules");
    }
    std::path::PathBuf::from(".nox").join("modules")
}

fn now_secs() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("time should be monotonic")
        .as_secs()
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::{RunManager, RunState};
    use nox_core::report::RunReportV04;
    use nox_core::worktree::session_worktree_path;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use tokio::time::{sleep, Duration};
    use uuid::Uuid;

    fn pipeline_yaml() -> &'static str {
        r#"
version: "v0.3"
name: "example"
context:
  repo: "."
  worktree: ".nox/worktrees/default"
steps:
  - id: "load-spec"
    uses: "good"
    with:
      cmd: ["cmd", "/C", "echo", "ok"]
  - id: "plan"
    uses: "bad"
    with:
      cmd: ["cmd", "/C", "exit", "1"]
"#
    }

    #[tokio::test]
    async fn run_manager_starts_runs_without_blocking() {
        let manager = RunManager::new();
        let first = manager.start_run("spec-a.yaml".to_string());
        let second = manager.start_run("spec-b.yaml".to_string());

        assert_ne!(first, second);
        assert!(manager.get_run(&first).is_some());
        assert!(manager.get_run(&second).is_some());
    }

    #[tokio::test]
    async fn run_manager_keeps_runs_independent() {
        let manager = RunManager::new();
        let first = manager.start_run("spec-a.yaml".to_string());
        let second = manager.start_run("spec-b.yaml".to_string());

        sleep(Duration::from_millis(50)).await;
        let first_status = manager.get_run(&first).expect("first run should exist");
        let second_status = manager.get_run(&second).expect("second run should exist");

        assert_eq!(first_status.run_id, first);
        assert_eq!(second_status.run_id, second);
        assert_ne!(first_status.run_id, second_status.run_id);
    }

    #[tokio::test]
    async fn run_ids_are_uuid_v4_and_unique() {
        let manager = RunManager::new();
        let first = manager.start_run("spec-a.yaml".to_string());
        let second = manager.start_run("spec-b.yaml".to_string());
        assert_ne!(first, second);

        let id_a = Uuid::parse_str(&first).expect("valid uuid");
        let id_b = Uuid::parse_str(&second).expect("valid uuid");
        assert_eq!(id_a.get_version_num(), 4);
        assert_eq!(id_b.get_version_num(), 4);
    }

    #[tokio::test]
    async fn run_lifecycle_states_reported() {
        let manager = RunManager::new();
        let run_id = manager.start_run("spec-a.yaml".to_string());

        let initial = manager.get_run(&run_id).expect("run should exist");
        assert!(matches!(initial.state, RunState::Queued | RunState::Running));

        sleep(Duration::from_millis(350)).await;
        let final_state = manager.get_run(&run_id).expect("run should exist");
        assert_eq!(final_state.state, RunState::Succeeded);
        assert!(final_state.finished_at.is_some());
    }

    #[tokio::test]
    async fn run_manager_shows_overlapping_running_states() {
        let manager = RunManager::new();
        let first = manager.start_run("spec-a.yaml".to_string());
        let second = manager.start_run("spec-b.yaml".to_string());

        let mut overlap_found = false;
        for _ in 0..20 {
            let first_state = manager.get_run(&first).expect("first exists").state;
            let second_state = manager.get_run(&second).expect("second exists").state;
            if first_state == RunState::Running && second_state == RunState::Running {
                overlap_found = true;
                break;
            }
            sleep(Duration::from_millis(20)).await;
        }

        assert!(overlap_found, "expected overlapping running states");
    }

    fn temp_repo_dir() -> PathBuf {
        let root = std::env::temp_dir().join(format!("noxd-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).expect("create temp repo");
        root
    }

    fn init_git_repo(path: &Path) {
        let status = Command::new("git")
            .arg("init")
            .arg(path)
            .status()
            .expect("git init");
        assert!(status.success(), "git init failed");

        let status = Command::new("git")
            .arg("-C")
            .arg(path)
            .arg("config")
            .arg("user.email")
            .arg("nox@example.com")
            .status()
            .expect("git config email");
        assert!(status.success(), "git config email failed");

        let status = Command::new("git")
            .arg("-C")
            .arg(path)
            .arg("config")
            .arg("user.name")
            .arg("nox")
            .status()
            .expect("git config name");
        assert!(status.success(), "git config name failed");

        fs::write(path.join("README.md"), "ok").expect("write file");
        let status = Command::new("git")
            .arg("-C")
            .arg(path)
            .arg("add")
            .arg(".")
            .status()
            .expect("git add");
        assert!(status.success(), "git add failed");

        let status = Command::new("git")
            .arg("-C")
            .arg(path)
            .arg("commit")
            .arg("-m")
            .arg("init")
            .status()
            .expect("git commit");
        assert!(status.success(), "git commit failed");
    }

    fn branch_exists(repo_root: &Path, branch: &str) -> bool {
        let output = Command::new("git")
            .arg("-C")
            .arg(repo_root)
            .arg("branch")
            .arg("--list")
            .arg(branch)
            .output()
            .expect("git branch list");
        let listing = String::from_utf8_lossy(&output.stdout);
        listing.lines().any(|line| line.trim_end().ends_with(branch))
    }

    fn worktree_count(repo_root: &Path) -> usize {
        let output = Command::new("git")
            .arg("-C")
            .arg(repo_root)
            .arg("worktree")
            .arg("list")
            .arg("--porcelain")
            .output()
            .expect("git worktree list");
        let listing = String::from_utf8_lossy(&output.stdout);
        listing
            .lines()
            .filter(|line| line.starts_with("worktree "))
            .count()
    }

    #[test]
    fn session_hooks_callable() {
        let temp = temp_repo_dir();
        init_git_repo(&temp);

        let manager = RunManager::new();
        let create = manager
            .session_create(super::SessionRequest {
                session_id: "".to_string(),
                repo_root: temp.clone(),
            })
            .expect("session create");

        assert!(!create.session_id.trim().is_empty());
        assert!(
            create.worktree_path.ends_with(std::path::Path::new(".nox").join("worktrees").join(&create.session_id)),
            "worktree path should use session id"
        );
        assert!(create.worktree_path.exists(), "worktree path exists");

        manager
            .session_cleanup(super::SessionRequest {
                session_id: create.session_id,
                repo_root: temp,
            })
            .expect("session cleanup");
    }

    #[test]
    fn session_rollback_cleans_state() {
        let temp = temp_repo_dir();
        init_git_repo(&temp);

        let session_id = "session-rollback";
        std::env::set_var("NOX_SESSION_FAIL_AFTER_WORKTREE", "1");

        let manager = RunManager::new();
        let result = manager.session_create(super::SessionRequest {
            session_id: session_id.to_string(),
            repo_root: temp.clone(),
        });
        std::env::remove_var("NOX_SESSION_FAIL_AFTER_WORKTREE");

        assert!(result.is_err(), "expected injected failure");

        let worktree_path = session_worktree_path(&temp, session_id);
        assert!(!worktree_path.exists(), "worktree dir should be removed");
        assert!(
            !branch_exists(&temp, &format!("nox/{}", session_id)),
            "session branch should be removed"
        );

        manager
            .session_cleanup(super::SessionRequest {
                session_id: session_id.to_string(),
                repo_root: temp,
            })
            .expect("cleanup idempotent");
    }

    #[test]
    fn session_idempotent_create_cleanup() {
        let temp = temp_repo_dir();
        init_git_repo(&temp);

        let manager = RunManager::new();
        let session_id = "session-idempotent";

        let first = manager
            .session_create(super::SessionRequest {
                session_id: session_id.to_string(),
                repo_root: temp.clone(),
            })
            .expect("first create");

        assert!(first.worktree_path.exists(), "worktree exists after create");
        assert_eq!(worktree_count(&temp), 2, "expect main + session worktree");
        assert!(
            branch_exists(&temp, &format!("nox/{}", session_id)),
            "session branch exists"
        );

        let second = manager
            .session_create(super::SessionRequest {
                session_id: session_id.to_string(),
                repo_root: temp.clone(),
            })
            .expect("second create");
        assert_eq!(first.worktree_path, second.worktree_path);
        assert_eq!(worktree_count(&temp), 2, "no additional worktrees created");

        manager
            .session_cleanup(super::SessionRequest {
                session_id: session_id.to_string(),
                repo_root: temp.clone(),
            })
            .expect("cleanup");
        assert_eq!(worktree_count(&temp), 1, "only main worktree remains");
        assert!(
            !branch_exists(&temp, &format!("nox/{}", session_id)),
            "session branch deleted"
        );

        manager
            .session_cleanup(super::SessionRequest {
                session_id: session_id.to_string(),
                repo_root: temp,
            })
            .expect("second cleanup");
    }

    #[tokio::test]
    async fn daemon_writes_report() {
        let temp = temp_repo_dir();
        let config_path = temp.join("pipeline.yaml");
        fs::write(&config_path, pipeline_yaml()).expect("write config");

        let manager = RunManager::new();
        let run_id = manager.start_run(config_path.to_string_lossy().to_string());

        sleep(Duration::from_millis(400)).await;

        let report_path = RunReportV04::path_for_run(&temp, &run_id);
        assert!(report_path.exists(), "expected report.json to exist");

        let data = fs::read_to_string(&report_path).expect("read report");
        assert!(data.contains(&format!("\"run_id\": \"{}\"", run_id)));
    }

    #[tokio::test]
    async fn report_schema_fields_present() {
        let temp = temp_repo_dir();
        let config_path = temp.join("pipeline.yaml");
        fs::write(&config_path, pipeline_yaml()).expect("write config");

        let manager = RunManager::new();
        let run_id = manager.start_run(config_path.to_string_lossy().to_string());

        sleep(Duration::from_millis(400)).await;

        let report_path = RunReportV04::path_for_run(&temp, &run_id);
        let data = fs::read_to_string(&report_path).expect("read report");

        assert!(data.contains("\"steps\""));
        assert!(data.contains("\"status\""));
        assert!(data.contains("\"outputs\""));
    }

    #[tokio::test]
    async fn report_steps_match_pipeline_order() {
        let temp = temp_repo_dir();
        let config_path = temp.join("pipeline.yaml");
        fs::write(&config_path, pipeline_yaml()).expect("write config");

        let modules_root = temp.join(".nox").join("modules");
        for name in ["good", "bad"] {
            let module_dir = modules_root.join(name);
            fs::create_dir_all(&module_dir).expect("module dir");
            fs::write(
                module_dir.join("module.json"),
                format!(
                    "{{\"name\":\"{}\",\"version\":\"0.1.0\",\"type\":\"shell\",\"entry\":\"bin/run\",\"description\":\"x\"}}",
                    name
                ),
            )
            .expect("manifest");
        }

        std::env::set_var(
            "NOX_GLOBAL_MODULES",
            temp.join(".nox").join("global-mods").to_string_lossy().to_string(),
        );

        let manager = RunManager::new();
        let run_id = manager.start_run(config_path.to_string_lossy().to_string());

        for _ in 0..50 {
            sleep(Duration::from_millis(20)).await;
            if let Some(run) = manager.get_run(&run_id) {
                if matches!(run.state, RunState::Succeeded | RunState::Failed) {
                    break;
                }
            }
        }

        let report_path = RunReportV04::path_for_run(&temp, &run_id);
        let data = fs::read_to_string(&report_path).expect("read report");
        let report: RunReportV04 = serde_json::from_str(&data).expect("parse report");
        let ids: Vec<String> = report.steps.iter().map(|s| s.id.clone()).collect();

        assert_eq!(ids, vec!["load-spec", "plan"]);
    }

    #[tokio::test]
    async fn report_entries_match_schema() {
        let temp = temp_repo_dir();
        let config_path = temp.join("pipeline.yaml");
        fs::write(&config_path, pipeline_yaml()).expect("write config");

        let modules_root = temp.join(".nox").join("modules");
        for name in ["good", "bad"] {
            let module_dir = modules_root.join(name);
            fs::create_dir_all(&module_dir).expect("module dir");
            fs::write(
                module_dir.join("module.json"),
                format!(
                    "{{\"name\":\"{}\",\"version\":\"0.1.0\",\"type\":\"shell\",\"entry\":\"bin/run\",\"description\":\"x\"}}",
                    name
                ),
            )
            .expect("manifest");
        }

        std::env::set_var(
            "NOX_GLOBAL_MODULES",
            temp.join(".nox").join("global-mods").to_string_lossy().to_string(),
        );

        let manager = RunManager::new();
        let run_id = manager.start_run(config_path.to_string_lossy().to_string());

        for _ in 0..50 {
            sleep(Duration::from_millis(20)).await;
            if let Some(run) = manager.get_run(&run_id) {
                if matches!(run.state, RunState::Succeeded | RunState::Failed) {
                    break;
                }
            }
        }

        let report_path = RunReportV04::path_for_run(&temp, &run_id);
        let data = fs::read_to_string(&report_path).expect("read report");
        let report: RunReportV04 = serde_json::from_str(&data).expect("parse report");

        assert_eq!(report.steps.len(), 2);

        let first = &report.steps[0];
        assert_eq!(first.kind, "good");
        assert_eq!(first.status, nox_core::report::StepStatusV04::Succeeded);
        assert!(first.error.is_none());
        let _: &serde_json::Map<String, serde_json::Value> = &first.outputs;

        let second = &report.steps[1];
        assert_eq!(second.kind, "bad");
        assert_eq!(second.status, nox_core::report::StepStatusV04::Failed);
        assert!(second.error.is_some());
        if let Some(err) = &second.error {
            assert_eq!(err.code, "module_failed");
            assert!(!err.message.is_empty());
        }
        let _: &serde_json::Map<String, serde_json::Value> = &second.outputs;
    }

    #[tokio::test]
    async fn pipeline_exec_halts_on_failure() {
        let temp = temp_repo_dir();
        let config_path = temp.join("pipeline.yaml");
        fs::write(&config_path, pipeline_yaml()).expect("write config");

        let modules_root = temp.join(".nox").join("modules");
        let good = modules_root.join("good");
        let bad = modules_root.join("bad");
        fs::create_dir_all(&good).expect("good module dir");
        fs::create_dir_all(&bad).expect("bad module dir");

        fs::write(
            good.join("module.json"),
            r#"{"name":"good","version":"0.1.0","type":"shell","entry":"bin/run","description":"good"}"#,
        )
        .expect("good manifest");
        fs::write(
            bad.join("module.json"),
            r#"{"name":"bad","version":"0.1.0","type":"shell","entry":"bin/run","description":"bad"}"#,
        )
        .expect("bad manifest");

        let manager = RunManager::new();
        std::env::set_var("NOX_GLOBAL_MODULES", temp.join(".nox").join("global-mods").to_string_lossy().to_string());
        let run_id = manager.start_run(config_path.to_string_lossy().to_string());

        let mut status = None;
        for _ in 0..30 {
            sleep(Duration::from_millis(20)).await;
            status = manager.get_run(&run_id);
            if status
                .as_ref()
                .map(|run| run.state)
                .is_some_and(|state| matches!(state, RunState::Succeeded | RunState::Failed))
            {
                break;
            }
        }
        let status = status.expect("run exists");
        assert_eq!(status.state, RunState::Failed);
        assert_eq!(status.step_results.len(), 2);
        assert_eq!(status.step_results[0].id, "load-spec");
        assert_eq!(status.step_results[0].result.status, nox_core::module_runner::ModuleRunStatus::Succeeded);
        assert_eq!(status.step_results[1].id, "plan");
        assert_eq!(status.step_results[1].result.status, nox_core::module_runner::ModuleRunStatus::Failed);
    }
}
