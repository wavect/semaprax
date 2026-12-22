//! `semaprax test --coverage` (`docs/PROJECT-TEST-CASES-V1.md`).
use crate::cli_fixture::{calculator, cli};
use crate::standalone_cli::{stderr, stdout};

const CORE: &str = r#"module calculator.core;

@id("calculator.unused")
fn unused(value: i64) -> i64
{
    if value > 0 { 1 } else { 2 }
}

@id("calculator.clamp")
fn clamp(value: i64) -> i64
{
    if value > 9 {
        9
    } else {
        value
    }
}

@id("calculator.kind")
fn kind(value: i64) -> i64
{
    match value {
        0 => 10,
        1 => 20,
        _ => 30,
    }
}

@id("calculator.sum")
fn sum(count: i64) -> i64
{
    let mut total = 0;
    let mut index = 0;
    while index < count {
        if index == 5 {
            total = total + 100;
        }
        total = total + index;
        index = index + 1;
    }
    total
}

@id("calculator.pick")
fn pick<T>(left: T, right: T, first: bool) -> T
{
    if first { left } else { right }
}
"#;

const TESTS: &str = r#"module calculator.tests;
use function @id("calculator.clamp") from calculator.core as clamp;
use function @id("calculator.kind") from calculator.core as kind;
use function @id("calculator.sum") from calculator.core as sum;
use function @id("calculator.total") from calculator.core as total;

@id("calculator.tests.main")
fn main() -> i64
{
    if clamp(3) == 3 { 0 } else { 1 }
}

@id("calculator.tests.kind")
fn test_kind() -> i64
{
    if kind(1) == 20 && sum(3) == 3 && total() == 3 { 0 } else { 1 }
}
"#;

const TOTAL: &str = r#"
@id("calculator.total")
fn total() -> i64
{
    if pick<bool>(true, false, true) { pick<i64>(3, 4, true) } else { 0 }
}
"#;

#[test]
fn coverage_reports_unreached_functions_and_branches_within_a_budget() {
    let fixture = calculator("coverage");
    let write = |name: &str, text: &str| {
        std::fs::write(fixture.root.join("src").join(name), text).unwrap();
    };
    write("core.spx", &format!("{CORE}{TOTAL}"));
    write("tests.spx", TESTS);
    write(
        "app.spx",
        "module calculator.app;\n\n@id(\"calculator.app.main\")\nfn main() -> i64\n{\n    0\n}\n",
    );
    let manifest = std::fs::read_to_string(fixture.root.join("semaprax.toml")).unwrap();
    let exports = manifest
        .lines()
        .find(|line| line.starts_with("web_exports"))
        .unwrap();
    std::fs::write(
        fixture.root.join("semaprax.toml"),
        manifest.replace(exports, "web_exports = [\"calculator.clamp\"]"),
    )
    .unwrap();

    let line = |text: &str| {
        let source = format!("{CORE}{TOTAL}");
        source[..source.find(text).unwrap()].matches('\n').count() + 1
    };
    let plain = cli(&fixture.root, &["test"]);
    assert!(plain.status.success(), "{}", stderr(&plain));
    let covered = cli(&fixture.root, &["test", "--coverage"]);
    assert!(covered.status.success(), "{}", stderr(&covered));
    assert!(covered.stderr.is_empty());
    let text = stdout(&covered);
    // The ordinary report is an unchanged prefix.
    let report = text.strip_prefix(&stdout(&plain)).unwrap();
    let mut rows = report.lines();
    assert_eq!(
        rows.next().unwrap(),
        "coverage: 5 of 7 functions called; 6 of 12 branches run in them"
    );
    let rows: Vec<&str> = rows.collect();
    let expected = [
        ("src/app.spx:4:", "calculator.app.main: never called"),
        ("fn unused", "calculator.unused: never called"),
        ("if value > 9", "calculator.clamp: then branch not run"),
        ("0 => 10", "calculator.kind: match arm not run"),
        ("_ => 30", "calculator.kind: match arm not run"),
        ("if index == 5", "calculator.sum: then branch not run"),
        ("if first", "calculator.pick: else branch not run"),
        ("if pick<bool>", "calculator.total: else branch not run"),
    ];
    assert_eq!(rows.len(), expected.len(), "{report}");
    for (row, (place, tail)) in rows.iter().zip(expected) {
        let place = if place.starts_with("src/") {
            place.to_owned()
        } else {
            format!("src/core.spx:{}:", line(place))
        };
        assert!(row.starts_with(&place) && row.ends_with(tail), "{row}");
    }

    let small = cli(&fixture.root, &["test", "--coverage", "--max-bytes", "200"]);
    assert!(small.status.success(), "{}", stderr(&small));
    let small = stdout(&small);
    let small = small.strip_prefix(&stdout(&plain)).unwrap();
    assert!(small.len() <= 200, "{small}");
    assert!(small.ends_with(" more; raise --max-bytes\n"), "{small}");
    assert!(report.starts_with(small.rsplit_once("omitted: ").unwrap().0));

    // A failing suite keeps its status and its stderr.
    write("tests.spx", &TESTS.replace("== 20", "== 21"));
    let plain = cli(&fixture.root, &["test"]);
    let failed = cli(&fixture.root, &["test", "--coverage"]);
    assert_eq!(failed.status.code(), Some(1));
    assert_eq!(failed.stderr, plain.stderr);
    assert!(stdout(&failed).starts_with("coverage: "));

    let refused = cli(&fixture.root, &["test", "--coverage", "--json"]);
    assert_eq!(refused.status.code(), Some(2));
    assert!(refused.stdout.is_empty());
}
