//! `check --lint` on a Project without a `profile` that runs as one program.
use super::*;

const MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "joined-lint"
version = "0.1.0"

[modules]
entry = "joined.app"
sources = ["src/app.spx", "src/batch.spx", "src/parser.spx", "src/spare.spx", "src/tests.spx"]
tests = ["joined.tests"]

[exports]
web = ["joined.app.main"]
"#;
const APP: &str = r#"module joined.app;
use function @id("joined.batch.total") from joined.batch as total;

@id("joined.app.main")
fn main() -> i64
{
    total(3)
}
"#;
/// `describe` is also a name of `joined.spare`, so the join respells it.
const BATCH: &str = r#"module joined.batch;
use function @id("joined.parser.field") from joined.parser as field;
use function @id("joined.parser.count") from joined.parser as count;
use function @id("joined.parser.even") from joined.parser as even;
use function @id("joined.parser.small") from joined.parser as small;
use function @id("joined.parser.same") from joined.parser as same;

@id("joined.batch.settings")
record Settings {
    @id("joined.batch.settings.retries")
    retries: i64,
    @id("joined.batch.settings.delay")
    delay: i64,
}

@id("joined.batch.describe")
fn describe(entries: borrow Vec<i64>) -> Result<Settings, i64>
{
    let retries = field(entries, 7);
    match retries {
        Some(found) => Ok(Settings { retries: found, delay: 1 }),
        None => Ok(Settings { retries: 0, delay: 0 }),
    }
}

@id("joined.batch.total")
fn total(seed: i64) -> i64
{
    let entries = vec_of<i64>(seed, 4);
    let known = match describe(entries) { Ok(settings) => settings.retries, Err(code) => code, };
    let evens = count<i64>(vec_of<i64>(seed, 4), even);
    let smalls = count<i64>(vec_of<i64>(seed, 4), small);
    let flags = count<bool>(vec_of<bool>(true, false), same);
    known + evens + smalls + flags
}
"#;
/// `count` has one finding, which every instance of it shows again.
const PARSER: &str = r#"module joined.parser;

@id("joined.parser.field")
fn field(entries: borrow Vec<i64>, key: i64) -> Option<i64>
{
    let first = vec_get<i64>(entries, 0usize);
    if first == key { Option<i64>::Some { value: vec_get<i64>(entries, 1usize) } } else { Option<i64>::None {} }
}

@id("joined.parser.count")
fn count<T>(values: own Vec<T>, keep: fn(T) -> bool) -> i64
{
    let index = 0usize;
    let unread = index + 1usize;
    if keep(values[index]) { 1 } else { 0 }
}

@id("joined.parser.same")
fn same(value: bool) -> bool
{
    value
}

@id("joined.parser.even")
fn even(value: i64) -> bool
{
    value % 2 == 0
}

@id("joined.parser.small")
fn small(value: i64) -> bool
{
    value < 9
}
"#;
/// Nothing imports this module.
const SPARE: &str = r#"module joined.spare;

@id("joined.spare.describe")
fn describe(value: i64) -> i64
{
    let spare = 1;
    value
}
"#;
const TESTS: &str = r#"module joined.tests;

@id("joined.tests.main")
fn main() -> i64
{
    0
}
"#;
const SOURCES: [(&str, &str); 5] = [
    ("src/app.spx", APP),
    ("src/batch.spx", BATCH),
    ("src/parser.spx", PARSER),
    ("src/spare.spx", SPARE),
    ("src/tests.spx", TESTS),
];

fn format_project(root: &Path) {
    let fmt = Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .args(["fmt", "."])
        .current_dir(root)
        .output()
        .unwrap();
    assert!(fmt.status.success(), "{fmt:?}");
}

fn project() -> PathBuf {
    let root = fixture();
    fs::create_dir(root.join("src")).unwrap();
    fs::write(root.join("semaprax.toml"), MANIFEST).unwrap();
    for (path, text) in SOURCES {
        fs::write(root.join(path), text).unwrap();
    }
    format_project(&root);
    root
}

