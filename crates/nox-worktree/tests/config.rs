use nox_worktree::load_worktree_config;
use std::fs;

fn write_config(root: &std::path::Path, content: &str) {
    let nox_dir = root.join(".nox");
    fs::create_dir_all(&nox_dir).expect("create .nox");
    fs::write(nox_dir.join("worktree.yaml"), content).expect("write config");
}

#[test]
fn config_parsing() {
    let temp = tempfile::tempdir().expect("temp dir");
    write_config(
        temp.path(),
        r#"
copy:
  - from: "a.env"
    to: "b.env"
link:
  - from: "cache"
    to: "cache"
validate_command:
  - "cmd"
  - "/C"
  - "exit"
  - "0"
fallback_copy: true
"#,
    );

    let config = load_worktree_config(temp.path()).expect("config should parse");
    assert_eq!(config.copy.len(), 1);
    assert_eq!(config.link.len(), 1);
    assert!(config.validate_command.is_some());
    assert!(config.fallback_copy);
}

#[test]
fn config_parsing_invalid_missing_fields() {
    let temp = tempfile::tempdir().expect("temp dir");
    write_config(
        temp.path(),
        r#"
copy:
  - from: ""
    to: ""
"#,
    );

    let err = load_worktree_config(temp.path()).expect_err("invalid config");
    let msg = err.to_string();
    assert!(msg.contains("copy rule requires from and to"));
}

#[test]
fn config_missing_error() {
    let temp = tempfile::tempdir().expect("temp dir");
    let err = load_worktree_config(temp.path()).expect_err("missing config");
    let msg = err.to_string();
    assert!(msg.contains("config file not found"));
}
