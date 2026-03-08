use nox_core::engine::{execute_pipeline, EngineError, ModuleExecutor};
use nox_core::module::{ModuleResult, ModuleStatus};
use nox_core::pipeline::load_from_path;
use nox_core::report::RunReport;
use nox_core::tool::ToolContext;
use nox_core::module::ModuleError;
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use tempfile::TempDir;

struct SuccessExecutor;

impl ModuleExecutor for SuccessExecutor {
    fn execute(
        &self,
        _ctx: &ToolContext,
        module: &nox_core::pipeline::PipelineModule,
    ) -> Result<ModuleResult, EngineError> {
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

fn base_context(temp: &TempDir, run_id: &str) -> ToolContext {
    let artifacts_dir = temp.path().join(".nox").join("runs").join(run_id);
    ToolContext {
        run_id: run_id.to_string(),
        repo_root: temp.path().to_path_buf(),
        worktree_path: temp.path().join("worktree"),
        artifacts_dir,
        prior_outputs: HashMap::new(),
        rules: None,
    }
}

#[test]
fn report_json_is_written() {
    let temp = TempDir::new().expect("tempdir");
    let run_id = "run-report-1".to_string();

    let ctx = base_context(&temp, &run_id);

    let config = load_from_path(fixture_path()).expect("fixture should parse");
    let executor = SuccessExecutor;

    let _ = execute_pipeline(&config, &executor, &ctx).expect("pipeline should execute");

    let report_path = ctx.artifacts_dir.join("report.json");
    assert!(report_path.exists(), "report.json should exist");

    let contents = fs::read_to_string(report_path).expect("read report.json");
    let report: RunReport = serde_json::from_str(&contents).expect("parse report.json");
    assert_eq!(report.run_id, run_id);
}

#[test]
fn report_updates_per_tool() {
    let temp = TempDir::new().expect("tempdir");
    let ctx = base_context(&temp, "run-report-2");

    let config = load_from_path(fixture_path()).expect("fixture should parse");
    let executor = SuccessExecutor;

    let _ = execute_pipeline(&config, &executor, &ctx).expect("pipeline should execute");

    let report_path = ctx.artifacts_dir.join("report.json");
    let contents = fs::read_to_string(report_path).expect("read report.json");
    let report: RunReport = serde_json::from_str(&contents).expect("parse report.json");

    assert_eq!(report.execution_order.len(), 2);
    assert!(report.results.contains_key("print-hello"));
    assert!(report.results.contains_key("time-now"));
    assert_eq!(report.status, nox_core::report::RunStatus::Succeeded);
}

struct FailOnSecondExecutor;

impl ModuleExecutor for FailOnSecondExecutor {
    fn execute(
        &self,
        _ctx: &ToolContext,
        module: &nox_core::pipeline::PipelineModule,
    ) -> Result<ModuleResult, EngineError> {
        if module.id == "time-now" {
            return Ok(ModuleResult {
                id: module.id.clone(),
                status: ModuleStatus::Failed,
                outputs: Value::Null,
                error: Some(ModuleError {
                    code: "FAIL".to_string(),
                    message: "forced failure".to_string(),
                }),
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
fn report_terminal_status_on_failure() {
    let temp = TempDir::new().expect("tempdir");
    let ctx = base_context(&temp, "run-report-3");

    let config = load_from_path(fixture_path()).expect("fixture should parse");
    let executor = FailOnSecondExecutor;

    let _ = execute_pipeline(&config, &executor, &ctx).expect("pipeline should execute");

    let report_path = ctx.artifacts_dir.join("report.json");
    let contents = fs::read_to_string(report_path).expect("read report.json");
    let report: RunReport = serde_json::from_str(&contents).expect("parse report.json");

    assert_eq!(report.status, nox_core::report::RunStatus::Failed);
    assert_eq!(report.failure.as_deref(), Some("forced failure"));
}
