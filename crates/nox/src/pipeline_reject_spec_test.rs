use crate::pipeline::PipelineCommands;
use crate::pipeline::execute;
use reqwest::Client;

#[tokio::test]
async fn pipeline_rejects_spec_flag() {
    let client = Client::new();
    let cmd = PipelineCommands::Run {
        config: "pipeline.yaml".to_string(),
        spec: Some("legacy.yaml".to_string()),
    };

    let err = execute(&client, "http://127.0.0.1:0", cmd)
        .await
        .expect_err("should reject --spec");
    let message = err.to_string();
    assert!(message.contains("--spec"));
    assert!(message.contains("--config"));
}
