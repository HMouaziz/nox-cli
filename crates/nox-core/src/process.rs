use crate::pipeline::PipelineConfig;

#[derive(Debug, Clone)]
pub struct ToolNode {
    pub id: String,
    pub kind: String,
    pub inputs: serde_json::Value,
}

#[derive(Debug, Clone)]
pub struct ProcessPlan {
    pub nodes: Vec<ToolNode>,
}

pub trait ProcessBuilder {
    fn build(&self, config: &PipelineConfig) -> ProcessPlan;
}

pub struct DefaultProcessBuilder;

impl ProcessBuilder for DefaultProcessBuilder {
    fn build(&self, config: &PipelineConfig) -> ProcessPlan {
        let nodes = config
            .modules
            .iter()
            .map(|module| ToolNode {
                id: module.id.clone(),
                kind: module.kind.clone(),
                inputs: module.inputs.clone(),
            })
            .collect();

        ProcessPlan { nodes }
    }
}
