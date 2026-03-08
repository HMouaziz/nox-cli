use nox_worktree::{execute_prepare_ops, run_validate_command, PrepareOp};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

fn setup_ops(root: &Path) -> Vec<PrepareOp> {
    let src = root.join("src");
    let out = root.join("out");
    fs::create_dir_all(&src).expect("create src");
    fs::create_dir_all(&out).expect("create out");

    let a = src.join("a.txt");
    let b = src.join("b.txt");
    let c = src.join("c.txt");
    fs::write(&a, "a").expect("write a");
    fs::write(&b, "b").expect("write b");
    fs::write(&c, "c").expect("write c");

    let t1 = out.join("1.txt");
    let t2 = out.join("2.txt");
    let t3 = out.join("3.txt");

    vec![
        PrepareOp::Copy { from: a, to: t3 },
        PrepareOp::Link { from: b, to: t1 },
        PrepareOp::Copy { from: c, to: t2 },
    ]
}

fn normalized_target(target: &Path) -> PathBuf {
    if target.exists() {
        return target.canonicalize().expect("canonicalize");
    }
    let parent = target.parent().expect("parent");
    let parent = parent.canonicalize().expect("canonicalize parent");
    let name = target.file_name().expect("filename");
    parent.join(name)
}

fn expected_order(ops: &[PrepareOp]) -> Vec<PathBuf> {
    let mut targets: Vec<PathBuf> = ops
        .iter()
        .map(|op| match op {
            PrepareOp::Copy { to, .. } => normalized_target(to),
            PrepareOp::Link { to, .. } => normalized_target(to),
        })
        .collect();
    targets.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));
    targets
}

fn init_repo(root: &Path) {
    let status = Command::new("git")
        .arg("init")
        .arg(root)
        .status()
        .expect("git init");
    assert!(status.success());

    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("config")
        .arg("user.email")
        .arg("nox@example.com")
        .status()
        .expect("git config email");
    assert!(status.success());

    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("config")
        .arg("user.name")
        .arg("nox")
        .status()
        .expect("git config name");
    assert!(status.success());

    fs::write(root.join("README.md"), "ok").expect("write file");
    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("add")
        .arg(".")
        .status()
        .expect("git add");
    assert!(status.success());

    let status = Command::new("git")
        .arg("-C")
        .arg(root)
        .arg("commit")
        .arg("-m")
        .arg("init")
        .status()
        .expect("git commit");
    assert!(status.success());
}

#[test]
fn prepare_deterministic_order() {
    let permutations: Vec<Vec<usize>> = vec![
        vec![0, 1, 2],
        vec![2, 0, 1],
        vec![1, 2, 0],
        vec![1, 0, 2],
        vec![2, 1, 0],
    ];

    for perm in permutations {
        let temp = tempfile::tempdir().expect("temp dir");
        let root = temp.path().to_path_buf();
        let ops = setup_ops(&root);
        let permuted: Vec<PrepareOp> = perm.iter().map(|idx| ops[*idx].clone()).collect();

        let expected = expected_order(&permuted);
        let first = execute_prepare_ops(&permuted).expect("execute");
        assert_eq!(first.ordered_targets, expected);
        assert_eq!(first.executed_targets.len(), 3);

        let second = execute_prepare_ops(&permuted).expect("execute second");
        assert_eq!(second.ordered_targets, expected);
        assert!(second.executed_targets.is_empty());
    }
}

#[test]
fn prepare_conflict_fails() {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path().to_path_buf();

    let src = root.join("src");
    let out = root.join("out");
    fs::create_dir_all(&src).expect("create src");
    fs::create_dir_all(&out).expect("create out");

    let a = src.join("a.txt");
    let b = src.join("b.txt");
    fs::write(&a, "a").expect("write a");
    fs::write(&b, "b").expect("write b");

    let target = out.join("same.txt");

    let ops = vec![
        PrepareOp::Copy {
            from: a,
            to: target.clone(),
        },
        PrepareOp::Link {
            from: b,
            to: target.clone(),
        },
    ];

    let err = execute_prepare_ops(&ops).expect_err("expected conflict");
    assert!(
        err.to_string().contains("PrepareConflictError"),
        "expected conflict error type"
    );
    assert!(!target.exists(), "conflict should not mutate filesystem");
}

#[test]
fn prepare_validate_command_fails() {
    let temp = tempfile::tempdir().expect("temp dir");
    let root = temp.path();
    init_repo(root);

    let fail_cmd = vec!["cmd".to_string(), "/C".to_string(), "exit".to_string(), "1".to_string()];
    let err = run_validate_command(root, &fail_cmd).expect_err("expected failure");
    assert!(err.to_string().contains("validate_command failed"));

    let dirty_cmd = vec![
        "cmd".to_string(),
        "/C".to_string(),
        "echo change>>README.md".to_string(),
    ];
    let err = run_validate_command(root, &dirty_cmd).expect_err("expected dirty failure");
    assert!(err.to_string().contains("modified tracked files"));
}
