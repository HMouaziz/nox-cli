use nox_core::engine::{execute_pipeline, EngineError, ModuleExecutor};
use nox_core::module::{ModuleResult, ModuleStatus};
use nox_core::pipeline::load_from_path;
use nox_core::tool::ToolContext;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

static CONTEXT_SEEN: AtomicBool = AtomicBool::new(false);

struct ContextAssertingExecutor;

impl ModuleExecutor for ContextAssertingExecutor {
    fn execute(
        &self,
        ctx: &ToolContext,
        module: &nox_core::pipeline::PipelineModule,
    ) -> Result<ModuleResult, EngineError> {
        assert!(!ctx.run_id.is_empty());
        assert!(!ctx.repo_root.as_os_str().is_empty());
        assert!(!ctx.worktree_path.as_os_str().is_empty());
        assert!(!ctx.artifacts_dir.as_os_str().is_empty());
        CONTEXT_SEEN.store(true, Ordering::SeqCst);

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

#[test]
fn tool_context_is_populated() {
    let config = load_from_path(fixture_path()).expect("fixture should parse");
    let ctx = ToolContext {
        run_id: "run-ctx-1".to_string(),
        repo_root: PathBuf::from("C:/repo"),
        worktree_path: PathBuf::from("C:/repo/.nox/runs/run-ctx-1/worktree"),
        artifacts_dir: PathBuf::from("C:/repo/.nox/runs/run-ctx-1"),
        prior_outputs: HashMap::new(),
        rules: None,
    };

    let executor = ContextAssertingExecutor;
    let _ = execute_pipeline(&config, &executor, &ctx).expect("pipeline should execute");

    assert!(CONTEXT_SEEN.load(Ordering::SeqCst));
}
