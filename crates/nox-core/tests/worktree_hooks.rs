use nox_core::worktree::{execute_worktree_ops, WorktreeExecutionLog, WorktreeOp};
use std::fs;
use std::path::{Path, PathBuf};

fn normalized_target(target: &Path) -> PathBuf {
    if target.exists() {
        return target.canonicalize().expect("canonicalize target");
    }
    let parent = target.parent().expect("target parent");
    let parent = parent.canonicalize().expect("canonicalize parent");
    let name = target.file_name().expect("target filename");
    parent.join(name)
}

fn expected_order(ops: &[WorktreeOp]) -> Vec<PathBuf> {
    let mut targets: Vec<PathBuf> = ops
        .iter()
        .map(|op| match op {
            WorktreeOp::Copy { to, .. } => normalized_target(to),
            WorktreeOp::Link { to, .. } => normalized_target(to),
        })
        .collect();
    targets.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));
    targets
}

fn setup_ops(root: &Path) -> Vec<WorktreeOp> {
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
        WorktreeOp::Copy { from: a, to: t3 },
        WorktreeOp::Link { from: b, to: t1 },
        WorktreeOp::Copy { from: c, to: t2 },
    ]
}

fn run_once(ops: &[WorktreeOp]) -> WorktreeExecutionLog {
    execute_worktree_ops(ops).expect("execute ops")
}

#[test]
fn worktree_hooks_deterministic_order() {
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
        let permuted: Vec<WorktreeOp> = perm.iter().map(|idx| ops[*idx].clone()).collect();

        let expected = expected_order(&permuted);
        let first = run_once(&permuted);

        assert_eq!(first.ordered_targets, expected);
        assert_eq!(first.executed_targets.len(), 3);

        let second = run_once(&permuted);
        assert_eq!(second.ordered_targets, expected);
        assert!(second.executed_targets.is_empty());
    }
}

#[test]
fn worktree_hooks_conflict_fails() {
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
        WorktreeOp::Copy {
            from: a,
            to: target.clone(),
        },
        WorktreeOp::Link {
            from: b,
            to: target.clone(),
        },
    ];

    let err = execute_worktree_ops(&ops).expect_err("expected conflict");
    assert!(
        err.message.contains("WorktreeHookConflictError"),
        "expected conflict error type"
    );
    assert!(!target.exists(), "conflict should not mutate filesystem");
}
