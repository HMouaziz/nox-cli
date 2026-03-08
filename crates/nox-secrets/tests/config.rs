use nox_secrets::{expand_packs, load_secrets_config};
use std::fs;

fn write_config(root: &std::path::Path, content: &str) {
    let nox_dir = root.join(".nox");
    fs::create_dir_all(&nox_dir).expect("create .nox");
    fs::write(nox_dir.join("secrets.yaml"), content).expect("write config");
}

#[test]
fn config_valid_yaml_expands_packs() {
    let temp = tempfile::tempdir().expect("temp dir");
    write_config(
        temp.path(),
        r#"
allowlist:
  - ".env"
packs:
  - "node"
  - "python"
"#,
    );

    let config = load_secrets_config(temp.path()).expect("config should parse");
    let expanded = expand_packs(&config).expect("expand packs");

    let mut expected: Vec<String> = vec![".env".to_string(), ".env.local".to_string()];
    expected.sort();
    let got: Vec<String> = expanded
        .expanded_paths
        .iter()
        .map(|p| p.to_string_lossy().to_string())
        .collect();
    assert_eq!(got, expected);
}

#[test]
fn config_missing_error() {
    let temp = tempfile::tempdir().expect("temp dir");
    let err = load_secrets_config(temp.path()).expect_err("missing config");
    let msg = err.to_string();
    assert!(msg.contains("config file not found"));
}
