use crate::errors::SecretsError;
use crate::log::SecretsLogEntry;
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct CopyPlan {
    pub entries: Vec<PathBuf>,
}

pub fn copy_allowlist(
    repo_root: &Path,
    worktree_root: &Path,
    allowlist: &[PathBuf],
) -> Result<Vec<SecretsLogEntry>, SecretsError> {
    let mut normalized: Vec<(String, PathBuf)> = Vec::new();

    for rel in allowlist.iter() {
        let norm = normalize_rel_path(rel)?;
        let rel_str = norm.to_string_lossy().to_string();
        normalized.push((rel_str, norm));
    }

    normalized.sort_by(|a, b| a.0.cmp(&b.0));

    let mut entries = Vec::new();

    for (rel_str, rel) in normalized.into_iter() {
        let src = repo_root.join(&rel);
        let dest = worktree_root.join(&rel);

        reject_symlink(&src)?;
        reject_symlink(&dest)?;

        if !src.exists() {
            return Err(SecretsError::MissingConfig(format!(
                "allowlisted file missing: {}",
                rel_str
            )));
        }

        if dest.exists() {
            let existing = std::fs::read(&dest)
                .map_err(|err| SecretsError::ConflictDetected(err.to_string()))?;
            let source =
                std::fs::read(&src).map_err(|err| SecretsError::ConflictDetected(err.to_string()))?;
            if existing == source {
                entries.push(SecretsLogEntry {
                    path: rel_str,
                    sha256: hash_bytes(&source),
                });
                continue;
            }
            return Err(SecretsError::ConflictDetected(rel.to_string_lossy().to_string()));
        }

        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|err| SecretsError::ConflictDetected(err.to_string()))?;
        }

        std::fs::copy(&src, &dest)
            .map_err(|err| SecretsError::ConflictDetected(err.to_string()))?;

        let bytes = std::fs::read(&dest).map_err(|err| SecretsError::ConflictDetected(err.to_string()))?;
        entries.push(SecretsLogEntry {
            path: rel_str,
            sha256: hash_bytes(&bytes),
        });
    }

    Ok(entries)
}

fn normalize_rel_path(path: &Path) -> Result<PathBuf, SecretsError> {
    if path.is_absolute() {
        return Err(SecretsError::AbsolutePathRejected(
            path.to_string_lossy().to_string(),
        ));
    }

    let mut parts = Vec::new();
    for comp in path.components() {
        use std::path::Component;
        match comp {
            Component::ParentDir => {
                if parts.pop().is_none() {
                    return Err(SecretsError::PathEscape(path.to_string_lossy().to_string()));
                }
            }
            Component::CurDir => {}
            Component::Normal(part) => {
                let part_str = part.to_str().ok_or_else(|| {
                    SecretsError::NonUtf8Path(path.to_string_lossy().to_string())
                })?;
                parts.push(part_str.to_string());
            }
            _ => {}
        }
    }

    let normalized = parts.join("/");
    Ok(PathBuf::from(normalized))
}

fn reject_symlink(path: &Path) -> Result<(), SecretsError> {
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return Err(SecretsError::SymlinkDetected(path.to_string_lossy().to_string()));
        }
    }
    Ok(())
}

fn hash_bytes(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    format!("{:x}", hasher.finalize())
}
