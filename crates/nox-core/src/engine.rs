use crate::module::{ModuleResult, ModuleStatus};
use crate::process::{DefaultProcessBuilder, ProcessBuilder, ProcessPlan};
use crate::pipeline::{PipelineConfig, PipelineModule};
use crate::report::{RunReport, RunStatus};
use crate::rules;
use crate::tool::ToolContext;
use crate::worktree::create_worktree;
use crate::path_guard;
use std::path::Path;
use serde_json::Value;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("module execution failed for '{module_id}': {message}")]
    ModuleExecution { module_id: String, message: String },
    #[error("failed to write report: {message}")]
    ReportWrite { message: String },
    #[error("rules violation: {message}")]
    RulesViolation { message: String },
}

pub trait ModuleExecutor {
    fn execute(
        &self,
        ctx: &ToolContext,
        module: &PipelineModule,
    ) -> Result<ModuleResult, EngineError>;
}

pub fn execute_pipeline(
    config: &PipelineConfig,
    executor: &dyn ModuleExecutor,
    ctx: &ToolContext,
) -> Result<RunReport, EngineError> {
    let builder = DefaultProcessBuilder;
    let plan = builder.build(config);
    execute_plan(&plan, executor, ctx)
}

pub fn execute_plan(
    plan: &ProcessPlan,
    executor: &dyn ModuleExecutor,
    ctx: &ToolContext,
) -> Result<RunReport, EngineError> {
    let mut report = RunReport::new(ctx.run_id.clone());
    for node in &plan.nodes {
        let module = PipelineModule {
            id: node.id.clone(),
            kind: node.kind.clone(),
            inputs: node.inputs.clone(),
        };

        if let Err(err) = validate_module_writes(ctx, &module) {
            report.status = RunStatus::Failed;
            report.failure = Some(err.to_string());
            report
                .write_to(&ctx.artifacts_dir)
                .map_err(|err| EngineError::ReportWrite {
                    message: err.to_string(),
                })?;
            return Ok(report);
        }

        let result = match executor.execute(ctx, &module) {
            Ok(result) => result,
            Err(err) => {
                report.status = RunStatus::Failed;
                report.failure = Some(err.to_string());
                report
                    .write_to(&ctx.artifacts_dir)
                    .map_err(|err| EngineError::ReportWrite {
                        message: err.to_string(),
                    })?;
                return Ok(report);
            }
        };

        report.execution_order.push(module.id.clone());
        let failed = result.status == ModuleStatus::Failed;
        let failure_message = result.error.as_ref().map(|e| e.message.clone());
        report.results.insert(module.id.clone(), result);
        if failed {
            report.status = RunStatus::Failed;
            report.failure = failure_message;
            report
                .write_to(&ctx.artifacts_dir)
                .map_err(|err| EngineError::ReportWrite {
                    message: err.to_string(),
                })?;
            return Ok(report);
        }
        report
            .write_to(&ctx.artifacts_dir)
            .map_err(|err| EngineError::ReportWrite {
                message: err.to_string(),
            })?;
    }
    Ok(report)
}

pub fn build_tool_context_with_worktree(
    repo_root: &Path,
    run_id: &str,
) -> Result<ToolContext, EngineError> {
    let worktree = create_worktree(repo_root, run_id).map_err(|err| {
        EngineError::ModuleExecution {
            module_id: "worktree".to_string(),
            message: err.to_string(),
        }
    })?;

    let artifacts_dir = repo_root
        .join(".nox")
        .join("runs")
        .join(run_id);

    Ok(ToolContext {
        run_id: run_id.to_string(),
        repo_root: repo_root.to_path_buf(),
        worktree_path: worktree.path,
        artifacts_dir,
        prior_outputs: std::collections::HashMap::new(),
        rules: None,
    })
}

pub fn build_tool_context_no_worktree(
    repo_root: &Path,
    run_id: &str,
) -> Result<ToolContext, EngineError> {
    let artifacts_dir = repo_root
        .join(".nox")
        .join("runs")
        .join(run_id);

    Ok(ToolContext {
        run_id: run_id.to_string(),
        repo_root: repo_root.to_path_buf(),
        worktree_path: repo_root.to_path_buf(),
        artifacts_dir,
        prior_outputs: std::collections::HashMap::new(),
        rules: None,
    })
}

fn validate_module_writes(
    ctx: &ToolContext,
    module: &PipelineModule,
) -> Result<(), EngineError> {
    let rules = match &ctx.rules {
        Some(rules) => rules,
        None => return Ok(()),
    };

    let writes = match module.inputs.get("writes") {
        Some(value) => value.as_array().cloned().unwrap_or_default(),
        None => return Ok(()),
    };

    for entry in writes {
        let path = entry.as_str().unwrap_or_default();
        if path.is_empty() {
            continue;
        }
        if let Err(err) = path_guard::validate_relative(path) {
            return Err(EngineError::RulesViolation {
                message: format!("invalid write path: {}", err.message),
            });
        }
        if !rules::is_path_allowed(rules, path) {
            return Err(EngineError::RulesViolation {
                message: format!("write path not allowed: {path}"),
            });
        }
    }

    Ok(())
}

pub struct NoopModuleExecutor;

impl ModuleExecutor for NoopModuleExecutor {
    fn execute(
        &self,
        _ctx: &ToolContext,
        module: &PipelineModule,
    ) -> Result<ModuleResult, EngineError> {
        Ok(ModuleResult {
            id: module.id.clone(),
            status: ModuleStatus::Succeeded,
            outputs: Value::Null,
            error: None,
        })
    }
}
