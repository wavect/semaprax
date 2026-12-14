//! Decode the public envelope independently of the compiler's package reader.
use crate::owned_npm_publication::{artifact_bytes, artifact_rows, ARTIFACTS};
use crate::temp_dir::TempDir;
use semaprax::project::ProjectNpmBuild;

pub fn artifacts(build: &ProjectNpmBuild) -> Vec<(String, Vec<u8>)> {
    let envelope = serde_json::from_str(build.envelope()).unwrap();
    decode(&envelope)
}

pub fn decode(envelope: &serde_json::Value) -> Vec<(String, Vec<u8>)> {
    artifact_rows(envelope)
        .iter()
        .zip(ARTIFACTS)
        .map(|(row, expected)| {
            assert_eq!(row["path"], expected);
            (expected.to_owned(), artifact_bytes(row))
        })
        .collect()
}

pub fn text<'a>(package: &'a [(String, Vec<u8>)], name: &str) -> &'a str {
    let (_, bytes) = package
        .iter()
        .find(|(path, _)| path == name)
        .unwrap_or_else(|| panic!("missing npm artifact {name}"));
    std::str::from_utf8(bytes).unwrap()
}

pub fn install(label: &str, package: Vec<(String, Vec<u8>)>) -> TempDir {
    let directory = TempDir::new(label);
    for (path, bytes) in package {
        std::fs::write(directory.join(path), bytes).unwrap();
    }
    directory
}
