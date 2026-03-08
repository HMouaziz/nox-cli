use std::path::Path;

use serde::Deserialize;

use crate::adapter::{SpecAdapter, YamlSpecAdapter};
use crate::spec_error::{
    SpecError, SpecErrorCode, CODE_MISSING_FIELD, CODE_UNSUPPORTED_VERSION,
};

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub version: i64,
    pub name: String,
    pub repo: Repo,
    pub workspace: Workspace,
    pub steps: Option<Vec<Step>>,
    pub verify: Option<Step>,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Repo {
    pub path: String,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Workspace {
    pub base_dir: String,
}

#[derive(Debug, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub kind: String,
    pub name: String,
    pub cmd: Vec<String>,
    pub timeout_sec: i64,
}

pub fn load_spec_from_path(path: impl AsRef<Path>) -> Result<Spec, SpecError> {
    let adapter = YamlSpecAdapter;
    adapter.load(path.as_ref())
}

pub fn validate_spec(spec: &Spec) -> Result<(), SpecError> {
    if spec.version != 0 {
        return Err(SpecError::new(
            SpecErrorCode::UnsupportedVersion,
            format!("{CODE_UNSUPPORTED_VERSION}: {}", spec.version),
        ));
    }

    if spec.name.trim().is_empty() {
        return Err(SpecError::new(
            SpecErrorCode::MissingField,
            format!("{CODE_MISSING_FIELD}: name"),
        ));
    }

    if spec.repo.path.trim().is_empty() {
        return Err(SpecError::new(
            SpecErrorCode::MissingField,
            format!("{CODE_MISSING_FIELD}: repo.path"),
        ));
    }

    if spec.workspace.base_dir.trim().is_empty() {
        return Err(SpecError::new(
            SpecErrorCode::MissingField,
            format!("{CODE_MISSING_FIELD}: workspace.base_dir"),
        ));
    }

    let steps = spec.steps.as_ref().ok_or_else(|| {
        SpecError::new(
            SpecErrorCode::MissingField,
            format!("{CODE_MISSING_FIELD}: steps"),
        )
    })?;

    if steps.is_empty() {
        return Err(SpecError::new(
            SpecErrorCode::MissingField,
            format!("{CODE_MISSING_FIELD}: steps"),
        ));
    }

    for (index, step) in steps.iter().enumerate() {
        validate_step(step, format!("steps[{index}]"))?;
    }

    if let Some(verify) = &spec.verify {
        validate_step(verify, "verify".to_string())?;
    }

    Ok(())
}

fn validate_step(step: &Step, path: String) -> Result<(), SpecError> {
    if step.kind.trim().is_empty() {
        return Err(SpecError::new(
            SpecErrorCode::MissingField,
            format!("{CODE_MISSING_FIELD}: {path}.kind"),
        ));
    }

    if step.kind != "command" {
        return Err(SpecError::new(
            SpecErrorCode::UnsupportedKind,
            format!("unsupported kind at {path}: {}", step.kind),
        ));
    }

    if step.name.trim().is_empty() {
        return Err(SpecError::new(
            SpecErrorCode::MissingField,
            format!("{CODE_MISSING_FIELD}: {path}.name"),
        ));
    }

    if step.cmd.is_empty() {
        return Err(SpecError::new(
            SpecErrorCode::MissingField,
            format!("{CODE_MISSING_FIELD}: {path}.cmd"),
        ));
    }

    if step.timeout_sec <= 0 {
        return Err(SpecError::new(
            SpecErrorCode::InvalidField,
            format!("invalid field: {path}.timeout_sec"),
        ));
    }

    Ok(())
}
