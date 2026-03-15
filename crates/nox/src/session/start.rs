use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::session_state;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionStateClass {
    Active,
    FailedOrClosed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartDecisionFacts {
    pub requested_session_exists: bool,
    pub requested_session_state: Option<SessionStateClass>,
    pub requested_session_branch_matches: bool,
    pub branch_exists: bool,
    pub branch_bound_to_other_active_session: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartDecision {
    Create,
    ReopenResume,
    AttachRecover,
    RecreateRebind,
    Block { code: &'static str },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreeAddMode {
    UseExistingBranch,
    CreateBranch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreePlan {
    ReuseExistingWorktree,
    Add(WorktreeAddMode),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellProgram {
    Pwsh,
    Posix(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LaunchError(pub String);

pub trait ShellLauncher {
    fn launch(&self, cwd: &Path) -> Result<(), LaunchError>;
}

pub struct SystemShellLauncher;

impl ShellLauncher for SystemShellLauncher {
    fn launch(&self, cwd: &Path) -> Result<(), LaunchError> {
        let mut cmd = match resolve_shell_program() {
            ShellProgram::Pwsh => Command::new("pwsh"),
            ShellProgram::Posix(program) => Command::new(program),
        };
        cmd.current_dir(cwd);
        cmd.spawn()
            .map_err(|err| LaunchError(err.to_string()))?;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShellLaunchOutcome {
    Skipped,
    Launched,
    Failed(String),
}

pub fn should_launch_shell(enabled: bool, interactive: bool) -> bool {
    enabled && interactive
}

pub fn resolve_shell_program() -> ShellProgram {
    #[cfg(windows)]
    {
        ShellProgram::Pwsh
    }
    #[cfg(not(windows))]
    {
        let shell = std::env::var("SHELL")
            .ok()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| "sh".to_string());
        ShellProgram::Posix(shell)
    }
}

pub fn launch_shell_if_enabled<L: ShellLauncher>(
    enabled: bool,
    interactive: bool,
    cwd: &Path,
    launcher: &L,
) -> ShellLaunchOutcome {
    if !should_launch_shell(enabled, interactive) {
        return ShellLaunchOutcome::Skipped;
    }
    match launcher.launch(cwd) {
        Ok(()) => ShellLaunchOutcome::Launched,
        Err(err) => ShellLaunchOutcome::Failed(err.0),
    }
}

pub fn shell_launch_warning(message: &str) -> String {
    format!("warning: shell launch failed: {message}")
}

pub fn shell_launch_fallback_line(worktree_path: &Path) -> String {
    format!(
        "fallback_worktree_path={}",
        worktree_path.display().to_string().replace('\\', "/")
    )
}

pub fn worktree_add_mode(decision: StartDecision) -> Option<WorktreeAddMode> {
    match decision {
        StartDecision::ReopenResume => Some(WorktreeAddMode::UseExistingBranch),
        StartDecision::Create | StartDecision::RecreateRebind => {
            Some(WorktreeAddMode::CreateBranch)
        }
        StartDecision::AttachRecover | StartDecision::Block { .. } => None,
    }
}

pub fn worktree_plan(
    repo_root: &Path,
    canonical_worktree_path: &Path,
    decision: StartDecision,
) -> Result<WorktreePlan, String> {
    match decision {
        StartDecision::ReopenResume => {
            if canonical_worktree_is_reusable(repo_root, canonical_worktree_path)? {
                Ok(WorktreePlan::ReuseExistingWorktree)
            } else {
                Ok(WorktreePlan::Add(WorktreeAddMode::UseExistingBranch))
            }
        }
        StartDecision::Create | StartDecision::RecreateRebind => {
            Ok(WorktreePlan::Add(WorktreeAddMode::CreateBranch))
        }
        StartDecision::AttachRecover | StartDecision::Block { .. } => Err(
            "session start blocked: invalid start decision state".to_string(),
        ),
    }
}

pub fn evaluate_start_decision(facts: StartDecisionFacts) -> StartDecision {
    if facts.requested_session_exists {
        if !facts.requested_session_branch_matches {
            return StartDecision::Block {
                code: "SESSION_BRANCH_MISMATCH",
            };
        }

        match facts.requested_session_state {
            Some(SessionStateClass::Active) => {
                if facts.branch_exists {
                    StartDecision::Block { code: "A2_ACTIVE" }
                } else {
                    StartDecision::Block {
                        code: "A5_RECONCILE_REQUIRED",
                    }
                }
            }
            Some(SessionStateClass::FailedOrClosed) => {
                if facts.branch_exists {
                    StartDecision::ReopenResume
                } else {
                    StartDecision::RecreateRebind
                }
            }
            None => StartDecision::Block {
                code: "INVALID_STATE",
            },
        }
    } else if !facts.branch_exists {
        StartDecision::Create
    } else if facts.branch_bound_to_other_active_session {
        StartDecision::Block {
            code: "A7_BRANCH_BOUND_ACTIVE_OTHER",
        }
    } else {
        StartDecision::AttachRecover
    }
}

pub fn resolve_branch_name(
    repo_root: &Path,
    session_id: &str,
    branch_arg: Option<&str>,
) -> Result<String, String> {
    let branch = branch_arg
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("nox/{session_id}"));

    validate_branch_name(repo_root, &branch)?;
    Ok(branch)
}

pub fn should_apply_resume_reconcile(
    repo_root: &Path,
    session_id: &str,
    requested_branch: &str,
) -> Result<bool, String> {
    let state_path = repo_root
        .join(".nox")
        .join("sessions")
        .join(session_id)
        .join("state.json");
    if !state_path.exists() {
        return Ok(false);
    }

    match session_state::read_state(&state_path) {
        Ok(state) => {
            if state.branch != requested_branch {
                return Ok(true);
            }
            match state.state.as_str() {
                "active" => Ok(true),
                "failed" if state.message.starts_with("reconcile R") => Ok(true),
                "failed" | "closed" => Ok(false),
                _ => Ok(true),
            }
        }
        Err(_) => Ok(true),
    }
}

fn validate_branch_name(repo_root: &Path, branch: &str) -> Result<(), String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .arg("check-ref-format")
        .arg("--branch")
        .arg(branch)
        .output()
        .map_err(|err| format!("failed to validate branch name '{branch}': {err}"))?;

    if !output.status.success() {
        return Err(format!(
            "invalid branch name '{branch}': branch must pass `git check-ref-format --branch`"
        ));
    }
    Ok(())
}

pub struct SessionStartLock {
    lock_path: PathBuf,
}

impl Drop for SessionStartLock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.lock_path);
    }
}

pub fn acquire_session_start_lock(repo_root: &Path) -> Result<SessionStartLock, String> {
    let locks_dir = repo_root.join(".nox").join("locks");
    std::fs::create_dir_all(&locks_dir).map_err(|err| {
        format!(
            "session start failed: unable to create locks directory '{}': {err}",
            locks_dir.display()
        )
    })?;
    let lock_path = locks_dir.join("session-start.lock");
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lock_path)
        .map_err(|_| {
            format!(
                "session start blocked: lock '{}' is already held by another session start operation. Remediation: retry after current start completes.",
                lock_path.display()
            )
        })?;
    Ok(SessionStartLock { lock_path })
}

pub fn enforce_collision_matrix(
    repo_root: &Path,
    session_id: &str,
    branch: &str,
    resume: bool,
) -> Result<StartDecision, String> {
    let state_path = repo_root
        .join(".nox")
        .join("sessions")
        .join(session_id)
        .join("state.json");
    let existing = if state_path.exists() {
        Some(session_state::read_state(&state_path)?)
    } else {
        None
    };

    let branch_exists = git_branch_exists(repo_root, branch)?;
    let branch_bound_to_other_active_session =
        find_active_binding(repo_root, branch, session_id)?.is_some();

    let facts = StartDecisionFacts {
        requested_session_exists: existing.is_some(),
        requested_session_state: existing.as_ref().map(classify_state),
        requested_session_branch_matches: existing
            .as_ref()
            .map(|state| state.branch == branch)
            .unwrap_or(true),
        branch_exists,
        branch_bound_to_other_active_session,
    };

    let decision = evaluate_start_decision(facts);
    match decision {
        StartDecision::Create => Ok(StartDecision::Create),
        StartDecision::ReopenResume | StartDecision::RecreateRebind => {
            if resume {
                Ok(decision)
            } else {
                let state_value = existing
                    .as_ref()
                    .map(|state| state.state.as_str())
                    .unwrap_or("closed");
                Err(format!(
                    "session start blocked: session '{}' exists in state '{}'. Remediation: rerun with `--resume` or choose a different --id.",
                    session_id, state_value
                ))
            }
        }
        StartDecision::AttachRecover => Err(format!(
            "session start blocked: branch '{}' already exists without an active session binding. Remediation: use explicit recover flow or choose a different branch.",
            branch
        )),
        StartDecision::Block { code } => match code {
            "SESSION_BRANCH_MISMATCH" => Err(format!(
                "session start blocked: session '{}' is bound to branch '{}', requested '{}'. Remediation: use matching --branch or a different --id.",
                session_id,
                existing
                    .as_ref()
                    .map(|state| state.branch.as_str())
                    .unwrap_or("unknown"),
                branch
            )),
            "A2_ACTIVE" => Err(format!(
                "session start blocked: session '{}' is already active. Remediation: use a different --id or run `nox session status --id {}`.",
                session_id, session_id
            )),
            "A5_RECONCILE_REQUIRED" => Err(format!(
                "session start blocked: session '{}' is active but branch '{}' is missing. Remediation: run reconcile/resume workflow before retrying start.",
                session_id, branch
            )),
            "A7_BRANCH_BOUND_ACTIVE_OTHER" => {
                let bound = find_active_binding(repo_root, branch, session_id)?
                    .unwrap_or_else(|| "unknown-session".to_string());
                Err(format!(
                    "session start blocked: branch '{}' is already bound to active session '{}'. Remediation: resume that session or choose a different branch.",
                    branch, bound
                ))
            }
            _ => Err("session start blocked: invalid start state".to_string()),
        },
    }
}

fn canonical_worktree_is_reusable(repo_root: &Path, canonical_worktree_path: &Path) -> Result<bool, String> {
    if !canonical_worktree_path.exists() {
        return Ok(false);
    }

    let list_output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .arg("worktree")
        .arg("list")
        .arg("--porcelain")
        .output()
        .map_err(|err| format!("failed to run git worktree list: {err}"))?;

    if !list_output.status.success() {
        let stderr = String::from_utf8_lossy(&list_output.stderr).trim().to_string();
        return Err(format!("git worktree list failed: {stderr}"));
    }

    let expected = normalize_path_for_compare(canonical_worktree_path);
    let listed = String::from_utf8_lossy(&list_output.stdout)
        .lines()
        .filter_map(|line| line.strip_prefix("worktree "))
        .any(|path| normalize_path_for_compare(Path::new(path)) == expected);

    Ok(listed)
}

fn normalize_path_for_compare(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/").to_lowercase()
}

fn classify_state(state: &session_state::PersistedSessionState) -> SessionStateClass {
    if state.state == "active" {
        SessionStateClass::Active
    } else {
        SessionStateClass::FailedOrClosed
    }
}

fn find_active_binding(
    repo_root: &Path,
    branch: &str,
    requested_session_id: &str,
) -> Result<Option<String>, String> {
    let sessions_root = repo_root.join(".nox").join("sessions");
    if !sessions_root.exists() {
        return Ok(None);
    }
    let entries = std::fs::read_dir(&sessions_root).map_err(|err| {
        format!(
            "session start failed: unable to scan sessions root '{}': {err}",
            sessions_root.display()
        )
    })?;
    for entry in entries {
        let entry = entry.map_err(|err| format!("session start failed: unable to read session entry: {err}"))?;
        let is_dir = entry
            .file_type()
            .map_err(|err| format!("session start failed: unable to inspect session entry type: {err}"))?
            .is_dir();
        if !is_dir {
            continue;
        }
        let session_name = entry.file_name().to_string_lossy().to_string();
        if session_name == requested_session_id {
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
        if state.branch == branch && state.state == "active" {
            return Ok(Some(state.session_id));
        }
    }
    Ok(None)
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
    Ok(listing.lines().any(|line| line.trim_end().ends_with(branch)))
}
