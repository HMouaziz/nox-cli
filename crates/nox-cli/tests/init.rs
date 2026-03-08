use nox_cli::init::{write_pipeline_stub, InitError};
use std::fs;

#[test]
fn init_writes_pipeline() {
    let temp = tempfile::tempdir().expect("temp dir");
    let path = write_pipeline_stub(temp.path()).expect("write stub");
    assert!(path.ends_with("pipeline.yaml"));
    let contents = fs::read_to_string(&path).expect("read pipeline");
    assert!(contents.contains("version: \"v0.3\""));
    assert!(contents.contains("steps: []"));
}

#[test]
fn init_fails_if_exists() {
    let temp = tempfile::tempdir().expect("temp dir");
    let path = temp.path().join("pipeline.yaml");
    fs::write(&path, "existing").expect("write existing");

    let err = write_pipeline_stub(temp.path()).expect_err("should fail");
    match err {
        InitError::AlreadyExists(found) => assert_eq!(found, path),
        _ => panic!("unexpected error"),
    }
}
