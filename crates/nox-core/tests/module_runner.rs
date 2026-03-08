use nox_core::module_manifest::ModuleManifest;
use nox_core::module_runner::{run_module, ModuleRunStatus};
use serde_json::json;
use std::fs;
use tempfile::TempDir;

fn shell_manifest() -> ModuleManifest {
    ModuleManifest {
        name: "shell".to_string(),
        version: "0.1.0".to_string(),
        module_type: "shell".to_string(),
        entry: "".to_string(),
        description: "shell".to_string(),
    }
}

#[test]
fn module_runner_shell_executes() {
    let manifest = shell_manifest();
    let inputs = json!({ "cmd": ["cmd", "/C", "echo", "hello"] });

    let result = run_module(&manifest, &inputs).expect("shell run");
    assert_eq!(result.status, ModuleRunStatus::Succeeded);
    assert!(result.outputs["stdout"].as_str().unwrap_or("").contains("hello"));
}

#[test]
fn module_runner_protocol_executes() {
    let temp = TempDir::new().expect("tempdir");
    let script = temp.path().join("echo-json.ps1");
    fs::write(&script, "Write-Output '{\"ok\":true}'\n").expect("write script");

    let manifest = ModuleManifest {
        name: "proto".to_string(),
        version: "0.1.0".to_string(),
        module_type: "protocol".to_string(),
        entry: "powershell".to_string(),
        description: "proto".to_string(),
    };

    let inputs = json!({ "arg": script.to_string_lossy() });

    let result = run_module(&manifest, &inputs).expect("protocol run");
    assert_eq!(result.status, ModuleRunStatus::Succeeded);
    assert_eq!(result.outputs["ok"], true);
}

#[test]
fn module_runner_no_name_branching() {
    let manifest = ModuleManifest {
        name: "whatever".to_string(),
        version: "0.1.0".to_string(),
        module_type: "shell".to_string(),
        entry: "".to_string(),
        description: "shell".to_string(),
    };

    let inputs = json!({ "cmd": ["cmd", "/C", "echo", "ok"] });
    let result = run_module(&manifest, &inputs).expect("shell run");
    assert_eq!(result.status, ModuleRunStatus::Succeeded);
}
