//! `check --lint` on Projects and on files with imports.
use super::*;

const MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "demo"
version = "0.1.0"
profile = "environment-io.v1"

[modules]
entry = "demo.app"
sources = ["src/app.spx", "src/log.spx", "src/tests.spx"]
tests = ["demo.tests"]

[exports]
web = []

[command]
function = "demo.app.inspect"

[capabilities]
required = ["process.environment.read", "process.stdout.write"]

[dependencies]
std.env = "=0.1.0"
std.format = "=0.1.0"
std.io = "=0.1.0"
"#;
const APP: &str = r#"module demo.app;
use type @id("std.io.writer") from std.io as Writer;
use type @id("demo.log.entry") from demo.log as Entry;
use function @id("demo.log.read-entry") from demo.log as read_entry;
use function @id("demo.log.show") from demo.log as show;
use function @id("std.env.value-into") from std.env as value_into;
use function @id("std.io.writer.from-bytes") from std.io as writer_from_bytes;
use function @id("std.io.writer.finish") from std.io as writer_finish;

permit { process.environment.read, process.stdout.write }

@id("demo.app.writer")
fn through_writer() -> usize
    uses { process.environment.read, process.stdout.write }
{
    let output = value_into(0usize, writer_from_bytes(bytes_zeroed(5usize)));
    let data = writer_finish(output);
    stdout_append(bytes_as_slice(data))
}

@id("demo.app.value")
fn through_value() -> usize
    uses { process.environment.read, process.stdout.write }
{
    let entry = read_entry(0usize);
    match own entry { Entry { label, value } => show(string_as_str(value)), }
}

@id("demo.app.label")
fn through_label() -> usize
    uses { process.environment.read, process.stdout.write }
{
    let entry = read_entry(0usize);
    match own entry { Entry { label, value } => show(string_as_str(label)), }
}

@id("demo.app.accepted")
fn accepted() -> usize
    uses { process.environment.read, process.stdout.write }
{
    let text = env_value_utf8(0usize);
    @audit("public setting") let count = show(text);
    count
}

@id("demo.app.inspect")
fn inspect() -> bool
    uses { process.environment.read, process.stdout.write }
{
    accepted() == 5usize
}

@id("demo.app.main")
fn main() -> i64
{
    let _unused = 1;
    _unused
}
"#;
const LOG: &str = r#"module demo.log;

permit { process.environment.read, process.stdout.write }

@id("demo.log.entry")
record Entry {
    @id("demo.log.entry.label")
    label: string,
    @id("demo.log.entry.value")
    value: string,
}

@id("demo.log.show")
fn show(text: borrow str) -> usize
    uses { process.stdout.write }
{
    stdout_append(str_as_bytes(text))
}

@id("demo.log.read-entry")
fn read_entry(index: usize) -> Entry
    uses { process.environment.read }
{
    let value = env_value_utf8(index);
    Entry { label: "entry", value: string_from_str(value) }
}
"#;
const TESTS: &str = r#"module demo.tests;
use function @id("demo.log.show") from demo.log as show;

permit { process.stdout.write }

@id("demo.tests.conformance")
fn conformance() -> bool
    uses { process.stdout.write }
{
    let text = "fixed";
    show(string_as_str(text)) == 5usize
}

@id("demo.tests.main")
fn main() -> i64
{
    0
}
"#;

fn project() -> PathBuf {
    let root = fixture();
    fs::create_dir(root.join("src")).unwrap();
    for (path, text) in [
        ("semaprax.toml", MANIFEST),
        ("src/app.spx", APP),
        ("src/log.spx", LOG),
        ("src/tests.spx", TESTS),
    ] {
        fs::write(root.join(path), text).unwrap();
    }
    root
}

/// The JSON rows of a passing run; the last one is the summary.
fn rows(root: &Path, arguments: &[&str]) -> Vec<serde_json::Value> {
    let result = cli(root, arguments);
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(result.status.success(), "{text}");
    assert!(result.stderr.is_empty());
    let rows = text.lines().map(|line| serde_json::from_str(line).unwrap());
    rows.collect()
}

