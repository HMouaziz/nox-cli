use nox_core::modules::rules_load;
use nox_core::pipeline::PipelineModule;
use nox_core::tool::ToolContext;
use serde_json::json;
use std::collections::HashMap;
use std::fs;
use tempfile::TempDir;

#[test]
fn rules_load_outputs_context() {
    let temp = TempDir::new().expect("tempdir");
    let worktree = temp.path().join("worktree");
    fs::create_dir_all(&worktree).expect("create worktree");

    let agents_path = worktree.join("AGENTS.md");
    fs::write(
        &agents_path,
        "rules_version: v0.2\nallowed_paths: crates/**, specs/**\n\
         disallowed_paths: .git/**\nallowed_commands: git, cargo\n\
         required_branch_pattern: prd/\nroles: ARCHITECT, PLANNER, EXECUTOR, REVIEWER\n",
    )
    .expect("write agents");

    let ctx = ToolContext {
        run_id: "run-rules-1".to_string(),
        repo_root: temp.path().to_path_buf(),
        worktree_path: worktree.clone(),
        artifacts_dir: temp.path().join(".nox").join("runs").join("run-rules-1"),
        prior_outputs: HashMap::new(),
        rules: None,
    };

    let module = PipelineModule {
        id: "rules".to_string(),
        kind: "rules.load".to_string(),
        inputs: json!({}),
    };

    let result = rules_load::execute(&ctx, &module);

    assert_eq!(result.id, "rules");
    assert_eq!(result.status, nox_core::module::ModuleStatus::Succeeded);
    assert!(result.error.is_none());

    let outputs = result.outputs;
    assert_eq!(outputs["rules_version"], "v0.2");
    assert!(outputs["allowed_paths"].is_array());
    assert!(outputs["disallowed_paths"].is_array());
    assert!(outputs["allowed_commands"].is_array());
    assert_eq!(outputs["required_branch_pattern"], "prd/");
    assert!(outputs["roles"].is_array());
}
