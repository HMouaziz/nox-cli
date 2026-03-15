use std::io::IsTerminal;
use std::sync::OnceLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    HumanRich,
    PlainDeterministic,
}

static OUTPUT_MODE: OnceLock<OutputMode> = OnceLock::new();

pub fn resolve_mode(is_tty: bool, plain: bool, no_color: bool) -> OutputMode {
    if plain || no_color || !is_tty {
        OutputMode::PlainDeterministic
    } else {
        OutputMode::HumanRich
    }
}

pub fn configure(plain: bool, no_color: bool) {
    let is_tty = std::io::stdout().is_terminal();
    let mode = resolve_mode(is_tty, plain, no_color);
    let _ = OUTPUT_MODE.set(mode);
}

pub fn current() -> OutputMode {
    *OUTPUT_MODE.get_or_init(|| {
        resolve_mode(std::io::stdout().is_terminal(), false, false)
    })
}

pub fn is_human_rich() -> bool {
    current() == OutputMode::HumanRich
}
