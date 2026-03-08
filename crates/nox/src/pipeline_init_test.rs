use std::fs;

use crate::pipeline_template::v03_template;

#[test]
fn pipeline_init_writes_v03() {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("pipeline.yaml");

    let template = v03_template();
    fs::write(&path, template).expect("write template");

    let contents = fs::read_to_string(&path).expect("read template");
    assert!(contents.contains("version: \"v0.3\""));
    assert!(contents.contains("context:"));
    assert!(contents.contains("steps:"));
}
