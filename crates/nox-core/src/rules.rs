use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Component, Path};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RulesContext {
    pub rules_version: String,
    pub allowed_paths: Vec<String>,
    pub disallowed_paths: Vec<String>,
    pub allowed_commands: Vec<String>,
    pub required_branch_pattern: String,
    pub roles: Vec<String>,
}

impl RulesContext {
    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).unwrap_or(Value::Null)
    }
}

pub fn parse_rules(contents: &str) -> RulesContext {
    let mut rules_version = "v0.2".to_string();
    let mut allowed_paths = Vec::new();
    let mut disallowed_paths = Vec::new();
    let mut allowed_commands = Vec::new();
    let mut required_branch_pattern = "prd/".to_string();
    let mut roles = vec![
        "ARCHITECT".to_string(),
        "PLANNER".to_string(),
        "EXECUTOR".to_string(),
        "REVIEWER".to_string(),
    ];

    for line in contents.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = match line.split_once(':') {
            Some((k, v)) => (k.trim(), v.trim()),
            None => continue,
        };

        match key {
            "rules_version" => rules_version = value.to_string(),
            "allowed_paths" => allowed_paths = split_list(value),
            "disallowed_paths" => disallowed_paths = split_list(value),
            "allowed_commands" => allowed_commands = split_list(value),
            "required_branch_pattern" => required_branch_pattern = value.to_string(),
            "roles" => roles = split_list(value),
            _ => {}
        }
    }

    RulesContext {
        rules_version,
        allowed_paths,
        disallowed_paths,
        allowed_commands,
        required_branch_pattern,
        roles,
    }
}

fn split_list(value: &str) -> Vec<String> {
    value
        .split(',')
        .map(|item| item.trim())
        .filter(|item| !item.is_empty())
        .map(|item| item.to_string())
        .collect()
}

pub fn is_path_allowed(rules: &RulesContext, relative: &str) -> bool {
    if relative.starts_with('/') || relative.starts_with('\\') {
        return false;
    }

    let rel_path = Path::new(relative);
    if rel_path.components().any(|c| matches!(c, Component::ParentDir)) {
        return false;
    }

    let normalized = relative.replace('\\', "/");
    if matches_any(&normalized, &rules.disallowed_paths) {
        return false;
    }

    if rules.allowed_paths.is_empty() {
        return true;
    }

    matches_any(&normalized, &rules.allowed_paths)
}

fn matches_any(path: &str, patterns: &[String]) -> bool {
    patterns.iter().any(|pattern| matches_pattern(path, pattern))
}

fn matches_pattern(path: &str, pattern: &str) -> bool {
    let pattern = pattern.trim();
    if pattern.is_empty() {
        return false;
    }
    if pattern == "*" || pattern == "**" {
        return true;
    }
    if let Some(prefix) = pattern.strip_suffix("/**") {
        return path.starts_with(prefix);
    }
    if let Some(prefix) = pattern.split('*').next() {
        if pattern.contains('*') {
            return path.starts_with(prefix);
        }
    }
    path == pattern
}
