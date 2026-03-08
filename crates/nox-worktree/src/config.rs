use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Deserialize, Clone)]
pub struct WorktreeConfig {
    #[serde(default)]
    pub copy: Vec<CopyRule>,
    #[serde(default)]
    pub link: Vec<LinkRule>,
    #[serde(default)]
    pub validate_command: Option<Vec<String>>,
    #[serde(default)]
    pub fallback_copy: bool,
}

#[derive(Debug, Deserialize, Clone)]
pub struct CopyRule {
    pub from: PathBuf,
    pub to: PathBuf,
}

#[derive(Debug, Deserialize, Clone)]
pub struct LinkRule {
    pub from: PathBuf,
    pub to: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum WorktreeConfigError {
    #[error("config file not found: {0}")]
    MissingConfig(String),
    #[error("config parse failed: {0}")]
    ParseFailed(String),
    #[error("config validation failed: {0}")]
    ValidationFailed(String),
}

pub fn load_worktree_config(repo_root: &Path) -> Result<WorktreeConfig, WorktreeConfigError> {
    let path = repo_root.join(".nox").join("worktree.yaml");
    if !path.exists() {
        return Err(WorktreeConfigError::MissingConfig(
            path.to_string_lossy().to_string(),
        ));
    }

    let raw = std::fs::read_to_string(&path)
        .map_err(|err| WorktreeConfigError::ParseFailed(err.to_string()))?;
    let config: WorktreeConfig =
        serde_yaml::from_str(&raw).map_err(|err| WorktreeConfigError::ParseFailed(err.to_string()))?;

    validate_config(&config)?;
    Ok(config)
}

fn validate_config(config: &WorktreeConfig) -> Result<(), WorktreeConfigError> {
    for rule in config.copy.iter() {
        if rule.from.as_os_str().is_empty() || rule.to.as_os_str().is_empty() {
            return Err(WorktreeConfigError::ValidationFailed(
                "copy rule requires from and to".to_string(),
            ));
        }
    }

    for rule in config.link.iter() {
        if rule.from.as_os_str().is_empty() || rule.to.as_os_str().is_empty() {
            return Err(WorktreeConfigError::ValidationFailed(
                "link rule requires from and to".to_string(),
            ));
        }
    }

    if let Some(cmd) = &config.validate_command {
        if cmd.is_empty() {
            return Err(WorktreeConfigError::ValidationFailed(
                "validate_command must not be empty".to_string(),
            ));
        }
    }

    Ok(())
}
