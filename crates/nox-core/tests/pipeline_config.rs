use nox_core::pipeline::load_from_path;
use std::path::PathBuf;

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("pipeline.yaml")
}

fn unknown_fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("pipeline_unknown_kind.yaml")
}

#[test]
fn pipeline_config_loads_valid_yaml() {
    let path = fixture_path();
    let config = load_from_path(path).expect("failed to load pipeline config");
    assert_eq!(config.version, "0.1");
    assert_eq!(config.name, "demo");
    assert_eq!(config.modules.len(), 2);
}

#[test]
fn rejects_unknown_module_kind() {
    let path = unknown_fixture_path();
    let err = load_from_path(path).expect_err("expected invalid module kind error");
    let message = err.to_string();
    assert!(message.contains("invalid module kind"));
    assert!(message.contains("unknown_kind"));
}
