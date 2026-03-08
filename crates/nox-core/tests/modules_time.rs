use chrono::DateTime;
use nox_core::modules::time;
use nox_core::pipeline::PipelineModule;
use serde_json::json;

#[test]
fn time_module_outputs_iso8601() {
    let module = PipelineModule {
        id: "time-now".to_string(),
        kind: "time".to_string(),
        inputs: json!({}),
    };

    let result = time::execute(&module);
    let timestamp = result.outputs["timestamp"]
        .as_str()
        .expect("timestamp should be a string");
    assert!(DateTime::parse_from_rfc3339(timestamp).is_ok());
}
