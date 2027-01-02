//! Joined Project callback instance inventory through the public CLI.
use crate::standalone_cli::{cli, stderr};
use serde_json::Value;
use std::{fs, path::Path};

#[path = "joined_instances/computed.rs"]
mod computed;

/// A binding that names its target directly.
fn exact(argument: usize, target: &str) -> Value {
    serde_json::json!({
        "argument":argument, "target":target, "target_kind":"function",
        "resolution":"exact", "reason":null, "producers":[],
    })
}

fn fixture() -> crate::image_project::ProjectFixture {
    let source =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("benchmarks/cross-language-v1/ailang/pipeline");
    let read = |name: &str| fs::read_to_string(source.join(name)).unwrap();
    crate::dependency_fixture::project(
        "joined-instances",
        "acme.pipeline",
        "vendor/pipeline.json",
        &read("provider.spx"),
        &read("semaprax.toml"),
        &[
            ("src/app.spx", &read("src/app.spx")),
            ("src/tests.spx", &read("src/tests.spx")),
        ],
    )
}

fn run(root: &Path, template: &str, extra: &[&str]) -> std::process::Output {
    let mut args = vec!["package", "instances", ".", template];
    args.extend_from_slice(extra);
    cli(root, &args)
}

#[test]
fn joined_callback_instances_are_bound_to_entry_and_test_roots() {
    let project = fixture();
    let lock = cli(project.path(), &["lock", "."]);
    assert!(lock.status.success(), "{}", stderr(&lock));
    let lock: Value = serde_json::from_slice(&lock.stdout).unwrap();
    for (template, callback) in [
        ("gc.map", "consumer.increment"),
        ("gc.filter", "consumer.even"),
        ("gc.fold", "consumer.add"),
    ] {
        let output = run(project.path(), template, &[]);
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let value: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(value["schema"], "semaprax.program-instances.v2");
        assert_eq!(value["template_id"], template);
        assert_eq!(value["module"], "acme.pipeline");
        assert!(value["next_cursor"].is_null());
        let instances = value["instances"].as_array().unwrap();
        assert_eq!(instances.len(), 1);
        let item = &instances[0];
        assert_eq!(item["entry"], true);
        assert_eq!(item["test"], false);
        assert!(item["type_arguments"].to_string().contains("i64"));
        assert_eq!(
            item["callback_targets"],
            serde_json::json!([{
                "root": "entry",
                "bindings":[exact(if template == "gc.fold" { 2 } else { 1 }, callback)]
            }])
        );
        assert_eq!(value["lock_digest"], lock["digest"]);
        assert_eq!(item["effects"], serde_json::json!([]));
        let id = item["instance_id"].as_str().unwrap();
        assert!(run(project.path(), template, &["--require", id])
            .status
            .success());
        assert!(
            !run(project.path(), template, &["--require", "wrong.instance"])
                .status
                .success()
        );
    }
}

#[test]
fn joined_test_only_instance_and_stale_cursor_are_not_entry_authority() {
    let project = fixture();
    let tests = project.path().join("src/tests.spx");
    let test_source = r#"module consumer.tests;
use function @id("gc.map") from acme.pipeline as map;
@id("consumer.tests.flip") fn flip(value: bool) -> bool { !value }
@id("consumer.tests.decrement") fn decrement(value: i64) -> i64 { value - 1 }
@id("consumer.tests.main") fn main() -> i64 {
    let minus = decrement;
    let other = map<i64>(vec_with_capacity<i64>(0usize), minus);
    let values = vec_push<bool>(vec_with_capacity<bool>(1usize), true);
    let mapped = map<bool>(values, flip);
    if vec_get<bool>(mapped, 0usize) { 1 } else { 0 }
}
"#;
    let canonical = semaprax::format::canonical(&semaprax::parse(test_source, &tests).unwrap());
    fs::write(&tests, &canonical).unwrap();
    let full = run(project.path(), "gc.map", &[]);
    assert!(
        full.status.success(),
        "{}",
        String::from_utf8_lossy(&full.stderr)
    );
    let value: Value = serde_json::from_slice(&full.stdout).unwrap();
    let rows = value["instances"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let shared = rows
        .iter()
        .find(|row| row["test"] == true && row["entry"] == true)
        .unwrap();
    assert_eq!(
        shared["callback_targets"],
        serde_json::json!([
            {"root":"entry","bindings":[exact(1, "consumer.increment")]},
            {"root":"test","bindings":[exact(1, "consumer.tests.decrement")]}
        ])
    );
    let test_only = rows
        .iter()
        .find(|row| row["test"] == true && row["entry"] == false)
        .unwrap();
    let id = test_only["instance_id"].as_str().unwrap();
    assert!(!run(project.path(), "gc.map", &["--require", id])
        .status
        .success());
    let page = run(project.path(), "gc.map", &["--page-size", "1"]);
    assert!(page.status.success());
    let page: Value = serde_json::from_slice(&page.stdout).unwrap();
    let cursor = page["next_cursor"].as_str().unwrap().to_owned();
    let next = ["--page-size", "1", "--cursor", &cursor];
    let last = run(project.path(), "gc.map", &next);
    assert!(last.status.success(), "{}", stderr(&last));
    let last: Value = serde_json::from_slice(&last.stdout).unwrap();
    assert_eq!(last["instances"][0], rows[1]);
    assert!(last["next_cursor"].is_null());
    for (name, args) in [
        ("gc.fold", next),
        ("gc.map", ["--page-size", "2", "--cursor", &cursor]),
    ] {
        let wrong = run(project.path(), name, &args);
        assert!(stderr(&wrong).contains("SPX-G229"), "{}", stderr(&wrong));
    }
    fs::write(&tests, canonical.replace("!value", "value")).unwrap();
    let stale = run(project.path(), "gc.map", &next);
    assert!(!stale.status.success());
    assert!(stderr(&stale).contains("SPX-G229"), "{}", stderr(&stale));
}

#[test]
fn joined_instances_refuse_alias_collisions_and_effectful_callbacks() {
    let project = fixture();
    let app = project.path().join("src/app.spx");
    let original = fs::read_to_string(&app).unwrap();
    let collision = original.replace("as filter;", "as map;");
    assert_ne!(collision, original);
    fs::write(&app, collision).unwrap();
    let collision = run(project.path(), "gc.map", &[]);
    assert!(!collision.status.success());
    assert!(collision.stdout.is_empty());
    assert!(
        !stderr(&collision).contains("SPX-G170"),
        "{}",
        stderr(&collision)
    );
    let effect = original.replace("fn increment(value: i64) -> i64\n{", "fn increment(value: i64) -> i64\n    uses { process.stdout.write }\n{\n    println(\"denied\");");
    assert_ne!(effect, original);
    fs::write(&app, effect).unwrap();
    let formatted = cli(project.path(), &["fmt", "src/app.spx"]);
    assert!(formatted.status.success(), "{}", stderr(&formatted));
    let denied = run(project.path(), "gc.map", &[]);
    assert!(!denied.status.success());
    assert!(denied.stdout.is_empty());
    assert!(stderr(&denied).contains("SPX-T202"), "{}", stderr(&denied));
}
