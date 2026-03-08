use crate::rules::RulesContext;
use serde_json::Value;
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct ToolContext {
    pub run_id: String,
    pub repo_root: PathBuf,
    pub worktree_path: PathBuf,
    pub artifacts_dir: PathBuf,
    pub prior_outputs: HashMap<String, Value>,
    pub rules: Option<RulesContext>,
}
