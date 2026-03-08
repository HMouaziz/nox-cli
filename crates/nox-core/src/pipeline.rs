use serde::Deserialize;
use serde_json::Value;
use std::fs;
use std::path::Path;
use thiserror::Error;

const VALID_MODULE_KINDS: &[&str] = &["print", "time", "rules.load"];

#[derive(Debug, Error)]
pub enum PipelineConfigError {
    #[error("failed to read pipeline config: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to parse pipeline config: {0}")]
    Parse(#[from] serde_yaml::Error),
    #[error("invalid module kind: {0}")]
    InvalidModuleKind(String),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PipelineConfig {
    pub version: String,
    pub name: String,
    pub modules: Vec<PipelineModule>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PipelineModule {
    pub id: String,
    pub kind: String,
    pub inputs: Value,
}

pub fn load_from_str(contents: &str) -> Result<PipelineConfig, PipelineConfigError> {
    let config: PipelineConfig = serde_yaml::from_str(contents)?;
    validate_module_kinds(&config)?;
    Ok(config)
}

pub fn load_from_path(path: impl AsRef<Path>) -> Result<PipelineConfig, PipelineConfigError> {
    let contents = fs::read_to_string(path)?;
    load_from_str(&contents)
}

fn validate_module_kinds(config: &PipelineConfig) -> Result<(), PipelineConfigError> {
    for module in &config.modules {
        if !VALID_MODULE_KINDS.contains(&module.kind.as_str()) {
            return Err(PipelineConfigError::InvalidModuleKind(module.kind.clone()));
        }
    }
    Ok(())
}
