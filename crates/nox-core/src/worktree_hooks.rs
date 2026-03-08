use std::path::PathBuf;

#[derive(Debug, Clone)]
pub enum WorktreeOp {
    Copy { from: PathBuf, to: PathBuf },
    Link { from: PathBuf, to: PathBuf },
}

#[derive(Debug, Clone)]
pub struct WorktreeHookRequest {
    pub session_id: String,
    pub ops: Vec<WorktreeOp>,
}
