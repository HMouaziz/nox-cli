use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandEnvelope {
    pub v: String,
    pub id: String,
    pub name: String,
    pub ts: String,
    pub source: CommandSource,
    pub scope: Option<CommandScope>,
    pub mode: Option<CommandMode>,
    pub dedupe: Option<CommandDedupe>,
    pub authz: Option<CommandAuthz>,
    pub input: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandSource {
    pub kind: String,
    pub session_id: Option<String>,
    pub user_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandScope {
    pub workspace_id: Option<String>,
    pub project_id: Option<String>,
    pub run_id: Option<String>,
    pub agent_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandMode {
    pub dry_run: Option<bool>,
    pub interactive: Option<bool>,
    pub timeout_ms: Option<u64>,
    pub priority: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandDedupe {
    pub key: Option<String>,
    pub ttl_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CommandAuthz {
    pub role: Option<String>,
    pub capabilities: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NoxEvent {
    Log { level: String, msg: String, ts: String },
    Progress {
        current: u64,
        total: Option<u64>,
        unit: Option<String>,
        ts: String,
    },
    Artifact {
        artifact_id: String,
        kind: String,
        uri: Option<String>,
        ts: String,
    },
    Result {
        ok: bool,
        output: Option<serde_json::Value>,
        error: Option<NoxError>,
        ts: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct NoxError {
    pub code: String,
    pub message: String,
    pub retryable: Option<bool>,
    pub details: Option<serde_json::Value>,
    pub cause: Option<Box<NoxError>>,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ProtocolError {
    #[error("unsupported envelope version: {0}")]
    UnsupportedVersion(String),
    #[error("invalid envelope: {0}")]
    InvalidEnvelope(String),
    #[error("multiple result events")]
    MultipleResults,
    #[error("result event not terminal")]
    ResultNotTerminal,
}

pub fn validate_envelope(envelope: &CommandEnvelope) -> Result<(), ProtocolError> {
    if envelope.v != "1" {
        return Err(ProtocolError::UnsupportedVersion(envelope.v.clone()));
    }
    if envelope.id.is_empty() || envelope.name.is_empty() || envelope.ts.is_empty() {
        return Err(ProtocolError::InvalidEnvelope(
            "missing required fields".to_string(),
        ));
    }
    Ok(())
}

pub fn validate_event_stream(events: &[NoxEvent]) -> Result<(), ProtocolError> {
    let mut result_count = 0;
    for (idx, event) in events.iter().enumerate() {
        if matches!(event, NoxEvent::Result { .. }) {
            result_count += 1;
            if idx != events.len() - 1 {
                return Err(ProtocolError::ResultNotTerminal);
            }
        }
    }
    match result_count {
        1 => Ok(()),
        0 => Err(ProtocolError::InvalidEnvelope(
            "missing result event".to_string(),
        )),
        _ => Err(ProtocolError::MultipleResults),
    }
}
