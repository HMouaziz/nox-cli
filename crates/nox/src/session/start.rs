use std::fs::OpenOptions;
use std::path::{Component, Path, PathBuf};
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
    pub prior_inactive_branch_state_exists: bool,
    pub branch_bound_to_other_active_session: bool,
    pub resume_requested: bool,
    pub recover_requested: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartDecision {
    CreateNewBranch,
    CreateAttachExistingBranch,
    Resume,
    Recover,
    Block { code: &'static str },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreeAddMode {
    UseExistingBranch,
    CreateBranch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorktreeRootSource {
    Cli,
    RepoConfig,
    GlobalConfig,
    Default,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedWorktreeRoot {
    pub root_path: PathBuf,
    pub source: WorktreeRootSource,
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
        StartDecision::Resume
        | StartDecision::Recover
        | StartDecision::CreateAttachExistingBranch => Some(WorktreeAddMode::UseExistingBranch),
        StartDecision::CreateNewBranch => Some(WorktreeAddMode::CreateBranch),
        StartDecision::Block { .. } => None,
    }
}

pub fn resolve_worktree_root(
    repo_root: &Path,
    cli_worktree_root: Option<&Path>,
    repo_config_path: &Path,
    global_config_path: &Path,
) -> Result<ResolvedWorktreeRoot, String> {
    if let Some(path) = cli_worktree_root {
        let absolute = ensure_absolute(path, "--worktree-root")?;
        return Ok(ResolvedWorktreeRoot {
            root_path: absolute,
            source: WorktreeRootSource::Cli,
        });
    }

    if let Some(value) = read_repo_config_worktree_root(repo_config_path)? {
        return Ok(ResolvedWorktreeRoot {
            root_path: value,
            source: WorktreeRootSource::RepoConfig,
        });
    }

    if let Some(value) = read_global_config_worktree_root(global_config_path)? {
        return Ok(ResolvedWorktreeRoot {
            root_path: value,
            source: WorktreeRootSource::GlobalConfig,
        });
    }

    let parent = repo_root.parent().ok_or_else(|| {
        format!(
            "failed to resolve default worktree root: repo root '{}' has no parent",
            repo_root.display()
        )
    })?;
    let repo_name = repo_root.file_name().ok_or_else(|| {
        format!(
            "failed to resolve default worktree root: repo root '{}' has no leaf name",
            repo_root.display()
        )
    })?;
    Ok(ResolvedWorktreeRoot {
        root_path: parent.join(".nox-worktrees").join(repo_name),
        source: WorktreeRootSource::Default,
    })
}

pub fn canonical_session_worktree_path(
    resolved_root: &Path,
    session_id: &str,
) -> Result<PathBuf, String> {
    if !resolved_root.is_absolute() {
        return Err(format!(
            "worktree root must be absolute (got '{}')",
            resolved_root.display()
        ));
    }
    let trimmed = session_id.trim();
    if trimmed.is_empty() {
        return Err("session id cannot be empty when deriving canonical worktree path".to_string());
    }
    Ok(resolved_root.join(trimmed).join("worktree"))
}

pub fn read_repo_config_worktree_root(path: &Path) -> Result<Option<PathBuf>, String> {
    read_worktree_root_from_config(path, "worktree_root", ':', "repo config")
}

pub fn read_global_config_worktree_root(path: &Path) -> Result<Option<PathBuf>, String> {
    read_worktree_root_from_config(path, "worktree_root", '=', "global config")
}

fn read_worktree_root_from_config(
    path: &Path,
    key: &str,
    separator: char,
    label: &str,
) -> Result<Option<PathBuf>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let raw = std::fs::read_to_string(path)
        .map_err(|err| format!("failed to read {} '{}': {err}", label, path.display()))?;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(value) = parse_config_key_value(trimmed, key, separator) {
            let parsed = PathBuf::from(value);
            let absolute = ensure_absolute(&parsed, key)?;
            return Ok(Some(absolute));
        }
    }
    Ok(None)
}

fn parse_config_key_value<'a>(
    line: &'a str,
    key: &str,
    separator: char,
) -> Option<&'a str> {
    let split = line.find(separator)?;
    let lhs = line[..split].trim();
    if lhs != key {
        return None;
    }
    let rhs = line[split + 1..].trim();
    if rhs.is_empty() {
        return None;
    }
    Some(rhs.trim_matches('"').trim_matches('\''))
}

