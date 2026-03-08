use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RunState {
    pub run_id: String,
    pub spec_name: String,
    pub status: String,
    pub workspace_path: PathBuf,
}

impl RunState {
    /// Durability is best-effort in v0: state is written to disk but no crash recovery exists.
    pub fn path_for_run(root: &Path, run_id: &str) -> PathBuf {
        root.join(".nox").join("runs").join(run_id).join("state.json")
    }

    pub fn write_to(&self, root: &Path) -> Result<(), std::io::Error> {
        let path = Self::path_for_run(root, &self.run_id);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let data = serde_json::to_vec_pretty(self)?;
        fs::write(path, data)?;
        Ok(())
    }

    pub fn read_from(root: &Path, run_id: &str) -> Result<Self, std::io::Error> {
        let path = Self::path_for_run(root, run_id);
        let data = fs::read(path)?;
        let state = serde_json::from_slice(&data)?;
        Ok(state)
    }
}
