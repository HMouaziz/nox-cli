use nox_core::engine::build_tool_context_no_worktree;
use std::path::PathBuf;

#[test]
fn worktree_opt_out_scope() {
    let repo_root = PathBuf::from("C:/repo");
    let ctx = build_tool_context_no_worktree(&repo_root, "run-no-worktree")
        .expect("context created");

    assert_eq!(ctx.worktree_path, repo_root);
}
