use std::path::Path;
use std::fs;

use crate::spec::Spec;
use crate::spec_error::SpecError;

pub trait SpecAdapter {
    fn load(&self, path: &Path) -> Result<Spec, SpecError>;
}

pub struct YamlSpecAdapter;

impl SpecAdapter for YamlSpecAdapter {
    fn load(&self, path: &Path) -> Result<Spec, SpecError> {
        let contents = fs::read_to_string(path).map_err(|err| {
            SpecError::new(
                crate::spec_error::SpecErrorCode::ParseError,
                format!("failed to read spec: {err}"),
            )
        })?;

        let spec: Spec = serde_yaml::from_str(&contents).map_err(|err| {
            SpecError::new(
                crate::spec_error::SpecErrorCode::ParseError,
                format!("failed to parse YAML: {err}"),
            )
        })?;

        crate::spec::validate_spec(&spec)?;
        Ok(spec)
    }
}
