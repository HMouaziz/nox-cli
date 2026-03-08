use nox_core::pipeline_v03::{PipelineConfigV03, PipelineContext, PipelineStep, validate_v03};
use serde_json::json;

#[test]
fn pipeline_rejects_duplicate_step_ids() {
    let config = PipelineConfigV03 {
        version: "v0.3".to_string(),
        name: "dup".to_string(),
        context: PipelineContext {
            repo: ".".to_string(),
            worktree: ".nox/worktrees/default".to_string(),
        },
        steps: vec![
            PipelineStep {
                id: "step-a".to_string(),
                uses: "module-a".to_string(),
                needs: Vec::new(),
                with: json!({}),
            },
            PipelineStep {
                id: "step-a".to_string(),
                uses: "module-b".to_string(),
                needs: Vec::new(),
                with: json!({}),
            },
        ],
    };

    let err = validate_v03(&config).expect_err("expected duplicate id to fail");
    assert!(err.contains("duplicate step id"));
}
