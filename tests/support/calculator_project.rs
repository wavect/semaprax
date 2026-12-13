use super::temp_dir::TempDir;

pub(super) const PATHS: [&str; 4] = [
    "semaprax.toml",
    "src/app.spx",
    "src/core.spx",
    "src/tests.spx",
];

pub(crate) fn calculator(label: &str) -> TempDir {
    let root = TempDir::new(label);
    std::fs::create_dir(root.join("src")).unwrap();
    let example =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/calculator-project");
    for relative in PATHS {
        std::fs::copy(example.join(relative), root.join(relative)).unwrap();
    }
    root
}