fn ensure_absolute(path: &Path, arg_name: &str) -> Result<PathBuf, String> {
    if path.is_absolute() {
        Ok(path.to_path_buf())
    } else {
        Err(format!(
            "{} must be an absolute path (got '{}')",
            arg_name,
            path.display()
        ))
    }
}

pub fn validate_worktree_path_within_root(
    resolved_root: &Path,
    candidate_worktree_path: &Path,
) -> Result<(), String> {
    let normalized_root = normalize_with_existing_ancestor(resolved_root)?;
    let normalized_candidate = normalize_with_existing_ancestor(candidate_worktree_path)?;

    if !is_component_prefix(&normalized_root, &normalized_candidate) {
        return Err(format!(
            "path guard failed: worktree path '{}' escaped resolved worktree root '{}'",
            candidate_worktree_path.display(),
            resolved_root.display()
        ));
    }

    Ok(())
}

fn normalize_with_existing_ancestor(path: &Path) -> Result<PathBuf, String> {
    let lexical = normalize_lexical_absolute(path)?;

    let mut existing = lexical.as_path();
    let mut suffix: Vec<PathBuf> = Vec::new();
    while !existing.exists() {
        let name = existing
            .file_name()
            .ok_or_else(|| format!("unable to normalize path '{}'", path.display()))?;
        suffix.push(PathBuf::from(name));
        existing = existing
            .parent()
            .ok_or_else(|| format!("unable to normalize path '{}'", path.display()))?;
    }

    let mut canonical = existing
        .canonicalize()
        .map_err(|err| format!("failed to canonicalize path '{}': {err}", existing.display()))?;
    for segment in suffix.iter().rev() {
        canonical.push(segment);
    }
    normalize_lexical_absolute(&canonical)
}

fn normalize_lexical_absolute(path: &Path) -> Result<PathBuf, String> {
    if !path.is_absolute() {
        return Err(format!("path must be absolute (got '{}')", path.display()));
    }

    let mut out = PathBuf::new();
    let mut normal_count = 0usize;
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => out.push(prefix.as_os_str()),
            Component::RootDir => out.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => {
                if normal_count == 0 {
                    return Err(format!(
                        "path escape via parent traversal is not allowed ('{}')",
                        path.display()
                    ));
                }
                out.pop();
                normal_count -= 1;
            }
            Component::Normal(seg) => {
                out.push(seg);
                normal_count += 1;
            }
        }
    }
    Ok(out)
}

fn is_component_prefix(root: &Path, candidate: &Path) -> bool {
    #[cfg(windows)]
    {
        let root_cmp = root.to_string_lossy().replace('\\', "/").to_lowercase();
        let candidate_cmp = candidate.to_string_lossy().replace('\\', "/").to_lowercase();
        return candidate_cmp == root_cmp || candidate_cmp.starts_with(&(root_cmp + "/"));
    }

    #[cfg(not(windows))]
    {
        candidate == root || candidate.starts_with(root)
    }
}

pub fn worktree_plan(
    repo_root: &Path,
    canonical_worktree_path: &Path,
    decision: StartDecision,
) -> Result<WorktreePlan, String> {
    match decision {
        StartDecision::Resume => {
            if canonical_worktree_is_reusable(repo_root, canonical_worktree_path)? {
                Ok(WorktreePlan::ReuseExistingWorktree)
            } else {
                Ok(WorktreePlan::Add(WorktreeAddMode::UseExistingBranch))
            }
        }
        StartDecision::CreateNewBranch => Ok(WorktreePlan::Add(WorktreeAddMode::CreateBranch)),
        StartDecision::CreateAttachExistingBranch | StartDecision::Recover => {
            Ok(WorktreePlan::Add(WorktreeAddMode::UseExistingBranch))
        }
        StartDecision::Block { .. } => Err("session start blocked: invalid start decision state".to_string()),
    }
}

