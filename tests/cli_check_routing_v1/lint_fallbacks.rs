//! SPX-LINT024: `None` or `Err` that becomes `Ok` with an empty value.
use super::*;

const CODE: &str = "SPX-LINT024";

/// Every line that ends in `//!` has one finding and no other line has any.
const FALLBACKS: &str = r#"module p.n024;
@id("limits") record Limits { @id("limits.r") retries: i64, @id("limits.d") delay: i64, }
@id("own") variant Answer { @id("own.ok") Ok { @id("own.ok.v") value: i64, }, @id("own.err") Err { @id("own.err.e") error: i64, }, }
@id("find") fn find(n: i64) -> Option<string> { if n > 0 { Some(string_from_i64(n)) } else { None } }
@id("read") fn read(n: i64) -> Result<string, string> { if n > 0 { Ok(string_from_i64(n)) } else { Err("bad") } }
@id("number") fn number(n: i64) -> Option<i64> { if n > 0 { Some(n) } else { None } }
@id("text") fn text(n: i64) -> Result<string, string> {
    match own find(n) {
        Some(text) => Ok(text),
        None => Ok(""), //!
    }
}
@id("failed") fn failed(n: i64) -> Result<string, string> {
    match own read(n) {
        Ok(text) => Ok(text),
        Err(error) => Ok(""), //!
    }
}
@id("record") fn limits(n: i64) -> Result<Limits, i64> {
    match number(n) {
        Some(found) => Ok(Limits { retries: found, delay: 5 }),
        None => Ok(Limits { retries: 0, delay: 0 }), //!
    }
}
@id("list") fn list(n: i64) -> Result<Vec<i64>, string> {
    if let Some(found) = number(n) { return Ok([found]); }
    Ok([]) //!
}
@id("object") fn object(n: i64) -> Result<Map<string, i64>, string> {
    if let Some(v) = number(n) { return Ok(map_set<string, i64>(map_new<string, i64>(1usize), "n", v)); }
    Ok(map_new<string, i64>(0usize)) //!
}
@id("repaired") fn repaired(n: i64) -> Result<string, string> {
    match own find(n) { Some(text) => Ok(text), None => Err("missing"), }
}
@id("scalar") fn scalar(n: i64) -> Result<i64, i64> {
    match number(n) { Some(found) => Ok(found), None => Ok(0), }
}
@id("flag") fn flag(n: i64) -> Result<bool, i64> {
    match number(n) { Some(found) => Ok(found > 3), None => Ok(false), }
}
@id("mixed") fn mixed(n: i64) -> Result<Limits, i64> {
    match number(n) {
        Some(found) => Ok(Limits { retries: found, delay: 5 }),
        None => Ok(Limits { retries: 0, delay: 5 }),
    }
}
@id("nothing") fn nothing(n: i64) -> Result<string, string> {
    match own find(n) { Some(text) => Ok("some"), None => Ok(""), }
}
@id("present") fn present(n: i64) -> Result<string, string> {
    match own find(n) { Some(text) => Ok(""), None => Ok("none"), }
}
@id("empty") fn empty(n: i64) -> Result<Vec<i64>, string> {
    if n < 0 { return Err("negative"); }
    let none: Vec<i64> = [];
    Ok(none)
}
@id("other") fn other(n: i64) -> Answer {
    match number(n) { Some(found) => Answer::Ok { value: found }, None => Answer::Ok { value: 0 }, }
}
@id("app.main") fn main() -> i64 { 0 }
"#;

#[test]
fn lint_reports_missing_data_that_becomes_an_empty_success() {
    marked_findings(
        FALLBACKS,
        CODE,
        &[
            "Err as an empty string",
            "None as a record of default values",
            "None as an empty list",
            "None as an empty map",
            "None as an empty string",
        ],
        &["missing data: None as an empty string"],
    );
}

