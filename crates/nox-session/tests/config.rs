use nox_session::config::{load_session_config, CleanupBehavior, SessionConfig};
use std::fs;

#[test]
fn config_valid_yaml_parses() {
    let temp = tempfile::tempdir().expect("temp dir");
    let repo = temp.path();
    let nox_dir = repo.join(".nox");
    fs::create_dir_all(&nox_dir).expect("create .nox");

    let yaml = "cleanup: {}\n";
    fs::write(nox_dir.join("session.yaml"), yaml).expect("write config");

    let first = load_session_config(repo).expect("load config");
    let second = load_session_config(repo).expect("load config");

    let expected = SessionConfig::default();
    assert_eq!(first, expected);
    assert_eq!(second, expected);
    assert_eq!(first, second);
    assert_eq!(first.cleanup.behavior, CleanupBehavior::Discard);
}

#[test]
fn config_missing_error() {
    let temp = tempfile::tempdir().expect("temp dir");
    let repo = temp.path();

    let err = load_session_config(repo).expect_err("missing config should error");
    let msg = err.to_string();
    assert!(msg.contains("config file not found"));
}
