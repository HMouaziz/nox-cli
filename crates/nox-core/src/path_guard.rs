use std::path::{Component, Path};

#[derive(Debug)]
pub struct PathGuardError {
    pub message: String,
}

pub fn validate_relative(path: &str) -> Result<(), PathGuardError> {
    if path.is_empty() {
        return Err(PathGuardError {
            message: "path is empty".to_string(),
        });
    }

    if path.starts_with('/') || path.starts_with('\\') {
        return Err(PathGuardError {
            message: "absolute paths are not allowed".to_string(),
        });
    }

    let rel_path = Path::new(path);
    if rel_path.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(PathGuardError {
            message: "parent directory escapes are not allowed".to_string(),
        });
    }

    Ok(())
}
