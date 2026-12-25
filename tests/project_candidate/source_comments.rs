//! A candidate keeps the comments of the sources it rewrites and leaves the
//! sources of a dependency alone.
use crate::candidate_helpers::{core_source, source_at, try_apply};
use crate::image_project::ProjectFixture;
use serde_json::json;
use std::path::Path;

const CORE: &str = r#"// arithmetic
module calculator.core;

@id("calculator.pair")
record Pair {
    // the first one
    @id("calculator.pair.left")
    left: i64,
}

// adds
@id("calculator.add")
fn add(left: i64, right: i64) -> i64
{
    // through a pair
    let pair = Pair { left: left };
    pair.left + right
}

@id("calculator.subtract")
fn subtract(left: i64, right: i64) -> i64
{
    left - right
}

@id("calculator.multiply")
fn multiply(left: i64, right: i64) -> i64
{
    left * right
}

@id("calculator.divide")
fn divide(left: i64, right: i64) -> i64
    requires right != 0
{
    left / right
}

@id("calculator.is-negative")
fn is_negative(value: i64) -> bool
{
    value < 0
}

@id("calculator.not")
fn not(value: bool) -> bool
{
    !value
}
// the end
"#;

fn commented() -> ProjectFixture {
    let fixture = ProjectFixture::calculator_named("candidate-comments");
    std::fs::write(fixture.path().join("src/core.spx"), CORE).unwrap();
    let app = fixture.path().join("src/app.spx");
    let text = std::fs::read_to_string(&app).unwrap().replace(
        "@id(\"calculator.app.main\")",
        "// starts\n@id(\"calculator.app.main\")",
    );
    std::fs::write(&app, text).unwrap();
    fixture
}

#[test]
fn a_rename_keeps_every_comment_of_the_source_it_rewrites() {
    let base = commented().open_candidate();
    let rename = |target: &str, name: &str| {
        let intent = json!({"kind":"rename_declaration","target":target,"name":name});
        core_source(&try_apply(&base, intent).unwrap()).to_owned()
    };
    assert_eq!(
        rename("calculator.add", "sum"),
        CORE.replace("fn add(", "fn sum(")
    );
    assert_eq!(
        rename("calculator.pair", "Couple"),
        CORE.replace("Pair {", "Couple {")
    );
    assert_eq!(
        rename("calculator.pair.left", "first"),
        CORE.replace("    left: i64,\n}", "    first: i64,\n}")
            .replace("{ left: left }", "{ first: left }")
            .replace("pair.left +", "pair.first +")
    );
}

#[test]
fn a_new_parameter_and_a_new_field_keep_the_comments_of_every_source() {
    let base = commented().open_candidate();
    let signature = try_apply(
        &base,
        json!({"kind":"change_function_signature","target":"calculator.add",
            "append_parameters":[{"name":"offset","type":"i64","argument":{"kind":"i64","value":0}}]}),
    )
    .unwrap();
    assert_eq!(
        core_source(&signature),
        CORE.replace(
            "fn add(left: i64, right: i64)",
            "fn add(left: i64, right: i64, offset: i64)"
        )
    );
    assert!(source_at(&signature, "src/app.spx").contains("// starts\n"));

    // A comment in a source the intention does not touch refused it before.
    let field = try_apply(
        &base,
        json!({"kind":"add_record_field","target":"calculator.pair","field":{
            "id":"calculator.pair.flag","name":"flag","type":"bool",
            "default":{"kind":"bool","value":false}}}),
    )
    .unwrap();
    let text = core_source(&field);
    assert!(text.contains("flag: bool"));
    for comment in CORE.lines().filter(|line| line.trim().starts_with("//")) {
        assert!(text.contains(comment), "{comment}:\n{text}");
    }
    assert_eq!(
        source_at(&field, "src/app.spx"),
        source_at(&base, "src/app.spx")
    );
}

const LIMITS: &str = r#"module calculator.limits;

@id("limits.seats")
record Seats {
    @id("limits.seats.count")
    count: i64,
}
    requires low(count)

@id("limits.low")
fn low(count: i64) -> bool
{
    count < 100
}

@id("limits.twice")
fn twice(n: i64) -> i64
{
    n * 2
}

@id("limits.apply")
fn apply(f: fn(i64) -> i64, n: i64) -> i64
{
    f(n)
}

@id("limits.next")
fn next(twice: i64) -> i64
{
    twice + 1
}

