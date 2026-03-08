use std::path::{Path, PathBuf};

use nox_core::report::{
    ReportErrorV04, RunReportV04, RunStatusV04, StepReportV04, StepStatusV04,
};

use crate::run_manager::{RunState, StepResult};

#[derive(Debug)]
pub enum ReportWriteError {
    Io(std::io::Error),
}

impl From<std::io::Error> for ReportWriteError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

impl std::fmt::Display for ReportWriteError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for ReportWriteError {}

pub fn write_report_for_run(
    run_id: &str,
    state: RunState,
    started_at: &str,
    ended_at: &str,
    config_path: &str,
    step_results: &[StepResult],
) -> Result<PathBuf, ReportWriteError> {
    let repo_root = repo_root_from_config(config_path)?;
    let steps = build_steps(config_path, step_results)?;
    let report = RunReportV04 {
        run_id: run_id.to_string(),
        status: map_run_status(state),
        started_at: started_at.to_string(),
        ended_at: ended_at.to_string(),
        steps,
    };

    report.write_to(&repo_root)?;
    Ok(RunReportV04::path_for_run(&repo_root, run_id))
}

fn repo_root_from_config(config_path: &str) -> Result<PathBuf, ReportWriteError> {
    let raw = Path::new(config_path);
    let full = if raw.is_absolute() {
        raw.to_path_buf()
    } else {
        std::env::current_dir()?.join(raw)
    };
    Ok(full
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf())
}

fn build_steps(
    config_path: &str,
    step_results: &[StepResult],
) -> Result<Vec<StepReportV04>, ReportWriteError> {
    let steps = load_steps(config_path)?;
    let mut reports = Vec::with_capacity(steps.len());

    for step in steps {
        let result = step_results.iter().find(|res| res.id == step.id);
        let (status, outputs, error) = match result {
            Some(res) => (
                map_result_status(&res.result.status),
                outputs_object(&res.result.outputs),
                error_for_result(&res.result),
            ),
            None => (StepStatusV04::Skipped, Default::default(), None),
        };

        reports.push(StepReportV04 {
            id: step.id,
            kind: step.uses,
            status,
            outputs,
            error,
        });
    }

    Ok(reports)
}

fn map_run_status(state: RunState) -> RunStatusV04 {
    match state {
        RunState::Succeeded => RunStatusV04::Succeeded,
        RunState::Failed => RunStatusV04::Failed,
        RunState::Stopped => RunStatusV04::Failed,
        RunState::Queued | RunState::Running => RunStatusV04::Failed,
    }
}

fn map_result_status(status: &nox_core::module_runner::ModuleRunStatus) -> StepStatusV04 {
    match status {
        nox_core::module_runner::ModuleRunStatus::Succeeded => StepStatusV04::Succeeded,
        nox_core::module_runner::ModuleRunStatus::Failed => StepStatusV04::Failed,
    }
}

fn error_for_result(result: &nox_core::module_runner::ModuleRunResult) -> Option<ReportErrorV04> {
    if result.status == nox_core::module_runner::ModuleRunStatus::Failed {
        return Some(ReportErrorV04 {
            code: "module_failed".to_string(),
            message: result.error.clone().unwrap_or_else(|| "module failed".to_string()),
        });
    }
    None
}

fn outputs_object(
    outputs: &serde_json::Value,
) -> serde_json::Map<String, serde_json::Value> {
    match outputs {
        serde_json::Value::Object(map) => map.clone(),
        _ => serde_json::Map::new(),
    }
}

fn load_steps(
    config_path: &str,
) -> Result<Vec<nox_core::pipeline_v03::PipelineStep>, ReportWriteError> {
    let data = std::fs::read_to_string(config_path)?;
    let config: nox_core::pipeline_v03::PipelineConfigV03 =
        serde_yaml::from_str(&data).map_err(|err| {
            ReportWriteError::Io(std::io::Error::new(std::io::ErrorKind::Other, err))
        })?;
    nox_core::pipeline_v03::validate_v03(&config).map_err(|err| {
        ReportWriteError::Io(std::io::Error::new(std::io::ErrorKind::Other, err))
    })?;
    Ok(config.steps)
}
