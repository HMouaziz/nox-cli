use std::env;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use clap::{Parser, Subcommand};
use reqwest::Client;
use serde::{Deserialize, Serialize};

mod pipeline;
mod pipeline_template;
mod control_plane;
mod output;
#[path = "session/state.rs"]
mod session_state;
#[path = "session/start.rs"]
mod session_start;
#[path = "session/bootstrap.rs"]
mod session_bootstrap;
#[path = "session/reconcile.rs"]
mod session_reconcile;
#[cfg(test)]
mod pipeline_init_test;
#[cfg(test)]
mod pipeline_reject_spec_test;

#[derive(Parser)]
#[command(name = "nox")]
#[command(about = "nox CLI")]
struct Cli {
    /// Force plain deterministic output (no color, no rich table/progress rendering).
    #[arg(long, global = true, default_value_t = false)]
    plain: bool,
    /// Disable rich rendering and force plain deterministic output.
    #[arg(long = "no-color", global = true, default_value_t = false)]
    no_color: bool,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    Init,
    Pipeline {
        #[command(subcommand)]
        command: pipeline::PipelineCommands,
    },
    Run {
        #[arg(long)]
        spec: String,
    },
    Status {
        run_id: String,
    },
    Logs {
        run_id: String,
    },
    Diff {
        run_id: String,
    },
    Stop {
        run_id: String,
    },
    Session {
        #[command(subcommand)]
        command: SessionCommands,
    },
}

#[derive(Subcommand)]
enum SessionCommands {
    /// Start or resume a session worktree.
    ///
    /// Bootstrap defaults:
    /// - If `.nox/session.yaml` is missing, bootstrap runs zero steps.
    /// - Output includes `bootstrap_status=skipped bootstrap_steps=0`.
    /// - Required bootstrap steps fail-fast on first failure.
    Start {
        /// Explicit session id. If omitted, nox generates one.
        #[arg(long)]
        id: Option<String>,
        /// Reopen an existing closed/failed session id.
        #[arg(long, default_value_t = false)]
        resume: bool,
        /// Launch a child shell in the created worktree (interactive rich mode only).
        #[arg(long, default_value_t = false)]
        open_shell: bool,
        /// Explicit git branch for the session (can differ from session id).
        #[arg(long)]
        branch: Option<String>,
        /// Absolute repo path. If omitted, repo is inferred from current directory.
        #[arg(long)]
        repo: Option<String>,
        /// Optional session config path. Defaults to <repo>/.nox/session.yaml.
        #[arg(long)]
        config: Option<String>,
    },
    /// Show session state for one session (`--id`) or list active sessions for repo.
    Status {
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        repo: Option<String>,
    },
    /// Quit a session and clean up its worktree.
    ///
    /// Handoff caveat:
    /// - Allowlisted gitignored handoff runs before cleanup.
    /// - If handoff conflicts, cleanup is aborted and session state is marked `failed`.
    Quit {
        /// Session id. If omitted, nox infers from cwd worktree or active session scan.
        #[arg(long)]
        id: Option<String>,
        /// Absolute repo path. If omitted, repo is inferred from current directory.
        #[arg(long)]
        repo: Option<String>,
        /// Delete the session branch after successful quit cleanup.
        #[arg(long)]
        delete_branch: bool,
    },
}

#[derive(Debug, Serialize)]
struct RunRequest {
    spec_path: String,
}

#[derive(Debug, Deserialize)]
struct RunResponse {
    run_id: String,
}

#[derive(Debug, Deserialize)]
struct StatusResponse {
    run_id: String,
    status: String,
    started_at: String,
    finished_at: Option<String>,
}

