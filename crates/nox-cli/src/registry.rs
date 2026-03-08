use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use thiserror::Error;

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Registry {
    pub modules: BTreeMap<String, RegistryModule>,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct RegistryModule {
    pub path: String,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct ModuleManifest {
    pub binary: String,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum RegistryError {
    #[error("registry not found: {0}")]
    RegistryNotFound(PathBuf),
    #[error("registry invalid: {0}")]
    RegistryInvalid(String),
    #[error("module path missing: {0}")]
    ModulePathMissing(PathBuf),
    #[error("module manifest missing: {0}")]
    ModuleManifestMissing(PathBuf),
    #[error("module manifest invalid: {0}")]
    ModuleManifestInvalid(String),
}

pub fn load_registry(registry_path: &Path) -> Result<Registry, RegistryError> {
    let contents = std::fs::read_to_string(registry_path)
        .map_err(|_| RegistryError::RegistryNotFound(registry_path.to_path_buf()))?;
    let registry: Registry =
        toml::from_str(&contents).map_err(|err| RegistryError::RegistryInvalid(err.to_string()))?;
    Ok(registry)
}

pub fn load_module_manifest(module_dir: &Path) -> Result<ModuleManifest, RegistryError> {
    if !module_dir.exists() {
        return Err(RegistryError::ModulePathMissing(module_dir.to_path_buf()));
    }
    let manifest_path = module_dir.join("module.toml");
    let contents = std::fs::read_to_string(&manifest_path)
        .map_err(|_| RegistryError::ModuleManifestMissing(manifest_path.clone()))?;
    let manifest: ModuleManifest =
        toml::from_str(&contents).map_err(|err| RegistryError::ModuleManifestInvalid(err.to_string()))?;
    Ok(manifest)
}

pub fn resolve_module_binary(module_dir: &Path, manifest: &ModuleManifest) -> Result<PathBuf, RegistryError> {
    let binary_path = module_dir.join(&manifest.binary);
    if !binary_path.exists() {
        return Err(RegistryError::ModulePathMissing(binary_path));
    }
    Ok(binary_path)
}
