use crate::module::{ModuleError, ModuleResult, ModuleStatus};
use crate::pipeline::PipelineModule;
use serde_json::json;

pub fn execute(module: &PipelineModule) -> ModuleResult {
    let message = module
        .inputs
        .get("message")
        .and_then(|value| value.as_str())
        .map(ToOwned::to_owned);

    match message {
        Some(message) => ModuleResult {
            id: module.id.clone(),
            status: ModuleStatus::Succeeded,
            outputs: json!({ "message": message }),
            error: None,
        },
        None => ModuleResult {
            id: module.id.clone(),
            status: ModuleStatus::Failed,
            outputs: json!({}),
            error: Some(ModuleError {
                code: "INVALID_INPUT".to_string(),
                message: "print module requires string input 'message'".to_string(),
            }),
        },
    }
}
