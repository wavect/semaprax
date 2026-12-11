use std::path::PathBuf;

use semaprax::{repair, workspace};

use super::temp_dir::TempDir;

#[derive(Clone, Copy)]
pub(super) enum Family {
    V1,
    V2,
    V3,
}

pub(super) struct Fixture {
    pub(super) root: TempDir,
    pub(super) patch: PathBuf,
    pub(super) evidence: PathBuf,
    raw_sources: Vec<(PathBuf, String)>,
}

impl Fixture {
    pub(super) fn new(label: &str, families: &[Family]) -> Self {
        let root = TempDir::new(&format!("workspace-patch-evidence-{label}"));
        let mut entries = Vec::new();
        let mut raw_sources = Vec::new();
        for (index, family) in families.iter().copied().enumerate() {
            let stem = ["alpha", "beta", "gamma", "delta"][index];
            let path = format!("{stem}.spx");
            let module = format!("workspace_evidence.{stem}");
            let source = match family {
                Family::V1 | Family::V2 => canonical(
                    &format!(
                        "module {module}; @id(\"{module}.helper\") fn helper()->i64{{{index}}} @id(\"{module}.main\") fn main()->i64{{helper()}}"
                    ),
                    &path,
                ),
                Family::V3 => canonical(
                    &format!(
                        "module {module}; fn helper(value:i64)->i64{{value+1}} @id(\"{module}.caller\") fn caller(value:i64)->i64{{helper(value)}} @id(\"{module}.main\") fn main()->i64{{caller({index})}}"
                    ),
                    &path,
                ),
            };
            let source_path = root.join(&path);
            std::fs::write(&source_path, &source).unwrap();
            let child_patch = match family {
                Family::V1 => format!(
                    "base {}\nrename {module}.helper to {stem}_answer\n",
                    revision(&source, &path)
                ),
                Family::V2 => format!(
                    "schema semaprax.semantic-patch.v2\nbase {}\nrename {module}.helper to {stem}_answer\nrequire no-new-effects\n",
                    revision(&source, &path)
                ),
                Family::V3 => {
                    let query = repair::DiagnosticRepairQuery::assign_function_id(format!(
                        "auto:{module}.helper"
                    ))
                    .unwrap();
                    let repairs: serde_json::Value =
                        serde_json::from_str(&repair::query(&source_path, &query).unwrap()).unwrap();
                    let preview: serde_json::Value = serde_json::from_str(
                        &repair::instantiate(
                            &source_path,
                            repairs["repair"]["id"].as_str().unwrap(),
                            &repair::PersistentDeclarationId::new(format!("{module}.helper"))
                                .unwrap(),
                        )
                        .unwrap(),
                    )
                    .unwrap();
                    preview["patch"]["source"].as_str().unwrap().to_owned()
                }
            };
            entries.push((path, child_patch));
            raw_sources.push((source_path, source));
        }

        let patch = write_workspace_patch(&root, &entries);
        Self {
            evidence: root.join("evidence.json"),
            root,
            patch,
            raw_sources,
        }
    }

    pub(super) fn assert_raw_sources_unchanged(&self) {
        for (path, expected) in &self.raw_sources {
            assert_eq!(std::fs::read_to_string(path).unwrap(), *expected);
        }
    }
}

pub(super) fn canonical(source: &str, path: &str) -> String {
    semaprax::format::canonical(&semaprax::parse(source, path).unwrap())
}

pub(super) fn revision(source: &str, path: &str) -> String {
    semaprax::graph::revision(&semaprax::parse(source, path).unwrap())
}

pub(super) fn assert_exclusive_lock_available(root: &std::path::Path) {
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(root.join(".semaprax-workspace/LOCK"))
        .unwrap();
    fs2::FileExt::try_lock_exclusive(&lock)
        .expect("a rejected evidence operation must synchronously release LOCK");
    fs2::FileExt::unlock(&lock).unwrap();
}

pub(super) fn write_workspace_patch(
    root: &std::path::Path,
    entries: &[(String, String)],
) -> PathBuf {
    let path_set = root.join("paths.json");
    let files = entries
        .iter()
        .map(|(path, _)| format!("{{\"path\":{}}}", serde_json::to_string(path).unwrap()))
        .collect::<Vec<_>>()
        .join(",");
    std::fs::write(
        &path_set,
        format!("{{\"schema\":\"semaprax.workspace-path-set.v1\",\"files\":[{files}]}}\n"),
    )
    .unwrap();
    let base_revision = workspace::initialize(root, &path_set).unwrap();

    let patch = root.join("change.wspatch");
    let files = entries
        .iter()
        .map(|(path, patch)| {
            format!(
                "{{\"path\":{},\"patch\":{}}}",
                serde_json::to_string(path).unwrap(),
                serde_json::to_string(patch).unwrap()
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    std::fs::write(
        &patch,
        format!(
            "{{\"schema\":\"semaprax.semantic-workspace-patch.v1\",\"base_workspace_revision\":\"{base_revision}\",\"files\":[{files}]}}\n"
        ),
    )
    .unwrap();
    patch
}
