use serde::Deserialize;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::packs::default_packs;

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("config file not found: {0}")]
    MissingConfig(String),
    #[error("config parse failed: {0}")]
    ParseFailed(String),
    #[error("invalid pack name: {0}")]
    InvalidPack(String),
}

#[derive(Debug, Deserialize, Clone)]
pub struct SecretsConfig {
    #[serde(default)]
    pub allowlist: Vec<PathBuf>,
    #[serde(default)]
    pub packs: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ExpandedSecrets {
    pub allowlist: Vec<PathBuf>,
    pub expanded_paths: Vec<PathBuf>,
}

pub fn load_secrets_config(repo_root: &Path) -> Result<SecretsConfig, ConfigError> {
    let path = repo_root.join(".nox").join("secrets.yaml");
    if !path.exists() {
        return Err(ConfigError::MissingConfig(
            path.to_string_lossy().to_string(),
        ));
    }

    let raw = std::fs::read_to_string(&path)
        .map_err(|err| ConfigError::ParseFailed(err.to_string()))?;
    let config: SecretsConfig =
        serde_yaml::from_str(&raw).map_err(|err| ConfigError::ParseFailed(err.to_string()))?;
    Ok(config)
}

pub fn expand_packs(config: &SecretsConfig) -> Result<ExpandedSecrets, ConfigError> {
    let packs = default_packs();
    let mut expanded: BTreeSet<PathBuf> = BTreeSet::new();

    for pack_name in config.packs.iter() {
        let entries = packs
            .get(pack_name.as_str())
            .ok_or_else(|| ConfigError::InvalidPack(pack_name.clone()))?;
        for entry in entries {
            expanded.insert(PathBuf::from(entry));
        }
    }

    let mut allowlist = config.allowlist.clone();
    allowlist.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));

    let expanded_paths = expanded.into_iter().collect();

    Ok(ExpandedSecrets {
        allowlist,
        expanded_paths,
    })
}
