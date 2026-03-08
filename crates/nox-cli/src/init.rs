use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum InitError {
    AlreadyExists(PathBuf),
    Io(String),
}

pub fn write_pipeline_stub(repo_root: &Path) -> Result<PathBuf, InitError> {
    let path = repo_root.join("pipeline.yaml");
    if path.exists() {
        return Err(InitError::AlreadyExists(path));
    }
    let contents = "version: \"v0.3\"\nsteps: []\n";
    std::fs::write(&path, contents).map_err(|err| InitError::Io(err.to_string()))?;
    Ok(path)
}
