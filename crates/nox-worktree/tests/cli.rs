use std::io::Write;
use std::process::{Command, Stdio};

use tempfile::TempDir;

fn init_repo() -> TempDir {
    let dir = TempDir::new().expect("temp repo");
    Command::new("git")
        .arg("init")
        .current_dir(dir.path())
        .status()
        .expect("git init");
    std::fs::write(dir.path().join("README.md"), "test").expect("write file");
    Command::new("git")
        .arg("-C")
        .arg(dir.path())
        .arg("add")
        .arg("README.md")
        .status()
        .expect("git add");
    Command::new("git")
        .arg("-c")
        .arg("user.name=Test")
        .arg("-c")
        .arg("user.email=test@example.com")
        .arg("-C")
        .arg(dir.path())
        .arg("commit")
        .arg("-m")
        .arg("init")
        .status()
        .expect("git commit");
    dir
}

fn write_worktree_config(repo_root: &std::path::Path) {
    let config_dir = repo_root.join(".nox");
    std::fs::create_dir_all(&config_dir).expect("config dir");
    std::fs::write(
        config_dir.join("worktree.yaml"),
        "copy: []\nlink: []\n",
    )
    .expect("write config");
}

fn bin_path() -> std::path::PathBuf {
    if let Ok(value) = std::env::var("CARGO_BIN_EXE_nox-worktree") {
        return value.into();
    }
    if let Ok(value) = std::env::var("CARGO_BIN_EXE_nox_worktree") {
        return value.into();
    }
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let root = manifest_dir
        .parent()
        .and_then(|p| p.parent())
        .unwrap_or(manifest_dir);
    let mut path = root.join("target");
    path.push("debug");
    let exe = if cfg!(windows) {
        "nox-worktree.exe"
    } else {
        "nox-worktree"
    };
    path.push(exe);
    path
}

fn run_module(input: &serde_json::Value) -> std::process::Output {
    let bin = bin_path();
    let mut child = Command::new(bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn module");
    {
        let mut stdin = child.stdin.take().expect("stdin");
        let payload = serde_json::to_string(input).expect("serialize");
        writeln!(stdin, "{payload}").expect("write stdin");
    }
    child.wait_with_output().expect("wait output")
}

fn parse_result(output: &std::process::Output) -> serde_json::Value {
    let stdout = String::from_utf8_lossy(&output.stdout);
    let last = stdout
        .lines()
        .last()
        .unwrap_or("{\"type\":\"result\",\"ok\":false}");
    serde_json::from_str(last).expect("parse result")
}

fn envelope(name: &str, input: serde_json::Value) -> serde_json::Value {
    serde_json::json!({
        "v": "1",
        "id": "test",
        "name": name,
        "ts": "0",
        "source": { "kind": "cli" },
        "input": input
    })
}

#[test]
fn cli_routes_actions() {
    let repo = init_repo();
    write_worktree_config(repo.path());
    let session_id = "sess-1";

    let create_env = envelope(
        "worktree.create",
        serde_json::json!({ "session_id": session_id, "repo_root": repo.path() }),
    );
    let create_out = run_module(&create_env);
    assert!(create_out.status.success());
    let result = parse_result(&create_out);
    assert_eq!(result["type"], "result");
    assert_eq!(result["ok"], true);

    let prepare_env = envelope(
        "worktree.prepare",
        serde_json::json!({ "session_id": session_id, "repo_root": repo.path() }),
    );
    let prepare_out = run_module(&prepare_env);
    assert!(prepare_out.status.success());

    let cleanup_env = envelope(
        "worktree.cleanup",
        serde_json::json!({ "session_id": session_id, "repo_root": repo.path() }),
    );
    let cleanup_out = run_module(&cleanup_env);
    assert!(cleanup_out.status.success());
}

#[test]
fn cli_emits_result_terminal() {
    let repo = init_repo();
    write_worktree_config(repo.path());
    let env = envelope(
        "worktree.create",
        serde_json::json!({ "session_id": "sess-2", "repo_root": repo.path() }),
    );
    let output = run_module(&env);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let lines: Vec<&str> = stdout.lines().collect();
    assert!(!lines.is_empty());
    let last = lines[lines.len() - 1];
    let result: serde_json::Value = serde_json::from_str(last).expect("result json");
    assert_eq!(result["type"], "result");
}

#[test]
fn cli_rejects_unknown_version() {
    let repo = init_repo();
    write_worktree_config(repo.path());
    let env = serde_json::json!({
        "v": "2",
        "id": "bad",
        "name": "worktree.create",
        "ts": "0",
        "source": { "kind": "cli" },
        "input": { "session_id": "sess-3", "repo_root": repo.path() }
    });
    let output = run_module(&env);
    assert_eq!(output.status.code(), Some(2));
}

#[test]
fn cli_unknown_command_fails() {
    let repo = init_repo();
    write_worktree_config(repo.path());
    let env = envelope(
        "worktree.unknown",
        serde_json::json!({ "session_id": "sess-4", "repo_root": repo.path() }),
    );
    let output = run_module(&env);
    assert!(output.status.success());
    let result = parse_result(&output);
    assert_eq!(result["ok"], false);
}

#[test]
fn cli_rejects_malformed_json() {
    let bin = bin_path();
    let mut child = Command::new(bin)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn module");
    {
        let mut stdin = child.stdin.take().expect("stdin");
        writeln!(stdin, "{{ not json").expect("write bad");
    }
    let output = child.wait_with_output().expect("wait output");
    assert_eq!(output.status.code(), Some(2));
}
