use std::process::Command;

use tempfile::TempDir;

fn write_registry_fixture(root: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let registry_dir = root.join(".nox").join("registry");
    let modules_dir = root.join(".nox").join("modules");
    std::fs::create_dir_all(&registry_dir).expect("registry dir");
    std::fs::create_dir_all(&modules_dir).expect("modules dir");
    let registry_path = registry_dir.join("registry.toml");
    (registry_path, modules_dir)
}

fn write_module_fixture(modules_dir: &std::path::Path, module: &str) -> std::path::PathBuf {
    let module_dir = modules_dir.join(module);
    std::fs::create_dir_all(&module_dir).expect("module dir");
    let manifest = module_dir.join("module.toml");
    std::fs::write(&manifest, "binary = \"bin/mock-module.cmd\"").expect("manifest");
    let bin_dir = module_dir.join("bin");
    std::fs::create_dir_all(&bin_dir).expect("bin dir");
    let bin = bin_dir.join("mock-module.cmd");
    std::fs::write(
        &bin,
        "@echo off\r\n\
echo {\"type\":\"log\",\"level\":\"info\",\"msg\":\"ok\",\"ts\":\"0\"}\r\n\
echo {\"type\":\"result\",\"ok\":true,\"output\":null,\"error\":null,\"ts\":\"0\"}\r\n",
    )
    .expect("write mock module");
    bin
}

fn write_registry_contents(
    registry_path: &std::path::Path,
    module: &str,
    module_dir: &std::path::Path,
) {
    let path = module_dir
        .to_string_lossy()
        .replace('\\', "/");
    let contents = format!(
        "[modules]\n{module} = {{ path = \"{path}\" }}\n"
    );
    std::fs::write(registry_path, contents).expect("write registry");
}

#[test]
fn cli_version_prints() {
    let bin = env!("CARGO_BIN_EXE_nox");
    let output = Command::new(bin)
        .arg("--version")
        .output()
        .expect("run nox");

    assert!(output.status.success());

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("nox "));
    assert!(stdout.contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn cli_init_writes_pipeline() {
    let bin = env!("CARGO_BIN_EXE_nox");
    let temp = TempDir::new().expect("temp dir");
    let output = Command::new(bin)
        .arg("init")
        .current_dir(temp.path())
        .output()
        .expect("run nox init");

    assert!(output.status.success());

    let pipeline_path = temp.path().join("pipeline.yaml");
    let contents = std::fs::read_to_string(&pipeline_path).expect("pipeline exists");
    assert!(contents.contains("version: \"v0.3\""));
    assert!(contents.contains("steps: []"));
}

#[test]
fn cli_dispatch_routes_module() {
    let bin = env!("CARGO_BIN_EXE_nox");
    let temp_home = TempDir::new().expect("temp home");
    let (registry_path, modules_dir) = write_registry_fixture(temp_home.path());
    let module = "session";
    let module_dir = modules_dir.join(module);
    let _bin_path = write_module_fixture(&modules_dir, module);
    write_registry_contents(&registry_path, module, &module_dir);

    let output = Command::new(bin)
        .arg("session")
        .arg("create")
        .env("USERPROFILE", temp_home.path())
        .env("HOME", temp_home.path())
        .output()
        .expect("run nox dispatch");

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        panic!("dispatch failed: {stderr}");
    }
}
