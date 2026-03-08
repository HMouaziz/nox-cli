use nox_secrets::copy::copy_allowlist;
use nox_secrets::log::{SecretsLog, SecretsLogEntry, write_log};
use std::fs;
use std::path::{Path, PathBuf};

fn write_allowlist_file(repo: &Path, rel: &str, contents: &str) {
    let path = repo.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("create parent");
    }
    fs::write(path, contents).expect("write file");
}

fn read_log(path: &Path) -> SecretsLog {
    let data = fs::read_to_string(path).expect("read log");
    serde_json::from_str(&data).expect("parse log")
}

#[test]
fn copy_allowlist_deterministic() {
    let temp = tempfile::tempdir().expect("temp dir");
    let repo = temp.path().join("repo");
    let worktree = temp.path().join("worktree");
    fs::create_dir_all(&repo).expect("repo dir");
    fs::create_dir_all(&worktree).expect("worktree dir");

    write_allowlist_file(&repo, "a/.env", "a");
    write_allowlist_file(&repo, "b/.env", "b");

    let allowlist = vec![PathBuf::from("b/.env"), PathBuf::from("a/.env")];
    let entries = copy_allowlist(&repo, &worktree, &allowlist).expect("copy");

    let log_path = worktree.join(".nox").join("secrets-log.json");
    write_log(&log_path, entries.clone()).expect("write log");

    let log = read_log(&log_path);
    let paths: Vec<String> = log.entries.iter().map(|e| e.path.clone()).collect();
    assert_eq!(paths, vec!["a/.env".to_string(), "b/.env".to_string()]);
    assert_eq!(log.version, "v0.1");

    let expected = entries
        .iter()
        .map(|e| SecretsLogEntry {
            path: e.path.clone(),
            sha256: e.sha256.clone(),
        })
        .collect::<Vec<_>>();
    assert_eq!(log.entries, expected);
}

#[test]
fn copy_conflict_fails() {
    let temp = tempfile::tempdir().expect("temp dir");
    let repo = temp.path().join("repo");
    let worktree = temp.path().join("worktree");
    fs::create_dir_all(&repo).expect("repo dir");
    fs::create_dir_all(&worktree).expect("worktree dir");

    write_allowlist_file(&repo, "a/.env", "a");
    let allowlist = vec![PathBuf::from("a/.env")];

    let dest = worktree.join("a").join(".env");
    fs::create_dir_all(dest.parent().expect("parent")).expect("parent");
    fs::write(&dest, "different").expect("seed conflict");

    let err = copy_allowlist(&repo, &worktree, &allowlist).expect_err("conflict expected");
    let msg = err.to_string();
    assert!(msg.contains("conflict"));

    let after = fs::read_to_string(&dest).expect("read dest");
    assert_eq!(after, "different");
}

#[test]
fn copy_path_escape_fails() {
    let temp = tempfile::tempdir().expect("temp dir");
    let repo = temp.path().join("repo");
    let worktree = temp.path().join("worktree");
    fs::create_dir_all(&repo).expect("repo dir");
    fs::create_dir_all(&worktree).expect("worktree dir");

    let allowlist = vec![PathBuf::from("../evil.txt")];
    let err = copy_allowlist(&repo, &worktree, &allowlist).expect_err("escape expected");
    let msg = err.to_string();
    assert!(msg.contains("escape"));
}

#[test]
fn copy_absolute_path_fails() {
    let temp = tempfile::tempdir().expect("temp dir");
    let repo = temp.path().join("repo");
    let worktree = temp.path().join("worktree");
    fs::create_dir_all(&repo).expect("repo dir");
    fs::create_dir_all(&worktree).expect("worktree dir");

    let abs = if cfg!(windows) {
        PathBuf::from(r"C:\abs\secret.txt")
    } else {
        PathBuf::from("/abs/secret.txt")
    };
    let allowlist = vec![abs];

    let err = copy_allowlist(&repo, &worktree, &allowlist).expect_err("absolute path expected");
    let msg = err.to_string();
    assert!(msg.contains("absolute"));

    let worktree_entries = fs::read_dir(&worktree).expect("read worktree");
    assert_eq!(worktree_entries.count(), 0);
}

#[test]
fn copy_idempotent_second_run() {
    let temp = tempfile::tempdir().expect("temp dir");
    let repo = temp.path().join("repo");
    let worktree = temp.path().join("worktree");
    fs::create_dir_all(&repo).expect("repo dir");
    fs::create_dir_all(&worktree).expect("worktree dir");

    write_allowlist_file(&repo, "a/.env", "a");
    write_allowlist_file(&repo, "b/.env", "b");
    let allowlist = vec![PathBuf::from("a/.env"), PathBuf::from("b/.env")];

    let entries_first = copy_allowlist(&repo, &worktree, &allowlist).expect("copy first");
    let log_path = worktree.join(".nox").join("secrets-log.json");
    write_log(&log_path, entries_first.clone()).expect("write log");
    let first_log = read_log(&log_path);

    let a_path = worktree.join("a").join(".env");
    let b_path = worktree.join("b").join(".env");
    let a_bytes_before = fs::read(&a_path).expect("read a");
    let b_bytes_before = fs::read(&b_path).expect("read b");

    let entries_second = copy_allowlist(&repo, &worktree, &allowlist).expect("copy second");
    write_log(&log_path, entries_second.clone()).expect("write log");
    let second_log = read_log(&log_path);

    assert_eq!(first_log, second_log);

    let a_bytes_after = fs::read(&a_path).expect("read a after");
    let b_bytes_after = fs::read(&b_path).expect("read b after");
    assert_eq!(a_bytes_before, a_bytes_after);
    assert_eq!(b_bytes_before, b_bytes_after);
}
