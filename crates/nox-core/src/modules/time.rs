use crate::module::{ModuleResult, ModuleStatus};
use crate::pipeline::PipelineModule;
use chrono::Utc;
use serde_json::json;

pub fn execute(module: &PipelineModule) -> ModuleResult {
    let timestamp = Utc::now().to_rfc3339();
    ModuleResult {
        id: module.id.clone(),
        status: ModuleStatus::Succeeded,
        outputs: json!({ "timestamp": timestamp }),
        error: None,
    }
}
