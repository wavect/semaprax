use crate::report_support::domain_digest;
use crate::temp_dir::TempDir;
use serde_json::{Map, Value};
use std::process::{Command, Output};

pub(super) struct EmptyRoot(TempDir);

impl EmptyRoot {
    pub fn new() -> Self {
        Self(TempDir::new("installed"))
    }

    pub fn path(&self) -> &std::path::Path {
        self.0.path()
    }

    pub fn invoke(&self, arguments: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .current_dir(self.path())
            .args(arguments)
            .output()
            .unwrap()
    }

    pub fn assert_empty(&self) {
        assert_eq!(std::fs::read_dir(self.path()).unwrap().count(), 0);
    }
}

fn sorted(value: &Value) -> Value {
    match value {
        Value::Array(items) => Value::Array(items.iter().map(sorted).collect()),
        Value::Object(object) => {
            let mut keys = object.keys().collect::<Vec<_>>();
            keys.sort_by(|left, right| left.as_bytes().cmp(right.as_bytes()));
            let mut result = Map::new();
            for key in keys {
                result.insert(key.clone(), sorted(&object[key]));
            }
            Value::Object(result)
        }
        other => other.clone(),
    }
}

pub(super) fn canonical(value: &Value) -> String {
    let mut output = serde_json::to_string(&sorted(value)).unwrap();
    output.push('\n');
    output
}

pub(super) fn envelope(bytes: &str, schema: &str, domain: &[u8], limit: usize) -> Value {
    assert!(bytes.ends_with('\n'));
    assert!(bytes.len() <= limit);
    let value: Value = serde_json::from_str(bytes).unwrap();
    assert_eq!(value["schema"], schema);
    assert_eq!(canonical(&value), bytes);
    let payload = canonical(&value["payload"]);
    assert_eq!(value["digest"], domain_digest(domain, payload.as_bytes()));
    assert_eq!(value["payload"]["authority"], false);
    assert_eq!(value["payload"]["compiler"]["package"], "semaprax");
    assert_eq!(
        value["payload"]["compiler"]["version"],
        env!("CARGO_PKG_VERSION")
    );
    assert_eq!(
        value["payload"]["compiler"]["binary_identity_claimed"],
        false
    );
    value
}
