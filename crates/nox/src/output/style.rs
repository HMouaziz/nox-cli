use crate::output::mode;
use owo_colors::OwoColorize;

fn render(value: &str, paint: impl FnOnce(&str) -> String) -> String {
    if mode::is_human_rich() {
        paint(value)
    } else {
        value.to_string()
    }
}

pub fn info(value: &str) -> String {
    render(value, |v| v.blue().to_string())
}

pub fn warn(value: &str) -> String {
    render(value, |v| v.yellow().to_string())
}

pub fn error(value: &str) -> String {
    render(value, |v| v.red().bold().to_string())
}

pub fn success(value: &str) -> String {
    render(value, |v| v.green().to_string())
}

pub fn key(value: &str) -> String {
    render(value, |v| v.bold().to_string())
}

pub fn path(value: &str) -> String {
    render(value, |v| v.cyan().to_string())
}

pub fn id(value: &str) -> String {
    render(value, |v| v.magenta().to_string())
}
