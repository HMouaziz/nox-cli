use nox_core::engine::{execute_pipeline, EngineError, ModuleExecutor};
use nox_core::module::ModuleResult;
use nox_core::pipeline::{PipelineConfig, PipelineModule};
use nox_core::rules::RulesContext;
use nox_core::tool::ToolContext;
use serde_json::json;
use std::collections::HashMap;
use tempfile::TempDir;

struct FailIfCalledExecutor;

impl ModuleExecutor for FailIfCalledExecutor {
    fn execute(
        &self,
        _ctx: &ToolContext,
        _module: &PipelineModule,
    ) -> Result<ModuleResult, EngineError> {
        panic!("executor should not be called for disallowed write");
    }
}

#[test]
fn rules_enforce_path_denies_write() {
    let temp = TempDir::new().expect("tempdir");
    let run_id = "run-rules-path".to_string();
    let artifacts_dir = temp.path().join(".nox").join("runs").join(&run_id);

    let rules = RulesContext {
        rules_version: "v0.2".to_string(),
        allowed_paths: vec!["**".to_string()],
        disallowed_paths: vec!["secrets/**".to_string()],
        allowed_commands: vec!["git".to_string()],
        required_branch_pattern: "prd/".to_string(),
        roles: vec!["EXECUTOR".to_string()],
    };

    let ctx = ToolContext {
        run_id: run_id.clone(),
        repo_root: temp.path().to_path_buf(),
        worktree_path: temp.path().join("worktree"),
        artifacts_dir: artifacts_dir.clone(),
        prior_outputs: HashMap::new(),
        rules: Some(rules),
    };

    let config = PipelineConfig {
        version: "0.1".to_string(),
        name: "rules-test".to_string(),
        modules: vec![PipelineModule {
            id: "print-1".to_string(),
            kind: "print".to_string(),
            inputs: json!({ "writes": ["secrets/hidden.txt"] }),
        }],
    };

    let executor = FailIfCalledExecutor;
    let report = execute_pipeline(&config, &executor, &ctx).expect("pipeline should return report");

    assert_eq!(report.status, nox_core::report::RunStatus::Failed);
    assert!(report.failure.as_deref().unwrap_or("").contains("write path not allowed"));
    assert!(report.results.is_empty());
    assert!(report.execution_order.is_empty());

    let report_path = artifacts_dir.join("report.json");
    assert!(report_path.exists(), "report.json should exist");
}