#[derive(Debug, Deserialize)]
struct LogsResponse {
    run_id: String,
    logs: std::collections::HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct StopResponse {
    run_id: String,
    status: String,
}

fn daemon_url() -> String {
    env::var("NOXD_URL").unwrap_or_else(|_| "http://127.0.0.1:7070".to_string())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    output::mode::configure(cli.plain, cli.no_color);
    let client = Client::new();
    let base = daemon_url();

    match cli.command {
        Commands::Init => {
            control_plane::init_layout_from_cwd()?;
        }
        Commands::Pipeline { command } => {
            pipeline::execute(&client, &base, command).await?;
        }
        Commands::Run { spec } => {
            let resp = client
                .post(format!("{base}/runs"))
                .json(&RunRequest { spec_path: spec })
                .send()
                .await?;
            let data: RunResponse = resp.json().await?;
            println!("{}", data.run_id);
        }
        Commands::Status { run_id } => {
            let resp = client
                .get(format!("{base}/runs/{run_id}"))
                .send()
                .await?;
            let data: StatusResponse = resp.json().await?;
            let finished = data.finished_at.unwrap_or_else(|| "-".to_string());
            println!("status={} started_at={} finished_at={}", data.status, data.started_at, finished);
        }
        Commands::Logs { run_id } => {
            let resp = client
                .get(format!("{base}/runs/{run_id}/logs"))
                .send()
                .await?;
            let data: LogsResponse = resp.json().await?;
            println!("run_id={}", data.run_id);
            for (name, contents) in data.logs {
                println!("--- {name} ---");
                print!("{contents}");
            }
        }
        Commands::Diff { run_id } => {
            let resp = client
                .get(format!("{base}/runs/{run_id}/diff"))
                .send()
                .await?;
            let diff = resp.text().await?;
            print!("{diff}");
        }
        Commands::Stop { run_id } => {
            let resp = client
                .post(format!("{base}/runs/{run_id}/stop"))
                .send()
                .await?;
            let data: StopResponse = resp.json().await?;
            println!("run_id={} status={}", data.run_id, data.status);
        }
        Commands::Session { command } => {
            match command {
                SessionCommands::Start {
                    id,
                    resume,
                    open_shell,
                    branch,
                    repo,
                    config,
                } => {
                    run_session_start(
                        id.as_deref(),
                        resume,
                        open_shell,
                        branch.as_deref(),
                        repo.as_deref(),
                        config.as_deref(),
                    )
                        .map_err(std::io::Error::other)?;
                }
                SessionCommands::Status { id, repo } => {
                    run_session_status(id.as_deref(), repo.as_deref()).map_err(std::io::Error::other)?;
                }
                SessionCommands::Quit {
                    id,
                    repo,
                    delete_branch,
                } => {
                    run_session_quit(id.as_deref(), repo.as_deref(), delete_branch)
                        .map_err(std::io::Error::other)?;
                }
            }
        }
    }

    Ok(())
}

fn run_session_start(
    session_id_arg: Option<&str>,
    resume: bool,
    open_shell: bool,
    branch_arg: Option<&str>,
    repo_arg: Option<&str>,
    config_arg: Option<&str>,
) -> Result<(), String> {
    session_reconcile::validate_resume_entry(session_id_arg, resume)?;

    let (repo_root, repo_inferred) = resolve_repo_root_with_source(repo_arg)?;
    if repo_inferred {
        println!(
            "{}={}",
            output::style::key("inferred_repo"),
            output::style::path(&repo_root.display().to_string())
        );
    }

    let (session_id, generated) = match session_id_arg {
        Some(id) => {
            validate_session_id(id)?;
            (id.to_string(), false)
        }
        None => (generate_session_id(&repo_root)?, true),
    };
    if generated {
        println!(
            "{}={}",
            output::style::key("generated_session_id"),
            output::style::id(&session_id)
        );
    }

    let _session_start_lock = session_start::acquire_session_start_lock(&repo_root)?;
    let session_root = repo_root.join(".nox").join("sessions").join(&session_id);
    let worktree_path = session_root.join("worktree");
    validate_session_paths(&repo_root, &session_id)?;

    let branch = session_start::resolve_branch_name(&repo_root, &session_id, branch_arg)?;
    if resume && session_start::should_apply_resume_reconcile(&repo_root, &session_id, &branch)? {
        session_reconcile::apply_resume_reconcile(&repo_root, &session_id, &branch)?;
    }

    let start_decision =
        session_start::enforce_collision_matrix(&repo_root, &session_id, &branch, resume)?;

    let worktree_plan =
        session_start::worktree_plan(&repo_root, &worktree_path, start_decision.clone())?;

    std::fs::create_dir_all(&session_root).map_err(|err| {
        format!(
            "failed to create session root '{}': {err}",
            session_root.display()
        )
    })?;

    if !matches!(worktree_plan, session_start::WorktreePlan::ReuseExistingWorktree) {
        let mut add_cmd = Command::new("git");
        add_cmd
            .arg("-C")
            .arg(&repo_root)
            .arg("worktree")
            .arg("add");
        match worktree_plan {
            session_start::WorktreePlan::Add(session_start::WorktreeAddMode::UseExistingBranch) => {
                add_cmd.arg(&worktree_path).arg(&branch);
            }
            session_start::WorktreePlan::Add(session_start::WorktreeAddMode::CreateBranch) => {
                add_cmd.arg("-b").arg(&branch).arg(&worktree_path);
            }
            session_start::WorktreePlan::ReuseExistingWorktree => unreachable!("guarded above"),
        }

        let add_output = add_cmd
            .output()
            .map_err(|err| format!("failed to run git worktree add: {err}"))?;

        if !add_output.status.success() {
            let stderr = String::from_utf8_lossy(&add_output.stderr).trim().to_string();
            return Err(format!(
                "session start failed: git worktree add returned {}. {}. Remediation: ensure branch/worktree is not active elsewhere and retry.",
                add_output.status, stderr
            ));
        }
    }

    let config_path = resolve_config_path(&repo_root, config_arg)?;
    let bootstrap_plan = match session_bootstrap::load_bootstrap_plan(&config_path) {
        Ok(plan) => plan,
        Err(err) => {
            let msg = format!("bootstrap config load failed: {err}");
            write_session_state(
                &session_root,
                &session_id,
                &branch,
                &worktree_path,
                "failed",
                &msg,
                &[],
                &config_path,
            )?;
            return Err(format!(
                "session start failed: {}. Remediation: fix session config and rerun `nox session start --id {}`.",
                msg, session_id
            ));
        }
    };
    let bootstrap_skipped = bootstrap_plan.secrets_copy.is_none()
        && bootstrap_plan.dependency_install.is_none();
    let bootstrap_result =
        match session_bootstrap::execute_bootstrap_steps(&session_root, &worktree_path, &bootstrap_plan) {
        Ok(result) => result,
        Err(err) => {
            let msg = format!("bootstrap execution failed: {err}");
            write_session_state(
                &session_root,
                &session_id,
                &branch,
                &worktree_path,
                "failed",
                &msg,
                &[],
                &config_path,
            )?;
            return Err(format!(
                "session start failed: {}. Remediation: inspect bootstrap command shell compatibility and rerun.",
                msg
            ));
        }
    };

    let (state, message) = if bootstrap_result
        .steps
        .iter()
        .any(|step| step.exit_code != 0)
    {
        (
            "failed",
            "bootstrap failed; inspect step logs and fix config/command before retry",
        )
    } else if bootstrap_skipped {
        (
            "active",
            "session ready for manual work (bootstrap skipped: no configured steps)",
        )
    } else {
        ("active", "session ready for manual work")
    };
    let bootstrap_status = if state == "failed" {
        "failed"
    } else if bootstrap_skipped {
        "skipped"
    } else {
        "completed"
    };

    write_session_state(
        &session_root,
        &session_id,
        &branch,
        &worktree_path,
        state,
        message,
        &bootstrap_result.steps,
        &config_path,
    )?;

    if state == "failed" {
        let failed_step = bootstrap_result
            .steps
            .iter()
            .find(|step| step.exit_code != 0)
            .expect("failed state has failed step");
        return Err(format!(
            "session start failed: bootstrap step '{}' exited {}. Remediation: fix step command and rerun `nox session start --id {}`.",
            failed_step.step_name, failed_step.exit_code, session_id
        ));
    }

    println!(
        "{} {}={} {}={} {}={} {}={} {}={} {}={} {}={} {}={}",
        output::style::info("session_start"),
        output::style::key("id"),
        output::style::id(&session_id),
        output::style::key("repo"),
        output::style::path(&repo_root.display().to_string()),
        output::style::key("branch"),
        output::style::id(&branch),
        output::style::key("worktree"),
        output::style::path(&worktree_path.display().to_string()),
        output::style::key("config"),
        output::style::path(&config_path.display().to_string()),
        output::style::key("state"),
        state,
        output::style::key("bootstrap_status"),
        bootstrap_status,
        output::style::key("bootstrap_steps"),
        bootstrap_result.steps.len()
    );

    match session_start::launch_shell_if_enabled(
        open_shell,
        output::mode::is_human_rich(),
        &worktree_path,
        &session_start::SystemShellLauncher,
    ) {
        session_start::ShellLaunchOutcome::Failed(message) => {
            eprintln!("{}", session_start::shell_launch_warning(&message));
            println!("{}", session_start::shell_launch_fallback_line(&worktree_path));
        }
        session_start::ShellLaunchOutcome::Skipped | session_start::ShellLaunchOutcome::Launched => {}
    }
    Ok(())
}

fn run_session_status(session_id_arg: Option<&str>, repo_arg: Option<&str>) -> Result<(), String> {
    let (repo_root, repo_inferred) = resolve_repo_root_with_source(repo_arg)?;
    if repo_inferred {
        println!(
            "{}={}",
            output::style::key("inferred_repo"),
            output::style::path(&repo_root.display().to_string())
        );
    }

    match session_id_arg {
        Some(session_id) => {
            validate_session_id(session_id)?;
            let state_path = repo_root
                .join(".nox")
                .join("sessions")
                .join(session_id)
                .join("state.json");
            if !state_path.exists() {
                return Err(format!(
                    "session status failed: state file not found at '{}'",
                    state_path.display()
                ));
            }
            let mut loaded = session_state::read_state(&state_path)?;

            let mut verified_ok = true;
            verified_ok = verified_ok && branch_exists(&repo_root, &loaded.branch)?;
            verified_ok = verified_ok && PathBuf::from(&loaded.worktree_path).exists();

            if loaded.state == "active" && !verified_ok {
                loaded.state = "failed".to_string();
                loaded.message =
                    "stale_session_state: runtime verification mismatch (missing branch/worktree)"
                        .to_string();
                session_state::write_state(&state_path, &loaded)?;
            }

            println!(
                "{} {}={} {}={}",
                output::style::info("session_status"),
                output::style::key("id"),
                output::style::id(session_id),
                output::style::key("repo"),
                output::style::path(&repo_root.display().to_string())
            );
            let rendered = std::fs::read_to_string(&state_path)
                .map_err(|err| format!("failed to read state file '{}': {err}", state_path.display()))?;
            println!("{rendered}");
            Ok(())
        }
        None => run_session_status_list(&repo_root),
    }
}

fn run_session_status_list(repo_root: &Path) -> Result<(), String> {
    let sessions_root = repo_root.join(".nox").join("sessions");
    if !sessions_root.exists() {
        println!("no sessions found");
        return Ok(());
    }
    if !sessions_root.is_dir() {
        return Err(format!(
            "unable to evaluate sessions: '{}' is not a directory",
            sessions_root.display()
        ));
    }

    let mut lines: Vec<String> = Vec::new();
    let mut table_rows: Vec<output::table::SessionStatusRow> = Vec::new();
    let entries = std::fs::read_dir(&sessions_root)
        .map_err(|err| format!("unable to evaluate sessions: {err}"))?;

    for entry in entries {
        let entry = entry.map_err(|err| format!("unable to evaluate sessions: {err}"))?;
        if !entry
            .file_type()
            .map_err(|err| format!("unable to evaluate sessions: {err}"))?
            .is_dir()
        {
            continue;
        }
        let folder_name = entry.file_name().to_string_lossy().to_string();
        let state_path = entry.path().join("state.json");
        if !state_path.exists() {
            continue;
        }

        let content = match std::fs::read_to_string(&state_path) {
            Ok(value) => value,
            Err(err) => {
                eprintln!(
                    "warning: skipped session file {}: {}",
                    state_path.display(),
                    err
                );
                continue;
            }
        };

        let session_id = match parse_json_string_field(&content, "session_id") {
            Some(value) => value,
            None => {
                eprintln!(
                    "warning: skipped session file {}: missing required field session_id",
                    state_path.display()
                );
                continue;
            }
        };
        if folder_name != session_id {
            eprintln!(
                "warning: skipped session file {}: folder/session_id mismatch",
                state_path.display()
            );
            continue;
        }

        let state = match parse_json_string_field(&content, "state") {
            Some(value) => value,
            None => {
                eprintln!(
                    "warning: skipped session file {}: missing required field state",
                    state_path.display()
                );
                continue;
            }
        };
        let branch = match parse_json_string_field(&content, "branch") {
            Some(value) => value,
            None => {
                eprintln!(
                    "warning: skipped session file {}: missing required field branch",
                    state_path.display()
                );
                continue;
            }
        };
        let worktree_path = match parse_json_string_field(&content, "worktree_path") {
            Some(value) => json_unescape(&value),
            None => {
                eprintln!(
                    "warning: skipped session file {}: missing required field worktree_path",
                    state_path.display()
                );
                continue;
            }
        };

        if state != "active" {
            continue;
        }

        lines.push(format!(
            "session_id={} state={} branch={} worktree_path={}",
            session_id, state, branch, worktree_path
        ));
        table_rows.push(output::table::SessionStatusRow {
            session_id,
            state,
            branch,
            worktree_path,
        });
    }

    lines.sort();
    table_rows.sort_by(|a, b| a.session_id.cmp(&b.session_id));
    if lines.is_empty() {
        println!("no sessions found");
        return Ok(());
    }
    if output::mode::is_human_rich() {
        print!("{}", output::table::render_session_status_table(&table_rows));
    } else {
        for line in lines {
            println!("{line}");
        }
    }
    Ok(())
}

fn run_session_quit(
    session_id_arg: Option<&str>,
    repo_arg: Option<&str>,
    delete_branch: bool,
) -> Result<(), String> {
    let repo_root = resolve_repo_root(repo_arg)?;
    let cwd = std::env::current_dir()
        .map_err(|err| format!("session quit failed: unable to read current directory: {err}"))?;
    let session_id = match session_id_arg {
        Some(id) => {
            validate_session_id(id)?;
            id.to_string()
        }
        None => match session_reconcile::resolve_quit_inference(&repo_root, &cwd)? {
            session_reconcile::QuitInferenceResult::Single(id) => id,
            session_reconcile::QuitInferenceResult::None => {
                return Err(
                    "session quit blocked: no active session candidates found. Remediation: use `nox session status` or pass `--id <session_id>`.".to_string()
                )
            }
            session_reconcile::QuitInferenceResult::Ambiguous(ids) => {
                return Err(format!(
                    "session quit blocked: ambiguous active session candidates ({}): {}. Remediation: rerun with `--id <session_id>`.",
                    ids.len(),
                    ids.join(",")
                ))
            }
        },
    };

    validate_session_id(&session_id)?;
    validate_session_paths(&repo_root, &session_id)?;

    let session_root = repo_root.join(".nox").join("sessions").join(&session_id);
    let state_path = session_root.join("state.json");
    let mut branch = format!("nox/{session_id}");
    let mut worktree_path = session_root.join("worktree");
    if state_path.exists() {
        let persisted = session_state::read_state(&state_path)?;
        branch = persisted.branch;
        worktree_path = PathBuf::from(persisted.worktree_path);
    }

    let handoff_allowlist = session_reconcile::default_handoff_allowlist()
        .iter()
        .map(|value| (*value).to_string())
        .collect::<Vec<_>>();
    let handoff_plan = session_reconcile::plan_handoff(
        &worktree_path,
        &repo_root,
        &handoff_allowlist,
        session_reconcile::default_handoff_denylist(),
    )?;
    let handoff_execution = session_reconcile::execute_handoff_copy_only(&handoff_plan);
    if handoff_execution.blocked {
        let reason = handoff_execution
            .files
            .last()
            .map(|entry| format!("{} ({:?}): {}", entry.path, entry.status, entry.message))
            .unwrap_or_else(|| "handoff blocked".to_string());
        write_quit_state(
            &state_path,
            &session_id,
            &branch,
            &worktree_path,
            "failed",
            &format!("session quit failed before cleanup during handoff: {reason}"),
        )?;
        return Err(format!(
            "session quit failed: handoff blocked before cleanup: {reason}. Remediation: resolve handoff conflicts and rerun `nox session quit --id {session_id}`."
        ));
    }

    let mut removed_worktree = false;
    if worktree_path.exists() {
        let output = Command::new("git")
            .arg("-C")
            .arg(&repo_root)
            .arg("worktree")
            .arg("remove")
            .arg("--force")
            .arg(&worktree_path)
            .output()
            .map_err(|err| format!("failed to run git worktree remove: {err}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            write_quit_state(
                &state_path,
                &session_id,
                &branch,
                &worktree_path,
                "failed",
                &format!(
                    "session quit failed during cleanup: git worktree remove returned {}. {}",
                    output.status, stderr
                ),
            )?;
            return Err(format!(
                "session quit failed: git worktree remove returned {}. {}. Remediation: close processes/editors holding files under '{}' and rerun `nox session quit --id {}`.",
                output.status,
                stderr,
                worktree_path.display(),
                session_id
            ));
        }
        removed_worktree = true;
    }
    if worktree_path.exists() {
        if let Err(err) = std::fs::remove_dir_all(&worktree_path) {
            write_quit_state(
                &state_path,
                &session_id,
                &branch,
                &worktree_path,
                "failed",
                &format!(
                    "session quit failed during cleanup: unable to remove worktree path '{}': {}",
                    worktree_path.display(),
                    err
                ),
            )?;
            return Err(format!(
                "session quit failed: unable to remove worktree path '{}': {err}. Remediation: close processes/editors holding files under '{}' and rerun `nox session quit --id {}`.",
                worktree_path.display(),
                worktree_path.display(),
                session_id
            ));
        }
        removed_worktree = true;
    }

    let mut deleted_branch = false;
    if delete_branch && branch_exists(&repo_root, &branch)? {
        let output = Command::new("git")
            .arg("-C")
            .arg(&repo_root)
            .arg("branch")
            .arg("-D")
            .arg(&branch)
            .output()
            .map_err(|err| format!("failed to run git branch -D: {err}"))?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            return Err(format!(
                "session quit failed: git branch -D returned {}. {}",
                output.status, stderr
            ));
        }
        deleted_branch = true;
    }

