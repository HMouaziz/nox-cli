use crate::module_manifest::ModuleManifest;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct ModuleRunResult {
    pub status: ModuleRunStatus,
    pub outputs: Value,
    pub error: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModuleRunStatus {
    Succeeded,
    Failed,
}

pub fn run_module(
    manifest: &ModuleManifest,
    inputs: &Value,
) -> Result<ModuleRunResult, String> {
    match manifest.module_type.as_str() {
        "shell" => run_shell(manifest, inputs),
        "protocol" => run_protocol(manifest, inputs),
        _ => Err(format!("unknown module type: {}", manifest.module_type)),
    }
}

fn run_shell(_manifest: &ModuleManifest, inputs: &Value) -> Result<ModuleRunResult, String> {
    let cmd = inputs
        .get("cmd")
        .and_then(|v| v.as_array())
        .ok_or_else(|| "shell module requires inputs.cmd".to_string())?;

    let mut parts = Vec::new();
    for item in cmd {
        let s = item
            .as_str()
            .ok_or_else(|| "shell cmd must be strings".to_string())?;
        parts.push(s.to_string());
    }

    if parts.is_empty() {
        return Err("shell cmd must not be empty".to_string());
    }

    let output = std::process::Command::new(&parts[0])
        .args(&parts[1..])
        .output()
        .map_err(|err| err.to_string())?;

    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    if output.status.success() {
        Ok(ModuleRunResult {
            status: ModuleRunStatus::Succeeded,
            outputs: serde_json::json!({ "stdout": stdout, "stderr": stderr }),
            error: None,
        })
    } else {
        Ok(ModuleRunResult {
            status: ModuleRunStatus::Failed,
            outputs: serde_json::json!({ "stdout": stdout, "stderr": stderr }),
            error: Some(format!("exit status: {}", output.status)),
        })
    }
}

fn run_protocol(manifest: &ModuleManifest, inputs: &Value) -> Result<ModuleRunResult, String> {
    let mut child = std::process::Command::new(&manifest.entry)
        .arg("-File")
        .arg(
            inputs
                .get("arg")
                .and_then(|v| v.as_str())
                .ok_or_else(|| "protocol inputs.arg required".to_string())?,
        )
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|err| err.to_string())?;

    if let Some(stdin) = &mut child.stdin {
        let data = serde_json::to_vec(inputs).map_err(|err| err.to_string())?;
        use std::io::Write;
        stdin.write_all(&data).map_err(|err| err.to_string())?;
    }

    let output = child.wait_with_output().map_err(|err| err.to_string())?;
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();

    if !output.status.success() {
        return Ok(ModuleRunResult {
            status: ModuleRunStatus::Failed,
            outputs: serde_json::json!({ "stdout": stdout, "stderr": stderr }),
            error: Some(format!("exit status: {}", output.status)),
        });
    }

    let parsed: Value = serde_json::from_str(&stdout)
        .map_err(|_| "protocol stdout must be valid JSON".to_string())?;

    Ok(ModuleRunResult {
        status: ModuleRunStatus::Succeeded,
        outputs: parsed,
        error: None,
    })
}
