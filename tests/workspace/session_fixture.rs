//! Host-controlled workspace CLI inputs shared by the session regressions.
use crate::image_project::ProjectFixture;
use semaprax::image_transport::{VNextPolicy, VNextSession};
use serde_json::{json, Value};
use std::process::{Command, Output};

#[path = "../support/piped_command.rs"]
mod piped_command;

pub(super) struct Fixture(pub(super) ProjectFixture);

impl Fixture {
    pub(super) fn new() -> Self {
        Self(ProjectFixture::calculator())
    }

    pub(super) fn session(&self) -> VNextSession {
        self.0.vnext_session(VNextPolicy::default())
    }

    pub(super) fn run_frames(&self, policy: &Value, frames: &[Value]) -> Output {
        let input: String = frames.iter().map(|frame| format!("{frame}\n")).collect();
        self.run(policy, &input)
    }

    pub(super) fn run(&self, policy: &Value, input: &str) -> Output {
        let path = self.0.path().join("host.json");
        std::fs::write(&path, policy.to_string()).unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax"));
        command
            .arg("serve-workspace")
            .arg(self.0.manifest())
            .arg(path);
        let (output, written) = piped_command::run(&mut command, input.as_bytes());
        written.unwrap();
        output
    }
}

pub(super) fn policy(version: u8) -> Value {
    let mut value = json!({"schema":format!("semaprax.workspace-host-policy.v{version}"),
        "candidate_prepare":false,"diagnostics":false,"build_enabled":false,
        "test_policy":null,"git_commit":null});
    for (first, name, field) in [
        (2, "frontend_cache", json!(false)),
        (3, "candidate_archives", json!([])),
        (4, "semantic_cache", json!(false)),
        (5, "semantic_cache_entry", Value::Null),
        (6, "draft_archives", json!([])),
        (7, "read_batch_workers", Value::Null),
    ] {
        if version >= first {
            value[name] = field;
        }
    }
    value
}

pub(super) fn rows(output: Output) -> Vec<Value> {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}