    let quit_message = if delete_branch {
        "session closed; worktree cleaned and branch deletion requested"
    } else {
        "session closed; worktree cleaned and branch preserved"
    };
    write_quit_state(
        &state_path,
        &session_id,
        &branch,
        &worktree_path,
        "closed",
        quit_message,
    )?;

    println!(
        "{} {}={} {}={} {}={} {}={}",
        output::style::info("session_quit"),
        output::style::key("id"),
        output::style::id(&session_id),
        output::style::key("repo"),
        output::style::path(&repo_root.display().to_string()),
        output::style::key("removed_worktree"),
        removed_worktree,
        output::style::key("deleted_branch"),
        deleted_branch
    );
    Ok(())
}

fn write_quit_state(
    state_path: &Path,
    session_id: &str,
    branch: &str,
    worktree_path: &Path,
    state: &str,
    message: &str,
) -> Result<(), String> {
    let quit_state = session_state::PersistedSessionState {
        version: Some("v0.10".to_string()),
        session_id: session_id.to_string(),
        branch: branch.to_string(),
        worktree_path: worktree_path.display().to_string(),
        state: state.to_string(),
        message: message.to_string(),
        config_path: None,
        bootstrap_steps: Vec::new(),
    };
    session_state::write_state(state_path, &quit_state)
}