pub fn evaluate_start_decision(facts: StartDecisionFacts) -> StartDecision {
    if facts.requested_session_exists {
        if !facts.resume_requested {
            return StartDecision::Block {
                code: "EXPLICIT_RESUME_REQUIRED",
            };
        }

        if !facts.requested_session_branch_matches {
            return StartDecision::Block {
                code: "RESUME_NOT_RESUMABLE",
            };
        }

        return match facts.requested_session_state {
            Some(SessionStateClass::Active) => {
                if facts.branch_exists {
                    StartDecision::Resume
                } else {
                    StartDecision::Block {
                        code: "A5_RECONCILE_REQUIRED",
                    }
                }
            }
            Some(SessionStateClass::FailedOrClosed) => StartDecision::Block {
                code: "RESUME_INACTIVE",
            },
            None => StartDecision::Block {
                code: "INVALID_STATE",
            },
        };
    }

    if !facts.branch_exists {
        return StartDecision::CreateNewBranch;
    }

    if facts.branch_bound_to_other_active_session {
        return StartDecision::Block {
            code: if facts.recover_requested {
                "CANNOT_RECOVER_ACTIVE_BINDING"
            } else {
                "ACTIVE_BINDING_REQUIRES_RESUME"
            },
        };
    }

    if facts.prior_inactive_branch_state_exists {
        return if facts.recover_requested {
            StartDecision::Recover
        } else {
            StartDecision::Block {
                code: "PRIOR_STATE_REQUIRES_RECOVER",
            }
        };
    }

    if facts.recover_requested {
        return StartDecision::Block {
            code: "RECOVER_REQUIRES_PRIOR_STATE",
        };
    }

    StartDecision::CreateAttachExistingBranch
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

pub fn validate_start_flag_contract(
    session_id_arg: Option<&str>,
    resume: bool,
    recover: bool,
    branch_arg: Option<&str>,
) -> Result<(), String> {
    if resume && recover {
        return Err(
            "session start blocked: --recover and --resume are mutually exclusive.".to_string(),
        );
    }
    if resume && session_id_arg.is_none() {
        return Err("session start blocked: --resume requires explicit --id.".to_string());
    }
    if recover && branch_arg.is_none() {
        return Err("session start blocked: --recover requires explicit --branch.".to_string());
    }
    Ok(())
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
    recover: bool,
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
    let prior_inactive_branch_state_exists =
        find_inactive_branch_state(repo_root, branch, session_id)?.is_some();

    let facts = StartDecisionFacts {
        requested_session_exists: existing.is_some(),
        requested_session_state: existing.as_ref().map(classify_state),
        requested_session_branch_matches: existing
            .as_ref()
            .map(|state| state.branch == branch)
            .unwrap_or(true),
        branch_exists,
        prior_inactive_branch_state_exists,
        branch_bound_to_other_active_session,
        resume_requested: resume,
        recover_requested: recover,
    };

    let decision = evaluate_start_decision(facts);
    match decision {
        StartDecision::CreateNewBranch
        | StartDecision::CreateAttachExistingBranch
        | StartDecision::Resume
        | StartDecision::Recover => Ok(decision),
        StartDecision::Block { code } => Err(collision_block_message(
            repo_root,
            session_id,
            branch,
            code,
        )?),
    }
}

fn collision_block_message(
    repo_root: &Path,
    session_id: &str,
    branch: &str,
    code: &str,
) -> Result<String, String> {
    match code {
        "EXPLICIT_RESUME_REQUIRED" => Ok(format!(
            "session start blocked: explicit --resume required when --id '{}' is provided.",
            session_id
        )),
        "RESUME_NOT_RESUMABLE" => Ok(
            "session start blocked: session id is not resumable for requested branch; run status and choose valid id.".to_string(),
        ),
        "RESUME_INACTIVE" => Ok(
            "session start blocked: session is not active; use --recover --branch <branch> or start a new session.".to_string(),
        ),
        "A5_RECONCILE_REQUIRED" => Ok(format!(
            "session start blocked: session '{}' is active but branch '{}' is missing. Remediation: run reconcile/resume workflow before retrying start.",
            session_id, branch
        )),
        "ACTIVE_BINDING_REQUIRES_RESUME" => {
            let bound = find_active_binding(repo_root, branch, session_id)?
                .unwrap_or_else(|| "unknown-session".to_string());
            Ok(format!(
                "session start blocked: branch is actively bound; use --resume --id {} or choose another branch.",
                bound
            ))
        }
        "CANNOT_RECOVER_ACTIVE_BINDING" => Ok(
            "session start blocked: cannot recover active binding; use --resume --id <session_id>.".to_string(),
        ),
        "PRIOR_STATE_REQUIRES_RECOVER" => Ok(format!(
            "session start blocked: branch '{}' has prior session state; rerun with --recover --branch <branch>.",
            branch
        )),
        "RECOVER_REQUIRES_PRIOR_STATE" => Ok(format!(
            "session start blocked: --recover is only valid when branch '{}' has prior inactive session state.",
            branch
        )),
        _ => Ok("session start blocked: invalid start state".to_string()),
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

fn find_inactive_branch_state(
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
        if state.branch == branch && state.state != "active" {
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
