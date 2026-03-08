use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecErrorCode {
    ParseError,
    UnsupportedVersion,
    MissingField,
    InvalidField,
    UnsupportedKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecError {
    pub code: SpecErrorCode,
    pub message: String,
}

impl SpecError {
    pub fn new(code: SpecErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

pub const CODE_UNSUPPORTED_VERSION: &str = "unsupported_version";
pub const CODE_MISSING_FIELD: &str = "missing_field";

impl fmt::Display for SpecError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}: {}", self.code, self.message)
    }
}

impl std::error::Error for SpecError {}
