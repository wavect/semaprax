//! Each test owns a fresh project root through its final assertion.
#[path = "../../tests/support/temp_dir.rs"]
mod temp_dir;
pub(super) use temp_dir::TempDir;

pub(super) fn calculator(label: &str) -> TempDir {
    let root = TempDir::new(label);
    std::fs::create_dir(root.join("src")).unwrap();
    let example =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project");
    for relative in [
        "semaprax.toml",
        "src/app.spx",
        "src/core.spx",
        "src/tests.spx",
    ] {
        std::fs::copy(example.join(relative), root.join(relative)).unwrap();
    }
    root
}
