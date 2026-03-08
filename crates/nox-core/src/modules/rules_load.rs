use crate::module::{ModuleError, ModuleResult, ModuleStatus};
use crate::pipeline::PipelineModule;
use crate::rules::parse_rules;
use crate::tool::ToolContext;
use serde_json::json;
use std::fs;
use std::path::PathBuf;

pub fn execute(ctx: &ToolContext, module: &PipelineModule) -> ModuleResult {
    let path = module
        .inputs
        .get("path")
        .and_then(|value| value.as_str())
        .map(PathBuf::from)
        .unwrap_or_else(|| ctx.worktree_path.join("AGENTS.md"));

    let contents = match fs::read_to_string(&path) {
        Ok(contents) => contents,
        Err(err) => {
            return ModuleResult {
                id: module.id.clone(),
                status: ModuleStatus::Failed,
                outputs: json!({}),
                error: Some(ModuleError {
                    code: "RULES_LOAD_FAILED".to_string(),
                    message: format!("failed to read rules: {err}"),
                }),
            }
        }
    };

    let rules = parse_rules(&contents);

    ModuleResult {
        id: module.id.clone(),
        status: ModuleStatus::Succeeded,
        outputs: rules.to_value(),
        error: None,
    }
}