fn validate_session_id(session_id: &str) -> Result<(), String> {
    if session_id.is_empty() {
        return Err("session id cannot be empty".to_string());
    }
    if !session_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err("invalid session id: expected [a-zA-Z0-9._-]+".to_string());
    }
    Ok(())
}

fn resolve_repo_root(repo_arg: Option<&str>) -> Result<PathBuf, String> {
    resolve_repo_root_with_source(repo_arg).map(|(path, _)| path)
}

fn resolve_repo_root_with_source(repo_arg: Option<&str>) -> Result<(PathBuf, bool), String> {
    let candidate = match repo_arg {
        Some(path) => {
            let parsed = PathBuf::from(path);
            if !parsed.is_absolute() {
                return Err("--repo must be an absolute path".to_string());
            }
            parsed
        }
        None => env::current_dir().map_err(|err| format!("failed to resolve current dir: {err}"))?,
    };

    let output = Command::new("git")
        .arg("-C")
        .arg(&candidate)
        .arg("rev-parse")
        .arg("--show-toplevel")
        .output()
        .map_err(|err| {
            if err.kind() == std::io::ErrorKind::NotFound {
                "git executable not found; repo inference requires git".to_string()
            } else {
                "unable to resolve repository root".to_string()
            }
        })?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if stderr.contains("not a git repository") {
            return Err("not inside a git repository; provide --repo or run inside repo".to_string());
        }
        if repo_arg.is_some() {
            return Err(format!(
                "unable to resolve repository root for '{}': {}",
                candidate.display(),
                if stderr.is_empty() {
                    "unknown git error"
                } else {
                    &stderr
                }
            ));
        }
        return Err("unable to resolve repository root".to_string());
    }

    let raw = String::from_utf8(output.stdout)
        .map_err(|err| format!("git rev-parse output was not utf-8: {err}"))?;
    let repo_root = PathBuf::from(raw.trim());
    if !repo_root.is_absolute() {
        return Err(format!(
            "repository preflight failed: git returned non-absolute root '{}'",
            repo_root.display()
        ));
    }
    Ok((repo_root, repo_arg.is_none()))
}