fn snapshot(root: &Path) -> Vec<String> {
    let paths = SOURCES.iter().map(|(path, _)| *path);
    paths
        .chain(["semaprax.toml"])
        .map(|path| fs::read_to_string(root.join(path)).unwrap())
        .collect()
}

/// The findings of a passing run and its summary.
fn rows(root: &Path, input: &str) -> (Vec<serde_json::Value>, serde_json::Value) {
    let result = cli(root, &[input, "--lint", "--json"]);
    let text = String::from_utf8(result.stdout).unwrap();
    assert!(result.status.success(), "{text}");
    assert!(result.stderr.is_empty());
    let mut rows: Vec<serde_json::Value> = text
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let summary = rows.pop().unwrap();
    (rows, summary)
}

/// The text at the range of a finding, in the file that the finding names.
fn marked(root: &Path, row: &serde_json::Value) -> String {
    let source = fs::read_to_string(root.join(row["path"].as_str().unwrap())).unwrap();
    let at = |name: &str| row["location"][name].as_u64().unwrap() as usize;
    let before = &source[..at("start")];
    assert_eq!(before.matches('\n').count() + 1, at("line"), "{row}");
    source[at("start")..at("end")].to_owned()
}

fn refused(root: &Path, code: &str) {
    for json in [true, false] {
        let mut arguments = vec!["semaprax.toml", "--lint"];
        arguments.extend(json.then_some("--json"));
        let result = cli(root, &arguments);
        assert_eq!(result.status.code(), Some(1));
        let text = String::from_utf8([result.stdout, result.stderr].concat()).unwrap();
        assert!(text.contains(code), "{text}");
        assert!(!text.contains("SPX-LINT"), "{text}");
        assert!(!text.contains("verified"), "{text}");
    }
}

#[test]
fn lint_joined_accepts_the_first_match_application() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/first-match");
    let checked = cli(&root, &[".", "--json"]);
    assert!(checked.status.success());
    let checked: serde_json::Value = serde_json::from_slice(&checked.stdout).unwrap();
    let (found, summary) = rows(&root, ".");
    assert_eq!(summary["status"], "verified");
    assert_eq!(summary["revision"], checked["revision"]);
    for flags in [&[".", "--sarif"][..], &[".", "--lint", "--sarif"][..]] {
        let report = cli(&root, flags);
        assert!(report.status.success(), "{report:?}");
        let doc: serde_json::Value = serde_json::from_slice(&report.stdout).unwrap();
        let results = doc["runs"][0]["results"].as_array().unwrap();
        if flags.contains(&"--lint") {
            assert_eq!(results.len(), found.len());
        } else {
            assert!(results.is_empty(), "{results:?}");
        }
    }
    assert_eq!(summary["lint"]["total"], found.len());
    let modules = summary["lint"]["modules"].as_array().unwrap();
    let paths: Vec<_> = modules.iter().map(|module| &module["path"]).collect();
    assert_eq!(
        paths,
        [
            "src/app.spx",
            "src/records.spx",
            "src/search.spx",
            "src/tests.spx"
        ]
    );
    let human = cli(&root, &[".", "--lint"]);
    assert!(human.status.success());
    assert!(String::from_utf8(human.stdout)
        .unwrap()
        .starts_with("verified "));
}

