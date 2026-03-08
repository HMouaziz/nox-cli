use nox_cli::dispatch::{dispatch_module, DispatchError};
use nox_cli::protocol::{CommandEnvelope, CommandSource};
use std::fs;
use std::path::{Path, PathBuf};

fn write_cmd_script(dir: &Path, name: &str, lines: &[&str]) -> PathBuf {
    let path = dir.join(format!("{name}.cmd"));
    let mut contents = String::from("@echo off\n");
    for line in lines {
        contents.push_str("echo ");
        contents.push_str(line);
        contents.push('\n');
    }
    contents.push_str("exit /b 0\n");
    fs::write(&path, contents).expect("write script");
    path
}

fn envelope() -> CommandEnvelope {
    CommandEnvelope {
        v: "1".to_string(),
        id: "abc".to_string(),
        name: "core.ping".to_string(),
        ts: "2026-02-25T00:00:00Z".to_string(),
        source: CommandSource {
            kind: "cli".to_string(),
            session_id: None,
            user_id: None,
        },
        scope: None,
        mode: None,
        dedupe: None,
        authz: None,
        input: None,
    }
}

fn cmd_args(script: &Path) -> (PathBuf, Vec<String>) {
    (
        PathBuf::from("cmd"),
        vec!["/C".to_string(), script.to_string_lossy().to_string()],
    )
}

#[test]
fn dispatch_invokes_module() {
    let temp = tempfile::tempdir().expect("temp dir");
    let script = write_cmd_script(
        temp.path(),
        "ok",
        &[
            r#"{"type":"log","level":"info","msg":"hi","ts":"2026-02-25T00:00:00Z"}"#,
            r#"{"type":"result","ok":true,"output":null,"error":null,"ts":"2026-02-25T00:00:01Z"}"#,
        ],
    );
    let (bin, args) = cmd_args(&script);
    let result = dispatch_module(&bin, &args, &envelope()).expect("dispatch");
    assert_eq!(result.exit_code, 0);
    assert_eq!(result.events.len(), 2);
}

#[test]
fn dispatch_rejects_invalid_jsonl() {
    let temp = tempfile::tempdir().expect("temp dir");
    let script = write_cmd_script(temp.path(), "bad", &[r#"{"type":"log""#]);
    let (bin, args) = cmd_args(&script);
    let err = dispatch_module(&bin, &args, &envelope()).expect_err("invalid jsonl");
    assert!(matches!(err, DispatchError::ProtocolViolation(_)));
}

#[test]
fn dispatch_requires_final_result() {
    let temp = tempfile::tempdir().expect("temp dir");
    let script = write_cmd_script(
        temp.path(),
        "missing_result",
        &[r#"{"type":"log","level":"info","msg":"hi","ts":"2026-02-25T00:00:00Z"}"#],
    );
    let (bin, args) = cmd_args(&script);
    let err = dispatch_module(&bin, &args, &envelope()).expect_err("missing result");
    assert!(matches!(err, DispatchError::ProtocolViolation(_)));
}
