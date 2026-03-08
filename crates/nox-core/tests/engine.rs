use nox_core::engine::{execute_pipeline, EngineError, ModuleExecutor};
use nox_core::module::{ModuleResult, ModuleStatus};
use nox_core::pipeline::load_from_path;
use nox_core::report::RunStatus;
use nox_core::tool::ToolContext;
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;

struct RecordingExecutor {
    order: RefCell<Vec<String>>,
}

impl RecordingExecutor {
    fn new() -> Self {
        Self {
            order: RefCell::new(Vec::new()),
        }
    }
}

impl ModuleExecutor for RecordingExecutor {
    fn execute(
        &self,
        _ctx: &ToolContext,
        module: &nox_core::pipeline::PipelineModule,
    ) -> Result<ModuleResult, EngineError> {
        self.order.borrow_mut().push(module.id.clone());
        Ok(ModuleResult {
            id: module.id.clone(),
            status: ModuleStatus::Succeeded,
            outputs: Value::Null,
            error: None,
        })
    }
}

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("pipeline.yaml")
}

fn fixture_context() -> ToolContext {
    ToolContext {
        run_id: "run-123".to_string(),
        repo_root: PathBuf::from("C:/repo"),
        worktree_path: PathBuf::from("C:/repo/.nox/runs/run-123/worktree"),
        artifacts_dir: PathBuf::from("C:/repo/.nox/runs/run-123"),
        prior_outputs: HashMap::new(),
        rules: None,
    }
}

#[test]
fn engine_sequential_execution() {
    let config = load_from_path(fixture_path()).expect("fixture should parse");
    let executor = RecordingExecutor::new();

    let report = execute_pipeline(&config, &executor, &fixture_context())
        .expect("pipeline should execute");

    assert_eq!(
        report.execution_order,
        vec!["print-hello".to_string(), "time-now".to_string()]
    );
    let order = executor.order.into_inner();
    assert_eq!(order, report.execution_order);
}

#[test]
fn engine_report_aggregation() {
    let config = load_from_path(fixture_path()).expect("fixture should parse");
    let executor = RecordingExecutor::new();

    let report = execute_pipeline(&config, &executor, &fixture_context())
        .expect("pipeline should execute");

    assert_eq!(report.results.len(), 2);
    assert!(report.results.contains_key("print-hello"));
    assert!(report.results.contains_key("time-now"));
}

struct FailOnTimeExecutor;

impl ModuleExecutor for FailOnTimeExecutor {
    fn execute(
        &self,
        _ctx: &ToolContext,
        module: &nox_core::pipeline::PipelineModule,
    ) -> Result<ModuleResult, EngineError> {
        if module.id == "time-now" {
            return Err(EngineError::ModuleExecution {
                module_id: module.id.clone(),
                message: "forced failure".to_string(),
            });
        }
        Ok(ModuleResult {
            id: module.id.clone(),
            status: ModuleStatus::Succeeded,
            outputs: Value::Null,
            error: None,
        })
    }
}

#[test]
fn engine_fail_fast() {
    let config = load_from_path(fixture_path()).expect("fixture should parse");
    let executor = FailOnTimeExecutor;

    let report = execute_pipeline(&config, &executor, &fixture_context())
        .expect("pipeline should return report");

    assert_eq!(report.status, RunStatus::Failed);
    assert_eq!(report.results.len(), 1);
    assert!(report.results.contains_key("print-hello"));
    assert!(!report.results.contains_key("time-now"));
    assert_eq!(report.execution_order, vec!["print-hello".to_string()]);
    assert!(report.failure.is_some());
}
