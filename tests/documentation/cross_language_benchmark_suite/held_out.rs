//! Shared setup for held-out candidates tested with all three local toolchains.
use super::{copy_fixture_tree, root, runner, write_json, Path, PathBuf, SUITE};

pub(super) struct HeldOutTask {
    pub(super) source: &'static str,
    pub(super) category: &'static str,
    pub(super) summary: &'static str,
}

impl HeldOutTask {
    pub(super) fn copy_to(&self, directory: &Path) -> PathBuf {
        let source = root().join(SUITE).join("tasks").join(self.source);
        let task = directory.join("task");
        for language in ["rust", "typescript", "semaprax"] {
            copy_fixture_tree(
                &source.join(format!("public/{language}")),
                &task.join(format!("public/{language}")),
            );
            copy_fixture_tree(
                &source.join(format!("hidden/{language}")),
                &task.join(format!("hidden/{language}")),
            );
        }
        std::fs::copy(source.join("EQUIVALENCE.md"), task.join("EQUIVALENCE.md")).unwrap();
        task
    }

    pub(super) fn run_all_ports(
        &self,
        directory: &Path,
        id: &str,
    ) -> (std::process::Output, PathBuf) {
        let tasks = serde_json::json!({
            "schema": "benchmark.cross_language.tasks.v1",
            "tasks": [{
                "id": id,
                "category": self.category,
                "split": "held_out",
                "summary": self.summary,
                "equivalence": "task/EQUIVALENCE.md",
                "languages": {
                    "rust": {"public": "task/public/rust", "hidden": "task/hidden/rust"},
                    "typescript": {"public": "task/public/typescript", "hidden": "task/hidden/typescript"},
                    "semaprax-project": {"public": "task/public/semaprax", "hidden": "task/hidden/semaprax"}
                }
            }]
        });
        let inventory = directory.join("tasks.json");
        write_json(&inventory, &tasks);

        let output = directory.join("result.json");
        let result = runner()
            .arg("--root")
            .arg(directory)
            .arg("--tasks")
            .arg(&inventory)
            .arg("--adapters")
            .arg(root().join(SUITE).join("adapters.json"))
            .arg("--semaprax")
            .arg(env!("CARGO_BIN_EXE_semaprax"))
            .arg("--only")
            .arg(id)
            .arg("--language")
            .arg("rust")
            .arg("--language")
            .arg("typescript")
            .arg("--language")
            .arg("semaprax-project")
            .arg("--output")
            .arg(&output)
            .output()
            .unwrap();
        (result, output)
    }
}
