use crate::output::{mode, style};

pub fn start(scope: &str, unit: &str) {
    if mode::is_human_rich() {
        println!(
            "[{}] {} {}",
            style::key(scope),
            style::id(unit),
            style::info("running...")
        );
    } else {
        println!(
            "scope={} unit={} status=running duration_ms=0",
            scope, unit
        );
    }
}

pub fn end(scope: &str, unit: &str, status: &str, duration_ms: u128) {
    if mode::is_human_rich() {
        println!(
            "[{}] {} {} {}={}ms",
            style::key(scope),
            style::id(unit),
            style_for_status(status, status),
            style::key("duration"),
            duration_ms
        );
    } else {
        println!(
            "scope={} unit={} status={} duration_ms={}",
            scope, unit, status, duration_ms
        );
    }
}

fn style_for_status(status: &str, text: &str) -> String {
    match status {
        "done" => style::success(text),
        "failed" | "timed_out" => style::warn(text),
        _ => style::info(text),
    }
}
