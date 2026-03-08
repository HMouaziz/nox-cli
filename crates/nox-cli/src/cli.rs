use std::io::{self, Write};
use std::path::PathBuf;

use nox_cli::dispatch;
use nox_cli::protocol::{CommandEnvelope, CommandSource};
use nox_cli::registry;
use std::time::{SystemTime, UNIX_EPOCH};
use nox_cli::init;

pub fn run(args: &[String]) -> i32 {
    if args.iter().any(|arg| arg == "--version") {
        print_version();
        return 0;
    }

    if let Some((command, _rest)) = args.split_first() {
        if command == "init" {
            let cwd = match std::env::current_dir() {
                Ok(path) => path,
                Err(err) => {
                    let _ = writeln!(io::stderr(), "init failed: {err}");
                    return 2;
                }
            };
            return match init::write_pipeline_stub(&cwd) {
                Ok(_path) => 0,
                Err(err) => {
                    let _ = writeln!(io::stderr(), "init failed: {err:?}");
                    2
                }
            };
        }

        if let Some((module, module_args)) = args.split_first() {
            if module_args.is_empty() {
                let _ = writeln!(io::stderr(), "unknown command");
                return 2;
            }
            return dispatch_module_command(module, module_args);
        }
    }

    let _ = writeln!(io::stderr(), "unknown command");
    2
}

fn print_version() {
    println!("nox {}", env!("CARGO_PKG_VERSION"));
}

fn dispatch_module_command(module: &str, module_args: &[String]) -> i32 {
    let registry_path = match registry_path() {
        Ok(path) => path,
        Err(err) => {
            let _ = writeln!(io::stderr(), "registry path error: {err}");
            return 3;
        }
    };

    let registry = match registry::load_registry(&registry_path) {
        Ok(value) => value,
        Err(err) => {
            let _ = writeln!(io::stderr(), "registry error: {err}");
            return 3;
        }
    };

    let module_entry = match registry.modules.get(module) {
        Some(value) => value,
        None => {
            let _ = writeln!(io::stderr(), "module not found: {module}");
            return 3;
        }
    };

    let module_dir = expand_module_path(&module_entry.path);
    let manifest = match registry::load_module_manifest(&module_dir) {
        Ok(value) => value,
        Err(err) => {
            let _ = writeln!(io::stderr(), "module manifest error: {err}");
            return 3;
        }
    };

    let binary = match registry::resolve_module_binary(&module_dir, &manifest) {
        Ok(value) => value,
        Err(err) => {
            let _ = writeln!(io::stderr(), "module binary error: {err}");
            return 3;
        }
    };

    let (command, args) = match module_args.split_first() {
        Some((cmd, rest)) => (cmd.clone(), rest.to_vec()),
        None => {
            let _ = writeln!(io::stderr(), "missing command");
            return 2;
        }
    };

    let envelope = build_envelope(module, &command);

    match dispatch::dispatch_module(&binary, &args, &envelope) {
        Ok(_result) => 0,
        Err(err) => {
            let _ = writeln!(io::stderr(), "dispatch error: {err}");
            2
        }
    }
}

fn build_envelope(module: &str, command: &str) -> CommandEnvelope {
    CommandEnvelope {
        v: "1".to_string(),
        id: new_id(),
        name: format!("{module}.{command}"),
        ts: now_iso8601(),
        source: CommandSource {
            kind: "cli".to_string(),
            session_id: None,
            user_id: None,
        },
        scope: None,
        mode: None,
        dedupe: None,
        authz: None,
        input: None,
    }
}

fn registry_path() -> io::Result<PathBuf> {
    let home = std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "home not set"))?;
    Ok(PathBuf::from(home)
        .join(".nox")
        .join("registry")
        .join("registry.toml"))
}

fn expand_module_path(path: &str) -> PathBuf {
    if let Some(stripped) = path.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(stripped);
        }
    }
    PathBuf::from(path)
}

fn now_iso8601() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!("{:010}.{:03}Z", now.as_secs(), now.subsec_millis())
}

fn new_id() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    format!("nox-{}-{}", now.as_secs(), now.subsec_nanos())
}
