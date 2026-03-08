use crate::module::ModuleResults;
use serde::{Deserialize, Serialize};
use serde_json::Map;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunStatus {
    Succeeded,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunReport {
    pub run_id: String,
    pub status: RunStatus,
    pub results: ModuleResults,
    pub execution_order: Vec<String>,
    pub failure: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunStatusV03 {
    Succeeded,
    Failed,
    Stopped,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepStatusV03 {
    Succeeded,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportErrorV03 {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepReportV03 {
    pub id: String,
    pub kind: String,
    pub status: StepStatusV03,
    pub outputs: Map<String, serde_json::Value>,
    pub error: Option<ReportErrorV03>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunReportV03 {
    pub run_id: String,
    pub status: RunStatusV03,
    pub started_at: String,
    pub ended_at: String,
    pub modules: Vec<StepReportV03>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunStatusV04 {
    Succeeded,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepStatusV04 {
    Succeeded,
    Failed,
    Skipped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReportErrorV04 {
    pub code: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StepReportV04 {
    pub id: String,
    pub kind: String,
    pub status: StepStatusV04,
    pub outputs: Map<String, serde_json::Value>,
    pub error: Option<ReportErrorV04>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RunReportV04 {
    pub run_id: String,
    pub status: RunStatusV04,
    pub started_at: String,
    pub ended_at: String,
    pub steps: Vec<StepReportV04>,
}

impl RunReport {
    pub fn new(run_id: impl Into<String>) -> Self {
        Self {
            run_id: run_id.into(),
            status: RunStatus::Succeeded,
            results: ModuleResults::new(),
            execution_order: Vec::new(),
            failure: None,
        }
    }

    pub fn path_for_run(artifacts_dir: &Path) -> PathBuf {
        artifacts_dir.join("report.json")
    }

    pub fn write_to(&self, artifacts_dir: &Path) -> Result<(), std::io::Error> {
        if !artifacts_dir.exists() {
            fs::create_dir_all(artifacts_dir)?;
        }

        let path = Self::path_for_run(artifacts_dir);
        let tmp_path = artifacts_dir.join("report.json.tmp");
        let data = serde_json::to_vec_pretty(self)?;
        fs::write(&tmp_path, data)?;

        if path.exists() {
            let _ = fs::remove_file(&path);
        }
        fs::rename(&tmp_path, &path)?;
        Ok(())
    }
}

impl RunReportV03 {
    pub fn path_for_run(repo_root: &Path, run_id: &str) -> PathBuf {
        repo_root
            .join(".nox")
            .join("runs")
            .join(run_id)
            .join("report.json")
    }

    pub fn write_to(&self, repo_root: &Path) -> Result<(), std::io::Error> {
        let path = Self::path_for_run(repo_root, &self.run_id);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let tmp_path = path.with_extension("json.tmp");
        let data = serde_json::to_vec_pretty(self)?;
        fs::write(&tmp_path, data)?;
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
        fs::rename(&tmp_path, &path)?;
        Ok(())
    }
}

impl RunReportV04 {
    pub fn path_for_run(repo_root: &Path, run_id: &str) -> PathBuf {
        repo_root
            .join(".nox")
            .join("runs")
            .join(run_id)
            .join("report.json")
    }

    pub fn write_to(&self, repo_root: &Path) -> Result<(), std::io::Error> {
        let path = Self::path_for_run(repo_root, &self.run_id);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }

        let tmp_path = path.with_extension("json.tmp");
        let data = serde_json::to_vec_pretty(self)?;
        fs::write(&tmp_path, data)?;
        if path.exists() {
            let _ = fs::remove_file(&path);
        }
        fs::rename(&tmp_path, &path)?;
        Ok(())
    }
}
