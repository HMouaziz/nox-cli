use std::collections::HashSet;

#[derive(Debug, Clone)]
pub struct Allowlist {
    allowed: HashSet<String>,
}

impl Allowlist {
    pub fn default() -> Self {
        let allowed = ["git", "cargo", "echo", "cmd", "powershell"]
            .into_iter()
            .map(String::from)
            .collect();
        Self { allowed }
    }

    pub fn from_rules(allowed: &[String]) -> Self {
        let allowed = allowed.iter().cloned().collect();
        Self { allowed }
    }

    pub fn is_allowed(&self, command: &str) -> bool {
        self.allowed.contains(command)
    }
}
