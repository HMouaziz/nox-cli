use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModuleManifest {
    pub name: String,
    pub version: String,
    #[serde(rename = "type")]
    pub module_type: String,
    pub entry: String,
    pub description: String,
}

pub fn validate_manifest(manifest: &ModuleManifest) -> Result<(), String> {
    if manifest.name.trim().is_empty() {
        return Err("manifest.name is required".to_string());
    }
    if manifest.version.trim().is_empty() {
        return Err("manifest.version is required".to_string());
    }
    if manifest.module_type.trim().is_empty() {
        return Err("manifest.type is required".to_string());
    }
    if manifest.entry.trim().is_empty() {
        return Err("manifest.entry is required".to_string());
    }
    Ok(())
}
