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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum SessionLifecycleState {
    Initializing,
    Active,
    Failed,
    Closed,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SessionState {
    pub session_id: String,
    pub branch: String,
    pub worktree_path: PathBuf,
    pub state: SessionLifecycleState,
    pub message: Option<String>,
    pub bootstrap_steps: Vec<BootstrapStepState>,
    pub config_path: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct BootstrapStepState {
    pub name: String,
    pub command: String,
    pub started_at_epoch_ms: u128,
    pub finished_at_epoch_ms: u128,
    pub exit_code: i32,
    pub message: String,
    pub stdout_log: Option<PathBuf>,
    pub stderr_log: Option<PathBuf>,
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

impl SessionState {
    pub fn path_for_session(root: &Path, session_id: &str) -> PathBuf {
        root.join(".nox")
            .join("sessions")
            .join(session_id)
            .join("state.json")
    }

    pub fn write_to(&self, root: &Path) -> Result<(), std::io::Error> {
        let path = Self::path_for_session(root, &self.session_id);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let data = serde_json::to_vec_pretty(self)?;
        fs::write(path, data)?;
        Ok(())
    }

    pub fn read_from(root: &Path, session_id: &str) -> Result<Self, std::io::Error> {
        let path = Self::path_for_session(root, session_id);
        let data = fs::read(path)?;
        let state = serde_json::from_slice(&data)?;
        Ok(state)
    }

    pub fn transition_to_closed(
        root: &Path,
        session_id: &str,
        message: Option<String>,
    ) -> Result<Self, std::io::Error> {
        let mut state = match Self::read_from(root, session_id) {
            Ok(existing) => existing,
            Err(_) => SessionState {
                session_id: session_id.to_string(),
                branch: format!("nox/{session_id}"),
                worktree_path: root
                    .join(".nox")
                    .join("sessions")
                    .join(session_id)
                    .join("worktree"),
                state: SessionLifecycleState::Closed,
                message: None,
                bootstrap_steps: Vec::new(),
                config_path: None,
            },
        };
        state.state = SessionLifecycleState::Closed;
        state.message = message;
        state.write_to(root)?;
        Ok(state)
    }
}