#[test]
fn lint_project_follows_flows_across_modules_and_dependencies() {
    let root = project();
    let found = rows(&root, &["semaprax.toml", "--lint", "--json"]);
    let (summary, found) = found.split_last().unwrap();
    assert_eq!(summary["status"], "verified");
    assert_eq!(summary["lint"]["total"], 3, "{found:?}");
    assert_eq!(
        summary["lint"]["modules"],
        serde_json::json!([
            {"path":"src/app.spx","total":3},
            {"path":"src/log.spx","total":0},
            {"path":"src/tests.spx","total":0}
        ])
    );
    assert!(found.iter().all(|row| row["path"] == "src/app.spx"));
    let line = |row: &serde_json::Value| {
        let line = row["location"]["line"].as_u64().unwrap() as usize;
        APP.lines().nth(line - 1).unwrap()
    };
    // `std.env` writes the value into a `Writer`, and `std.io` returns its data.
    assert_eq!(found[0]["code"], "SPX-LINT010");
    assert!(line(&found[0]).contains("stdout_append(bytes_as_slice(data))"));
    let message = found[0]["message"].as_str().unwrap();
    assert!(message.contains("from `env_value_utf8` at "), "{message}");
    assert!(message.contains("env.spx:"), "{message}");
    assert!(message.ends_with("reaches standard output through `stdout_append`"));
    // A record of another module: its `value` holds the text, its `label` not.
    assert_eq!(found[1]["code"], "SPX-LINT010");
    assert!(line(&found[1]).contains("show(string_as_str(value))"));
    let message = found[1]["message"].as_str().unwrap();
    assert!(message.contains("at src/log.spx:"), "{message}");
    assert!(message.contains("`show`, which leads to `stdout_append` at src/log.spx:"));
    // The other rules read each module too.
    assert_eq!(found[2]["code"], "SPX-LINT002");

    // A directory, its manifest and the default order give the same report.
    let directory = cli(&root, &[".", "--lint"]);
    let manifest = cli(&root, &["semaprax.toml", "--lint"]);
    same_result(&directory, &manifest);
    let text = String::from_utf8(directory.stdout).unwrap();
    assert!(text.contains("  src/app.spx lint warnings 3\n"), "{text}");
    assert!(text.ends_with("lint warnings 3, shown 3, omitted 0\n"));
    for (arguments, code) in [
        (&["semaprax.toml", "--lint", "--fatal-warnings"][..], 1),
        (&["semaprax.toml", "--lint", "--fix-plan", "--json"][..], 2),
        (&["semaprax.toml", "--lint", "--review", "--json"][..], 2),
    ] {
        assert_eq!(cli(&root, arguments).status.code(), Some(code));
    }

    // One acceptance removes one finding, and only in its own module.
    let write = "let entry = read_entry(0usize);\n    match own entry { Entry { label, value } => show(string_as_str(value)), }";
    assert!(APP.contains(write));
    let accepted = "let entry = read_entry(0usize);\n    match own entry { Entry { label, value } => { @audit(\"shown\") let count = show(string_as_str(value)); count }, }";
    let source = APP.replace(write, accepted);
    let program = semaprax::parse(&source, Path::new("src/app.spx")).unwrap();
    fs::write(
        root.join("src/app.spx"),
        semaprax::format::canonical(&program),
    )
    .unwrap();
    let left = rows(&root, &["semaprax.toml", "--lint", "--json"]);
    assert_eq!(left.last().unwrap()["lint"]["total"], 2, "{left:?}");

    // A refused Project has no lint report.
    fs::write(
        root.join("src/log.spx"),
        LOG.replace("text: borrow str", "text: i64"),
    )
    .unwrap();
    let refused = cli(&root, &["semaprax.toml", "--lint", "--json"]);
    assert_eq!(refused.status.code(), Some(1));
    let text = String::from_utf8(refused.stdout).unwrap();
    assert!(
        !text.contains("SPX-LINT") && !text.contains("verified"),
        "{text}"
    );
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_project_reads_a_file_with_imports_through_its_project() {
    let root = project();
    let all = rows(&root, &["semaprax.toml", "--lint", "--json"]);
    let file = rows(&root, &["src/app.spx", "--lint", "--json"]);
    assert_eq!(all[..3], file[..3]);
    assert_eq!(file[3]["path"], "src/app.spx");
    assert_eq!(
        file[3]["lint"]["modules"],
        serde_json::json!([{"path":"src/app.spx","total":3}])
    );
    let quiet = rows(
        &root,
        &["src/tests.spx", "--lint", "--fatal-warnings", "--json"],
    );
    assert_eq!(quiet.len(), 1);
    // Outside its Project an import still has no meaning.
    fs::write(root.join("src/other.spx"), TESTS).unwrap();
    for path in ["src/other.spx", "alone.spx"] {
        fs::write(root.join(path), TESTS).unwrap();
        let refused = cli(&root, &[path, "--lint", "--json"]);
        assert_eq!(refused.status.code(), Some(1));
        assert!(String::from_utf8(refused.stdout)
            .unwrap()
            .contains("SPX-G172"));
    }
    fs::remove_file(root.join("semaprax.toml")).unwrap();
    let refused = cli(&root, &["src/app.spx", "--lint"]);
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8(refused.stderr)
        .unwrap()
        .contains("SPX-G172"));
    fs::remove_dir_all(root).unwrap();
}

