use std::path::Path;
use std::process::Command;

use crate::session_state;

pub type SessionId = String;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QuitInferenceResult {
    Single(SessionId),
    None,
    Ambiguous(Vec<SessionId>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HandoffStatus {
    Copied,
    SkippedConflict,
    Blocked,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HandoffFileResult {
    pub path: String,
    pub status: HandoffStatus,
    pub message: String,
}

#[derive(Debug, Clone)]
pub struct HandoffFilePlan {
    pub relative_path: String,
    pub source_path: std::path::PathBuf,
    pub destination_path: std::path::PathBuf,
}

#[derive(Debug, Clone, Default)]
pub struct HandoffPlan {
    pub files: Vec<HandoffFilePlan>,
}

#[derive(Debug, Clone, Default)]
pub struct HandoffExecution {
    pub files: Vec<HandoffFileResult>,
    pub blocked: bool,
}

pub fn validate_resume_entry(session_id_arg: Option<&str>, resume: bool) -> Result<(), String> {
    if resume && session_id_arg.is_none() {
        return Err(
            "session start blocked: --resume requires explicit --id. Remediation: rerun with `--id <session_id> --resume`."
                .to_string(),
        );
    }
    Ok(())
}

pub fn resolve_quit_inference(repo_root: &Path, cwd: &Path) -> Result<QuitInferenceResult, String> {
    let active_sessions = active_sessions(repo_root)?;

    if let Some(session_id) = infer_from_cwd(cwd, &active_sessions) {
        return Ok(QuitInferenceResult::Single(session_id));
    }

    match active_sessions.len() {
        0 => Ok(QuitInferenceResult::None),
        1 => Ok(QuitInferenceResult::Single(
            active_sessions
                .into_iter()
                .next()
                .expect("single active session exists")
                .session_id,
        )),
        _ => {
            let mut ids = active_sessions
                .into_iter()
                .map(|session| session.session_id)
                .collect::<Vec<_>>();
            ids.sort();
            Ok(QuitInferenceResult::Ambiguous(ids))
        }
    }
}

pub fn default_handoff_denylist() -> &'static [&'static str] {
    &["node_modules", "dist", ".next", "target"]
}

pub fn default_handoff_allowlist() -> &'static [&'static str] {
    &[".env"]
}

pub fn plan_handoff(
    worktree_root: &Path,
    clone_root: &Path,
    allowlist: &[String],
    denylist: &[&str],
) -> Result<HandoffPlan, String> {
    let mut plan = HandoffPlan::default();
    for item in allowlist {
        let relative = item.trim().replace('\\', "/");
        if relative.is_empty() {
            continue;
        }
        if is_denied_path(&relative, denylist) {
            continue;
        }
        let source_path = worktree_root.join(&relative);
        if !source_path.is_file() {
            continue;
        }
        plan.files.push(HandoffFilePlan {
            relative_path: relative.clone(),
            source_path,
            destination_path: clone_root.join(&relative),
        });
    }
    Ok(plan)
}

pub fn execute_handoff_copy_only(plan: &HandoffPlan) -> HandoffExecution {
    let mut execution = HandoffExecution::default();
    for file in &plan.files {
        if file.destination_path.exists() {
            execution.files.push(HandoffFileResult {
                path: file.relative_path.clone(),
                status: HandoffStatus::Blocked,
                message: format!(
                    "conflict at '{}': destination already exists",
                    file.relative_path
                ),
            });
            execution.blocked = true;
            break;
        }

        if let Some(parent) = file.destination_path.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                execution.files.push(HandoffFileResult {
                    path: file.relative_path.clone(),
                    status: HandoffStatus::Error,
                    message: format!(
                        "failed to create destination directory '{}': {err}",
                        parent.display()
                    ),
                });
                execution.blocked = true;
                break;
            }
        }

        match std::fs::copy(&file.source_path, &file.destination_path) {
            Ok(_) => execution.files.push(HandoffFileResult {
                path: file.relative_path.clone(),
                status: HandoffStatus::Copied,
                message: "copied".to_string(),
            }),
            Err(err) => {
                execution.files.push(HandoffFileResult {
                    path: file.relative_path.clone(),
                    status: HandoffStatus::Error,
                    message: format!("copy failed: {err}"),
                });
                execution.blocked = true;
                break;
            }
        }
    }
    execution
}

