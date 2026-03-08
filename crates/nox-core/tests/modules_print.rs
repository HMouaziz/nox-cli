use nox_core::modules::print;
use nox_core::pipeline::PipelineModule;
use serde_json::json;

#[test]
fn print_module_outputs_message() {
    let module = PipelineModule {
        id: "print-hello".to_string(),
        kind: "print".to_string(),
        inputs: json!({ "message": "hello" }),
    };

    let result = print::execute(&module);
    assert_eq!(result.id, "print-hello");
    assert_eq!(result.outputs["message"], "hello");
}