const CHECKED_MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "checked"
version = "0.1.0"
profile = "source-command.v1"

[modules]
entry = "demo.app"
sources = ["src/app.spx", "src/check.spx", "src/sink.spx", "src/tests.spx"]
tests = ["demo.tests"]

[exports]
web = []

[command]
function = "demo.app.main"
input = "argv-utf8+file-text.v1"

[capabilities]
required = ["fs.read", "process.args.read"]

[targets]
matrix = ["native64"]
"#;
const CHECK: &str = r#"module demo.check;

@id("demo.check.allowed")
fn allowed(name: borrow str) -> bool
{
    name == str"a.txt" || name == str"b.txt"
}
"#;
const SINK: &str = r#"module demo.sink;

permit { fs.read }

@id("demo.sink.open")
fn open(path: borrow str) -> i64
    uses { fs.read }
{
    let text = file_read_text(path);
    0
}
"#;
const PLAIN_TESTS: &str = r#"module demo.tests;

@id("demo.tests.main")
fn main() -> i64
{
    0
}
"#;

/// A Project counts the flows it does not follow as a single file does.
#[test]
fn lint_project_counts_the_flows_that_end_in_a_container() {
    let root = fixture();
    fs::create_dir(root.join("src")).unwrap();
    let kept = "let mut items = vec_with_capacity<string>(1usize);\n    items = vec_push<string>(items, string_from_str(name));\n    0";
    for (path, text) in [
        ("semaprax.toml", CHECKED_MANIFEST),
        ("src/check.spx", CHECK),
        ("src/sink.spx", SINK),
        ("src/tests.spx", PLAIN_TESTS),
        ("src/app.spx", &command(kept)),
    ] {
        fs::write(root.join(path), text).unwrap();
    }
    let summary = |path: &str| {
        let found = rows(&root, &[path, "--lint", "--json"]);
        found.last().unwrap()["lint"].clone()
    };
    assert_eq!(summary("semaprax.toml")["unfollowed"], 1);
    // The standalone control needs its own entrypoint.
    fs::write(
        root.join("control.spx"),
        format!("{CHECK}\n@id(\"control.main\") fn main() -> i64 {{ 0 }}\n"),
    )
    .unwrap();
    assert!(summary("control.spx").get("unfollowed").is_none());
    fs::remove_dir_all(root).unwrap();
}

/// The source is read here, checked in `demo.check` and opened in `demo.sink`.
fn command(body: &str) -> String {
    format!(
        "module demo.app;\nuse function @id(\"demo.check.allowed\") from demo.check as allowed;\nuse function @id(\"demo.sink.open\") from demo.sink as open;\n\npermit {{ fs.read, process.args.read }}\n\n@id(\"demo.app.main\")\nfn main() -> i64\n    uses {{ fs.read, process.args.read }}\n{{\n    let name = arg_utf8(0usize);\n    {body}\n}}\n"
    )
}

#[test]
fn lint_project_follows_input_from_source_past_a_check_to_a_sink() {
    let root = fixture();
    fs::create_dir(root.join("src")).unwrap();
    for (path, text) in [
        ("semaprax.toml", CHECKED_MANIFEST),
        ("src/check.spx", CHECK),
        ("src/sink.spx", SINK),
        ("src/tests.spx", PLAIN_TESTS),
    ] {
        fs::write(root.join(path), text).unwrap();
    }
    let lint = |body: &str| {
        fs::write(root.join("src/app.spx"), command(body)).unwrap();
        let mut found = rows(&root, &["semaprax.toml", "--lint", "--json"]);
        found.pop();
        found.retain(|row| row["code"] == "SPX-LINT013");
        found
    };
    assert_eq!(
        lint("if allowed(name) { open(name) } else { 0 }"),
        Vec::<serde_json::Value>::new()
    );
    let found = lint("if allowed(name) { 0 } else { open(name) }");
    assert_eq!(found.len(), 1, "{found:?}");
    let found = lint("open(name)");
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["path"], "src/app.spx");
    let message = found[0]["message"].as_str().unwrap();
    assert!(message.contains("text from `arg_utf8` at "), "{message}");
    assert!(
        message.contains("through `open`, which leads to `file_read_text` at src/sink.spx:"),
        "{message}"
    );
    fs::remove_dir_all(root).unwrap();
}
