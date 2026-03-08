use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Event {
    pub run_id: String,
    pub kind: String,
    pub message: String,
}

impl Event {
    pub fn path_for_run(root: &Path, run_id: &str) -> PathBuf {
        root.join(".nox")
            .join("runs")
            .join(run_id)
            .join("events.jsonl")
    }

    pub fn append_to(&self, root: &Path) -> Result<(), std::io::Error> {
        let path = Self::path_for_run(root, &self.run_id);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;

        let line = serde_json::to_string(self)?;
        writeln!(file, "{line}")?;
        Ok(())
    }
}
