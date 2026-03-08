use nox_core::path_guard::validate_relative;

#[test]
fn path_guard_blocks_parent_escape() {
    let err = validate_relative("../secrets.txt").expect_err("should reject parent escape");
    assert!(err.message.contains("parent directory"));
}

#[test]
fn path_guard_rejects_absolute_paths() {
    let err = validate_relative("/etc/passwd").expect_err("should reject absolute path");
    assert!(err.message.contains("absolute"));
}
