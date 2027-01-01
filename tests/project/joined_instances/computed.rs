//! Computed callbacks in the joined inventory. Nothing here runs a program.
use super::{cli, run, stderr, Value};
use std::{fs, path::Path};

const PROVIDER: &str = r#"module acme.pipeline;
@id("gc.both") fn both<T>(values: own Vec<T>, first: fn(T) -> T, second: fn(T) -> T) -> Vec<T> {
    let mut output = vec_with_capacity<T>(1usize);
    let item = first(values[0usize]);
    output = vec_push<T>(output, second(item));
    output
}
@id("acme.pipeline.main") fn main() -> i64 { 0 }
"#;

const TESTS: &str = r#"module consumer.tests;
@id("consumer.tests.main") fn main() -> i64 { 0 }
"#;

/// `idle` has the callback type and is invoked, but is never passed.
fn app(body: &str) -> String {
    format!(
        r#"module consumer.app;
use function @id("gc.both") from acme.pipeline as both;
@id("consumer.increment") fn increment(value: i64) -> i64 {{ value + 1 }}
@id("consumer.decrement") fn decrement(value: i64) -> i64 {{ value - 1 }}
@id("consumer.idle") fn idle(value: i64) -> i64 {{ value }}
@id("consumer.fixed") fn fixed() -> fn(i64) -> i64 {{ increment }}
@id("consumer.choose") fn choose(flag: bool) -> fn(i64) -> i64 {{
    if flag {{ increment }} else {{ decrement }}
}}
@id("consumer.offset") fn offset(by: i64) -> fn(i64) -> i64 {{
    fn(value: i64) -> i64 {{ by + value }}
}}
@id("consumer.one") fn one() -> Vec<i64> {{
    vec_push<i64>(vec_with_capacity<i64>(1usize), 1)
}}
@id("consumer.shadow") fn shadow(increment: fn(i64) -> i64) -> i64 {{
    let result: Vec<i64> = both<i64>(one(), increment, increment);
    result[0usize]
}}
@id("consumer.work") fn work(flag: bool) -> i64 {{
    let spare = idle;
    let base = spare(0);
    {body}
}}
@id("consumer.main") fn main() -> i64 {{ work(true) }}
"#
    )
}

fn project(body: &str) -> crate::image_project::ProjectFixture {
    let manifest = fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("benchmarks/cross-language-v1/ailang/pipeline/semaprax.toml"),
    )
    .unwrap();
    crate::dependency_fixture::project(
        "joined-computed",
        "acme.pipeline",
        "vendor/pipeline.json",
        PROVIDER,
        &manifest,
        &[("src/app.spx", &app(body)), ("src/tests.spx", TESTS)],
    )
}

fn page(root: &Path) -> Value {
    let first = run(root, "gc.both", &[]);
    assert!(first.status.success(), "{}", stderr(&first));
    assert_eq!(first.stdout, run(root, "gc.both", &[]).stdout);
    let page: Value = serde_json::from_slice(&first.stdout).unwrap();
    assert_eq!(page["target_execution"], false);
    let lock = cli(root, &["lock", "."]);
    assert!(lock.status.success(), "{}", stderr(&lock));
    let lock: Value = serde_json::from_slice(&lock.stdout).unwrap();
    assert_eq!(page["lock_digest"], lock["digest"]);
    page
}

