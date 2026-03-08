use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct SecretsLog {
    pub version: String,
    pub entries: Vec<SecretsLogEntry>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct SecretsLogEntry {
    pub path: String,
    pub sha256: String,
}

pub fn write_log(path: &std::path::Path, entries: Vec<SecretsLogEntry>) -> Result<(), std::io::Error> {
    let log = SecretsLog {
        version: "v0.1".to_string(),
        entries,
    };
    let data = serde_json::to_vec_pretty(&log).map_err(|err| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, err.to_string())
    })?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, data)?;
    Ok(())
}