#[test]
fn lint_joined_places_each_finding_once_in_its_own_source() {
    let root = project();
    let before = snapshot(&root);
    let (found, summary) = rows(&root, "semaprax.toml");
    assert_eq!(
        summary["lint"]["modules"],
        serde_json::json!([
            {"path":"src/app.spx","total":0},
            {"path":"src/batch.spx","total":1},
            {"path":"src/parser.spx","total":1},
            {"path":"src/spare.spx","total":1},
            {"path":"src/tests.spx","total":0}
        ]),
        "{found:#?}"
    );
    let codes: Vec<_> = found.iter().map(|row| &row["code"]).collect();
    assert_eq!(codes, ["SPX-LINT024", "SPX-LINT014", "SPX-LINT003"]);
    // `fmt` may write the constructor out, so only its fields are fixed.
    assert!(marked(&root, &found[0]).contains("delay: 0"), "{found:#?}");
    assert_eq!(marked(&root, &found[1]), "unread");
    assert_eq!(marked(&root, &found[2]), "spare");
    // Each range lies in the function with this stable identity.
    for (row, id) in found.iter().zip([
        "joined.batch.describe",
        "joined.parser.count",
        "joined.spare.describe",
    ]) {
        let source = fs::read_to_string(root.join(row["path"].as_str().unwrap())).unwrap();
        let start = row["location"]["start"].as_u64().unwrap() as usize;
        let (_, last) = source[..start].rsplit_once("@id(\"").unwrap();
        assert!(last.starts_with(&format!("{id}\")")), "{row}");
    }
    // The message counts lines in the file too, not in the joined text.
    let batch = fs::read_to_string(root.join("src/batch.spx")).unwrap();
    let (line, text) = batch
        .lines()
        .enumerate()
        .find(|(_, line)| line.contains("field(entries, 7)"))
        .unwrap();
    let column = text.find("field(").unwrap() + 1;
    let message = found[0]["message"].as_str().unwrap();
    let start = format!("`None` from `field` at {}:{column} becomes `Ok`", line + 1);
    assert!(message.starts_with(&start), "{message}");

    // The directory, a second run and the human form agree.
    assert_eq!(rows(&root, ".").0, found);
    let human = cli(&root, &["semaprax.toml", "--lint"]);
    assert!(human.status.success());
    let warnings = String::from_utf8(human.stderr).unwrap();
    for row in &found {
        let place = format!(
            "{}:{}:{}",
            row["path"].as_str().unwrap(),
            row["location"]["line"],
            row["location"]["column"]
        );
        assert_eq!(warnings.matches(&place).count(), 1, "{place}\n{warnings}");
    }
    let text = String::from_utf8(human.stdout).unwrap();
    assert!(text.ends_with("lint warnings 3, shown 3, omitted 0\n"));
    let fatal = cli(&root, &["semaprax.toml", "--lint", "--fatal-warnings"]);
    assert_eq!(fatal.status.code(), Some(1));

    // A file with imports is read through the same Project.
    let (own, summary) = rows(&root, "src/batch.spx");
    assert_eq!(own, found[..1]);
    assert_eq!(
        summary["lint"]["modules"],
        serde_json::json!([{"path":"src/batch.spx","total":1}])
    );
    assert_eq!(snapshot(&root), before);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_joined_takes_a_reviewed_reason_and_a_correction() {
    let root = project();
    let fallbacks = || {
        format_project(&root);
        let (found, _) = rows(&root, "semaprax.toml");
        let codes = found.iter().filter(|row| row["code"] == "SPX-LINT024");
        codes.count()
    };
    assert_eq!(fallbacks(), 1);
    let accepted = BATCH.replace(
        "    let retries = field",
        "    @audit(\"no field means no retries\") let retries = field",
    );
    assert_ne!(accepted, BATCH);
    fs::write(root.join("src/batch.spx"), accepted).unwrap();
    assert_eq!(fallbacks(), 0);
    let corrected = BATCH.replace(
        "None => Ok(Settings { retries: 0, delay: 0 })",
        "None => Err(1)",
    );
    assert_ne!(corrected, BATCH);
    fs::write(root.join("src/batch.spx"), corrected).unwrap();
    assert_eq!(fallbacks(), 0);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_joined_keeps_errors_and_refuses_edits() {
    let root = project();
    let before = snapshot(&root);
    // An edit would have to choose between the joined text and the files.
    for arguments in [
        &["semaprax.toml", "--lint", "--fix-plan", "--json"][..],
        &["semaprax.toml", "--lint", "--review", "--json"][..],
    ] {
        assert_eq!(cli(&root, arguments).status.code(), Some(2));
    }
    let plan = cli(&root, &["src/batch.spx", "--lint", "--fix-plan", "--json"]);
    assert_eq!(plan.status.code(), Some(1));
    let plan = String::from_utf8(plan.stdout).unwrap();
    assert!(!plan.contains("\"edits\""), "{plan}");
    assert_eq!(snapshot(&root), before);

    // The report follows the current bytes: a type error, then a bad import.
    let batch = fs::read_to_string(root.join("src/batch.spx")).unwrap();
    let path = root.join("src/batch.spx");
    fs::write(&path, batch.replace("known + evens", "true + evens")).unwrap();
    refused(&root, "SPX-T");
    fs::write(
        &path,
        batch.replace("joined.parser.even", "joined.parser.odd"),
    )
    .unwrap();
    refused(&root, "SPX-G");
    fs::write(&path, &batch).unwrap();
    assert_eq!(rows(&root, "semaprax.toml").0.len(), 3);

    // A file that the manifest does not list still has no Project.
    fs::write(root.join("src/other.spx"), &batch).unwrap();
    let other = cli(&root, &["src/other.spx", "--lint", "--json"]);
    assert_eq!(other.status.code(), Some(1));
    let text = String::from_utf8(other.stdout).unwrap();
    assert!(text.contains("SPX-G172") && !text.contains("SPX-LINT"));
    fs::remove_dir_all(root).unwrap();
}

/// An effect that the entry module permits only for another module is needed.
#[test]
fn lint_joined_follows_text_and_effects_across_modules() {
    let root = project();
    let permit = "permit { process.environment.read, process.stdout.write }\n";
    let app = format!(
        "module joined.app;\nuse function @id(\"joined.batch.quiet\") from joined.batch as quiet;\n\n{permit}\n@id(\"joined.app.main\")\nfn main() -> i64\n{{\n    quiet(3)\n}}\n"
    );
    let batch = format!(
        "module joined.batch;\nuse function @id(\"joined.parser.show\") from joined.parser as show;\n\n{permit}\n@id(\"joined.batch.total\")\nfn total(seed: i64) -> i64\n    uses {{ process.environment.read, process.stdout.write }}\n{{\n    let text = env_value_utf8(0usize);\n    let count = show(text);\n    if count == 0usize {{ seed }} else {{ 0 }}\n}}\n\n@id(\"joined.batch.quiet\")\nfn quiet(seed: i64) -> i64\n{{\n    seed\n}}\n"
    );
    let parser = "module joined.parser;\n\npermit { process.stdout.write }\n\n@id(\"joined.parser.show\")\nfn show(text: borrow str) -> usize\n    uses { process.stdout.write }\n{\n    stdout_append(str_as_bytes(text))\n}\n";
    fs::write(root.join("src/app.spx"), app).unwrap();
    fs::write(root.join("src/batch.spx"), batch).unwrap();
    fs::write(root.join("src/parser.spx"), parser).unwrap();
    format_project(&root);
    let (found, _) = rows(&root, "semaprax.toml");
    assert!(
        found.iter().all(|row| row["code"] != "SPX-LINT019"),
        "{found:#?}"
    );
    let flows: Vec<_> = found
        .iter()
        .filter(|row| row["code"] == "SPX-LINT010")
        .collect();
    assert_eq!(flows.len(), 1, "{found:#?}");
    assert_eq!(marked(&root, flows[0]), "show(text)");
    let place = |path: &str, call: &str| {
        let source = fs::read_to_string(root.join(path)).unwrap();
        let start = source.find(call).unwrap();
        let line = source[..start].matches('\n').count() + 1;
        let column = start - source[..start].rfind('\n').unwrap();
        format!("{line}:{column}")
    };
    let read = place("src/batch.spx", "env_value_utf8(");
    let write = place("src/parser.spx", "stdout_append(");
    let message = flows[0]["message"].as_str().unwrap();
    assert!(
        message.contains(&format!("from `env_value_utf8` at {read} reaches")),
        "{message}"
    );
    assert!(
        message.contains(&format!("`stdout_append` at src/parser.spx:{write}")),
        "{message}"
    );
    fs::remove_dir_all(root).unwrap();
}

/// Only a sample refutes these clauses. `grow` of `joined.app` is false through
/// an imported function, its namesake in `joined.spare` is true, and `busy`
/// leaves `late` its share of the steps.
#[test]
fn lint_joined_keeps_the_counterexamples_that_only_a_sample_finds() {
    let root = project();
    let app = APP.replacen(
        "module joined.app;\n",
        "module joined.app;\nuse function @id(\"joined.parser.echo\") from joined.parser as echo;\n",
        1,
    ) + "\n@id(\"joined.app.grow\")\nfn grow(x: i64) -> i64\n    ensures result > x\n{\n    echo(x)\n}\n";
    let batch = format!(
        "{BATCH}\n@id(\"joined.batch.busy\")\nfn busy(x: i64) -> i64\n    ensures result >= 0\n{{\n    let mut i = 0;\n    while i < 100000 {{\n        i = i + 1;\n        i < 100000\n    }}\n    i\n}}\n"
    );
    let parser =
        format!("{PARSER}\n@id(\"joined.parser.echo\")\nfn echo(x: i64) -> i64\n{{\n    x\n}}\n");
    let spare = format!(
        "{SPARE}\n@id(\"joined.spare.grow\")\nfn grow(x: i64) -> i64\n    ensures result >= x\n{{\n    x\n}}\n\n@id(\"joined.spare.late\")\nfn late(x: i64) -> i64\n    ensures result > x\n{{\n    x\n}}\n"
    );
    fs::write(root.join("src/app.spx"), &app).unwrap();
    fs::write(root.join("src/batch.spx"), batch).unwrap();
    fs::write(root.join("src/parser.spx"), parser).unwrap();
    fs::write(root.join("src/spare.spx"), spare).unwrap();
    format_project(&root);

    let refuted = |arguments: &[&str]| {
        let result = cli(&root, arguments);
        let text = String::from_utf8(result.stdout).unwrap();
        assert!(result.status.success(), "{text}");
        let rows = text
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap());
        rows.filter(|row| row["code"] == "SPX-S114")
            .collect::<Vec<_>>()
    };
    let found = refuted(&["semaprax.toml", "--json"]);
    assert_eq!(found.len(), 2, "{found:#?}");
    for (row, (path, name)) in found
        .iter()
        .zip([("src/app.spx", "grow"), ("src/spare.spx", "late")])
    {
        assert_eq!(row["path"], path, "{row}");
        assert_eq!(marked(&root, row).trim(), "result > x");
        let message = row["message"].as_str().unwrap();
        let sample = format!("property sample with x = 0; to reproduce, call `{name}(0)`");
        assert!(message.contains(&sample), "{message}");
    }
    assert_eq!(refuted(&["semaprax.toml", "--lint", "--json"]), found);
    for flags in [
        &["semaprax.toml", "--sarif"][..],
        &["semaprax.toml", "--lint", "--sarif"][..],
    ] {
        let output = cli(&root, flags);
        assert!(output.status.success(), "{output:?}");
        let document: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let results = document["runs"][0]["results"].as_array().unwrap();
        let samples: Vec<_> = results
            .iter()
            .filter(|row| row["ruleId"] == "SPX-S114")
            .collect();
        assert_eq!(samples.len(), found.len(), "{results:#?}");
        for (row, expected) in samples.iter().zip(&found) {
            assert_eq!(
                row["locations"][0]["physicalLocation"]["artifactLocation"]["uri"],
                expected["path"]
            );
            assert!(row.get("fixes").is_none());
        }
    }

    // `src/app.spx` has no other finding, so the sample alone is fatal.
    let (own, summary) = rows(&root, "src/app.spx");
    assert_eq!(own, found[..1]);
    assert_eq!(summary["lint"]["total"], 0);
    let fatal = || cli(&root, &["src/app.spx", "--lint", "--fatal-warnings"]);
    assert_eq!(fatal().status.code(), Some(1));
    fs::write(
        root.join("src/app.spx"),
        app.replace("result > x", "result >= x"),
    )
    .unwrap();
    format_project(&root);
    let fixed = fatal();
    assert!(fixed.status.success(), "{fixed:?}");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_joined_discards_findings_when_a_held_source_changes() {
    use semaprax::project::{with_authenticated_project, ProjectProgram};
    let root = project();
    let manifest = root.join("semaprax.toml");
    let refusal =
        with_authenticated_project(&manifest, |snapshot| snapshot.check().map(|_| ())).unwrap_err();
    let mut inspected = false;
    let errors = ProjectProgram::with_after_refusal(&manifest, refusal, |linked| {
        assert!(!linked.checked_modules().is_empty());
        inspected = true;
        let path = root.join("src/parser.spx");
        let text = fs::read_to_string(&path).unwrap();
        fs::write(path, format!("{text}\n")).unwrap();
        Ok(linked.revision().to_owned())
    })
    .unwrap_err();
    assert!(inspected);
    assert!(errors.iter().any(|e| e.code == "SPX-J102"), "{errors:?}");
    fs::remove_dir_all(root).unwrap();
}

/// The caller generated for a carrier result needs a parseable module even
/// when an unrelated declaration states a termination measure.
#[test]
fn lint_joined_keeps_carrier_samples_beside_a_measure() {
    let root = project();
    let app = root.join("src/app.spx");
    let carriers = r#"
@id("joined.app.checked")
fn checked(x: i64) -> Result<i64, i64>
    ensures match result { Ok(v) => v > x, Err(e) => e == 7, }
{
    Ok(x)
}

@id("joined.app.maybe")
fn maybe(x: i64) -> Option<i64>
    ensures match result { Some(v) => v > x, None => false, }
{
    Some(x)
}
"#;
    let down = r#"
@id("joined.app.down")
fn down(n: i64) -> i64
    requires 0 <= n && n <= 40
    decreases n
{
    if n == 0 { 0 } else { 1 + down(n - 1) }
}
"#;
    let probe = |functions: &str, measure: &str| {
        fs::write(&app, format!("{APP}{functions}{measure}")).unwrap();
        format_project(&root);
        let (found, _) = rows(&root, "src/app.spx");
        found
            .into_iter()
            .filter(|row| row["code"] == "SPX-S114")
            .collect::<Vec<_>>()
    };
    let before = probe(carriers, "");
    assert_eq!(before.len(), 2, "{before:?}");
    for name in ["checked", "maybe"] {
        let marker = format!("call `{name}(0)`");
        let row = before
            .iter()
            .find(|row| row["message"].as_str().unwrap().contains(&marker))
            .unwrap();
        assert_eq!(row["path"], "src/app.spx");
        assert!(marked(&root, row).contains("v > x"), "{row}");
    }
    assert_eq!(probe(carriers, down), before);
    assert!(probe(&carriers.replace("v > x", "v == x"), down).is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn lint_joined_sarif_matches_project_and_selected_file() {
    let root = project();
    let batch = root.join("src/batch.spx");
    let text = fs::read_to_string(&batch).unwrap();
    fs::write(
        &batch,
        text.replacen("module joined.batch;", "// café\nmodule joined.batch;", 1),
    )
    .unwrap();
    format_project(&root);
    for input in ["semaprax.toml", "src/batch.spx"] {
        let (expected, _) = rows(&root, input);
        let output = cli(&root, &[input, "--lint", "--sarif"]);
        assert!(output.status.success(), "{output:?}");
        let document: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        let actual = document["runs"][0]["results"].as_array().unwrap();
        assert_eq!(actual.len(), expected.len(), "{actual:#?}");
        for (row, finding) in actual.iter().zip(&expected) {
            assert_eq!(row["ruleId"], finding["code"]);
            let location = &row["locations"][0]["physicalLocation"];
            assert_eq!(location["artifactLocation"]["uri"], finding["path"]);
            assert_eq!(location["region"]["startLine"], finding["location"]["line"]);
            assert_eq!(
                location["region"]["startColumn"],
                finding["location"]["column"]
            );
            assert!(row.get("fixes").is_none(), "{row}");
        }
        assert_eq!(
            cli(&root, &[input, "--lint", "--fatal-warnings", "--sarif"])
                .status
                .code(),
            Some(1)
        );
    }
    let text = fs::read_to_string(&batch).unwrap();
    fs::write(
        &batch,
        text.replace("joined.parser.even", "joined.parser.odd"),
    )
    .unwrap();
    let output = cli(&root, &["semaprax.toml", "--lint", "--sarif"]);
    assert_eq!(output.status.code(), Some(1));
    let report = String::from_utf8(output.stdout).unwrap();
    assert!(
        report.contains("SPX-G") && !report.contains("SPX-LINT"),
        "{report}"
    );
    fs::remove_dir_all(root).unwrap();
}
