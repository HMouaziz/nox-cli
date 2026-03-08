use std::path::Path;

use nox_core::adapter::SpecAdapter;
use nox_core::spec::Spec;
use nox_core::spec_error::{SpecError, SpecErrorCode};

struct DummyAdapter;

impl SpecAdapter for DummyAdapter {
    fn load(&self, _path: &Path) -> Result<Spec, SpecError> {
        Err(SpecError::new(
            SpecErrorCode::ParseError,
            "dummy adapter",
        ))
    }
}

#[test]
fn adapter_trait_compiles() {
    let adapter = DummyAdapter;
    let err = adapter
        .load(Path::new("does-not-matter.yml"))
        .expect_err("dummy error");
    assert_eq!(err.code, SpecErrorCode::ParseError);
}

#[test]
fn yaml_adapter_loads_example() {
    let repo_root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crate dir")
        .parent()
        .expect("repo root");
    let path = repo_root.join("specs").join("v0").join("example.yml");
    let adapter = nox_core::adapter::YamlSpecAdapter;
    let spec = adapter.load(&path).expect("yaml adapter loads");
    assert_eq!(spec.version, 0);
}
