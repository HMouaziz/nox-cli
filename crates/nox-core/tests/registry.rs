use nox_core::pipeline_v03::PipelineStep;
use nox_core::registry::{load_registry, resolve_pipeline_steps};
use serde_json::json;
use std::fs;
use tempfile::TempDir;

fn write_manifest(dir: &std::path::Path, name: &str) {
    let path = dir.join("module.json");
    let contents = format!(
        "{{\"name\":\"{}\",\"version\":\"0.1.0\",\"type\":\"shell\",\"entry\":\"bin/run\",\"description\":\"x\"}}",
        name
    );
    fs::write(path, contents).expect("write manifest");
}

#[test]
fn registry_discovers_local_and_global() {
    let repo = TempDir::new().expect("repo");
    let global = TempDir::new().expect("global");

    let repo_mod = repo.path().join(".nox").join("modules").join("local-mod");
    let global_mod = global.path().join("global-mod");
    fs::create_dir_all(&repo_mod).expect("repo mod dir");
    fs::create_dir_all(&global_mod).expect("global mod dir");

    write_manifest(&repo_mod, "local-mod");
    write_manifest(&global_mod, "global-mod");

    let registry = load_registry(repo.path(), global.path()).expect("registry loads");
    assert!(registry.modules.contains_key("local-mod"));
    assert!(registry.modules.contains_key("global-mod"));
}

#[test]
fn registry_rejects_duplicate_names() {
    let repo = TempDir::new().expect("repo");
    let global = TempDir::new().expect("global");

    let repo_mod = repo.path().join(".nox").join("modules").join("dup");
    let global_mod = global.path().join("dup");
    fs::create_dir_all(&repo_mod).expect("repo mod dir");
    fs::create_dir_all(&global_mod).expect("global mod dir");

    write_manifest(&repo_mod, "dup");
    write_manifest(&global_mod, "dup");

    let err = load_registry(repo.path(), global.path()).expect_err("duplicate names");
    assert!(err.message.contains("duplicate"));
}

#[test]
fn registry_reports_manifest_errors() {
    let repo = TempDir::new().expect("repo");
    let global = TempDir::new().expect("global");

    let repo_mod = repo.path().join(".nox").join("modules").join("bad");
    fs::create_dir_all(&repo_mod).expect("repo mod dir");
    // missing module.json

    let err = load_registry(repo.path(), global.path()).expect_err("missing manifest");
    assert!(err.message.contains("missing manifest"));
}

#[test]
fn pipeline_exec_missing_module_fails() {
    let repo = TempDir::new().expect("repo");
    let global = TempDir::new().expect("global");

    let repo_mod = repo.path().join(".nox").join("modules").join("present");
    fs::create_dir_all(&repo_mod).expect("repo mod dir");
    write_manifest(&repo_mod, "present");

    let registry = load_registry(repo.path(), global.path()).expect("registry loads");
    let steps = vec![
        PipelineStep {
            id: "step-a".to_string(),
            uses: "present".to_string(),
            needs: Vec::new(),
            with: json!({}),
        },
        PipelineStep {
            id: "step-b".to_string(),
            uses: "missing".to_string(),
            needs: Vec::new(),
            with: json!({}),
        },
    ];

    let err = resolve_pipeline_steps(&registry, &steps).expect_err("missing module");
    assert!(err.message.contains("missing module"));
}
