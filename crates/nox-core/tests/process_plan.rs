use nox_core::engine::{execute_plan, EngineError, ModuleExecutor};
use nox_core::module::{ModuleResult, ModuleStatus};
use nox_core::process::{DefaultProcessBuilder, ProcessBuilder};
use nox_core::pipeline::load_from_path;
use nox_core::tool::ToolContext;
use serde_json::Value;
use std::collections::HashMap;
use std::cell::RefCell;
use std::path::PathBuf;
use tempfile::TempDir;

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

fn fixture_context() -> (TempDir, ToolContext) {
    let temp = TempDir::new().expect("tempdir");
    let root = temp.path().to_path_buf();
    let ctx = ToolContext {
        run_id: "run-plan-1".to_string(),
        repo_root: root.clone(),
        worktree_path: root.join(".nox").join("runs").join("run-plan-1").join("worktree"),
        artifacts_dir: root.join(".nox").join("runs").join("run-plan-1"),
        prior_outputs: HashMap::new(),
        rules: None,
    };
    (temp, ctx)
}

#[test]
fn process_plan_expands_ordered_nodes() {
    let config = load_from_path(fixture_path()).expect("fixture should parse");
    let builder = DefaultProcessBuilder;
    let plan = builder.build(&config);

    let ids: Vec<String> = plan.nodes.iter().map(|n| n.id.clone()).collect();
    assert_eq!(ids, vec!["print-hello".to_string(), "time-now".to_string()]);
}

#[test]
fn process_plan_v01_adapter_golden() {
    let config = load_from_path(fixture_path()).expect("fixture should parse");
    let builder = DefaultProcessBuilder;
    let plan = builder.build(&config);

    let kinds: Vec<String> = plan.nodes.iter().map(|n| n.kind.clone()).collect();
    assert_eq!(kinds, vec!["print".to_string(), "time".to_string()]);
}

#[test]
fn process_plan_executes_in_order() {
    let config = load_from_path(fixture_path()).expect("fixture should parse");
    let builder = DefaultProcessBuilder;
    let plan = builder.build(&config);

    let (_temp, ctx) = fixture_context();
    let executor = RecordingExecutor::new();
    let report = execute_plan(&plan, &executor, &ctx).expect("plan should execute");

    assert_eq!(
        report.execution_order,
        vec!["print-hello".to_string(), "time-now".to_string()]
    );
    let order = executor.order.into_inner();
    assert_eq!(order, report.execution_order);
}
