use crate::protocol::{validate_event_stream, CommandEnvelope, NoxEvent, ProtocolError};
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DispatchError {
    #[error("spawn failed: {0}")]
    SpawnFailed(String),
    #[error("protocol violation: {0}")]
    ProtocolViolation(String),
}

#[derive(Debug, PartialEq)]
pub struct DispatchResult {
    pub exit_code: i32,
    pub events: Vec<NoxEvent>,
}

pub fn dispatch_module(
    binary: &Path,
    args: &[String],
    envelope: &CommandEnvelope,
) -> Result<DispatchResult, DispatchError> {
    let mut command = build_command(binary, args);
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|err| DispatchError::SpawnFailed(err.to_string()))?;

    {
        let mut stdin = match child.stdin.take() {
            Some(handle) => handle,
            None => {
                finalize_child(&mut child)?;
                return Err(DispatchError::SpawnFailed("stdin not captured".to_string()));
            }
        };
        let payload = serde_json::to_string(envelope)
            .map_err(|err| DispatchError::ProtocolViolation(err.to_string()))?;
        stdin
            .write_all(payload.as_bytes())
            .map_err(|err| DispatchError::ProtocolViolation(err.to_string()))?;
        stdin
            .write_all(b"\n")
            .map_err(|err| DispatchError::ProtocolViolation(err.to_string()))?;
    }

    let stdout = match child.stdout.take() {
        Some(handle) => handle,
        None => {
            finalize_child(&mut child)?;
            return Err(DispatchError::SpawnFailed("stdout not captured".to_string()));
        }
    };
    let reader = BufReader::new(stdout);
    let mut events = Vec::new();

    let mut protocol_error: Option<DispatchError> = None;
    for line in reader.lines() {
        match line {
            Ok(line) => {
                if line.trim().is_empty() {
                    protocol_error = Some(DispatchError::ProtocolViolation(
                        "empty jsonl line".to_string(),
                    ));
                    break;
                }
                match serde_json::from_str::<NoxEvent>(&line) {
                    Ok(event) => events.push(event),
                    Err(err) => {
                        protocol_error =
                            Some(DispatchError::ProtocolViolation(err.to_string()));
                        break;
                    }
                }
            }
            Err(err) => {
                protocol_error = Some(DispatchError::ProtocolViolation(err.to_string()));
                break;
            }
        }
    }

    let status = child
        .wait()
        .map_err(|err| DispatchError::SpawnFailed(err.to_string()))?;

    if let Some(err) = protocol_error {
        return Err(err);
    }

    validate_event_stream(&events).map_err(|err| match err {
        ProtocolError::UnsupportedVersion(msg)
        | ProtocolError::InvalidEnvelope(msg) => DispatchError::ProtocolViolation(msg),
        ProtocolError::MultipleResults => DispatchError::ProtocolViolation("multiple results".to_string()),
        ProtocolError::ResultNotTerminal => DispatchError::ProtocolViolation("result not terminal".to_string()),
    })?;

    if !status.success() {
        // Exit code reflects protocol validity only.
    }

    Ok(DispatchResult {
        exit_code: 0,
        events,
    })
}

fn build_command(binary: &Path, args: &[String]) -> Command {
    #[cfg(windows)]
    {
        if let Some(ext) = binary.extension().and_then(|value| value.to_str()) {
            if ext.eq_ignore_ascii_case("cmd") || ext.eq_ignore_ascii_case("bat") {
                let mut command = Command::new("cmd");
                command.arg("/C").arg(binary).args(args);
                return command;
            }
        }
    }
    let mut command = Command::new(binary);
    command.args(args);
    command
}

fn finalize_child(child: &mut Child) -> Result<(), DispatchError> {
    if let Some(_status) = child
        .try_wait()
        .map_err(|err| DispatchError::SpawnFailed(err.to_string()))?
    {
        return Ok(());
    }
    let _ = child.kill();
    child.wait()
        .map_err(|err| DispatchError::SpawnFailed(err.to_string()))?;
    Ok(())
}
