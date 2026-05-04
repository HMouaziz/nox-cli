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
        println!("scope={} unit={} status=running duration_ms=0", scope, unit);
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

pub fn start_stage(stage: &str) {
    if mode::is_human_rich() {
        println!(
            "{} {}={} {}={} {}={}",
            style::info("session_start_activity"),
            style::key("stage"),
            stage,
            style::key("status"),
            "running",
            style::key("duration_ms"),
            0
        );
    } else {
        println!("{}", format_start_activity_plain_line(stage, "running", 0));
    }
}

pub fn end_stage(stage: &str, status: &str, duration_ms: u64) {
    if mode::is_human_rich() {
        println!(
            "{} {}={} {}={} {}={}",
            style_for_status(status, "session_start_activity"),
            style::key("stage"),
            stage,
            style::key("status"),
            status,
            style::key("duration_ms"),
            duration_ms
        );
    } else {
        println!(
            "{}",
            format_start_activity_plain_line(stage, status, duration_ms)
        );
    }
}

pub fn format_start_activity_plain_line(stage: &str, status: &str, duration_ms: u64) -> String {
    let normalized_duration = if status == "running" { 0 } else { duration_ms };
    format!(
        "stage={} status={} duration_ms={}",
        stage, status, normalized_duration
    )
}

fn style_for_status(status: &str, text: &str) -> String {
    match status {
        "done" => style::success(text),
        "failed" | "timed_out" => style::warn(text),
        _ => style::info(text),
    }
}
