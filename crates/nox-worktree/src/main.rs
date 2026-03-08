use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use nox_worktree::{
    cleanup_session, create_worktree, execute_prepare_ops, load_worktree_config,
    run_validate_command, worktree_path, PrepareOp,
};

#[derive(Debug, Deserialize)]
struct CommandEnvelope {
    v: String,
    name: String,
    input: Option<Value>,
}

#[derive(Debug, Deserialize)]
struct ModuleInput {
    session_id: String,
    repo_root: String,
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum NoxEvent {
    Result {
        ok: bool,
        output: Option<Value>,
        error: Option<NoxError>,
        ts: String,
    },
}

#[derive(Debug, Serialize)]
struct NoxError {
    code: String,
    message: String,
}

fn main() {
    let mut buffer = String::new();
    if io::stdin().read_to_string(&mut buffer).is_err() {
        exit_protocol_violation("stdin read failed");
    }

    let envelope: CommandEnvelope = match serde_json::from_str(&buffer) {
        Ok(value) => value,
        Err(_) => {
            exit_protocol_violation("invalid json");
        }
    };

    if envelope.v != "1" {
        exit_protocol_violation("unsupported version");
    }

    let input = match parse_input(envelope.input) {
        Ok(value) => value,
        Err(err) => {
            emit_result(false, None, Some(err));
            std::process::exit(0);
        }
    };

    let action = match parse_action(&envelope.name) {
        Ok(value) => value,
        Err(err) => {
            emit_result(false, None, Some(err));
            std::process::exit(0);
        }
    };

    let result = match action.as_str() {
        "create" => handle_create(&input),
        "prepare" => handle_prepare(&input),
        "cleanup" => handle_cleanup(&input),
        _ => Err(nox_error("unknown_command", "unsupported action")),
    };

    match result {
        Ok(output) => emit_result(true, Some(output), None),
        Err(err) => emit_result(false, None, Some(err)),
    }
}

fn parse_input(input: Option<Value>) -> Result<ModuleInput, NoxError> {
    let value = input.ok_or_else(|| nox_error("missing_input", "input required"))?;
    serde_json::from_value(value)
        .map_err(|_| nox_error("invalid_input", "input parse failed"))
}

fn parse_action(name: &str) -> Result<String, NoxError> {
    let parts: Vec<&str> = name.split('.').collect();
    if parts.len() != 2 || parts[0] != "worktree" {
        return Err(nox_error("invalid_command", "unsupported command"));
    }
    Ok(parts[1].to_string())
}

fn handle_create(input: &ModuleInput) -> Result<Value, NoxError> {
    let repo_root = Path::new(&input.repo_root);
    let path =
        create_worktree(repo_root, &input.session_id).map_err(map_ops_error)?;
    Ok(json_output("create", &path))
}

fn handle_prepare(input: &ModuleInput) -> Result<Value, NoxError> {
    let repo_root = Path::new(&input.repo_root);
    let worktree_root = worktree_path(repo_root, &input.session_id);
    let config =
        load_worktree_config(repo_root).map_err(|err| nox_error("config_error", &err.to_string()))?;
    let ops = build_prepare_ops(repo_root, &worktree_root, &config);
    execute_prepare_ops(&ops).map_err(|err| nox_error("prepare_error", &err.to_string()))?;
    if let Some(cmd) = &config.validate_command {
        run_validate_command(&worktree_root, cmd)
            .map_err(|err| nox_error("validate_error", &err.to_string()))?;
    }
    Ok(json_output("prepare", &worktree_root))
}

fn handle_cleanup(input: &ModuleInput) -> Result<Value, NoxError> {
    let repo_root = Path::new(&input.repo_root);
    cleanup_session(repo_root, &input.session_id).map_err(map_ops_error)?;
    Ok(json_output("cleanup", &repo_root.join(".nox").join("worktrees").join(&input.session_id)))
}

fn build_prepare_ops(
    repo_root: &Path,
    worktree_root: &Path,
    config: &nox_worktree::WorktreeConfig,
) -> Vec<PrepareOp> {
    let mut ops = Vec::new();
    for rule in config.copy.iter() {
        ops.push(PrepareOp::Copy {
            from: repo_root.join(&rule.from),
            to: worktree_root.join(&rule.to),
        });
    }
    for rule in config.link.iter() {
        ops.push(PrepareOp::Link {
            from: repo_root.join(&rule.from),
            to: worktree_root.join(&rule.to),
        });
    }
    ops
}

fn json_output(action: &str, path: &PathBuf) -> Value {
    serde_json::json!({
        "action": action,
        "path": path.to_string_lossy().to_string()
    })
}

fn emit_result(ok: bool, output: Option<Value>, error: Option<NoxError>) {
    let event = NoxEvent::Result {
        ok,
        output,
        error,
        ts: "0".to_string(),
    };
    let line = serde_json::to_string(&event).unwrap_or_else(|_| "{\"type\":\"result\",\"ok\":false}".to_string());
    println!("{line}");
}

fn exit_protocol_violation(message: &str) -> ! {
    let _ = writeln!(io::stderr(), "protocol violation: {message}");
    std::process::exit(2);
}

fn map_ops_error(err: nox_worktree::WorktreeOpsError) -> NoxError {
    nox_error("ops_error", &err.to_string())
}

fn nox_error(code: &str, message: &str) -> NoxError {
    NoxError {
        code: code.to_string(),
        message: message.to_string(),
    }
}
