//! SPX-LINT014: a computed value that nothing reads.
use super::*;

const SOURCE: &str = r#"module app.unread;

permit { clock.read, process.stdout.write }

@id("u.point")
record Point { @id("u.point.x") x: i64, }

@id("u.valid")
fn valid(n: i64) -> bool { n > 0 }

@id("u.parse")
fn parse(n: i64) -> Result<i64, i64>
{
    if n > 0 { Result<i64, i64>::Ok { value: n } } else { Result<i64, i64>::Err { error: 1 } }
}

@id("u.save")
fn save(n: i64) -> Result<i64, i64>
    uses { clock.read }
{
    parse(n)
}

@id("u.show")
fn show(n: i64) -> i64
    uses { clock.read }
{
    n
}

@id("u.assure")
fn assure(n: i64)
    requires n > 0
{
}

@id("u.first")
fn first<T>(left: T, right: i64) -> i64 { right }

@id("u.reported")
fn reported(n: i64) -> i64
{
    let answer = valid(n); // Value
    let sum = n + 1; // Computed
    let parsed = parse(n); // Error
    let point = Point { x: n }; // Computed
    let picked = if n > 1 { valid(n) } else { false }; // Computed
    let generic = first<i64>(n, 2); // Value
    valid(n); // Dropped
    while valid(n) { let inner = valid(n); } // Value
    n
}

@id("u.write")
fn write(text: borrow str) -> i64
    uses { process.stdout.write }
{
    let count = stdout_write(str_as_bytes(text));
    0
}

@id("u.effects")
fn effects(n: i64) -> i64
    uses { clock.read }
{
    let saved = save(n); // Error
    let shown = show(n);
    show(n);
    n
}

@id("u.silent")
fn silent(n: i64) -> Result<i64, i64>
{
    let _checked = valid(n);
    let read = valid(n);
    let text = "a";
    let moved = text;
    let mut kept = parse(n);
    kept = parse(n + 1);
    assure(n);
    let literal = 5;
    if n > 0 { let twice = valid(n); }
    let twice = valid(n);
    if read && twice { parse(n) } else { parse(1) }
}

@id("u.early")
fn early(n: i64) -> Result<i64, i64>
{
    let value = parse(n)?;
    Result<i64, i64>::Ok { value: 1 }
}

@id("app.main")
fn main() -> i64 { 0 }
"#;

#[test]
fn lint_reports_values_that_nothing_reads() {
    let root = fixture();
    let mut rows = lint_rows(&root, SOURCE);
    let summary = rows.pop().unwrap();
    assert_eq!(summary["status"], "verified", "{summary}");
    let found: Vec<_> = rows
        .iter()
        .filter(|row| row["code"] == "SPX-LINT014")
        .map(|row| {
            let message = row["message"].as_str().unwrap();
            let kind = if message.contains("unnoticed") {
                "Error"
            } else if message.starts_with("the result of") {
                "Dropped"
            } else if message.ends_with("is computed but never read") {
                "Computed"
            } else {
                "Value"
            };
            (row["location"]["line"].as_u64().unwrap() as usize, kind)
        })
        .collect();
    let expected: Vec<_> = SOURCE
        .lines()
        .enumerate()
        .filter_map(|(index, line)| {
            Some((
                index + 1,
                line.split_once("; ")
                    .and_then(|_| line.rsplit_once("// "))?
                    .1,
            ))
        })
        .collect();
    assert_eq!(found, expected, "{rows:#?}");
    let answer = rows
        .iter()
        .find(|row| row["message"].as_str().unwrap().starts_with("`answer`"))
        .unwrap();
    assert_eq!(
        answer["message"],
        "`answer` is never read, so the result of `valid` is ignored"
    );
    assert!(answer["help"].as_str().unwrap().contains("`_answer`"));

    // The review binds each finding, and the plan leaves it to the author.
    fs::write(root.join("input.spx"), SOURCE).unwrap();
    let review = cli(&root, &["input.spx", "--lint", "--review", "--json"]);
    assert!(review.status.success(), "{review:?}");
    let review: serde_json::Value = serde_json::from_slice(&review.stdout).unwrap();
    assert_eq!(review["counts"]["SPX-LINT014"], expected.len());
    let subjects: Vec<_> = review["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|row| row["code"] == "SPX-LINT014")
        .map(|row| row["subject"].as_str().unwrap())
        .collect();
    assert!(subjects.contains(&"answer") && subjects.contains(&"valid"));
    let lines = cli(&root, &["input.spx", "--lint", "--review", "--lines"]);
    assert!(String::from_utf8_lossy(&lines.stdout).contains(" unread value answer\n"));
}

/// Whether a call has effects is known across the sources of a Project.
#[test]
fn lint_follows_unread_results_through_imports() {
    let root = fixture();
    let project = root.join("shop");
    fs::create_dir_all(project.join("src")).unwrap();
    for (path, text) in [
        ("semaprax.toml", "schema = \"semaprax.project.v1\"\nname = \"shop\"\nentry = \"shop.app\"\nsources = [\"src/app.spx\", \"src/core.spx\", \"src/tests.spx\"]\nweb_exports = [\"shop.in_stock\"]\ntests = [\"shop.tests\"]\n"),
        ("src/app.spx", "module shop.app;\nuse function @id(\"shop.in_stock\") from shop.core as in_stock;\n\n@id(\"shop.app.main\")\nfn main() -> i64\n{\n    let available = in_stock(3);\n    in_stock(4);\n    7\n}\n"),
        ("src/core.spx", "module shop.core;\n\n@id(\"shop.in_stock\")\nfn in_stock(count: i64) -> bool\n{\n    count > 0\n}\n"),
        ("src/tests.spx", "module shop.tests;\n\n@id(\"shop.tests.main\")\nfn main() -> i64\n{\n    0\n}\n"),
    ] {
        fs::write(project.join(path), text).unwrap();
    }
    let output = cli(&root, &["shop", "--lint"]);
    let shown = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{output:?}");
    for (message, place) in [
        (
            "`available` is never read, so the result of `in_stock` is ignored",
            "src/app.spx:7:9",
        ),
        (
            "the result of `in_stock` is ignored and the call has no effect",
            "src/app.spx:8:5",
        ),
    ] {
        assert!(
            shown.contains(&format!("warning[SPX-LINT014]: {message} at {place}")),
            "{shown}"
        );
    }
}