/// Each context as its resolution and its two targets.
fn contexts(page: &Value) -> Vec<(String, [String; 2])> {
    let rows = page["instances"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{page}");
    assert_eq!(rows[0]["entry"], true);
    assert_eq!(rows[0]["test"], false);
    let contexts = rows[0]["callback_targets"].as_array().unwrap();
    contexts
        .iter()
        .map(|context| {
            assert_eq!(context["root"], "entry");
            let bindings = context["bindings"].as_array().unwrap();
            assert_eq!(bindings.len(), 2);
            assert_eq!(bindings[0]["resolution"], bindings[1]["resolution"]);
            let text = |value: &Value| value.as_str().unwrap_or("unknown").to_owned();
            (
                text(&bindings[0]["resolution"]),
                [text(&bindings[0]["target"]), text(&bindings[1]["target"])],
            )
        })
        .collect()
}

fn same(resolution: &str, target: &str) -> (String, [String; 2]) {
    (
        resolution.to_owned(),
        [target.to_owned(), target.to_owned()],
    )
}

const PASS: &str = "let result: Vec<i64> = both<i64>(one(), chosen, chosen); base + result[0usize]";

#[test]
fn a_returned_callback_is_exact_and_names_its_producer() {
    let project = project(&format!("let chosen = fixed(); {PASS}"));
    let page = page(project.path());
    assert_eq!(contexts(&page), [same("exact", "consumer.increment")]);
    assert_eq!(page["callable_flow"]["entry"], "closed");
    assert_eq!(page["unresolved"], serde_json::json!([]));
    let binding = &page["instances"][0]["callback_targets"][0]["bindings"][0];
    let producers = binding["producers"].as_array().unwrap();
    assert_eq!(producers.len(), 1);
    assert_eq!(producers[0]["callee"], "consumer.fixed");
    assert_eq!(producers[0]["path"], "src/app.spx");
    let source = fs::read_to_string(project.path().join("src/app.spx")).unwrap();
    let line = producers[0]["line"].as_u64().unwrap() as usize;
    assert!(source.lines().nth(line - 1).unwrap().contains("fixed()"));

    let forged = run(project.path(), "gc.both", &["--require", "forged.instance"]);
    assert!(!forged.status.success());
    assert!(stderr(&forged).contains("SPX-G227"), "{}", stderr(&forged));
}

#[test]
fn a_runtime_choice_is_possible_and_keeps_arguments_correlated() {
    let expected = [
        same("possible", "consumer.decrement"),
        same("possible", "consumer.increment"),
    ];
    let mut digests = Vec::new();
    for choice in ["choose(flag)", "if flag { increment } else { decrement }"] {
        let project = project(&format!("let chosen = {choice}; {PASS}"));
        let page = page(project.path());
        // No mixed pair, and `idle` is not offered for its type.
        assert_eq!(contexts(&page), expected, "{choice}");
        digests.push(page["lock_digest"].clone());
    }
    assert_ne!(digests[0], digests[1]);
}

#[test]
fn a_capturing_closure_is_one_exact_target() {
    let project = project(&format!("let chosen = offset(40); {PASS}"));
    let page = page(project.path());
    let contexts = contexts(&page);
    assert_eq!(contexts.len(), 1);
    assert_eq!(contexts[0].0, "exact");
    assert_eq!(contexts[0].1[0], contexts[0].1[1]);
    let binding = &page["instances"][0]["callback_targets"][0]["bindings"][0];
    assert_eq!(binding["target_kind"], "closure");
    assert_eq!(binding["producers"][0]["callee"], "consumer.offset");
    assert_eq!(page["callable_flow"]["entry"], "closed");
}

#[test]
fn a_shadowing_parameter_wins_over_the_function_of_that_name() {
    let project = project("base + shadow(decrement)");
    assert_eq!(
        contexts(&page(project.path())),
        [same("exact", "consumer.decrement")]
    );
}

#[test]
fn too_many_independent_choices_are_refused_without_a_page() {
    let mut body = String::new();
    let mut sum = "base".to_owned();
    for index in 0..9 {
        body.push_str(&format!("let pick{index} = choose(flag); "));
        sum.push_str(&format!(" + pick{index}(0)"));
    }
    let project = project(&format!("{body}{sum}"));
    let refused = run(project.path(), "gc.both", &[]);
    assert!(!refused.status.success());
    assert!(refused.stdout.is_empty());
    assert!(
        stderr(&refused).contains("SPX-G228"),
        "{}",
        stderr(&refused)
    );
}