fn generate_session_id(repo_root: &Path) -> Result<String, String> {
    let sessions_root = repo_root.join(".nox").join("sessions");
    std::fs::create_dir_all(&sessions_root).map_err(|err| {
        format!(
            "failed to create sessions root '{}': {err}",
            sessions_root.display()
        )
    })?;
    for attempt in 0..5u8 {
        let candidate = build_session_id_candidate(attempt)?;
        let session_dir = sessions_root.join(&candidate);
        match std::fs::create_dir(&session_dir) {
            Ok(_) => return Ok(candidate),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(format!(
                    "failed to create session directory '{}': {err}",
                    session_dir.display()
                ));
            }
        }
    }
    Err("failed to generate unique session id after 5 attempts; provide --id explicitly and retry".to_string())
}

fn build_session_id_candidate(attempt: u8) -> Result<String, String> {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|err| format!("system clock error: {err}"))?;
    let timestamp = format_utc_timestamp(now.as_secs());
    let mix = now.subsec_nanos() as u64
        ^ ((std::process::id() as u64) << 16)
        ^ ((attempt as u64) * 0x9e37);
    let suffix = (mix & 0xffff) as u16;
    Ok(format!("ses-{timestamp}-{suffix:04x}"))
}

fn format_utc_timestamp(unix_secs: u64) -> String {
    let secs = unix_secs as i64;
    let days = secs.div_euclid(86_400);
    let secs_of_day = secs.rem_euclid(86_400);
    let hour = secs_of_day / 3_600;
    let minute = (secs_of_day % 3_600) / 60;
    let second = secs_of_day % 60;
    let (year, month, day) = civil_from_days(days);
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

fn civil_from_days(days_since_unix_epoch: i64) -> (i64, i64, i64) {
    let z = days_since_unix_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = y + if m <= 2 { 1 } else { 0 };
    (year, m, d)
}

fn validate_session_paths(repo_root: &Path, session_id: &str) -> Result<(), String> {
    let expected_session_root = repo_root.join(".nox").join("sessions").join(session_id);
    let expected_worktree = expected_session_root.join("worktree");
    if !expected_session_root.starts_with(repo_root.join(".nox").join("sessions")) {
        return Err("path guard failed: session root escaped repo .nox/sessions".to_string());
    }
    if !expected_worktree.starts_with(&expected_session_root) {
        return Err("path guard failed: worktree path escaped session root".to_string());
    }
    Ok(())
}

fn branch_exists(repo_root: &Path, branch: &str) -> Result<bool, String> {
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

fn resolve_config_path(repo_root: &Path, config_arg: Option<&str>) -> Result<PathBuf, String> {
    match config_arg {
        Some(path) => {
            let parsed = PathBuf::from(path);
            if !parsed.is_absolute() {
                return Err("--config must be an absolute path".to_string());
            }
            Ok(parsed)
        }
        None => Ok(repo_root.join(".nox").join("session.yaml")),
    }
}

fn write_session_state(
    session_root: &Path,
    session_id: &str,
    branch: &str,
    worktree_path: &Path,
    lifecycle_state: &str,
    message: &str,
    steps: &[session_bootstrap::BootstrapStepResult],
    config_path: &Path,
) -> Result<(), String> {
    let state_path = session_root.join("state.json");
    let record = session_state::PersistedSessionState {
        version: Some("v0.10".to_string()),
        session_id: session_id.to_string(),
        branch: branch.to_string(),
        worktree_path: worktree_path.display().to_string(),
        state: lifecycle_state.to_string(),
        message: message.to_string(),
        config_path: Some(config_path.display().to_string()),
        bootstrap_steps: steps
            .iter()
            .map(|step| session_state::PersistedBootstrapStep {
                step_name: step.step_name.to_string(),
                command: step.command.clone(),
                started_at_epoch_ms: step.started_at_epoch_ms,
                finished_at_epoch_ms: step.finished_at_epoch_ms,
                duration_ms: step.duration_ms,
                timed_out: step.timed_out,
                exit_code: step.exit_code,
                message: step.message.clone(),
                stdout_log_path: step.stdout_log_path.display().to_string(),
                stderr_log_path: step.stderr_log_path.display().to_string(),
            })
            .collect(),
    };
    session_state::write_state(&state_path, &record)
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

fn rewrite_state_to_failed(state_doc: &str, reason: &str) -> String {
    let updated_state = replace_first(
        state_doc,
        "\"state\": \"active\"",
        "\"state\": \"failed\"",
    );
    replace_first(
        &updated_state,
        "\"message\": \"session ready for manual work\"",
        &format!("\"message\": \"{}\"", json_escape(reason)),
    )
}

fn replace_first(input: &str, from: &str, to: &str) -> String {
    if let Some(index) = input.find(from) {
        let mut output = String::with_capacity(input.len() - from.len() + to.len());
        output.push_str(&input[..index]);
        output.push_str(to);
        output.push_str(&input[index + from.len()..]);
        output
    } else {
        input.to_string()
    }
}
