use serde::Deserialize;
use serde_json::Value;
use std::collections::HashSet;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PipelineConfigV03 {
    pub version: String,
    pub name: String,
    pub context: PipelineContext,
    pub steps: Vec<PipelineStep>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PipelineContext {
    pub repo: String,
    pub worktree: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PipelineStep {
    pub id: String,
    pub uses: String,
    #[serde(default)]
    pub needs: Vec<String>,
    #[serde(default)]
    pub with: Value,
}

pub fn validate_v03(config: &PipelineConfigV03) -> Result<(), String> {
    if config.version.trim().is_empty() {
        return Err("version is required".to_string());
    }
    if config.name.trim().is_empty() {
        return Err("name is required".to_string());
    }
    if config.context.repo.trim().is_empty() {
        return Err("context.repo is required".to_string());
    }
    if config.context.worktree.trim().is_empty() {
        return Err("context.worktree is required".to_string());
    }
    if config.steps.is_empty() {
        return Err("steps must not be empty".to_string());
    }
    let mut seen_ids = HashSet::new();
    for step in &config.steps {
        if step.id.trim().is_empty() {
            return Err("step.id is required".to_string());
        }
        if !seen_ids.insert(step.id.as_str()) {
            return Err(format!("duplicate step id: {}", step.id));
        }
        if step.uses.trim().is_empty() {
            return Err("step.uses is required".to_string());
        }
        if !step.needs.is_empty() {
            return Err("needs is not supported in v0.3".to_string());
        }
    }
    Ok(())
}