#[test]
fn lint_fallback_names_its_source_and_takes_a_reviewed_reason() {
    let root = fixture();
    let rows = lint_rows(&root, FALLBACKS);
    let row = rows.iter().find(|row| row["code"] == CODE).unwrap();
    let start = FALLBACKS.find("Ok(\"\"), //!").unwrap();
    assert_eq!(row["location"]["start"], start);
    assert_eq!(row["location"]["end"], start + "Ok(\"\")".len());
    assert_eq!(
        row["message"],
        "`None` from `find` at 8:15 becomes `Ok` with an empty string, so a caller cannot tell \
         missing data from an empty value"
    );
    assert!(row["help"].as_str().unwrap().contains("return `Err`"));
    assert_eq!(rows, lint_rows(&root, FALLBACKS));
    let human = cli(&root, &["lint.spx", "--lint"]);
    let human = String::from_utf8(human.stderr).unwrap();
    assert!(human.contains("warning[SPX-LINT024]"), "{human}");
    // No edit is ever proposed.
    let plan = lint_plan(&root, FALLBACKS, 0);
    assert!(plan["manual"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["code"] == CODE && row["reason"] == "requires_decision"));

    // The reason covers one read, and the review lists it.
    let before = rows.iter().filter(|row| row["code"] == CODE).count();
    let accepted = FALLBACKS.replacen(
        "    match number(n) {\n        Some(found) => Ok(Limits { retries: found, delay: 5 }),",
        "    @audit(\"no limits means none\") let given = number(n);\n    match given {\n        \
         Some(found) => Ok(Limits { retries: found, delay: 5 }),",
        1,
    );
    assert_ne!(accepted, FALLBACKS);
    let left = lint_rows(&root, &accepted);
    let after = left.iter().filter(|row| row["code"] == CODE).count();
    assert_eq!(after, before - 1, "{left:#?}");
    let review = cli(&root, &["lint.spx", "--lint", "--review", "--json"]);
    let review: serde_json::Value = serde_json::from_slice(&review.stdout).unwrap();
    assert_eq!(review["accepted"][0]["reason"], "no limits means none");
    assert_eq!(
        review["accepted"][0]["subject"],
        "None as a record of default values"
    );
    fs::remove_dir_all(root).unwrap();
}

const MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "fallback"
version = "0.1.0"
profile = "owned-data-api.v1"

[modules]
entry = "fallback.app"
sources = ["src/app.spx", "src/parser.spx", "src/tests.spx"]
tests = ["fallback.tests"]

[exports]
web = ["fallback.app.echo"]
"#;
/// The value behind `key` in a list of keys and values.
const PARSER: &str = r#"module fallback.parser;

@id("fallback.parser.field")
fn field(entries: borrow Vec<i64>, key: i64) -> Option<i64>
{
    let length = vec_len<i64>(entries);
    let mut index = 0usize;
    let mut found = false;
    let mut value = 0;
    while index + 1usize < length && !found {
        found = vec_get<i64>(entries, index) == key;
        value = if found { vec_get<i64>(entries, index + 1usize) } else { value };
        index = index + 2usize;
        0
    }
    if found { Option<i64>::Some { value: value } } else { Option<i64>::None {} }
}
"#;
const APP: &str = r#"module fallback.app;
use function @id("fallback.parser.field") from fallback.parser as field;

@id("fallback.app.settings")
record Settings {
    @id("fallback.app.settings.retries")
    retries: i64,
    @id("fallback.app.settings.delay")
    delay: i64,
}

@id("fallback.app.read")
fn read(entries: borrow Vec<i64>) -> Result<Settings, i64>
{
    let retries = field(entries, 7);
    match retries {
        Some(count) => Ok(Settings { retries: count, delay: 1 }),
        None => Ok(Settings { retries: 0, delay: 0 }),
    }
}

@id("fallback.app.main")
fn main() -> i64
{
    let entries = vec_of<i64>(3, 4);
    match read(entries) { Ok(settings) => settings.retries, Err(code) => code, }
}

@id("fallback.app.echo")
fn echo(value: i64) -> i64
{
    value
}
"#;
const TESTS: &str = r#"module fallback.tests;

@id("fallback.tests.main")
fn main() -> i64
{
    0
}
"#;

