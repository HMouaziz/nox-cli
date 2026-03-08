use serde::Deserialize;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SessionConfig {
    #[serde(default)]
    pub cleanup: CleanupConfig,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CleanupConfig {
    #[serde(default)]
    pub behavior: CleanupBehavior,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CleanupBehavior {
    Discard,
}

impl Default for CleanupBehavior {
    fn default() -> Self {
        CleanupBehavior::Discard
    }
}

impl Default for CleanupConfig {
    fn default() -> Self {
        CleanupConfig {
            behavior: CleanupBehavior::Discard,
        }
    }
}

impl Default for SessionConfig {
    fn default() -> Self {
        SessionConfig {
            cleanup: CleanupConfig::default(),
        }
    }
}

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("config file not found: {0}")]
    MissingConfig(PathBuf),
    #[error("invalid config: {0}")]
    InvalidConfig(String),
}

pub fn load_session_config(repo_root: &Path) -> Result<SessionConfig, ConfigError> {
    let path = repo_root.join(".nox").join("session.yaml");
    let contents = std::fs::read_to_string(&path)
        .map_err(|_| ConfigError::MissingConfig(path.clone()))?;
    serde_yaml::from_str(&contents).map_err(|err| ConfigError::InvalidConfig(err.to_string()))
}
