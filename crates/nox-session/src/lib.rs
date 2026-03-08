pub mod config;
pub mod create;
pub mod cleanup;
pub mod errors;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PipelineStep {
    pub module: String,
    pub action: String,
    pub params: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionInput {
    pub session_id: Option<String>,
    pub repo_root: std::path::PathBuf,
    pub worktree_root: std::path::PathBuf,
    pub steps: Vec<PipelineStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum SessionStatus {
    Created,
    AlreadyExists,
    CleanedUp,
    NoOp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionOutput {
    pub session_id: String,
    pub status: SessionStatus,
}
