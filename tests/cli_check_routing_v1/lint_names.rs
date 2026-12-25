//! SPX-LINT022: a new name that reads like a comparison with a constant.
use super::*;

/// Every line that ends in `//!` has one finding and no other line has any.
const NAMES: &str = r#"module p.n022;
@id("limit") fn limit() -> i64 { 3 }
@id("max") fn MAX() -> i64 { 9 }
@id("point") record Point { x: i64, limit: i64 }
@id("a") fn a(n: i64) -> i64
    requires match n { 0 => false, limit => true, } //!
    ensures match result { 3 => true, value if value == limit() => true, _ => true, }
{
    match n {
        1 => 1,
        limit => limit, //!
    }
}
@id("b") fn b(n: Option<i64>) -> i64 { match n { Option::Some { value: limit } => limit, Option::None {} => 0, } } //!
@id("c") fn c(p: Point) -> i64 { match p { Point { x: MAX, limit } => MAX + limit, } } //!
@id("d") fn d(MAX: i64) -> i64 { MAX } //!
@id("e") fn e(limit: i64) -> i64 { limit }
@id("f") fn f() -> i64 { let limit = limit(); limit }
@id("g") fn g() -> i64 {
    let MAX = 4; //!
    MAX
}
@id("h") fn h(n: i64) -> i64 { match n { 3 => 1, other => other, } }
@id("app.main") fn main() -> i64 { 0 }
"#;

#[test]
fn lint_reports_names_that_look_like_constants() {
    marked_findings(
        NAMES,
        "SPX-LINT022",
        &["MAX", "limit"],
        &["new name MAX", "new name limit"],
    );
}

/// The parser refuses only the constants of the same file.
#[test]
fn lint_reports_a_pattern_named_like_an_imported_constant() {
    let root = fixture();
    fs::create_dir(root.join("src")).unwrap();
    let app = r#"module demo.app;
use function @id("demo.limits.limit") from demo.limits as LIMIT;
use function @id("demo.limits.twice") from demo.limits as TWICE;

@id("demo.app.known")
fn known(n: i64) -> i64
{
    match n {
        LIMIT => 1,
    }
}

@id("demo.app.other")
fn other(n: i64) -> i64
{
    match n {
        TWICE => TWICE,
    }
}

@id("demo.app.main")
fn main() -> i64
{
    known(5) + other(LIMIT()) - TWICE(2)
}
"#;
    let app = semaprax::parse(app, Path::new("src/app.spx")).unwrap();
    let app = semaprax::format::canonical(&app);
    for (path, text) in [
        (
            "semaprax.toml",
            "schema = \"semaprax.project.v1\"\nname = \"demo\"\nentry = \"demo.app\"\nsources = [\"src/app.spx\", \"src/limits.spx\", \"src/tests.spx\"]\nweb_exports = [\"demo.app.known\"]\ntests = [\"demo.tests\"]\n",
        ),
        ("src/app.spx", app.as_str()),
        (
            "src/limits.spx",
            "module demo.limits;\n\n@id(\"demo.limits.limit\")\nfn LIMIT() -> i64\n{\n    3\n}\n\n@id(\"demo.limits.twice\")\nfn TWICE(n: i64) -> i64\n{\n    n + n\n}\n",
        ),
        (
            "src/tests.spx",
            "module demo.tests;\n\n@id(\"demo.tests.main\")\nfn main() -> i64\n{\n    0\n}\n",
        ),
    ] {
        fs::write(root.join(path), text).unwrap();
    }
    let result = cli(&root, &["semaprax.toml", "--lint", "--json"]);
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(result.status.success(), "{text}");
    let found: Vec<serde_json::Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .filter(|row: &serde_json::Value| row["code"] == "SPX-LINT022")
        .collect();
    // `TWICE` takes a value, so it is no constant.
    assert_eq!(found.len(), 1, "{text}");
    let line = found[0]["location"]["line"].as_u64().unwrap() as usize;
    assert!(app.lines().nth(line - 1).unwrap().contains("LIMIT =>"));
    let message = found[0]["message"].as_str().unwrap();
    assert!(
        message.contains("does not compare with `LIMIT()`"),
        "{message}"
    );
    fs::remove_dir_all(root).unwrap();
}
