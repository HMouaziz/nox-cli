use std::path::PathBuf;

use nox_core::spec::load_spec_from_path;
use nox_core::spec_error::{SpecErrorCode, CODE_MISSING_FIELD, CODE_UNSUPPORTED_VERSION};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crate dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

#[test]
fn loads_example_spec() {
    let path = repo_root().join("specs").join("v0").join("example.yml");
    let spec = load_spec_from_path(path).expect("spec loads");
    assert_eq!(spec.version, 0);
    assert!(!spec.name.is_empty());
    assert!(spec.steps.as_ref().is_some_and(|steps| !steps.is_empty()));
}

#[test]
fn rejects_unsupported_version() {
    let yaml = r#"
version: 1
name: "bad"
repo:
  path: "."
workspace:
  base_dir: ".nox/runs"
steps:
  - kind: "command"
    name: "noop"
    cmd: ["echo", "hi"]
    timeout_sec: 1
"#;

    let tmp_dir = tempfile::tempdir().expect("tempdir");
    let path = tmp_dir.path().join("bad.yml");
    std::fs::write(&path, yaml).expect("write yaml");

    let err = load_spec_from_path(&path).expect_err("unsupported version");
    assert_eq!(err.code, SpecErrorCode::UnsupportedVersion);
    assert!(
        err.message.contains(CODE_UNSUPPORTED_VERSION),
        "expected error code string in message"
    );
}

#[test]
fn rejects_missing_steps() {
    let yaml = r#"
version: 0
name: "missing-steps"
repo:
  path: "."
workspace:
  base_dir: ".nox/runs"
"#;

    let tmp_dir = tempfile::tempdir().expect("tempdir");
    let path = tmp_dir.path().join("bad.yml");
    std::fs::write(&path, yaml).expect("write yaml");

    let err = load_spec_from_path(&path).expect_err("missing steps");
    assert_eq!(err.code, SpecErrorCode::MissingField);
    assert!(
        err.message.contains(CODE_MISSING_FIELD),
        "expected missing_field code in message"
    );
}
