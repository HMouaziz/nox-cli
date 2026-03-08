use std::collections::HashMap;
use std::{env, fs};

use axum::{extract::Path, extract::State, http::StatusCode, Json};
use serde::{Deserialize, Serialize};

use crate::run_manager::{RunManager, RunState};

#[derive(Debug, Clone)]
pub struct AppState {
    pub run_manager: RunManager,
}

#[derive(Debug, Deserialize)]
pub struct RunRequest {
    pub config_path: String,
}

#[derive(Debug, Serialize)]
pub struct RunResponse {
    pub run_id: String,
}

#[derive(Debug, Serialize)]
pub struct RunStatusResponse {
    pub run_id: String,
    pub status: String,
    pub started_at: String,
    pub finished_at: Option<String>,
}

pub async fn post_runs(
    State(state): State<AppState>,
    Json(req): Json<RunRequest>,
) -> Result<Json<RunResponse>, StatusCode> {
    let run_id = state.run_manager.start_run(req.config_path);

    Ok(Json(RunResponse { run_id }))
}

#[derive(Debug, Serialize)]
pub struct StopResponse {
    pub run_id: String,
    pub status: String,
}

pub async fn get_run(
    State(state): State<AppState>,
    Path(run_id): Path<String>,
) -> Result<Json<RunStatusResponse>, StatusCode> {
    let status = state
        .run_manager
        .get_run(&run_id)
        .ok_or(StatusCode::NOT_FOUND)?;

    Ok(Json(RunStatusResponse {
        run_id,
        status: run_state_to_string(status.state),
        started_at: status.started_at.clone(),
        finished_at: status.finished_at.clone(),
    }))
}

pub async fn post_run_stop(
    State(state): State<AppState>,
    Path(run_id): Path<String>,
) -> Result<Json<StopResponse>, StatusCode> {
    let status = state
        .run_manager
        .stop_run(&run_id)
        .ok_or(StatusCode::NOT_FOUND)?;

    Ok(Json(StopResponse {
        run_id,
        status: run_state_to_string(status.state),
    }))
}

#[derive(Debug, Serialize)]
pub struct RunLogsResponse {
    pub run_id: String,
    pub logs: HashMap<String, String>,
}

pub async fn get_run_logs(
    Path(run_id): Path<String>,
) -> Result<Json<RunLogsResponse>, StatusCode> {
    let root = env::current_dir().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let logs_dir = root
        .join(".nox")
        .join("runs")
        .join(&run_id)
        .join("logs");

    if !logs_dir.exists() {
        return Err(StatusCode::NOT_FOUND);
    }

    let mut logs = HashMap::new();
    for entry in fs::read_dir(&logs_dir).map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)? {
        let entry = entry.map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
        let path = entry.path();
        if path.is_file() {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("unknown")
                .to_string();
            let contents = fs::read_to_string(&path)
                .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
            logs.insert(name, contents);
        }
    }

    Ok(Json(RunLogsResponse { run_id, logs }))
}

pub async fn get_run_diff(Path(run_id): Path<String>) -> Result<String, StatusCode> {
    let root = env::current_dir().map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    let worktree_path = root
        .join(".nox")
        .join("runs")
        .join(&run_id)
        .join("worktree");

    let diff = nox_core::diff::get_diff(&worktree_path)
        .map_err(|_| StatusCode::INTERNAL_SERVER_ERROR)?;
    Ok(diff)
}

fn run_state_to_string(state: RunState) -> String {
    match state {
        RunState::Queued => "queued",
        RunState::Running => "running",
        RunState::Succeeded => "succeeded",
        RunState::Failed => "failed",
        RunState::Stopped => "stopped",
    }
    .to_string()
}
