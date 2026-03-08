use crate::module_manifest::{validate_manifest, ModuleManifest};
use crate::pipeline_v03::PipelineStep;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub struct ModuleRegistry {
    pub modules: HashMap<String, ModuleEntry>,
}

#[derive(Debug, Clone)]
pub struct ModuleEntry {
    pub manifest: ModuleManifest,
    pub root: PathBuf,
}

#[derive(Debug)]
pub struct RegistryError {
    pub message: String,
}

impl RegistryError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

pub fn load_registry(repo_root: &Path, global_root: &Path) -> Result<ModuleRegistry, RegistryError> {
    let mut modules = HashMap::new();

    let repo_root = repo_root.join(".nox").join("modules");
    let global_root = global_root.to_path_buf();

    let mut duplicates = Vec::new();

    for root in [global_root, repo_root] {
        if !root.exists() {
            continue;
        }
        for entry in fs::read_dir(&root).map_err(|err| RegistryError::new(err.to_string()))? {
            let entry = entry.map_err(|err| RegistryError::new(err.to_string()))?;
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let manifest_path = path.join("module.json");
            if !manifest_path.exists() {
                return Err(RegistryError::new(format!(
                    "missing manifest: {}",
                    manifest_path.display()
                )));
            }
            let contents = fs::read_to_string(&manifest_path)
                .map_err(|err| RegistryError::new(err.to_string()))?;
            let manifest: ModuleManifest = serde_json::from_str(&contents)
                .map_err(|err| RegistryError::new(err.to_string()))?;
            validate_manifest(&manifest).map_err(RegistryError::new)?;

            if modules.contains_key(&manifest.name) {
                duplicates.push((manifest.name.clone(), path.clone()));
                continue;
            }

            modules.insert(
                manifest.name.clone(),
                ModuleEntry {
                    manifest,
                    root: path,
                },
            );
        }
    }

    if !duplicates.is_empty() {
        return Err(RegistryError::new("duplicate module names detected"));
    }

    Ok(ModuleRegistry { modules })
}

pub fn resolve_pipeline_steps(
    registry: &ModuleRegistry,
    steps: &[PipelineStep],
) -> Result<Vec<ModuleEntry>, RegistryError> {
    let mut resolved = Vec::with_capacity(steps.len());
    for step in steps {
        let entry = registry.modules.get(&step.uses).ok_or_else(|| {
            RegistryError::new(format!("missing module: {}", step.uses))
        })?;
        resolved.push(entry.clone());
    }
    Ok(resolved)
}
