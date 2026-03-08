use nox_cli::registry::{load_registry, RegistryError};
use std::fs;

#[test]
fn registry_loads_modules() {
    let temp = tempfile::tempdir().expect("temp dir");
    let registry_path = temp.path().join("registry.toml");
    fs::write(
        &registry_path,
        r#"
        [modules.session]
        path = "session"

        [modules.worktree]
        path = "worktree"
        "#,
    )
    .expect("write registry");

    let registry = load_registry(&registry_path).expect("load registry");
    let names = registry.modules.keys().cloned().collect::<Vec<_>>();
    assert_eq!(names, vec!["session".to_string(), "worktree".to_string()]);
}

#[test]
fn registry_invalid_toml_fails() {
    let temp = tempfile::tempdir().expect("temp dir");
    let registry_path = temp.path().join("registry.toml");
    fs::write(&registry_path, "not = [valid").expect("write registry");

    let err = load_registry(&registry_path).expect_err("invalid toml");
    assert!(matches!(err, RegistryError::RegistryInvalid(_)));
}

#[test]
fn registry_resolves_binary() {
    let temp = tempfile::tempdir().expect("temp dir");
    let module_dir = temp.path().join("session");
    fs::create_dir_all(&module_dir).expect("module dir");

    fs::write(
        module_dir.join("module.toml"),
        r#"
        binary = "bin/nox-session"
        "#,
    )
    .expect("write manifest");

    let bin_path = module_dir.join("bin");
    fs::create_dir_all(&bin_path).expect("bin dir");
    fs::write(bin_path.join("nox-session"), "stub").expect("write binary");

    let manifest =
        nox_cli::registry::load_module_manifest(&module_dir).expect("manifest");
    let resolved =
        nox_cli::registry::resolve_module_binary(&module_dir, &manifest).expect("binary");
    assert!(resolved.ends_with("bin/nox-session"));
}

#[test]
fn registry_missing_module_path_fails() {
    let temp = tempfile::tempdir().expect("temp dir");
    let module_dir = temp.path().join("missing");

    let err = nox_cli::registry::load_module_manifest(&module_dir).expect_err("missing path");
    assert!(matches!(err, RegistryError::ModulePathMissing(_)));
}
