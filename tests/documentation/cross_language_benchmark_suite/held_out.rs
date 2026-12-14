//! Shared setup for held-out candidates tested with all three local toolchains.
use super::{
    copy_fixture_tree, document, result_for, root, runner, scratch, write_json, Path, PathBuf,
    SUITE,
};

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

    pub(super) fn assert_correct(&self, id: &str) {
        let directory = scratch(id);
        self.copy_to(&directory);
        let (result, output) = self.run_all_ports(&directory, id);
        assert!(
            result.status.success(),
            "{id}: {}",
            String::from_utf8_lossy(&result.stderr)
        );
        Self::assert_records(&output, id, "ok", true);
    }

    pub(super) fn assert_hidden_failure(&self, directory: &Path, id: &str) {
        let (result, output) = self.run_all_ports(directory, id);
        assert_eq!(result.status.code(), Some(1), "{id}: {result:?}");
        Self::assert_records(&output, id, "failed", false);
    }

    fn assert_records(output: &Path, id: &str, status: &str, hidden_passed: bool) {
        let report = document(output);
        let languages = ["rust", "typescript", "semaprax-project"];
        assert_eq!(
            report["results"].as_array().unwrap().len(),
            languages.len(),
            "{id}: {report}"
        );
        for language in languages {
            let key = format!("{id}::{language}");
            let record = result_for(&report, &key);
            assert_eq!(record["status"], status, "{key}: {record}");
            assert_eq!(record["public"]["passed"], true, "{key}: {record}");
            assert_eq!(record["hidden"]["passed"], hidden_passed, "{key}: {record}");
            assert_eq!(record["leak_check"], "ok", "{key}: {record}");
        }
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
