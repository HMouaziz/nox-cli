use nox_core::module::{ModuleError, ModuleInput, ModuleResult, ModuleResults, ModuleStatus};
use serde_json::json;

#[test]
fn module_contract_types_construct() {
    let input = ModuleInput {
        id: "print-1".to_string(),
        kind: "print".to_string(),
        inputs: json!({ "message": "hello" }),
    };

    let result = ModuleResult {
        id: input.id.clone(),
        status: ModuleStatus::Succeeded,
        outputs: json!({ "message": "hello" }),
        error: None,
    };

    let err = ModuleError {
        code: "E_TEST".to_string(),
        message: "boom".to_string(),
    };

    assert_eq!(input.id, "print-1");
    assert_eq!(result.status, ModuleStatus::Succeeded);
    assert_eq!(err.code, "E_TEST");
}

#[test]
fn results_namespaced_by_module_id() {
    let mut results: ModuleResults = ModuleResults::new();
    results.insert(
        "print-1".to_string(),
        ModuleResult {
            id: "print-1".to_string(),
            status: ModuleStatus::Succeeded,
            outputs: json!({ "message": "hello" }),
            error: None,
        },
    );
    assert!(results.contains_key("print-1"));
}