#[test]
fn lint_follows_a_missing_field_from_an_imported_parser() {
    let root = fixture();
    fs::create_dir(root.join("src")).unwrap();
    for (path, text) in [
        ("semaprax.toml", MANIFEST),
        ("src/app.spx", APP),
        ("src/parser.spx", PARSER),
        ("src/tests.spx", TESTS),
    ] {
        fs::write(root.join(path), text).unwrap();
    }
    let lint = || {
        let fmt = Command::new(env!("CARGO_BIN_EXE_semaprax"))
            .args(["fmt", "."])
            .current_dir(&root)
            .output()
            .unwrap();
        assert!(fmt.status.success(), "{fmt:?}");
        let result = cli(&root, &["semaprax.toml", "--lint", "--json"]);
        let text = String::from_utf8(result.stdout).unwrap();
        assert!(result.status.success(), "{text}");
        text
    };
    let first = lint();
    assert_eq!(first, lint());
    let rows: Vec<serde_json::Value> = first
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .filter(|row: &serde_json::Value| row["code"] == CODE)
        .collect();
    assert_eq!(rows.len(), 1, "{first}");
    assert_eq!(rows[0]["path"], "src/app.spx");
    assert_eq!(rows[0]["location"]["line"], 32);
    let message = rows[0]["message"].as_str().unwrap();
    assert!(
        message.starts_with("`None` from `field` at 31:19 becomes `Ok` with a record"),
        "{message}"
    );

    let repaired = APP.replace(
        "None => Ok(Settings { retries: 0, delay: 0 })",
        "None => Err(1)",
    );
    assert_ne!(repaired, APP);
    fs::write(root.join("src/app.spx"), repaired).unwrap();
    let repaired = lint();
    assert!(!repaired.contains(CODE), "{repaired}");
    fs::remove_dir_all(root).unwrap();
}

/// A bounded review: the bundled applications that build or read a `Result`.
#[test]
fn lint_fallback_is_silent_on_bundled_applications() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples");
    for path in [
        "banking_ledger.spx",
        "expression_evaluator.spx",
        "order_lifecycle.spx",
        "support-routing-project/semaprax.toml",
        "frame-payload-project/semaprax.toml",
    ] {
        let result = cli(&examples, &[path, "--lint", "--json"]);
        let text = String::from_utf8(result.stdout).unwrap();
        assert!(result.status.success(), "{path}: {text}");
        assert!(!text.contains(CODE), "{path}: {text}");
    }
}

#[test]
fn owned_json_field_results_warn_only_for_the_provided_empty_object() {
    let source = r#"module p.fallback;
@id("read") fn read(text: string) -> Result<Json, string> {
    let v = json_parse(text)?;
    match own v.get("fields") { Some(fields) => Ok(fields), None => Ok(json_object()), }
}
@id("early") fn early(text: string) -> Result<Json, string> {
    let v = json_parse(text)?;
    if let Some(fields) = v.get("fields") { return Ok(fields); }
    Ok(json_object())
}
@id("strict") fn strict(text: string) -> Result<Json, string> {
    let v = json_parse(text)?;
    match own v.get("fields") { Some(fields) => Ok(fields), None => Err("missing"), }
}
@id("main") fn main() -> i64 { 0 }
"#;
    let root = fixture();
    let rows = lint_rows(&root, source);
    let found = rows
        .iter()
        .filter(|row| row["code"] == CODE)
        .collect::<Vec<_>>();
    assert_eq!(found.len(), 2, "{rows:?}");
    for (row, (index, _)) in found.iter().zip(source.match_indices("Ok(json_object())")) {
        assert_eq!(row["location"]["start"], index, "{row}");
        assert_eq!(
            row["location"]["end"],
            index + "Ok(json_object())".len(),
            "{row}"
        );
        assert!(
            row["message"]
                .as_str()
                .unwrap()
                .contains("an empty JSON object"),
            "{row}"
        );
    }
    // A user can choose the same name and persistent identity for an
    // ordinary function that constructs a nonempty object.
    let own = source.replace(
        "@id(\"main\")",
        r#"@id("p.fallback.json_object")
fn json_object() -> Json { json_parse("{\"x\":1}").unwrap() }
@id("main")"#,
    );
    let rows = lint_rows(&root, &own);
    assert!(!rows.iter().any(|row| row["code"] == CODE), "{rows:?}");
    fs::remove_dir_all(root).unwrap();
}
