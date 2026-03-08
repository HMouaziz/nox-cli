use std::path::Path;
use std::process::Command;

pub fn get_diff(worktree_path: &Path) -> Result<String, std::io::Error> {
    let output = Command::new("git")
        .arg("-C")
        .arg(worktree_path)
        .arg("diff")
        .arg("--no-ext-diff")
        .arg("--")
        .arg(".")
        .output()?;

    Ok(String::from_utf8_lossy(&output.stdout).to_string())
}