pub fn apply_resume_reconcile(
    repo_root: &Path,
    session_id: &str,
    requested_branch: &str,
) -> Result<(), String> {
    let state_path = repo_root
        .join(".nox")
        .join("sessions")
        .join(session_id)
        .join("state.json");
    let mut persisted = session_state::read_state(&state_path).map_err(|_| {
        format!(
            "session start blocked: reconcile R4 corrupted state for session '{}'. Remediation: run `nox session quit --id {}` or repair state.json manually.",
            session_id, session_id
        )
    })?;

    if persisted.branch != requested_branch {
        return Err(format!(
            "session start blocked: reconcile R5 requested branch '{}' does not match persisted '{}'. Remediation: resume with `--branch {}` or choose a different --id.",
            requested_branch, persisted.branch, persisted.branch
        ));
    }

    let branch_exists = git_branch_exists(repo_root, &persisted.branch)?;
    let worktree_exists = std::path::PathBuf::from(&persisted.worktree_path).exists();

    match persisted.state.as_str() {
        "active" if !branch_exists => {
            persisted.state = "failed".to_string();
            persisted.message =
                "reconcile R1: persisted active but branch missing; explicit resume required after repairing branch/worktree".to_string();
            session_state::write_state(&state_path, &persisted)?;
            Err(format!(
                "session start blocked: reconcile R1 branch missing for active session '{}'. Remediation: restore branch '{}' and rerun --resume.",
                session_id, persisted.branch
            ))
        }
        "active" if !worktree_exists => {
            persisted.state = "failed".to_string();
            persisted.message =
                "reconcile R2: persisted active but worktree missing; explicit resume required after recreating worktree".to_string();
            session_state::write_state(&state_path, &persisted)?;
            Err(format!(
                "session start blocked: reconcile R2 worktree missing for active session '{}'. Remediation: restore worktree and rerun --resume.",
                session_id
            ))
        }
        "active" => Ok(()),
        "failed" | "closed" if branch_exists && worktree_exists => Ok(()),
        "failed" | "closed" => Err(format!(
            "session start blocked: reconcile R3 requires persisted branch/worktree to exist before resume for session '{}'. Remediation: restore branch/worktree or recreate session.",
            session_id
        )),
        _ => Err(format!(
            "session start blocked: reconcile R4 unsupported persisted state '{}'. Remediation: run `nox session quit --id {}` and recreate session.",
            persisted.state, session_id
        )),
    }
}

#[derive(Debug, Clone)]
struct ActiveSession {
    session_id: String,
    worktree_path: std::path::PathBuf,
}

fn infer_from_cwd(cwd: &Path, active_sessions: &[ActiveSession]) -> Option<String> {
    let cwd_norm = normalize_path_for_compare(cwd);
    active_sessions
        .iter()
        .find(|session| cwd_norm.starts_with(&normalize_path_for_compare(&session.worktree_path)))
        .map(|session| session.session_id.clone())
}

fn active_sessions(repo_root: &Path) -> Result<Vec<ActiveSession>, String> {
    let registry_root = resolve_registry_root(repo_root)?;
    let sessions_root = registry_root.join(".nox").join("sessions");
    if !sessions_root.exists() {
        return Ok(Vec::new());
    }
    let entries = std::fs::read_dir(&sessions_root).map_err(|err| {
        format!(
            "session quit failed: unable to scan sessions root '{}': {err}",
            sessions_root.display()
        )
    })?;

    let mut sessions = Vec::new();
    for entry in entries {
        let entry = entry
            .map_err(|err| format!("session quit failed: unable to read session entry: {err}"))?;
        let is_dir = entry
            .file_type()
            .map_err(|err| {
                format!("session quit failed: unable to inspect session entry type: {err}")
            })?
            .is_dir();
        if !is_dir {
            continue;
        }

        let state_path = entry.path().join("state.json");
        if !state_path.exists() {
            continue;
        }
        let state = match session_state::read_state(&state_path) {
            Ok(value) => value,
            Err(_) => continue,
        };
        if state.state != "active" {
            continue;
        }
        sessions.push(ActiveSession {
            session_id: state.session_id,
            worktree_path: std::path::PathBuf::from(state.worktree_path),
        });
    }
    Ok(sessions)
}

fn resolve_registry_root(repo_root: &Path) -> Result<std::path::PathBuf, String> {
    let default_sessions = repo_root.join(".nox").join("sessions");
    if default_sessions.exists() {
        return Ok(repo_root.to_path_buf());
    }

    let common_dir_output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .arg("rev-parse")
        .arg("--git-common-dir")
        .output()
        .map_err(|err| format!("session quit failed: unable to resolve git common dir: {err}"))?;
    if !common_dir_output.status.success() {
        return Ok(repo_root.to_path_buf());
    }

    let common_dir_raw = String::from_utf8_lossy(&common_dir_output.stdout)
        .trim()
        .to_string();
    if common_dir_raw.is_empty() {
        return Ok(repo_root.to_path_buf());
    }

    let common_dir = if Path::new(&common_dir_raw).is_absolute() {
        std::path::PathBuf::from(common_dir_raw)
    } else {
        repo_root.join(common_dir_raw)
    };
    if common_dir.file_name().and_then(|name| name.to_str()) != Some(".git") {
        return Ok(repo_root.to_path_buf());
    }
    let candidate = common_dir
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| repo_root.to_path_buf());
    Ok(candidate)
}

fn normalize_path_for_compare(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

fn is_denied_path(path: &str, denylist: &[&str]) -> bool {
    let components = path
        .split('/')
        .filter(|component| !component.is_empty())
        .collect::<Vec<_>>();
    components
        .iter()
        .any(|component| denylist.iter().any(|entry| component == entry))
}

fn git_branch_exists(repo_root: &Path, branch: &str) -> Result<bool, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .arg("branch")
        .arg("--list")
        .arg(branch)
        .output()
        .map_err(|err| format!("failed to run git branch --list: {err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!("git branch --list failed: {stderr}"));
    }
    let listing = String::from_utf8_lossy(&output.stdout);
    Ok(listing
        .lines()
        .any(|line| line.trim_end().ends_with(branch)))
}