@id("limits.total")
fn total(n: i64) -> i64
    requires low(n)
{
    apply(twice, n) + twice(n) + next(n)
}
"#;

/// A rename follows a function into invariant clauses and function values, and
/// leaves a local value of the same name alone.
#[test]
fn a_function_rename_changes_every_use_and_no_local_value() {
    let fixture = ProjectFixture::calculator_named("candidate-uses");
    let manifest = fixture.path().join("semaprax.toml");
    let text = std::fs::read_to_string(&manifest).unwrap().replace(
        "\"src/tests.spx\"]",
        "\"src/limits.spx\", \"src/tests.spx\"]",
    );
    std::fs::write(&manifest, text).unwrap();
    std::fs::write(fixture.path().join("src/limits.spx"), LIMITS).unwrap();
    let base = fixture.open_candidate();
    let rename = |target: &str, name: &str| {
        let intent = json!({"kind":"rename_declaration","target":target,"name":name});
        source_at(&try_apply(&base, intent).unwrap(), "src/limits.spx").to_owned()
    };
    assert_eq!(
        rename("limits.low", "lower"),
        LIMITS.replace("low(", "lower(")
    );
    assert_eq!(
        rename("limits.twice", "double"),
        LIMITS
            .replace("fn twice(", "fn double(")
            .replace("apply(twice, n) + twice(n)", "apply(double, n) + double(n)")
    );
    let grown = try_apply(
        &base,
        json!({"kind":"change_function_signature","target":"limits.low",
            "append_parameters":[{"name":"most","type":"i64","argument":{"kind":"i64","value":9}}]}),
    )
    .unwrap();
    let text = source_at(&grown, "src/limits.spx");
    assert!(text.contains("requires low(count, 9)"), "{text}");
    assert!(text.contains("requires low(n, 9)"), "{text}");
}

const MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "calculator"
version = "0.1.0"
profile = "owned-data-api.v1"

[modules]
entry = "calculator.app"
sources = SOURCES
tests = ["calculator.tests"]

[exports]
web = ["calculator.multiply"]

[dependencies]
std.text = "=0.1.0"

[targets]
matrix = ["native64"]
"#;

#[test]
fn a_nominal_rename_admits_the_file_count_of_a_project() {
    let fixture = commented();
    let mut names = vec!["src/app.spx".to_owned(), "src/core.spx".to_owned()];
    for index in 0..13 {
        let path = format!("src/part{index:02}.spx");
        let text = match index {
            0 => "module calculator.part00;\nuse function @id(\"std.text.equals\") from std.text as equals;\n\n@id(\"calculator.part00\")\nfn part(value: borrow str) -> bool\n{\n    equals(value, value)\n}\n".to_owned(),
            _ => format!("module calculator.part{index:02};\n\n@id(\"calculator.part{index:02}\")\nfn part() -> i64\n{{\n    {index}\n}}\n"),
        };
        std::fs::write(fixture.path().join(&path), text).unwrap();
        names.push(path);
    }
    names.push("src/tests.spx".to_owned());
    let names = serde_json::to_string(&names).unwrap().replace(',', ", ");
    std::fs::write(fixture.manifest(), MANIFEST.replace("SOURCES", &names)).unwrap();
    let base = fixture.open_candidate();
    // Sixteen files of the Project and one of its dependency.
    assert_eq!(base.revision().sources().len(), 17);
    let intent = json!({"kind":"rename_declaration","target":"calculator.pair","name":"Couple"});
    let renamed = try_apply(&base, intent).unwrap();
    assert_eq!(core_source(&renamed), CORE.replace("Pair {", "Couple {"));
}

#[test]
fn a_source_of_a_dependency_is_not_changed() {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples/catalog-scoped-record-successor/semaprax.toml");
    let base = semaprax::project::with_authenticated_project(&manifest, |snapshot| {
        semaprax::project::ProjectCandidate::open(
            snapshot.retain_revision(),
            snapshot.project_revision(),
        )
    })
    .unwrap();
    let intent = json!({"kind":"rename_declaration","target":"std.text.equals","name":"same"});
    let errors = match try_apply(&base, intent) {
        Ok(_) => panic!("a dependency source was changed"),
        Err(errors) => errors,
    };
    assert_eq!(errors[0].code, "SPX-G222");
    assert!(errors[0].message.contains("a source of a dependency"));
}
