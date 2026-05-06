use std::env;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use clap::{Parser, Subcommand};
use reqwest::Client;
use serde::{Deserialize, Serialize};

mod control_plane;
mod output;
mod pipeline;
#[cfg(test)]
mod pipeline_init_test;
#[cfg(test)]
mod pipeline_reject_spec_test;
mod pipeline_template;
#[path = "session/bootstrap.rs"]
mod session_bootstrap;
#[path = "session/reconcile.rs"]
mod session_reconcile;
#[path = "session/start.rs"]
mod session_start;
#[path = "session/state.rs"]
mod session_state;

#[derive(Parser)]
#[command(name = "nox")]
#[command(version, about = "nox CLI")]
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
    /// Run the bounded env/bootstrap setup wizard for the current repo.
    Wizard {
        /// Absolute repo path. If omitted, repo is inferred from current directory.
        #[arg(long)]
        repo: Option<String>,
    },
    /// Configure the repo-local worktree root used by session start.
    WorktreeRoot {
        /// Worktree root path to persist into .nox/session.yaml. Relative paths resolve from cwd.
        #[arg(long)]
        path: Option<String>,
        /// Remove the repo-local worktree root override and return to configured defaults.
        #[arg(long, default_value_t = false)]
        reset: bool,
        /// Absolute repo path. If omitted, repo is inferred from current directory.
        #[arg(long)]
        repo: Option<String>,
    },
    /// Start, recover, or resume a session worktree.
    ///
    /// Bootstrap defaults:
    /// - If `.nox/session.yaml` is missing, bootstrap runs zero steps.
    /// - Output includes `bootstrap_status=skipped bootstrap_steps=0`.
    /// - Required bootstrap steps fail-fast on first failure.
    ///
    /// Recover/resume contract:
    /// - `--resume` requires `--id` and is valid only for an existing active binding.
    /// - `--recover` requires `--branch` and is valid only for prior inactive branch state.
    ///
    /// Worktree root precedence:
    /// `--worktree-root` > `.nox/session.yaml` > `~/.config/nox/config.toml` > `<repo-parent>/.nox-worktrees/<repo-name>/`.
    Start {
        /// Explicit session id. If omitted, nox generates one.
        #[arg(long)]
        id: Option<String>,
        /// Resume an existing active session id (requires --id).
        #[arg(long, default_value_t = false)]
        resume: bool,
        /// Recover an existing branch with prior inactive session state (requires --branch).
        #[arg(long, default_value_t = false)]
        recover: bool,
        /// Launch a child shell in the created worktree (interactive rich mode only).
        #[arg(long, default_value_t = false)]
        open_shell: bool,
        /// Explicit git branch for the session (can differ from session id).
        #[arg(long)]
        branch: Option<String>,
        /// Absolute repo path. If omitted, repo is inferred from current directory.
        #[arg(long)]
        repo: Option<String>,
        /// Absolute worktree root path override.
        #[arg(long)]
        worktree_root: Option<String>,
        /// Optional session config path. Defaults to <repo>/.nox/session.yaml.
        #[arg(long)]
        config: Option<String>,
    },
    /// Run deterministic readiness diagnostics for a session id.
    ///
    /// Plain output contract:
    /// `check=<...> status=<pass|warn|fail> detail=<...>` in deterministic order.
    ///
    /// Exit semantics:
    /// - all pass -> 0
    /// - warn only -> 0
    /// - any fail -> 1
    Doctor {
        /// Session id to validate.
        #[arg(long)]
        id: String,
        /// Absolute repo path. If omitted, repo is inferred from current directory.
        #[arg(long)]
        repo: Option<String>,
    },
    /// Show session state for one session (`--id`) or list active sessions for repo.
    Status {
        #[arg(long)]
        id: Option<String>,
        #[arg(long)]
        repo: Option<String>,
    },
    /// Print a session worktree path for shell navigation.
    Path {
        /// Session id to resolve.
        #[arg(long)]
        id: Option<String>,
        /// Branch name to resolve to an active session.
        #[arg(long)]
        branch: Option<String>,
        /// Absolute repo path. If omitted, repo is inferred from current directory.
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

enum TimedCommandOutput {
    Completed(Output),
    TimedOut { message: String },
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

const DOCTOR_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DoctorCheckName {
    SessionBinding,
    WorktreePath,
    GitWorktreeIntegrity,
    Toolchain,
    EnvSourceOfTruth,
    EnvMarker,
    StateIntegrity,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DoctorCheckStatus {
    Pass,
    Warn,
    Fail,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DoctorCheck {
    name: DoctorCheckName,
    status: DoctorCheckStatus,
    detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DoctorReport {
    schema_version: u32,
    session_id: String,
    checks: Vec<DoctorCheck>,
}

fn daemon_url() -> String {
    env::var("NOXD_URL").unwrap_or_else(|_| "http://127.0.0.1:7070".to_string())
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    if env::args_os().len() == 2
        && env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("-v"))
    {
        println!("nox {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }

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
            let resp = client.get(format!("{base}/runs/{run_id}")).send().await?;
            let data: StatusResponse = resp.json().await?;
            let finished = data.finished_at.unwrap_or_else(|| "-".to_string());
            println!(
                "status={} started_at={} finished_at={}",
                data.status, data.started_at, finished
            );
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
        Commands::Session { command } => match command {
            SessionCommands::Wizard { repo } => {
                run_session_wizard(repo.as_deref()).map_err(std::io::Error::other)?;
            }
            SessionCommands::WorktreeRoot { path, reset, repo } => {
                run_session_worktree_root(path.as_deref(), reset, repo.as_deref())
                    .map_err(std::io::Error::other)?;
            }
            SessionCommands::Start {
                id,
                resume,
                recover,
                open_shell,
                branch,
                repo,
                worktree_root,
                config,
            } => {
                run_session_start(
                    id.as_deref(),
                    resume,
                    recover,
                    open_shell,
                    branch.as_deref(),
                    repo.as_deref(),
                    worktree_root.as_deref(),
                    config.as_deref(),
                )
                .map_err(std::io::Error::other)?;
            }
            SessionCommands::Status { id, repo } => {
                run_session_status(id.as_deref(), repo.as_deref())
                    .map_err(std::io::Error::other)?;
            }
            SessionCommands::Path { id, branch, repo } => {
                run_session_path(id.as_deref(), branch.as_deref(), repo.as_deref())
                    .map_err(std::io::Error::other)?;
            }
            SessionCommands::Quit {
                id,
                repo,
                delete_branch,
            } => {
                run_session_quit(id.as_deref(), repo.as_deref(), delete_branch)
                    .map_err(std::io::Error::other)?;
            }
            SessionCommands::Doctor { id, repo } => {
                let report =
                    run_session_doctor(&id, repo.as_deref()).map_err(std::io::Error::other)?;
                render_doctor_report(&report);
                if doctor_has_failures(&report) {
                    std::process::exit(1);
                }
            }
        },
    }

    Ok(())
}

fn run_session_wizard(repo_arg: Option<&str>) -> Result<(), String> {
    let repo_root = resolve_repo_root(repo_arg)?;
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut input = stdin.lock();
    let mut output = stdout.lock();
    session_bootstrap::run_env_setup_wizard(&repo_root, &mut input, &mut output)?;
    Ok(())
}

fn run_session_worktree_root(
    path_arg: Option<&str>,
    reset: bool,
    repo_arg: Option<&str>,
) -> Result<(), String> {
    if reset && path_arg.is_some() {
        return Err(
            "session worktree-root blocked: --path and --reset are mutually exclusive".to_string(),
        );
    }

    let repo_root = resolve_repo_root(repo_arg)?;
    let repo_config_path = repo_root.join(".nox").join("session.yaml");
    let global_config_path = resolve_global_nox_config_path()?;
    match (path_arg, reset) {
        (Some(path_arg), false) => {
            let worktree_root = resolve_user_path(path_arg)?;
            session_start::write_repo_config_worktree_root(&repo_config_path, &worktree_root)?;
            println!(
                "{}={} {}={} {}={}",
                output::style::key("configured_worktree_root"),
                output::style::path(&worktree_root.display().to_string()),
                output::style::key("scope"),
                "repo_config",
                output::style::key("config_path"),
                output::style::path(&repo_config_path.display().to_string())
            );
        }
        (None, true) => {
            let removed = session_start::reset_repo_config_worktree_root(&repo_config_path)?;
            let resolved = session_start::resolve_worktree_root(
                &repo_root,
                None,
                &repo_config_path,
                &global_config_path,
            )?;
            println!(
                "{}={} {}={} {}={} {}={}",
                output::style::key("reset_worktree_root"),
                removed,
                output::style::key("worktree_root"),
                output::style::path(&resolved.root_path.display().to_string()),
                output::style::key("worktree_root_source"),
                resolved.source.as_str(),
                output::style::key("config_path"),
                output::style::path(&repo_config_path.display().to_string())
            );
        }
        (None, false) => {
            let resolved = session_start::resolve_worktree_root(
                &repo_root,
                None,
                &repo_config_path,
                &global_config_path,
            )?;
            println!(
                "{}={} {}={} {}={}",
                output::style::key("worktree_root"),
                output::style::path(&resolved.root_path.display().to_string()),
                output::style::key("worktree_root_source"),
                resolved.source.as_str(),
                output::style::key("config_path"),
                output::style::path(&repo_config_path.display().to_string())
            );
        }
        (Some(_), true) => unreachable!("mutually exclusive path/reset checked above"),
    }
    Ok(())
}

fn resolve_user_path(path_arg: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(path_arg);
    if path.is_absolute() {
        return Ok(path);
    }
    let cwd =
        env::current_dir().map_err(|err| format!("failed to resolve current directory: {err}"))?;
    Ok(cwd.join(path))
}

fn run_session_start(
    session_id_arg: Option<&str>,
    resume: bool,
    recover: bool,
    open_shell: bool,
    branch_arg: Option<&str>,
    repo_arg: Option<&str>,
    worktree_root_arg: Option<&str>,
    config_arg: Option<&str>,
) -> Result<(), String> {
    struct ResolverState {
        repo_root: PathBuf,
        session_id: String,
        session_root: PathBuf,
        repo_session_config_path: PathBuf,
        global_config_path: PathBuf,
        branch: String,
        start_decision: session_start::StartDecision,
        _session_start_lock: session_start::SessionStartLock,
    }

    let resolver = run_start_stage("resolver", || {
        session_start::validate_start_flag_contract(session_id_arg, resume, recover, branch_arg)?;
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

        let session_start_lock = session_start::acquire_session_start_lock(&repo_root)?;
        let session_root = repo_root.join(".nox").join("sessions").join(&session_id);
        let branch = session_start::resolve_branch_name(&repo_root, &session_id, branch_arg)?;

        if resume && session_start::should_apply_resume_reconcile(&repo_root, &session_id, &branch)?
        {
            session_reconcile::apply_resume_reconcile(&repo_root, &session_id, &branch)?;
        }

        let start_decision = session_start::enforce_collision_matrix(
            &repo_root,
            &session_id,
            &branch,
            resume,
            recover,
        )?;

        Ok(ResolverState {
            repo_root: repo_root.clone(),
            session_id: session_id.clone(),
            session_root,
            repo_session_config_path: repo_root.join(".nox").join("session.yaml"),
            global_config_path: resolve_global_nox_config_path()?,
            branch,
            start_decision,
            _session_start_lock: session_start_lock,
        })
    })?;

    struct WorktreeState {
        worktree_root: session_start::ResolvedWorktreeRoot,
        worktree_path: PathBuf,
    }

    let worktree = run_start_stage("worktree", || {
        let worktree_root = session_start::resolve_worktree_root(
            &resolver.repo_root,
            worktree_root_arg.map(Path::new),
            &resolver.repo_session_config_path,
            &resolver.global_config_path,
        )?;
        let worktree_path = session_start::canonical_session_worktree_path(
            &worktree_root.root_path,
            &resolver.session_id,
        )?;
        validate_session_state_path(&resolver.repo_root, &resolver.session_id)?;
        validate_worktree_path(&worktree_root.root_path, &worktree_path)?;

        let worktree_plan = session_start::worktree_plan(
            &resolver.repo_root,
            &worktree_path,
            resolver.start_decision.clone(),
        )?;

        if !matches!(
            worktree_plan,
            session_start::WorktreePlan::ReuseExistingWorktree
        ) {
            session_start::preflight_start_before_worktree_mutation(
                &resolver.repo_root,
                &worktree_path,
                &resolver.session_id,
            )?;

            std::fs::create_dir_all(&resolver.session_root).map_err(|err| {
                format!(
                    "failed to create session root '{}': {err}",
                    resolver.session_root.display()
                )
            })?;

            let mut add_cmd = Command::new("git");
            add_cmd
                .arg("-C")
                .arg(&resolver.repo_root)
                .arg("worktree")
                .arg("add");
            match worktree_plan {
                session_start::WorktreePlan::Add(
                    session_start::WorktreeAddMode::UseExistingBranch,
                ) => {
                    add_cmd.arg(&worktree_path).arg(&resolver.branch);
                }
                session_start::WorktreePlan::Add(session_start::WorktreeAddMode::CreateBranch) => {
                    add_cmd.arg("-b").arg(&resolver.branch).arg(&worktree_path);
                }
                session_start::WorktreePlan::ReuseExistingWorktree => unreachable!("guarded above"),
            }

            let add_output = add_cmd
                .output()
                .map_err(|err| format!("failed to run git worktree add: {err}"))?;

            if !add_output.status.success() {
                let stderr = String::from_utf8_lossy(&add_output.stderr)
                    .trim()
                    .to_string();
                return Err(format!(
                    "session start failed: git worktree add returned {}. {}. Remediation: ensure branch/worktree is not active elsewhere and retry.",
                    add_output.status, stderr
                ));
            }
        } else {
            std::fs::create_dir_all(&resolver.session_root).map_err(|err| {
                format!(
                    "failed to create session root '{}': {err}",
                    resolver.session_root.display()
                )
            })?;
        }

        Ok(WorktreeState {
            worktree_root,
            worktree_path,
        })
    })?;

    struct BootstrapPlanState {
        config_path: PathBuf,
        bootstrap_plan: session_bootstrap::BootstrapPlan,
        bootstrap_skipped: bool,
        env_marker_path: PathBuf,
        current_env_marker: session_bootstrap::EnvMarkerSnapshot,
    }

    let bootstrap_plan_state = run_start_stage("bootstrap_plan", || {
        session_bootstrap::validate_toolchain_requirements(&resolver.repo_root)
            .map_err(|err| format!("session start failed: {err}"))?;
        let detected_manager = session_bootstrap::detect_package_manager(&resolver.repo_root)
            .map_err(|err| format!("session start failed: {err}"))?;
        let env_marker_path = resolver.session_root.join("env-state.json");
        let current_env_marker =
            session_bootstrap::compute_env_state_marker(&resolver.repo_root, &detected_manager)?;
        let config_path = resolve_config_path(&resolver.repo_root, config_arg)?;
        let mut bootstrap_plan = match session_bootstrap::load_bootstrap_plan(&config_path) {
            Ok(plan) => plan,
            Err(err) => {
                let msg = format!("bootstrap config load failed: {err}");
                write_session_state(
                    &resolver.session_root,
                    &resolver.session_id,
                    &resolver.branch,
                    &worktree.worktree_path,
                    "failed",
                    &msg,
                    &[],
                    &config_path,
                )?;
                return Err(format!(
                    "session start failed: {}. Remediation: fix session config and rerun `nox session start --id {}`.",
                    msg, resolver.session_id
                ));
            }
        };

        if resume {
            let previous_marker = session_state::read_env_state_marker(&env_marker_path)
                .ok()
                .map(|marker| session_bootstrap::EnvMarkerSnapshot {
                    manager: marker.manager,
                    lockfile_hash: marker.lockfile_hash,
                    toolchain_fingerprint: marker.toolchain_fingerprint,
                });
            let should_rerun = session_bootstrap::should_rerun_dependency_install_on_resume(
                bootstrap_plan.install_strategy,
                previous_marker.as_ref(),
                &current_env_marker,
            );
            if !should_rerun {
                bootstrap_plan.install_strategy = session_bootstrap::InstallStrategy::Never;
            }
        }

        let bootstrap_skipped = bootstrap_plan.secrets_copy.is_none()
            && !session_bootstrap::will_run_dependency_install(
                &worktree.worktree_path,
                &bootstrap_plan,
            );
        Ok(BootstrapPlanState {
            config_path,
            bootstrap_plan,
            bootstrap_skipped,
            env_marker_path,
            current_env_marker,
        })
    })?;

    output::progress::start_stage("bootstrap_run");
    let bootstrap_run_started = Instant::now();
    let bootstrap_result = match session_bootstrap::execute_bootstrap_steps(
        &resolver.session_root,
        &worktree.worktree_path,
        &bootstrap_plan_state.bootstrap_plan,
    ) {
        Ok(result) => result,
        Err(err) => {
            let msg = format!("bootstrap execution failed: {err}");
            write_session_state(
                &resolver.session_root,
                &resolver.session_id,
                &resolver.branch,
                &worktree.worktree_path,
                "failed",
                &msg,
                &[],
                &bootstrap_plan_state.config_path,
            )?;
            output::progress::end_stage(
                "bootstrap_run",
                "failed",
                bootstrap_run_started.elapsed().as_millis() as u64,
            );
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
    } else if bootstrap_plan_state.bootstrap_skipped {
        (
            "active",
            "session ready for manual work (bootstrap skipped: no configured steps)",
        )
    } else {
        ("active", "session ready for manual work")
    };
    let bootstrap_status = if state == "failed" {
        "failed"
    } else if bootstrap_plan_state.bootstrap_skipped {
        "skipped"
    } else {
        "completed"
    };

    write_session_state(
        &resolver.session_root,
        &resolver.session_id,
        &resolver.branch,
        &worktree.worktree_path,
        state,
        message,
        &bootstrap_result.steps,
        &bootstrap_plan_state.config_path,
    )?;
    session_state::write_env_state_marker(
        &bootstrap_plan_state.env_marker_path,
        &session_state::EnvStateMarker {
            manager: bootstrap_plan_state.current_env_marker.manager.clone(),
            lockfile_hash: bootstrap_plan_state
                .current_env_marker
                .lockfile_hash
                .clone(),
            toolchain_fingerprint: bootstrap_plan_state
                .current_env_marker
                .toolchain_fingerprint
                .clone(),
        },
    )?;

    if state == "failed" {
        output::progress::end_stage(
            "bootstrap_run",
            "failed",
            bootstrap_run_started.elapsed().as_millis() as u64,
        );
        let failed_step = bootstrap_result
            .steps
            .iter()
            .find(|step| step.exit_code != 0)
            .expect("failed state has failed step");
        return Err(format!(
            "session start failed: bootstrap step '{}' exited {}. Remediation: fix step command and rerun `nox session start --id {}`.",
            failed_step.step_name, failed_step.exit_code, resolver.session_id
        ));
    }

    output::progress::end_stage(
        "bootstrap_run",
        if bootstrap_plan_state.bootstrap_skipped {
            "skipped"
        } else {
            "done"
        },
        bootstrap_run_started.elapsed().as_millis() as u64,
    );

    println!(
        "{} {}={} {}={} {}={} {}={} {}={} {}={} {}={} {}={} {}={} {}={}",
        output::style::info("session_start"),
        output::style::key("id"),
        output::style::id(&resolver.session_id),
        output::style::key("repo"),
        output::style::path(&resolver.repo_root.display().to_string()),
        output::style::key("branch"),
        output::style::id(&resolver.branch),
        output::style::key("worktree_root"),
        output::style::path(&worktree.worktree_root.root_path.display().to_string()),
        output::style::key("worktree_root_source"),
        format!("{:?}", worktree.worktree_root.source).to_lowercase(),
        output::style::key("worktree"),
        output::style::path(&worktree.worktree_path.display().to_string()),
        output::style::key("config"),
        output::style::path(&bootstrap_plan_state.config_path.display().to_string()),
        output::style::key("state"),
        state,
        output::style::key("bootstrap_status"),
        bootstrap_status,
        output::style::key("bootstrap_steps"),
        bootstrap_result.steps.len()
    );

    if output::mode::is_human_rich() {
        println!(
            "{}",
            session_start::navigation_helper_line_for_session(
                &resolver.session_id,
                &resolver.branch
            )
        );
    }

    match session_start::launch_shell_if_enabled(
        open_shell,
        output::mode::is_human_rich(),
        &worktree.worktree_path,
        &session_start::SystemShellLauncher,
    ) {
        session_start::ShellLaunchOutcome::Failed(message) => {
            eprintln!("{}", session_start::shell_launch_warning(&message));
            println!(
                "{}",
                session_start::shell_launch_fallback_line(&worktree.worktree_path)
            );
        }
        session_start::ShellLaunchOutcome::Skipped
        | session_start::ShellLaunchOutcome::Launched => {}
    }
    Ok(())
}

fn run_start_stage<T, F>(stage: &str, operation: F) -> Result<T, String>
where
    F: FnOnce() -> Result<T, String>,
{
    output::progress::start_stage(stage);
    let started = Instant::now();
    let result = operation();
    let status = if result.is_ok() { "done" } else { "failed" };
    output::progress::end_stage(stage, status, started.elapsed().as_millis() as u64);
    result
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
            let rendered = std::fs::read_to_string(&state_path).map_err(|err| {
                format!(
                    "failed to read state file '{}': {err}",
                    state_path.display()
                )
            })?;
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
        print!(
            "{}",
            output::table::render_session_status_table(&table_rows)
        );
    } else {
        for line in lines {
            println!("{line}");
        }
    }
    Ok(())
}

#[derive(Debug, Clone)]
struct SessionPathCandidate {
    session_id: String,
    branch: String,
    worktree_path: String,
    state: String,
}

fn run_session_path(
    session_id_arg: Option<&str>,
    branch_arg: Option<&str>,
    repo_arg: Option<&str>,
) -> Result<(), String> {
    if session_id_arg.is_some() && branch_arg.is_some() {
        return Err("session path blocked: use only one of --id or --branch".to_string());
    }

    let repo_root = resolve_repo_root(repo_arg)?;
    let candidates = collect_session_path_candidates(&repo_root)?;
    let matches = match (session_id_arg, branch_arg) {
        (Some(session_id), None) => {
            validate_session_id(session_id)?;
            candidates
                .into_iter()
                .filter(|candidate| candidate.session_id == session_id)
                .collect::<Vec<_>>()
        }
        (None, Some(branch)) => candidates
            .into_iter()
            .filter(|candidate| candidate.state == "active" && candidate.branch == branch)
            .collect::<Vec<_>>(),
        (None, None) => candidates
            .into_iter()
            .filter(|candidate| candidate.state == "active")
            .collect::<Vec<_>>(),
        (Some(_), Some(_)) => unreachable!("exclusive args checked above"),
    };

    match matches.len() {
        0 => {
            if let Some(branch) = branch_arg {
                Err(format!(
                    "session path blocked: no active session found for branch '{branch}'. Remediation: run `nox session status` or start a session for that branch."
                ))
            } else if let Some(session_id) = session_id_arg {
                Err(format!(
                    "session path blocked: no session found for id '{session_id}'. Remediation: run `nox session status`."
                ))
            } else {
                Err(
                    "session path blocked: no active session candidates found. Remediation: run `nox session status` or pass --id/--branch."
                        .to_string(),
                )
            }
        }
        1 => {
            let candidate = matches.first().expect("single candidate");
            if candidate.state != "active" {
                return Err(format!(
                    "session path blocked: session '{}' is '{}', not active. Remediation: run `nox session status` or choose an active session.",
                    candidate.session_id, candidate.state
                ));
            }
            let path = render_existing_session_path(candidate)?;
            println!("{path}");
            Ok(())
        }
        _ => Err(format!(
            "session path blocked: ambiguous active session candidates ({}): {}. Remediation: rerun with --id <session_id> or --branch <branch>.",
            matches.len(),
            render_session_path_candidates(&matches)
        )),
    }
}

fn collect_session_path_candidates(repo_root: &Path) -> Result<Vec<SessionPathCandidate>, String> {
    let sessions_root = repo_root.join(".nox").join("sessions");
    if !sessions_root.exists() {
        return Ok(Vec::new());
    }
    let entries = std::fs::read_dir(&sessions_root)
        .map_err(|err| format!("unable to evaluate sessions: {err}"))?;
    let mut candidates = Vec::new();

    for entry in entries {
        let entry = entry.map_err(|err| format!("unable to evaluate sessions: {err}"))?;
        if !entry
            .file_type()
            .map_err(|err| format!("unable to evaluate sessions: {err}"))?
            .is_dir()
        {
            continue;
        }
        let state_path = entry.path().join("state.json");
        if !state_path.exists() {
            continue;
        }
        let state = session_state::read_state(&state_path)?;
        candidates.push(SessionPathCandidate {
            session_id: state.session_id,
            branch: state.branch,
            worktree_path: state.worktree_path,
            state: state.state,
        });
    }

    candidates.sort_by(|left, right| left.session_id.cmp(&right.session_id));
    Ok(candidates)
}

fn render_existing_session_path(candidate: &SessionPathCandidate) -> Result<String, String> {
    let path = PathBuf::from(&candidate.worktree_path);
    if !path.exists() {
        return Err(format!(
            "session path blocked: worktree path '{}' for session '{}' does not exist. Remediation: run `nox session doctor --id {}` or `nox session quit --id {}` to reconcile stale state.",
            candidate.worktree_path, candidate.session_id, candidate.session_id, candidate.session_id
        ));
    }

    let display = path.display().to_string();
    #[cfg(windows)]
    {
        Ok(display.replace('/', "\\"))
    }
    #[cfg(not(windows))]
    {
        Ok(display)
    }
}

fn render_session_path_candidates(candidates: &[SessionPathCandidate]) -> String {
    candidates
        .iter()
        .map(|candidate| {
            format!(
                "{}:{}:{}",
                candidate.session_id, candidate.branch, candidate.worktree_path
            )
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn run_session_doctor(session_id: &str, repo_arg: Option<&str>) -> Result<DoctorReport, String> {
    validate_session_id(session_id)?;
    let (repo_root, repo_inferred) = resolve_repo_root_with_source(repo_arg)?;
    if repo_inferred {
        println!(
            "{}={}",
            output::style::key("inferred_repo"),
            output::style::path(&repo_root.display().to_string())
        );
    }

    let state_path = repo_root
        .join(".nox")
        .join("sessions")
        .join(session_id)
        .join("state.json");
    let state_result = if !state_path.exists() {
        Err(format!(
            "state file missing at '{}'. Remediation: run `nox session start --id {}` first.",
            state_path.display(),
            session_id
        ))
    } else {
        session_state::read_state(&state_path).map_err(|err| {
            format!("{err}. Remediation: restore valid state.json and rerun doctor.")
        })
    };

    let checks = vec![
        evaluate_doctor_session_binding(&repo_root, session_id, state_result.as_ref().ok()),
        evaluate_doctor_worktree_path(state_result.as_ref().ok()),
        evaluate_doctor_git_worktree_integrity(&repo_root, state_result.as_ref().ok()),
        evaluate_doctor_toolchain(&repo_root),
        evaluate_doctor_env_source_of_truth(&repo_root),
        evaluate_doctor_env_marker(&repo_root, session_id),
        evaluate_doctor_state_integrity(state_result),
    ];

    Ok(DoctorReport {
        schema_version: DOCTOR_SCHEMA_VERSION,
        session_id: session_id.to_string(),
        checks,
    })
}

fn evaluate_doctor_session_binding(
    repo_root: &Path,
    session_id: &str,
    state: Option<&session_state::PersistedSessionState>,
) -> DoctorCheck {
    let Some(state) = state else {
        return DoctorCheck {
            name: DoctorCheckName::SessionBinding,
            status: DoctorCheckStatus::Fail,
            detail:
                "session binding unavailable because state integrity failed. Remediation: fix state integrity first."
                    .to_string(),
        };
    };
    if state.session_id != session_id {
        return DoctorCheck {
            name: DoctorCheckName::SessionBinding,
            status: DoctorCheckStatus::Fail,
            detail: format!(
                "session id mismatch in state (expected '{}', found '{}'). Remediation: fix state.json and rerun doctor.",
                session_id, state.session_id
            ),
        };
    }

    match has_other_active_binding(repo_root, session_id, &state.branch) {
        Ok(true) => DoctorCheck {
            name: DoctorCheckName::SessionBinding,
            status: DoctorCheckStatus::Fail,
            detail: format!(
                "branch '{}' is actively bound by another session. Remediation: close conflicting session or choose another branch.",
                state.branch
            ),
        },
        Ok(false) => {
            if state.state == "active" {
                DoctorCheck {
                    name: DoctorCheckName::SessionBinding,
                    status: DoctorCheckStatus::Pass,
                    detail: format!("session is active on branch '{}'", state.branch),
                }
            } else {
                DoctorCheck {
                    name: DoctorCheckName::SessionBinding,
                    status: DoctorCheckStatus::Warn,
                    detail: format!(
                        "session lifecycle state is '{}' (not active). Remediation: start or recover session before running workloads.",
                        state.state
                    ),
                }
            }
        }
        Err(err) => DoctorCheck {
            name: DoctorCheckName::SessionBinding,
            status: DoctorCheckStatus::Fail,
            detail: format!(
                "unable to evaluate session binding: {err}. Remediation: rerun doctor after repository state is readable."
            ),
        },
    }
}

fn evaluate_doctor_worktree_path(
    state: Option<&session_state::PersistedSessionState>,
) -> DoctorCheck {
    let Some(state) = state else {
        return DoctorCheck {
            name: DoctorCheckName::WorktreePath,
            status: DoctorCheckStatus::Fail,
            detail:
                "worktree path unavailable because state integrity failed. Remediation: fix state integrity first."
                    .to_string(),
        };
    };

    let worktree_path = PathBuf::from(&state.worktree_path);
    if !worktree_path.is_absolute() {
        return DoctorCheck {
            name: DoctorCheckName::WorktreePath,
            status: DoctorCheckStatus::Fail,
            detail: format!(
                "worktree path '{}' is not absolute. Remediation: fix state worktree_path and rerun doctor.",
                state.worktree_path
            ),
        };
    }
    if !worktree_path.exists() {
        return DoctorCheck {
            name: DoctorCheckName::WorktreePath,
            status: DoctorCheckStatus::Fail,
            detail: format!(
                "worktree path '{}' is missing. Remediation: recover session or recreate worktree.",
                state.worktree_path
            ),
        };
    }
    DoctorCheck {
        name: DoctorCheckName::WorktreePath,
        status: DoctorCheckStatus::Pass,
        detail: format!("worktree path '{}' is present", state.worktree_path),
    }
}

fn evaluate_doctor_git_worktree_integrity(
    repo_root: &Path,
    state: Option<&session_state::PersistedSessionState>,
) -> DoctorCheck {
    let Some(state) = state else {
        return DoctorCheck {
            name: DoctorCheckName::GitWorktreeIntegrity,
            status: DoctorCheckStatus::Fail,
            detail:
                "git worktree integrity unavailable because state integrity failed. Remediation: fix state integrity first."
                    .to_string(),
        };
    };

    let worktree_path = PathBuf::from(&state.worktree_path);
    if !worktree_path.exists() {
        return DoctorCheck {
            name: DoctorCheckName::GitWorktreeIntegrity,
            status: DoctorCheckStatus::Fail,
            detail: format!(
                "worktree path '{}' is not present in filesystem. Remediation: recover session worktree and rerun doctor.",
                state.worktree_path
            ),
        };
    }
    if !branch_exists(repo_root, &state.branch).unwrap_or(false) {
        return DoctorCheck {
            name: DoctorCheckName::GitWorktreeIntegrity,
            status: DoctorCheckStatus::Fail,
            detail: format!(
                "branch '{}' is missing from repository refs. Remediation: restore branch or recover session.",
                state.branch
            ),
        };
    }

    match resolve_git_worktree_binding(repo_root, &worktree_path) {
        Ok(Some(bound_branch)) => {
            if bound_branch == state.branch {
                DoctorCheck {
                    name: DoctorCheckName::GitWorktreeIntegrity,
                    status: DoctorCheckStatus::Pass,
                    detail: format!(
                        "git worktree is linked and bound to branch '{}'",
                        state.branch
                    ),
                }
            } else {
                DoctorCheck {
                    name: DoctorCheckName::GitWorktreeIntegrity,
                    status: DoctorCheckStatus::Fail,
                    detail: format!(
                        "worktree branch mismatch (expected '{}', found '{}'). Remediation: reconcile session binding or recreate worktree.",
                        state.branch, bound_branch
                    ),
                }
            }
        }
        Ok(None) => DoctorCheck {
            name: DoctorCheckName::GitWorktreeIntegrity,
            status: DoctorCheckStatus::Fail,
            detail:
                "worktree is detached or not listed in git worktree registry. Remediation: reattach/recreate worktree before use."
                    .to_string(),
        },
        Err(err) => DoctorCheck {
            name: DoctorCheckName::GitWorktreeIntegrity,
            status: DoctorCheckStatus::Fail,
            detail: format!(
                "unable to evaluate git worktree integrity: {err}. Remediation: repair git worktree metadata and rerun doctor."
            ),
        },
    }
}

fn evaluate_doctor_toolchain(repo_root: &Path) -> DoctorCheck {
    match session_bootstrap::validate_toolchain_requirements(repo_root) {
        Ok(()) => DoctorCheck {
            name: DoctorCheckName::Toolchain,
            status: DoctorCheckStatus::Pass,
            detail: "toolchain requirements satisfied".to_string(),
        },
        Err(err) => DoctorCheck {
            name: DoctorCheckName::Toolchain,
            status: DoctorCheckStatus::Fail,
            detail: err,
        },
    }
}

fn evaluate_doctor_env_source_of_truth(repo_root: &Path) -> DoctorCheck {
    let manager = match session_bootstrap::detect_package_manager(repo_root) {
        Ok(value) => value,
        Err(err) => {
            return DoctorCheck {
                name: DoctorCheckName::EnvSourceOfTruth,
                status: DoctorCheckStatus::Fail,
                detail: err,
            };
        }
    };
    let config_path = repo_root.join(".nox").join("session.yaml");
    let plan = match session_bootstrap::load_bootstrap_plan(&config_path) {
        Ok(plan) => plan,
        Err(err) => {
            return DoctorCheck {
                name: DoctorCheckName::EnvSourceOfTruth,
                status: DoctorCheckStatus::Fail,
                detail: format!(
                    "bootstrap config load failed: {err}. Remediation: fix .nox/session.yaml and rerun doctor."
                ),
            };
        }
    };

    DoctorCheck {
        name: DoctorCheckName::EnvSourceOfTruth,
        status: DoctorCheckStatus::Pass,
        detail: format!(
            "manager={} install_strategy={}",
            manager,
            doctor_install_strategy_name(plan.install_strategy)
        ),
    }
}

fn evaluate_doctor_env_marker(repo_root: &Path, session_id: &str) -> DoctorCheck {
    let marker_path = repo_root
        .join(".nox")
        .join("sessions")
        .join(session_id)
        .join("env-state.json");
    if !marker_path.exists() {
        return DoctorCheck {
            name: DoctorCheckName::EnvMarker,
            status: DoctorCheckStatus::Warn,
            detail: format!(
                "env marker missing at '{}'. Remediation: run `nox session start --id {} --resume` to regenerate marker.",
                marker_path.display(),
                session_id
            ),
        };
    }

    let marker = match session_state::read_env_state_marker(&marker_path) {
        Ok(value) => value,
        Err(err) => {
            return DoctorCheck {
                name: DoctorCheckName::EnvMarker,
                status: DoctorCheckStatus::Fail,
                detail: format!(
                    "{err}. Remediation: regenerate env marker via `nox session start --id {} --resume`.",
                    session_id
                ),
            };
        }
    };

    let detected_manager = match session_bootstrap::detect_package_manager(repo_root) {
        Ok(value) => value,
        Err(err) => {
            return DoctorCheck {
                name: DoctorCheckName::EnvMarker,
                status: DoctorCheckStatus::Fail,
                detail: err,
            };
        }
    };
    let current = match session_bootstrap::compute_env_state_marker(repo_root, &detected_manager) {
        Ok(value) => value,
        Err(err) => {
            return DoctorCheck {
                name: DoctorCheckName::EnvMarker,
                status: DoctorCheckStatus::Fail,
                detail: format!(
                    "failed to compute current env marker: {err}. Remediation: fix repository env inputs and rerun doctor."
                ),
            };
        }
    };

    if marker.manager != current.manager
        || marker.lockfile_hash != current.lockfile_hash
        || marker.toolchain_fingerprint != current.toolchain_fingerprint
    {
        return DoctorCheck {
            name: DoctorCheckName::EnvMarker,
            status: DoctorCheckStatus::Warn,
            detail:
                "env marker differs from current repository/toolchain fingerprint. Remediation: rerun session start to refresh environment."
                    .to_string(),
        };
    }

    DoctorCheck {
        name: DoctorCheckName::EnvMarker,
        status: DoctorCheckStatus::Pass,
        detail: "env marker is present and matches current repository/toolchain".to_string(),
    }
}

fn evaluate_doctor_state_integrity(
    state_result: Result<session_state::PersistedSessionState, String>,
) -> DoctorCheck {
    match state_result {
        Ok(_) => DoctorCheck {
            name: DoctorCheckName::StateIntegrity,
            status: DoctorCheckStatus::Pass,
            detail: "state.json is readable and valid".to_string(),
        },
        Err(err) => DoctorCheck {
            name: DoctorCheckName::StateIntegrity,
            status: DoctorCheckStatus::Fail,
            detail: err,
        },
    }
}

fn doctor_install_strategy_name(strategy: session_bootstrap::InstallStrategy) -> &'static str {
    match strategy {
        session_bootstrap::InstallStrategy::Never => "never",
        session_bootstrap::InstallStrategy::IfMissing => "if-missing",
        session_bootstrap::InstallStrategy::Always => "always",
    }
}

fn render_doctor_report(report: &DoctorReport) {
    println!("doctor_schema_version={}", report.schema_version);
    println!("session_id={}", report.session_id);
    for check in &report.checks {
        println!(
            "check={} status={} detail={}",
            doctor_check_name_key(check.name),
            doctor_check_status_key(check.status),
            check.detail
        );
    }
}

fn doctor_has_failures(report: &DoctorReport) -> bool {
    report
        .checks
        .iter()
        .any(|check| matches!(check.status, DoctorCheckStatus::Fail))
}

fn doctor_check_name_key(name: DoctorCheckName) -> &'static str {
    match name {
        DoctorCheckName::SessionBinding => "session_binding",
        DoctorCheckName::WorktreePath => "worktree_path",
        DoctorCheckName::GitWorktreeIntegrity => "git_worktree_integrity",
        DoctorCheckName::Toolchain => "toolchain",
        DoctorCheckName::EnvSourceOfTruth => "env_source_of_truth",
        DoctorCheckName::EnvMarker => "env_marker",
        DoctorCheckName::StateIntegrity => "state_integrity",
    }
}

fn doctor_check_status_key(status: DoctorCheckStatus) -> &'static str {
    match status {
        DoctorCheckStatus::Pass => "pass",
        DoctorCheckStatus::Warn => "warn",
        DoctorCheckStatus::Fail => "fail",
    }
}

fn has_other_active_binding(
    repo_root: &Path,
    session_id: &str,
    branch: &str,
) -> Result<bool, String> {
    let sessions_root = repo_root.join(".nox").join("sessions");
    if !sessions_root.exists() {
        return Ok(false);
    }
    for entry in std::fs::read_dir(&sessions_root).map_err(|err| {
        format!(
            "unable to read sessions directory '{}': {err}",
            sessions_root.display()
        )
    })? {
        let entry =
            entry.map_err(|err| format!("unable to read sessions directory entry: {err}"))?;
        if !entry
            .file_type()
            .map_err(|err| format!("unable to read session entry type: {err}"))?
            .is_dir()
        {
            continue;
        }
        let sid = entry.file_name().to_string_lossy().to_string();
        if sid == session_id {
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
        if state.state == "active" && state.branch == branch {
            return Ok(true);
        }
    }
    Ok(false)
}

fn resolve_git_worktree_binding(
    repo_root: &Path,
    worktree_path: &Path,
) -> Result<Option<String>, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo_root)
        .arg("worktree")
        .arg("list")
        .arg("--porcelain")
        .output()
        .map_err(|err| format!("failed to run git worktree list --porcelain: {err}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        return Err(format!("git worktree list --porcelain failed: {stderr}"));
    }

    let expected = normalize_path_key(worktree_path);
    let mut current_worktree: Option<String> = None;
    let mut current_branch: Option<String> = None;
    let mut current_detached = false;

    for line in String::from_utf8_lossy(&output.stdout).lines() {
        if line.is_empty() {
            if current_worktree.as_deref() == Some(expected.as_str()) {
                if current_detached {
                    return Ok(None);
                }
                return Ok(current_branch);
            }
            current_worktree = None;
            current_branch = None;
            current_detached = false;
            continue;
        }
        if let Some(value) = line.strip_prefix("worktree ") {
            current_worktree = Some(normalize_path_key(Path::new(value)));
            continue;
        }
        if let Some(value) = line.strip_prefix("branch refs/heads/") {
            current_branch = Some(value.to_string());
            continue;
        }
        if line == "detached" {
            current_detached = true;
        }
    }

    if current_worktree.as_deref() == Some(expected.as_str()) {
        if current_detached {
            return Ok(None);
        }
        return Ok(current_branch);
    }

    Ok(None)
}

fn normalize_path_key(path: &Path) -> String {
    let normalized = path.display().to_string().replace('\\', "/");
    if cfg!(windows) {
        normalized.to_ascii_lowercase()
    } else {
        normalized
    }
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
    validate_session_state_path(&repo_root, &session_id)?;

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
        let mut remove_cmd = Command::new("git");
        remove_cmd
            .arg("-C")
            .arg(&repo_root)
            .arg("worktree")
            .arg("remove")
            .arg("--force")
            .arg(&worktree_path);
        let remove_result =
            run_command_with_timeout(remove_cmd, git_cleanup_timeout(), "git worktree remove")?;

        match remove_result {
            TimedCommandOutput::Completed(output) if !output.status.success() => {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
                if should_try_filesystem_cleanup_after_git_remove_failure(
                    &stderr,
                    &worktree_path,
                    &session_id,
                ) && worktree_path.exists()
                {
                    if let Err(err) = std::fs::remove_dir_all(&worktree_path) {
                        write_quit_state(
                            &state_path,
                            &session_id,
                            &branch,
                            &worktree_path,
                            "failed",
                            &format!(
                                "session quit failed during cleanup: git worktree remove returned {} and fallback removal failed for '{}': {}. {}",
                                output.status,
                                worktree_path.display(),
                                err,
                                stderr
                            ),
                        )?;
                        return Err(format!(
                            "session quit failed: git worktree remove returned {}. fallback removal failed for '{}': {err}. {}. Remediation: close processes/editors holding files under '{}' and rerun `nox session quit --id {}`.",
                            output.status,
                            worktree_path.display(),
                            stderr,
                            worktree_path.display(),
                            session_id
                        ));
                    }
                    if let Err(err) = prune_git_worktrees(&repo_root) {
                        write_quit_state(
                            &state_path,
                            &session_id,
                            &branch,
                            &worktree_path,
                            "failed",
                            &format!(
                                "session quit failed during cleanup: fallback removed '{}', but git worktree prune failed: {}",
                                worktree_path.display(),
                                err
                            ),
                        )?;
                        return Err(format!(
                            "session quit failed: fallback removed '{}', but git worktree prune failed: {err}. Remediation: run `git -C '{}' worktree prune` before starting new sessions.",
                            worktree_path.display(),
                            repo_root.display()
                        ));
                    }
                    removed_worktree = true;
                } else {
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
            }
            TimedCommandOutput::Completed(_) => {
                removed_worktree = true;
            }
            TimedCommandOutput::TimedOut { message } => {
                if !is_canonical_session_worktree_path(&worktree_path, &session_id) {
                    write_quit_state(
                        &state_path,
                        &session_id,
                        &branch,
                        &worktree_path,
                        "failed",
                        &format!("session quit failed during cleanup: {message}"),
                    )?;
                    return Err(format!(
                        "session quit failed: {message}. Remediation: close processes/editors holding files under '{}' and rerun `nox session quit --id {}`.",
                        worktree_path.display(),
                        session_id
                    ));
                }
                if let Err(err) = std::fs::remove_dir_all(&worktree_path) {
                    write_quit_state(
                        &state_path,
                        &session_id,
                        &branch,
                        &worktree_path,
                        "failed",
                        &format!(
                            "session quit failed during cleanup: {message}; fallback removal failed for '{}': {}",
                            worktree_path.display(), err
                        ),
                    )?;
                    return Err(format!(
                        "session quit failed: {message}; fallback removal failed for '{}': {err}. Remediation: close processes/editors holding files under '{}' and rerun `nox session quit --id {}`.",
                        worktree_path.display(),
                        worktree_path.display(),
                        session_id
                    ));
                }
                if let Err(err) = prune_git_worktrees(&repo_root) {
                    write_quit_state(
                        &state_path,
                        &session_id,
                        &branch,
                        &worktree_path,
                        "failed",
                        &format!(
                            "session quit failed during cleanup: fallback removed '{}', but git worktree prune failed: {}",
                            worktree_path.display(),
                            err
                        ),
                    )?;
                    return Err(format!(
                        "session quit failed: fallback removed '{}', but git worktree prune failed: {err}. Remediation: run `git -C '{}' worktree prune` before starting new sessions.",
                        worktree_path.display(),
                        repo_root.display()
                    ));
                }
                removed_worktree = true;
            }
        }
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
        let mut branch_cmd = Command::new("git");
        branch_cmd
            .arg("-C")
            .arg(&repo_root)
            .arg("branch")
            .arg("-D")
            .arg(&branch);
        let output = match run_command_with_timeout(
            branch_cmd,
            git_cleanup_timeout(),
            "git branch -D",
        )? {
            TimedCommandOutput::Completed(output) => output,
            TimedCommandOutput::TimedOut { message } => {
                write_quit_state(
                    &state_path,
                    &session_id,
                    &branch,
                    &worktree_path,
                    "failed",
                    &format!("session quit failed during cleanup: {message}"),
                )?;
                return Err(format!(
                    "session quit failed: {message}. Remediation: switch off branch '{}' in the repository and rerun `nox session quit --id {}`.",
                    branch, session_id
                ));
            }
        };
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
            write_quit_state(
                &state_path,
                &session_id,
                &branch,
                &worktree_path,
                "failed",
                &format!(
                    "session quit failed during cleanup: git branch -D returned {}. {}",
                    output.status, stderr
                ),
            )?;
            return Err(format!(
                "session quit failed: git branch -D returned {}. {}. Remediation: switch off branch '{}' in the repository and rerun `nox session quit --id {}`.",
                output.status, stderr, branch, session_id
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
    session_state::write_state(state_path, &quit_state).map_err(|err| {
        format!(
            "session quit failed: unable to persist cleanup state for session '{}': {}. Remediation: fix permissions for '{}' and rerun `nox session quit --id {}`.",
            session_id,
            err,
            state_path.display(),
            session_id
        )
    })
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
        None => {
            env::current_dir().map_err(|err| format!("failed to resolve current dir: {err}"))?
        }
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
            return Err(
                "not inside a git repository; provide --repo or run inside repo".to_string(),
            );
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
    Err(
        "failed to generate unique session id after 5 attempts; provide --id explicitly and retry"
            .to_string(),
    )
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

fn validate_session_state_path(repo_root: &Path, session_id: &str) -> Result<(), String> {
    let expected_session_root = repo_root.join(".nox").join("sessions").join(session_id);
    if !expected_session_root.starts_with(repo_root.join(".nox").join("sessions")) {
        return Err("path guard failed: session root escaped repo .nox/sessions".to_string());
    }
    Ok(())
}

fn resolve_global_nox_config_path() -> Result<PathBuf, String> {
    let home = env::var("HOME")
        .ok()
        .or_else(|| env::var("USERPROFILE").ok())
        .ok_or_else(|| {
            "failed to resolve home directory for global config (~/.config/nox/config.toml)"
                .to_string()
        })?;
    Ok(PathBuf::from(home)
        .join(".config")
        .join("nox")
        .join("config.toml"))
}

fn validate_worktree_path(worktree_root: &Path, worktree_path: &Path) -> Result<(), String> {
    session_start::validate_worktree_path_within_root(worktree_root, worktree_path)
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
    Ok(listing
        .lines()
        .any(|line| line.trim_end().ends_with(branch)))
}

fn git_cleanup_timeout() -> Duration {
    Duration::from_secs(15)
}

fn run_command_with_timeout(
    mut command: Command,
    timeout: Duration,
    label: &str,
) -> Result<TimedCommandOutput, String> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("failed to run {label}: {err}"))?;
    let started = Instant::now();

    loop {
        if child
            .try_wait()
            .map_err(|err| format!("failed while waiting for {label}: {err}"))?
            .is_some()
        {
            let output = child
                .wait_with_output()
                .map_err(|err| format!("failed to collect {label} output: {err}"))?;
            return Ok(TimedCommandOutput::Completed(output));
        }

        if started.elapsed() >= timeout {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(TimedCommandOutput::TimedOut {
                message: format!("{label} timed out after {} seconds", timeout.as_secs()),
            });
        }

        std::thread::sleep(Duration::from_millis(50));
    }
}

fn should_try_filesystem_cleanup_after_git_remove_failure(
    stderr: &str,
    worktree_path: &Path,
    session_id: &str,
) -> bool {
    if !is_canonical_session_worktree_path(worktree_path, session_id) {
        return false;
    }
    let lower = stderr.to_ascii_lowercase();
    lower.contains("directory not empty")
        || lower.contains("failed to delete")
        || lower.contains("not a working tree")
}

fn is_canonical_session_worktree_path(worktree_path: &Path, session_id: &str) -> bool {
    let Some(file_name) = worktree_path.file_name().and_then(|name| name.to_str()) else {
        return false;
    };
    if file_name != "worktree" {
        return false;
    }
    worktree_path
        .parent()
        .and_then(|parent| parent.file_name())
        .and_then(|name| name.to_str())
        == Some(session_id)
}

fn prune_git_worktrees(repo_root: &Path) -> Result<(), String> {
    let mut prune_cmd = Command::new("git");
    prune_cmd
        .arg("-C")
        .arg(repo_root)
        .arg("worktree")
        .arg("prune");
    let output =
        match run_command_with_timeout(prune_cmd, git_cleanup_timeout(), "git worktree prune")? {
            TimedCommandOutput::Completed(output) => output,
            TimedCommandOutput::TimedOut { message } => return Err(message),
        };
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    Err(format!(
        "git worktree prune returned {}. {}",
        output.status, stderr
    ))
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
    let updated_state = replace_first(state_doc, "\"state\": \"active\"", "\"state\": \"failed\"");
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
