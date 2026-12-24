//! Locals that the parser generates are never reported.
use super::*;

/// Tuples, text and range `match`, map and vector literals, every `for` form
/// and `println` inside and outside a loop.
const SOURCE: &str = r#"// Each construct below makes the parser generate a local.
module app.generated;
permit { process.stdout.write }

@id("app.pair")
fn pair() -> (i64, i64) {
    (3, 4)
}

@id("app.kind")
fn kind(value: i64) -> i64 {
    match string_from_i64(value) { "1" => 1, "2" => 2, _ => 0, }
}

@id("app.size")
fn size(value: i64) -> i64 {
    match value + 1 { 0..10 => 1, 10..=20 => 2, _ => 3, }
}

@id("app.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let (mut a, mut b) = pair();
    (a, b) = (b, a);
    let mut counts: Map<string, i64> = map_new<string, i64>(4usize);
    counts["a"] = a;
    counts["b"] = b;
    let mut total = 0;
    for (word, count) in counts {
        println(word);
        total = total + count;
        0
    }
    let names: Vec<string> = ["x", "y"];
    for name in names {
        println(string_from_i64(total));
        println(name);
        0
    }
    for letter in "xyz" {
        println("letter");
        if letter == 'x' { total += 1; }
        0
    }
    for index in 0..2 {
        println("fixed");
        total += size(index) + kind(index);
        0
    }
    let value = 3;
    if total > value { println("large"); }
    total;
    0
}
"#;

#[test]
fn lint_never_reports_a_generated_name() {
    let root = fixture();
    let parsed = semaprax::parse(SOURCE, Path::new("lint.spx")).unwrap();
    // `fmt` writes the generated names out, so they also reach a source file.
    let formatted = semaprax::format::canonical(&parsed);
    assert!(formatted.matches("let _if").count() >= 12, "{formatted}");
    assert!(formatted.contains("let mut _if"), "{formatted}");
    assert!(formatted.contains("{ _if"), "{formatted}");
    for source in [SOURCE, &formatted] {
        let mut rows = lint_rows(&root, source);
        assert_eq!(rows.pop().unwrap()["lint"]["total"], 1, "{rows:?}");
        // The authored statement `total;` is the only finding.
        assert_eq!(rows[0]["code"], "SPX-LINT001");
        let quiet = source.replace("    total;\n", "");
        assert_ne!(quiet, source);
        fs::write(root.join("lint.spx"), &quiet).unwrap();
        let fatal = cli(&root, &["lint.spx", "--lint", "--fatal-warnings"]);
        assert!(
            fatal.status.success(),
            "{}",
            String::from_utf8_lossy(&fatal.stderr)
        );
        let review = cli(&root, &["lint.spx", "--lint", "--review", "--json"]);
        assert!(review.status.success());
        let review: serde_json::Value = serde_json::from_slice(&review.stdout).unwrap();
        for finding in review["findings"].as_array().unwrap() {
            assert!(
                !finding["subject"].as_str().unwrap().contains("_if"),
                "{finding}"
            );
        }
    }
    // Only the generated form is exempt; a near miss is an authored name.
    for (name, count) in [("_if7", 0), ("_if", 1), ("_if07", 1), ("_if7a", 1)] {
        let source = format!(
            "module app.names;\n@id(\"app.main\") fn main() -> i64 {{ let {name} = 1; {name} }}\n"
        );
        let rows = lint_rows(&root, &source);
        let found = rows.iter().filter(|row| row["code"] == "SPX-LINT002");
        assert_eq!(found.count(), count, "{name}");
    }
    fs::remove_dir_all(root).unwrap();
}
