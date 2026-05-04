use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistedBootstrapStep {
    pub step_name: String,
    pub command: String,
    pub started_at_epoch_ms: u128,
    pub finished_at_epoch_ms: u128,
    pub duration_ms: u128,
    pub timed_out: bool,
    pub exit_code: i32,
    pub message: String,
    pub stdout_log_path: String,
    pub stderr_log_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistedSessionState {
    pub version: Option<String>,
    pub session_id: String,
    pub branch: String,
    pub worktree_path: String,
    pub state: String,
    pub message: String,
    pub config_path: Option<String>,
    pub bootstrap_steps: Vec<PersistedBootstrapStep>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvStateMarker {
    pub manager: String,
    pub lockfile_hash: String,
    pub toolchain_fingerprint: String,
}

pub fn read_state(path: &Path) -> Result<PersistedSessionState, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|err| format!("failed to read state file '{}': {err}", path.display()))?;

    let session_id = parse_json_string_field(&raw, "session_id").ok_or_else(|| {
        format!(
            "failed to parse state file '{}': missing required field session_id",
            path.display()
        )
    })?;
    let branch = parse_json_string_field(&raw, "branch").ok_or_else(|| {
        format!(
            "failed to parse state file '{}': missing required field branch",
            path.display()
        )
    })?;
    let worktree_path = parse_json_string_field(&raw, "worktree_path").ok_or_else(|| {
        format!(
            "failed to parse state file '{}': missing required field worktree_path",
            path.display()
        )
    })?;
    let state = parse_json_string_field(&raw, "state").ok_or_else(|| {
        format!(
            "failed to parse state file '{}': missing required field state",
            path.display()
        )
    })?;

    Ok(PersistedSessionState {
        version: parse_json_string_field(&raw, "version"),
        session_id: json_unescape(&session_id),
        branch: json_unescape(&branch),
        worktree_path: json_unescape(&worktree_path),
        state: json_unescape(&state),
        message: parse_json_string_field(&raw, "message")
            .map(|m| json_unescape(&m))
            .unwrap_or_default(),
        config_path: parse_json_string_field(&raw, "config_path").map(|c| json_unescape(&c)),
        bootstrap_steps: Vec::new(),
    })
}

pub fn write_state(path: &Path, state: &PersistedSessionState) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| {
            format!(
                "failed to create state directory '{}': {err}",
                parent.display()
            )
        })?;
    }

    let mut json = String::new();
    json.push_str("{\n");
    if let Some(version) = &state.version {
        json.push_str(&format!("  \"version\": \"{}\",\n", json_escape(version)));
    }
    json.push_str(&format!(
        "  \"session_id\": \"{}\",\n",
        json_escape(&state.session_id)
    ));
    json.push_str(&format!(
        "  \"branch\": \"{}\",\n",
        json_escape(&state.branch)
    ));
    json.push_str(&format!(
        "  \"worktree_path\": \"{}\",\n",
        json_escape(&state.worktree_path)
    ));
    json.push_str(&format!(
        "  \"state\": \"{}\",\n",
        json_escape(&state.state)
    ));
    json.push_str(&format!(
        "  \"message\": \"{}\",\n",
        json_escape(&state.message)
    ));
    if let Some(config_path) = &state.config_path {
        json.push_str(&format!(
            "  \"config_path\": \"{}\",\n",
            json_escape(config_path)
        ));
    }
    json.push_str("  \"bootstrap_steps\": [\n");
    for (index, step) in state.bootstrap_steps.iter().enumerate() {
        json.push_str("    {\n");
        json.push_str(&format!(
            "      \"step_name\": \"{}\",\n",
            json_escape(&step.step_name)
        ));
        json.push_str(&format!(
            "      \"command\": \"{}\",\n",
            json_escape(&step.command)
        ));
        json.push_str(&format!(
            "      \"started_at_epoch_ms\": {},\n",
            step.started_at_epoch_ms
        ));
        json.push_str(&format!(
            "      \"finished_at_epoch_ms\": {},\n",
            step.finished_at_epoch_ms
        ));
        json.push_str(&format!("      \"duration_ms\": {},\n", step.duration_ms));
        json.push_str(&format!("      \"timed_out\": {},\n", step.timed_out));
        json.push_str(&format!("      \"exit_code\": {},\n", step.exit_code));
        json.push_str(&format!(
            "      \"message\": \"{}\",\n",
            json_escape(&step.message)
        ));
        json.push_str(&format!(
            "      \"stdout_log_path\": \"{}\",\n",
            json_escape(&step.stdout_log_path)
        ));
        json.push_str(&format!(
            "      \"stderr_log_path\": \"{}\"\n",
            json_escape(&step.stderr_log_path)
        ));
        if index + 1 == state.bootstrap_steps.len() {
            json.push_str("    }\n");
        } else {
            json.push_str("    },\n");
        }
    }
    json.push_str("  ]\n");
    json.push_str("}\n");

    std::fs::write(path, json)
        .map_err(|err| format!("failed to write state file '{}': {err}", path.display()))
}

pub fn read_env_state_marker(path: &Path) -> Result<EnvStateMarker, String> {
    let raw = std::fs::read_to_string(path)
        .map_err(|err| format!("failed to read env marker '{}': {err}", path.display()))?;
    let manager = parse_json_string_field(&raw, "manager").ok_or_else(|| {
        format!(
            "failed to parse env marker '{}': missing manager",
            path.display()
        )
    })?;
    let lockfile_hash = parse_json_string_field(&raw, "lockfile_hash").ok_or_else(|| {
        format!(
            "failed to parse env marker '{}': missing lockfile_hash",
            path.display()
        )
    })?;
    let toolchain_fingerprint =
        parse_json_string_field(&raw, "toolchain_fingerprint").ok_or_else(|| {
            format!(
                "failed to parse env marker '{}': missing toolchain_fingerprint",
                path.display()
            )
        })?;

    Ok(EnvStateMarker {
        manager: json_unescape(&manager),
        lockfile_hash: json_unescape(&lockfile_hash),
        toolchain_fingerprint: json_unescape(&toolchain_fingerprint),
    })
}

pub fn write_env_state_marker(path: &Path, marker: &EnvStateMarker) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| {
            format!(
                "failed to create env marker directory '{}': {err}",
                parent.display()
            )
        })?;
    }

    let json = format!(
        "{{\n  \"manager\": \"{}\",\n  \"lockfile_hash\": \"{}\",\n  \"toolchain_fingerprint\": \"{}\"\n}}\n",
        json_escape(&marker.manager),
        json_escape(&marker.lockfile_hash),
        json_escape(&marker.toolchain_fingerprint),
    );
    std::fs::write(path, json)
        .map_err(|err| format!("failed to write env marker '{}': {err}", path.display()))
}

fn parse_json_string_field(doc: &str, key: &str) -> Option<String> {
    let needle = format!("\"{key}\": \"");
    let start = doc.find(&needle)? + needle.len();
    let mut end = start;
    let bytes = doc.as_bytes();
    while end < doc.len() {
        if bytes[end] == b'"' && bytes[end - 1] != b'\\' {
            break;
        }
        end += 1;
    }
    if end >= doc.len() {
        return None;
    }
    Some(doc[start..end].to_string())
}

fn json_escape(input: &str) -> String {
    input
        .replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
        .replace('\t', "\\t")
}

fn json_unescape(input: &str) -> String {
    input
        .replace("\\\\", "\\")
        .replace("\\\"", "\"")
        .replace("\\n", "\n")
        .replace("\\r", "\r")
        .replace("\\t", "\t")
}
