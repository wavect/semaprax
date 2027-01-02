//! A Project whose `main` is an ordinary program (`docs/PROJECT-PROGRAM-V1.md`):
//! it has effects, shares its types and generic functions between modules, and
//! runs as a single file with the same declarations would.

use crate::cli_fixture::{cli, replace_exactly_once, Fixture};
use crate::standalone_cli::{stderr, stdout};
use std::fs;

const MANIFEST: &str = r#"schema = "semaprax.manifest.v1"

[package]
name = "shop"
version = "0.1.0"

[modules]
entry = "shop.app"
sources = ["src/app.spx", "src/core.spx", "src/tests.spx"]
tests = ["shop.tests"]

[exports]
web = ["shop.main"]
"#;

/// `Line` and `note` mean something else in `CORE`, and `line` is a name here
/// and a parameter there.
const APP: &str = r#"module shop.app;
use type @id("shop.row") from shop.core as Line;
use function @id("shop.make") from shop.core as make;
use function @id("shop.total") from shop.core as total;
use function @id("shop.count") from shop.core as count;

permit { process.args.read, process.stdout.write }

@id("shop.note")
fn note(line: borrow Line) -> i64
{
    line.n
}

@id("shop.main")
fn main() -> i64
    uses { process.args.read, process.stdout.write }
{
    let line = make("tea", 3);
    let numbers = vec_of<i64>(1, 2, 3);
    let number = note(line);
    let given = args_len();
    let whole = total(line, i64_from_usize(given));
    let size = count<i64>(numbers, 0);
    { let _if5 = string_concat(string_format("{} {} {}", number, whole, size), "\n"); let _if6 = string_as_str(_if5); stdout_write(str_as_bytes(_if6)) };
    7
}
"#;

const CORE: &str = r#"module shop.core;

@id("shop.row")
record Row {
    @id("shop.row.name")
    name: string,
    @id("shop.row.n")
    n: i64,
}

@id("shop.core.note")
fn note(n: i64) -> i64
{
    n * 100
}

@id("shop.make")
fn make(name: string, n: i64) -> Row
{
    Row { name: name, n: n }
}

@id("shop.total")
fn total(row: borrow Row, line: i64) -> i64
    requires line != 0
{
    let text = note(row.n);
    text / line
}

@id("shop.count")
fn count<T>(v: borrow Vec<T>, w: T) -> i64
{
    i64_from_usize(vec_len<T>(v))
}
"#;

const TESTS: &str = r#"module shop.tests;

@id("shop.tests.main")
fn main() -> i64
{
    0
}
"#;

/// A program without effects, whose value `run` prints.
const QUIET_APP: &str = r#"module shop.app;
use function @id("shop.twice") from shop.core as twice;

@id("shop.main")
fn main() -> i64
{
    twice(21)
}
"#;

/// Permits more than the entry module does.
const LOUD_CORE: &str = r#"module shop.core;

permit { process.stdout.write }

@id("shop.twice")
fn twice(n: i64) -> i64
{
    n * 2
}

@id("shop.say")
fn say(n: i64) -> i64
    uses { process.stdout.write }
{
    { let _if1 = string_concat(string_format("{}", n), "\n"); let _if2 = string_as_str(_if1); stdout_write(str_as_bytes(_if2)) };
    n
}
"#;

fn project(label: &str, app: &str, core: &str) -> Fixture {
    project_with_tests(label, app, core, TESTS)
}

fn project_with_tests(label: &str, app: &str, core: &str, tests: &str) -> Fixture {
    let fixture = Fixture::new(label);
    let source = fixture.root.join("src");
    fs::create_dir(&source).unwrap();
    fs::write(fixture.root.join("semaprax.toml"), MANIFEST).unwrap();
    for (name, text) in [("app", app), ("core", core), ("tests", tests)] {
        fs::write(source.join(format!("{name}.spx")), text).unwrap();
    }
    fixture
}

/// A case of its own, and a law. The test module below names its case equally.
const TESTED_CORE: &str = r#"module shop.core;

@id("shop.twice")
fn twice(n: i64) -> i64
    requires n != 7
{
    n * 2
}

@id("shop.core.test")
fn test_twice() -> i64
{
    twice(2) - 4
}

@id("shop.core.law")
law grows(n: i64)
    requires 0 <= n && n < 5
{
    twice(n) >= n
}
"#;

/// The case prints and reads an argument, which no scalar Project may do.
const PRINTING_TESTS: &str = r#"module shop.tests;
use function @id("shop.twice") from shop.core as twice;

permit { process.args.read, process.stdout.write }

@id("shop.tests.test")
@given_args("tea")
@expect_stdout("tea 6\n")
fn test_twice() -> i64
    uses { process.args.read, process.stdout.write }
{
    { let _if2 = { let _if1 = arg_utf8(0usize); string_format("{} {}\n", string_from_str(_if1), twice(3)) }; let _if3 = string_as_str(_if2); stdout_write(str_as_bytes(_if3)) };
    0
}

@id("shop.tests.helper")
fn test_helper(n: i64) -> i64
{
    n
}

@id("shop.tests.main")
fn main() -> i64
{
    0
}
"#;

/// `LOUD_CORE` without its effect.
fn quiet_core() -> String {
    let core = replace_exactly_once(LOUD_CORE, "permit { process.stdout.write }\n\n", "");
    let end = core.find("\n@id(\"shop.say\")").unwrap();
    core[..end].to_owned()
}

/// `docs/TEST-CASE-TIMEOUT-V1.md`, on the clock of the host.
#[test]
fn a_case_timeout_bounds_the_cases_and_laws_of_a_project() {
    let report = |label: &str, core: &str, limit: &str| {
        let fixture = project_with_tests(label, QUIET_APP, core, PRINTING_TESTS);
        let run = cli(
            fixture.root.path(),
            &["test", "--case-timeout-ms", limit, "--json"],
        );
        let text = stdout(&run);
        let json: serde_json::Value = serde_json::from_str(text.trim())
            .unwrap_or_else(|error| panic!("{error}: {text}{}", stderr(&run)));
        (run.status.code(), json)
    };
    let (code, json) = report("case-timeout-pass", TESTED_CORE, "300000");
    assert_eq!(code, Some(0), "{json}");
    assert_eq!(json["totals"]["cases"], 4, "{json}");
    assert_eq!(json["totals"]["passed"], 4, "{json}");

    let stalled = format!(
        "{TESTED_CORE}\n@id(\"shop.core.stall\")\nfn test_stall() -> i64\n{{\n    let mut index = 0;\n    while index < 1000000000 {{\n        index = index + 1;\n        0\n    }}\n    0\n}}\n"
    );
    let (code, json) = report("case-timeout-stall", &stalled, "20");
    assert_eq!(code, Some(1), "{json}");
    assert_eq!(json["passed"], false);
    assert_eq!(json["totals"]["cases"], 5, "{json}");
    assert_eq!(json["totals"]["timed_out"], 1, "{json}");
    // Laws come last, so this one is never reached and never passes.
    let law = json["cases"].as_array().unwrap().last().unwrap();
    assert_eq!(law["stable_id"], "shop.core.law");
    assert_eq!(law["status"], "not_run");
    assert_eq!(law["passed"], false);
}

/// A Project that its own profile links runs the cases that plain `test` runs:
/// those of the test module, then the laws of every source.
#[test]
fn a_case_timeout_loads_a_project_through_its_profile() {
    let tests = format!(
        "{TESTS}\n@id(\"shop.tests.stall\")\nfn test_stall() -> i64\n{{\n    let mut index = 0;\n    while index < 1000000000 {{\n        index = index + 1;\n        0\n    }}\n    0\n}}\n\n@id(\"shop.tests.after\")\nfn test_after() -> i64\n{{\n    0\n}}\n"
    );
    let fixture = project_with_tests("case-timeout-scalar", QUIET_APP, TESTED_CORE, &tests);
    let run = cli(
        fixture.root.path(),
        &["test", "--case-timeout-ms", "50", "--json"],
    );
    assert_eq!(run.status.code(), Some(1), "{}", stderr(&run));
    let json: serde_json::Value = serde_json::from_str(stdout(&run).trim()).unwrap();
    let rows: Vec<_> = json["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["stable_id"].as_str().unwrap(),
                row["status"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("shop.tests.main", "passed"),
            ("shop.tests.stall", "timed_out"),
            ("shop.tests.after", "not_run"),
            ("shop.core.law", "not_run"),
        ]
    );

    // `useful-data.v1`, which does not run as one program.
    let example = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/json-integer");
    let run = cli(&example, &["test", "--case-timeout-ms", "300000", "--json"]);
    assert_eq!(run.status.code(), Some(0), "{}", stderr(&run));
    let json: serde_json::Value = serde_json::from_str(stdout(&run).trim()).unwrap();
    assert_eq!(json["totals"]["cases"], 1, "{json}");
    assert_eq!(json["totals"]["passed"], 1, "{json}");
}

#[test]
fn main_prints_and_reads_arguments_on_both_engines() {
    let fixture = project("program-main-engines", APP, CORE);
    let root = fixture.root.path();
    let checked = cli(root, &["check"]);
    assert!(checked.status.success(), "{}", stderr(&checked));
    assert!(stdout(&checked).starts_with("verified project shop (sha256:"));
    for command in [
        &["run", ".", "--", "a", "b"][..],
        &["run", ".", "--native", "--", "a", "b"][..],
    ] {
        let run = cli(root, command);
        assert_eq!(run.status.code(), Some(7), "{command:?}: {}", stderr(&run));
        assert_eq!(stdout(&run), "3 150 3\n", "{command:?}");
    }
}

#[test]
fn a_failure_names_the_file_and_the_line_of_its_module() {
    let fixture = project("program-main-failure", APP, CORE);
    let run = cli(fixture.root.path(), &["run"]);
    assert_eq!(run.status.code(), Some(1));
    let report = stderr(&run);
    for line in [
        "error: a `requires` precondition was false at src/core.spx:25:14\n",
        "project execution failed with language status ",
        "  contract: requires line != 0 in shop.total\n",
        "  source: src/core.spx:25:14\n",
    ] {
        assert!(report.contains(line), "{line}: {report}");
    }
}

#[test]
fn build_writes_the_program_where_a_project_executable_goes() {
    let fixture = project("program-main-build", APP, CORE);
    let root = fixture.root.path();
    let output = root.join(format!("shop-out{}", std::env::consts::EXE_SUFFIX));
    let build = cli(root, &["build", "--target", "native"]);
    assert!(build.status.success(), "{}", stderr(&build));
    assert!(stdout(&build).starts_with("built project native executable "));
    let program = std::process::Command::new(&output)
        .arg("a")
        .output()
        .unwrap();
    assert_eq!(program.status.code(), Some(7));
    assert_eq!(stdout(&program), "3 300 3\n");
    // A second build does not replace the first one.
    let again = cli(root, &["build", "--target", "native"]);
    assert_eq!(again.status.code(), Some(1));
    let report = stderr(&again);
    assert!(
        report.contains("error[SPX-I307]: cannot reserve fresh project native destination "),
        "{report}"
    );
}

/// `note` has another spelling in the joined program, which no report shows.
#[test]
fn a_native_contract_failure_has_the_names_of_the_source() {
    let core = replace_exactly_once(CORE, "requires line != 0", "requires note(line) != 0");
    let fixture = project("program-main-contract", APP, &core);
    for command in [&["run"][..], &["run", ".", "--native"]] {
        let run = cli(fixture.root.path(), command);
        assert_eq!(run.status.code().map(|code| code != 0), Some(true));
        let report = stderr(&run);
        assert!(
            report.contains("contract: requires note(line) != 0 in shop.total\n"),
            "{command:?}: {report}"
        );
        assert!(!report.contains("shop_core_note"), "{command:?}: {report}");
    }
}

#[test]
fn the_entry_module_names_the_authority_of_the_program() {
    let fixture = project("program-main-authority", QUIET_APP, LOUD_CORE);
    let root = fixture.root.path();
    for command in [&["check"][..], &["run"], &["run", ".", "--native"]] {
        let refused = cli(root, command);
        assert_eq!(refused.status.code(), Some(1), "{command:?}");
        assert_eq!(stdout(&refused), "", "{command:?}");
        let report = stderr(&refused);
        assert!(
            report.contains(
                "module `shop.core` permits `process.stdout.write`, which the entry module \
                 `shop.app` does not permit at src/app.spx:1:1"
            ),
            "{command:?}: {report}"
        );
        assert!(
            report.contains("add `process.stdout.write` to the `permit { … }` of `shop.app`"),
            "{command:?}: {report}"
        );
    }
}

#[test]
fn an_effect_of_another_profile_names_what_a_program_may_permit() {
    let core = LOUD_CORE.replace(
        "process.stdout.write }\n\n@id(\"shop.twice",
        "network.connect }\n\n@id(\"shop.twice",
    );
    let end = core.find("\n@id(\"shop.say\")").unwrap();
    let fixture = project("program-main-network", QUIET_APP, &core[..end]);
    let refused = cli(fixture.root.path(), &["check"]);
    assert_eq!(refused.status.code(), Some(1));
    let report = stderr(&refused);
    assert!(
        report.contains("declares capabilities outside the selected project linker profile"),
        "{report}"
    );
    assert!(
        report.contains("for another effect select a `profile`"),
        "{report}"
    );
}

#[test]
fn a_flag_that_grants_needs_its_permit() {
    let fixture = project("program-main-grant", APP, CORE);
    let refused = cli(
        fixture.root.path(),
        &["run", ".", "--allow-write", ".", "--", "a"],
    );
    assert_eq!(refused.status.code(), Some(2));
    assert_eq!(stdout(&refused), "");
    assert!(
        stderr(&refused).contains("fs.write"),
        "{}",
        stderr(&refused)
    );
}

#[test]
fn a_type_that_a_signature_shows_is_imported_by_name() {
    let app = replace_exactly_once(
        QUIET_APP,
        "use function @id(\"shop.twice\") from shop.core as twice;",
        "use function @id(\"shop.total\") from shop.core as total;",
    );
    let app = replace_exactly_once(&app, "twice(21)", "1");
    let fixture = project("program-main-type", &app, CORE);
    let refused = cli(fixture.root.path(), &["check"]);
    assert_eq!(refused.status.code(), Some(1));
    let report = stderr(&refused);
    assert!(
        report.contains(
            "`total` shows type `Row`, which this module does not import at src/app.spx:2:1"
        ),
        "{report}"
    );
    assert!(
        report.contains(
            "add `use type @id(\"shop.row\") from shop.core as Row;` after the module line"
        ),
        "{report}"
    );
}

/// An imported record owns an `Option<string>`. A profile, which links the modules
/// one by one, names what to write.
#[test]
fn an_imported_record_owns_an_optional_text() {
    const NOTED_APP: &str = r#"module shop.app;
use type @id("shop.row") from shop.core as Line;
use function @id("shop.make") from shop.core as make;

@id("shop.size")
fn size(line: own Line) -> i64
{
    match own line { Line { n, note } => match own note { Option::Some { value: x } => n + string_len(x), Option::None {} => n, }, }
}

@id("shop.main")
fn main() -> i64
{
    size(make(3)) * 10 + size(make(0))
}
"#;
    const NOTED_CORE: &str = r#"module shop.core;

@id("shop.row")
record Row {
    @id("shop.row.n")
    n: i64,
    @id("shop.row.note")
    note: Option<string>,
}

@id("shop.make")
fn make(n: i64) -> Row
{
    if n > 0 { Row { n: n, note: Option<string>::Some { value: "tea" } } } else { Row { n: n, note: Option<string>::None {} } }
}
"#;
    let fixture = project("program-main-noted", NOTED_APP, NOTED_CORE);
    let root = fixture.root.path();
    for command in [&["run"][..], &["run", ".", "--native"][..]] {
        let run = cli(root, command);
        assert!(run.status.success(), "{command:?}: {}", stderr(&run));
        assert_eq!(stdout(&run), "60\n", "{command:?}");
    }
    let manifest = replace_exactly_once(
        MANIFEST,
        "version = \"0.1.0\"\n",
        "version = \"0.1.0\"\nprofile = \"owned-data-api.v1\"\n",
    );
    fs::write(root.join("semaprax.toml"), manifest).unwrap();
    let refused = cli(root, &["check"]);
    assert_eq!(refused.status.code(), Some(1));
    let report = stderr(&refused);
    for text in [
        "SPX-G172",
        "src/app.spx:2:1",
        "`note: string, has_note: bool`",
    ] {
        assert!(report.contains(text), "{text}: {report}");
    }
}

#[test]
fn a_command_that_takes_no_program_names_those_that_do() {
    let fixture = project("program-main-commands", APP, CORE);
    let root = fixture.root.path();
    for target in ["npm", "oci"] {
        let refused = cli(root, &["build", "--target", target]);
        assert_eq!(refused.status.code(), Some(1), "{target}");
        let report = stderr(&refused);
        for text in [
            "this Project runs as one program: `semaprax check`",
            "`semaprax build --target web` accept it",
        ] {
            assert!(report.contains(text), "{target}: {report}");
        }
        assert!(!root.join(format!("shop-{target}")).exists());
    }
}

/// Runs `script`, an ES module, next to the Web package of the Project.
pub(super) fn node(root: &std::path::Path, script: &str) -> String {
    fs::write(root.join("probe.mjs"), script).unwrap();
    let output = std::process::Command::new("node")
        .arg("probe.mjs")
        .current_dir(root)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    stdout(&output).to_owned()
}

/// The program prints and reads an argument in Node.js as it does elsewhere.
#[test]
fn a_web_package_is_the_page_of_the_program() {
    let fixture = project("program-main-web", APP, CORE);
    let root = fixture.root.path();
    let build = cli(root, &["build", "--target", "web"]);
    assert!(build.status.success(), "{}", stderr(&build));
    assert!(stdout(&build).starts_with("built project web package "));
    let page = r#"import { readFileSync } from "node:fs";
import { instantiateBytes, semanticStatus } from "./shop-web/semaprax.js";
const bytes = readFileSync("shop-web/app.wasm");
const { instance, output } = await instantiateBytes(bytes, { args: ["a", "b"] });
const value = instance.exports.semaprax_main();
console.log(`${new TextDecoder().decode(output().stdout)}${value}`);
const none = await instantiateBytes(bytes);
try {
  none.instance.exports.semaprax_main();
} catch (error) {
  console.log(semanticStatus(error).domain_id);
}
"#;
    assert_eq!(node(root, page), "3 150 3\n7\nsemaprax.contract.v1\n");
    // A second build does not replace the first one.
    let again = cli(root, &["build", "--target", "web"]);
    assert_eq!(again.status.code(), Some(1));
}

/// `web` names a function of another module. What only `main` needs, a record
/// with a text and two effects, is no part of that package.
#[test]
fn a_web_package_offers_the_functions_that_the_manifest_names() {
    let fixture = project("program-main-web-exports", APP, CORE);
    let root = fixture.root.path();
    let named =
        |id: &str| replace_exactly_once(MANIFEST, "[\"shop.main\"]", &format!("[\"{id}\"]"));
    fs::write(root.join("semaprax.toml"), named("shop.core.note")).unwrap();
    let output = root.join("out");
    let arguments = ["build", ".", "--target", "web", "-o", "out"];
    let build = cli(root, &arguments);
    assert!(build.status.success(), "{}", stderr(&build));
    let call = r#"import { readFileSync } from "node:fs";
import { exportIds, instantiateBytes } from "./out/semaprax.bindings.js";
const functions = await instantiateBytes(readFileSync("out/app.wasm"));
console.log(exportIds.join(), String(functions.call("shop.core.note", 3n).value));
"#;
    assert_eq!(node(root, call), "shop.core.note 300\n");

    // This one reaches the record.
    fs::remove_dir_all(&output).unwrap();
    let sold = "\n@id(\"shop.sold\")\nfn sold(n: i64) -> i64\n{\n    let row = make(\"tea\", n);\n    row.n\n}\n";
    fs::write(root.join("src/core.spx"), format!("{CORE}{sold}")).unwrap();
    fs::write(root.join("semaprax.toml"), named("shop.sold")).unwrap();
    let refused = cli(root, &arguments);
    assert_eq!(refused.status.code(), Some(1));
    let report = stderr(&refused);
    assert!(report.contains("SPX-W115"), "{report}");
    assert!(
        report.contains("with only the identity of `main` there, the web package runs the whole"),
        "{report}"
    );
    assert!(!output.exists());
}

#[test]
fn a_web_package_refuses_an_effect_that_a_page_has_not() {
    let app = r#"module shop.app;

permit { fs.write }

@id("shop.main")
fn main() -> i64
    uses { fs.write }
{
    let name = "a.txt";
    let view = string_as_str(name);
    let path = str_as_bytes(view);
    let done = file_write_atomic(path, byte_len(path), path, byte_len(path));
    0
}
"#;
    let fixture = project("program-main-web-effect", app, &quiet_core());
    let root = fixture.root.path();
    let refused = cli(root, &["build", "--target", "web"]);
    assert_eq!(refused.status.code(), Some(1));
    let report = stderr(&refused);
    assert!(report.contains("SPX-W114"), "{report}");
    assert!(
        report.contains("with another effect use `semaprax run`"),
        "{report}"
    );
    assert!(!root.join("shop-web").exists());
}

/// `fmt` knows from the other file, and from the compiler for `std.*`, that a
/// parameter is a `str`, so a text is written as in one file.
#[test]
fn a_text_is_lent_to_an_imported_function() {
    let core = "module shop.core;\n\n@id(\"shop.size\")\nfn size(n: i64, text: borrow str) -> i64\n{\n    n * str_len_bytes(text)\n}\n";
    let app = r#"module shop.app;
use function @id("shop.size") from shop.core as size;
use function @id("std.text.ops.replace_all") from std.text.ops as replace_all;

@id("shop.main")
fn main() -> i64
{
    let name = "coffee";
    let dashed: string = replace_all("a-b", "-", "+++");
    size(1, "tea") * 100 + size(1, name) * 10 + size(1, dashed)
}
"#;
    let fixture = project("program-main-lent", app, core);
    let root = fixture.root.path();
    let manifest = format!("{MANIFEST}\n[dependencies]\nstd.text.ops = \"=0.1.0\"\n");
    fs::write(root.join("semaprax.toml"), manifest).unwrap();
    let refused = cli(root, &["check"]);
    assert_eq!(refused.status.code(), Some(1));
    let report = stderr(&refused);
    assert!(
        report.contains("write a literal as a view, `size(str\"…\")`"),
        "{report}"
    );
    let formatted = cli(root, &["fmt", "."]);
    assert!(formatted.status.success(), "{}", stderr(&formatted));
    let text = fs::read_to_string(root.join("src/app.spx")).unwrap();
    for call in [
        "replace_all(str\"a-b\", str\"-\", str\"+++\")",
        "size(1, str\"tea\")",
        "size(1, string_as_str(name))",
        "size(1, string_as_str(dashed))",
    ] {
        assert!(text.contains(call), "{call}: {text}");
    }
    let run = cli(root, &["run"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert_eq!(stdout(&run).trim_end(), "365");
}

/// `fmt` knows the record or scalar that an imported function returns, so a
/// template prints an `f64` of it without a typed `let` (#4078).
#[test]
fn imported_f64_fields_and_results_print_without_annotations() {
    let core = r#"module shop.core;

@id("shop.answer")
record Answer {
    @id("shop.answer.x")
    x: Vec<f64>,
    @id("shop.answer.error")
    error: f64,
    @id("shop.answer.rcond")
    rcond: f64,
}

@id("shop.spread")
record Spread {
    @id("shop.spread.low")
    low: f64,
    @id("shop.spread.high")
    high: f64,
}

@id("shop.pair")
record Pair {
    @id("shop.pair.spread")
    spread: Spread,
    @id("shop.pair.calls")
    calls: i64,
}

@id("shop.solve")
fn solve(error: f64) -> Answer
{
    let x = vec_of<f64>(1.0, 2.0);
    Answer { x: x, error: error, rcond: 2.5 }
}

@id("shop.pair-of")
fn pair_of(low: f64) -> Pair
{
    Pair { spread: Spread { low: low, high: 1.0 }, calls: 1 }
}

@id("shop.mean")
fn mean(a: f64, b: f64) -> f64
{
    (a + b) / 2.0
}
"#;
    let app = r#"module shop.app;
use type @id("shop.answer") from shop.core as Answer;
use type @id("shop.spread") from shop.core as Band;
use type @id("shop.pair") from shop.core as Pair;
use function @id("shop.solve") from shop.core as solve;
use function @id("shop.pair-of") from shop.core as pair_of;
use function @id("shop.mean") from shop.core as mean;

permit { process.stdout.write }

@id("shop.traced")
fn traced(x: f64) -> Band
    uses { process.stdout.write }
{
    println("call {}", x);
    Band { low: x, high: 1.0 }
}

@id("shop.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let answer = solve(-0.004);
    println(string_format("{} {}", answer.error, answer.rcond));
    println("{:.2} {:.0} {:>6.1}|{:08.2}", answer.error, answer.rcond, answer.rcond, answer.error);
    println("{}", vec_len<f64>(answer.x));
    println("{} {:.2}", pair_of(-0.0).spread.low, pair_of(0.125).spread.low);
    println("{} {:.1}", traced(1.5).low, traced(-2.25).low);
    let average = mean(1.0, 4.0);
    println("{} {:.0} {}", average, mean(3.0, 4.0), -mean(1.0, 2.0));
    0
}
"#;
    let expected = "-0.004 2.5\n-0.00 2    2.5|-0000.00\n2\n-0.0 0.12\n\
                    call 1.5\ncall -2.25\n1.5 -2.2\n2.5 4 -1.5\n";
    let fixture = project("program-main-f64-fields", app, core);
    let root = fixture.root.path();
    for args in [&["fmt", "."][..], &["fmt", ".", "--check"], &["check"]] {
        let done = cli(root, args);
        assert!(done.status.success(), "{args:?}: {}", stderr(&done));
    }
    let text = fs::read_to_string(root.join("src/app.spx")).unwrap();
    for call in [
        "f64_shortest_text(answer.error)",
        "f64_shortest_text(pair_of(-0.0).spread.low)",
        "f64_shortest_text(average)",
    ] {
        assert!(text.contains(call), "{call}: {text}");
    }
    for args in [&["run", "."][..], &["run", ".", "--native"]] {
        let run = cli(root, args);
        assert!(run.status.success(), "{args:?}: {}", stderr(&run));
        assert_eq!(stdout(&run), expected, "{args:?}");
    }
    let built = cli(root, &["build", "--target", "web"]);
    assert!(built.status.success(), "{}", stderr(&built));
    let page = r#"import { readFileSync } from "node:fs";
import { instantiateBytes } from "./shop-web/semaprax.js";
const { instance, output } = await instantiateBytes(readFileSync("shop-web/app.wasm"), { args: [] });
instance.exports.semaprax_main();
process.stdout.write(new TextDecoder().decode(output().stdout));
"#;
    assert_eq!(node(root, page), expected);

    // A precision is for an `f64` only, and a record is no value of a template.
    for (label, line, code) in [
        (
            "precision",
            "println(\"{:.2}\", pair_of(1.0).calls);",
            "SPX-T204",
        ),
        (
            "record",
            "println(\"{}\", pair_of(1.0).spread);",
            "SPX-T205",
        ),
    ] {
        let app = replace_exactly_once(app, "let average = mean(1.0, 4.0);", line);
        let app = replace_exactly_once(&app, "average, mean(3.0", "0.5, mean(3.0");
        let fixture = project(&format!("program-main-f64-{label}"), &app, core);
        let root = fixture.root.path();
        let formatted = cli(root, &["fmt", "."]);
        if label == "precision" {
            // Erroneous imported precision must be caught before a standalone
            // reparse can infer f64 and produce an unhelpful G170.
            assert_eq!(formatted.status.code(), Some(1), "{line}");
            assert!(stderr(&formatted).contains(code), "{}", stderr(&formatted));
            assert_eq!(fs::read_to_string(root.join("src/app.spx")).unwrap(), app);
        } else {
            assert!(formatted.status.success(), "{}", stderr(&formatted));
            let refused = cli(root, &["check"]);
            assert_eq!(refused.status.code(), Some(1), "{line}");
            assert!(stderr(&refused).contains(code), "{}", stderr(&refused));
        }
    }
}

/// The scalar profile links this Project, and its run is the one it had.
#[test]
fn a_scalar_project_also_runs_natively_and_takes_no_arguments() {
    let fixture = project("program-main-scalar", QUIET_APP, &quiet_core());
    let root = fixture.root.path();
    for command in [&["run"][..], &["run", ".", "--native"]] {
        let run = cli(root, command);
        assert!(run.status.success(), "{command:?}: {}", stderr(&run));
        assert_eq!(stdout(&run).trim_end(), "42", "{command:?}");
    }
    let refused = cli(root, &["run", ".", "--", "a"]);
    assert_eq!(refused.status.code(), Some(2));
    assert!(
        stderr(&refused).contains("add `process.args.read` to the module permits"),
        "{}",
        stderr(&refused)
    );
}

#[test]
fn test_runs_the_cases_and_laws_of_every_module() {
    let fixture = project_with_tests("program-main-test", QUIET_APP, TESTED_CORE, PRINTING_TESTS);
    let root = fixture.root.path();
    let passed = cli(root, &["test"]);
    assert!(passed.status.success(), "{}", stderr(&passed));
    assert_eq!(
        stdout(&passed),
        "tests passed (3 on declared inputs)\nlaw shop.core.law held on 64 samples and 3 inputs at its constants, not proved\n"
    );
    let native = cli(root, &["test", "--target", "native"]);
    assert!(native.status.success(), "{}", stderr(&native));
    assert_eq!(stdout(&native), "tests passed (3 on declared inputs)\n");

    let json = cli(root, &["test", "--json"]);
    let report: serde_json::Value = serde_json::from_slice(&json.stdout).unwrap();
    assert_eq!(report["schema"], "semaprax.declared-input-tests.v1");
    assert_eq!(report["laws"][0]["text"], "twice(n) >= n");
    let rows: Vec<_> = report["tests"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            [&row["stable_id"], &row["name"], &row["stdout"]].map(|text| text.as_str().unwrap())
        })
        .collect();
    assert_eq!(
        rows,
        [
            ["shop.tests.main", "main", ""],
            ["shop.core.test", "test_twice", ""],
            ["shop.tests.test", "test_twice", "tea 6\n"],
        ]
    );
}

#[test]
fn a_failed_test_names_the_file_of_its_failure() {
    let tests = replace_exactly_once(PRINTING_TESTS, "twice(3)", "twice(7)");
    let core = replace_exactly_once(TESTED_CORE, "twice(2) - 4", "twice(2)");
    let fixture = project_with_tests("program-main-test-failure", QUIET_APP, &core, &tests);
    let root = fixture.root.path();
    let failed = cli(root, &["test"]);
    assert_eq!(failed.status.code(), Some(1));
    let report = stderr(&failed);
    for line in [
        "failed shop.core.test: returned 4\n",
        "failed shop.tests.test: failed with `semaprax.contract.v1` status 1\n",
        "  contract: requires n != 7 in shop.twice\n",
        "  source: src/core.spx:5:14\n",
        "tests failed: 2 of 3\n",
    ] {
        assert!(report.contains(line), "{line}: {report}");
    }
    let lines = cli(
        root,
        &[
            "test",
            "--case",
            "shop.tests.test",
            "--case",
            "shop.core.test",
            "--lines",
        ],
    );
    assert_eq!(lines.status.code(), Some(1), "{}", stderr(&lines));
    assert_eq!(
        stdout(&lines),
        "FAIL shop.core.test returned 4\nFAIL shop.tests.test requires\n"
    );
}

#[test]
fn a_selection_has_the_report_of_a_project() {
    let fixture = project_with_tests(
        "program-main-selection",
        QUIET_APP,
        TESTED_CORE,
        PRINTING_TESTS,
    );
    let root = fixture.root.path();
    let list = cli(root, &["test", "--list", "--lines"]);
    assert!(list.status.success(), "{}", stderr(&list));
    assert_eq!(
        stdout(&list),
        "shop.core.law\nshop.core.test\nshop.tests.test\n"
    );
    let list = cli(root, &["test", "--list", "--json"]);
    let listed: serde_json::Value = serde_json::from_slice(&list.stdout).unwrap();
    assert_eq!(listed["schema"], "semaprax.project-test-selection.v1");
    assert_eq!(listed["main"], "shop.tests.main");
    assert_eq!(
        listed["skipped"],
        serde_json::json!([{"name": "test_helper", "reason": "it takes parameters"}])
    );
    let revision = listed["project_revision"].as_str().unwrap();
    let selected = [
        "test",
        "--case",
        "shop.tests.test",
        "--case",
        "shop.core.law",
        "--if-revision",
    ];
    let run = cli(root, &[&selected[..], &[revision, "--json"]].concat());
    assert!(run.status.success(), "{}", stderr(&run));
    let run: serde_json::Value = serde_json::from_slice(&run.stdout).unwrap();
    assert_eq!(run["passed"], true);
    assert_eq!(run["available"], 3);
    assert_eq!(run["cases"][0]["outcome"]["kind"], "law_held");
    assert_eq!(run["cases"][1]["name"], "test_twice");
    assert_eq!(run["cases"][1]["outcome"]["value"], "0");
    assert!(run["cases"][1]["fuel"]["steps_used"].as_u64().unwrap() > 0);

    let stale = format!("sha256:{}", "0".repeat(64));
    let refused = cli(root, &[&selected[..], &[&stale, "--json"]].concat());
    assert_eq!(refused.status.code(), Some(1));
    assert!(
        stdout(&refused).contains("\"code\":\"SPX-F117\"") && !stdout(&refused).contains("cases"),
        "{}",
        stdout(&refused)
    );

    let other = replace_exactly_once(PRINTING_TESTS, "tea 6", "tea 7");
    fs::write(root.join("src/tests.spx"), other).unwrap();
    let failed = cli(root, &["test", "--case", "shop.tests.test", "--lines"]);
    assert_eq!(failed.status.code(), Some(1));
    assert_eq!(
        stdout(&failed),
        "FAIL shop.tests.test stdout is \"tea 6\\n\", expected \"tea 7\\n\"\n"
    );
}

#[test]
fn a_selection_by_change_runs_the_whole_suite() {
    let fixture = project_with_tests(
        "program-main-affected",
        QUIET_APP,
        TESTED_CORE,
        PRINTING_TESTS,
    );
    let root = fixture.root.path();
    let run = cli(root, &["test", "--affected-by", "shop.twice"]);
    assert!(run.status.success(), "{}", stderr(&run));
    assert!(stdout(&run).starts_with("tests passed (3 on declared inputs)\n"));
    assert!(stderr(&run).contains("the whole suite runs"));
    let unknown = cli(root, &["test", "--affected-by", "shop.twise"]);
    assert_eq!(unknown.status.code(), Some(1));
    assert!(
        stderr(&unknown).contains("the nearest stable ID is `shop.twice`"),
        "{}",
        stderr(&unknown)
    );
    let coverage = cli(root, &["test", "--coverage"]);
    assert_eq!(coverage.status.code(), Some(1));
    assert!(
        stderr(&coverage).contains("SPX-F118"),
        "{}",
        stderr(&coverage)
    );
}

/// `std.*` is in the compiler, so nothing is fetched.
const STD_APP: &str = r#"module shop.app;
use function @id("std.num.gcd") from std.num as gcd;
use function @id("std.text.ops.replace_all") from std.text.ops as replace_all;

permit { process.stdout.write }

@id("shop.main")
fn main() -> i64
    uses { process.stdout.write }
{
    { let _if1 = string_format("{} {}\n", gcd(12, 18), replace_all(str"a-b", str"-", str"+")); let _if2 = string_as_str(_if1); stdout_write(str_as_bytes(_if2)) };
    0
}
"#;

#[test]
fn a_program_calls_bundled_packages_on_both_engines() {
    let fixture = project("program-main-std", STD_APP, &quiet_core());
    let root = fixture.root.path();
    let manifest =
        format!("{MANIFEST}\n[dependencies]\nstd.num = \"=0.1.0\"\nstd.text.ops = \"=0.1.0\"\n");
    fs::write(root.join("semaprax.toml"), &manifest).unwrap();
    let checked = cli(root, &["check"]);
    assert!(checked.status.success(), "{}", stderr(&checked));
    for command in [&["run"][..], &["run", ".", "--native"]] {
        let run = cli(root, command);
        assert!(run.status.success(), "{command:?}: {}", stderr(&run));
        assert_eq!(stdout(&run), "6 a+b\n", "{command:?}");
    }
    let tested = cli(root, &["test"]);
    assert!(tested.status.success(), "{}", stderr(&tested));
    assert_eq!(stdout(&tested), "tests passed (1 on declared inputs)\n");

    // The entry module lends a package no effect that it does not name.
    let app = replace_exactly_once(
        STD_APP,
        "use function @id(\"std.num.gcd\") from std.num as gcd;",
        "use function @id(\"std.env.count\") from std.env as count;\nuse function @id(\"std.num.gcd\") from std.num as gcd;",
    );
    fs::write(root.join("src/app.spx"), app).unwrap();
    fs::write(
        root.join("semaprax.toml"),
        replace_exactly_once(&manifest, "std.num =", "std.env = \"=0.1.0\"\nstd.num ="),
    )
    .unwrap();
    let refused = cli(root, &["check"]);
    assert_eq!(refused.status.code(), Some(1));
    let report = stderr(&refused);
    assert!(
        report.contains(
            "error[SPX-E101]: module `shop.app` imports `count` from `std.env`, which uses \
             `process.environment.read`, but does not permit it at src/app.spx:2:1"
        ),
        "{report}"
    );
}

/// Generic carriers cross the private module boundary in both directions.
/// Only the scalar entry is exported to Web (#3050).
#[test]
fn an_imported_generic_function_returns_its_vector() {
    let app = r#"module shop.app;
use function @id("shop.append") from shop.core as add;
use function @id("shop.first") from shop.core as read_first;

@id("shop.main")
fn main() -> i64 {
    let start = vec_push<i64>(vec_with_capacity<i64>(2usize), 4);
    let values = add<i64>(start, 2);
    read_first<i64>(values) * 10 + vec_get<i64>(values, 1usize)
}
"#;
    let core = r#"module shop.core;

@id("shop.append")
fn append<T>(items: own Vec<T>, value: T) -> Vec<T> {
    vec_push<T>(items, value)
}

@id("shop.first")
fn first<T>(items: borrow Vec<T>) -> T {
    vec_get<T>(items, 0usize)
}
"#;
    let fixture = project("program-generic-vector", app, core);
    let root = fixture.root.path();
    let formatted = cli(root, &["fmt", "."]);
    assert!(formatted.status.success(), "{}", stderr(&formatted));
    for args in [&["run", "."][..], &["run", ".", "--native"][..]] {
        let run = cli(root, args);
        assert!(run.status.success(), "{args:?}: {}", stderr(&run));
        assert_eq!(stdout(&run), "42\n");
    }
    let built = cli(root, &["build", "--target", "web"]);
    assert!(built.status.success(), "{}", stderr(&built));
    let script = r#"import { readFileSync } from "node:fs";
import { instantiateBytes } from "./shop-web/semaprax.js";
const { instance } = await instantiateBytes(readFileSync("shop-web/app.wasm"));
console.log(String(instance.exports.semaprax_main()));
"#;
    assert_eq!(node(root, script), "42\n");
}

/// The same declarations in two modules and one file (#3049). A command
/// streams the line before the failed precondition. A Web call publishes
/// output only on success, in either layout.
#[test]
fn two_modules_match_one_file_on_success_and_failure() {
    const IMPORTS: &str = r#"use type @id("shop.row") from shop.core as Row;
use function @id("shop.make") from shop.core as make;
use function @id("shop.total") from shop.core as total;
use function @id("shop.count") from shop.core as count;
"#;
    const PERMITS: &str = "permit { process.args.read, process.stdout.write }";
    const MAIN: &str = r#"@id("shop.main")
fn main() -> i64
    uses { process.args.read, process.stdout.write }
{
    let line = make("tea", 3);
    let numbers = vec_of<i64>(1, 2, 3);
    let size = count<i64>(numbers, 0);
    println("{}", size);
    let whole = total(line, i64_from_usize(args_len()));
    println("{}", whole);
    7
}
"#;
    let project = Fixture::new("program-parity-project");
    let single = Fixture::new("program-parity-file");
    // V1 requires one test module. The provider can also be the test module.
    let manifest = replace_exactly_once(MANIFEST, r#", "src/tests.spx""#, "");
    let manifest = replace_exactly_once(&manifest, "shop.tests", "shop.core");
    fs::write(project.root.join("semaprax.toml"), manifest).unwrap();
    fs::create_dir(project.root.join("src")).unwrap();
    fs::write(project.root.join("src/core.spx"), CORE).unwrap();
    fs::write(
        project.root.join("src/app.spx"),
        format!("module shop.app;\n{IMPORTS}\n{PERMITS}\n\n{MAIN}"),
    )
    .unwrap();
    let declarations = CORE.strip_prefix("module shop.core;\n").unwrap();
    fs::write(
        single.root.join("single.spx"),
        format!("module shop.app;\n\n{PERMITS}\n{declarations}\n{MAIN}"),
    )
    .unwrap();

    let page = r#"import { readFileSync } from "node:fs";
import { instantiateBytes, semanticStatus } from "./web/semaprax.js";
const bytes = readFileSync("web/app.wasm");
for (const args of [["a", "b"], []]) {
  const { instance, output } = await instantiateBytes(bytes, { args });
  let result;
  try {
    result = String(instance.exports.semaprax_main());
  } catch (error) {
    const status = semanticStatus(error);
    if (!status) throw error;
    result = status.domain_id + "/" + status.code;
  }
  const { stdout, stderr } = output();
  console.log(JSON.stringify([result, new TextDecoder().decode(stdout), new TextDecoder().decode(stderr)]));
}
"#;
    for (root, input) in [
        (project.root.path(), "."),
        (single.root.path(), "single.spx"),
    ] {
        for command in ["fmt", "check"] {
            let result = cli(root, &[command, input]);
            assert!(
                result.status.success(),
                "{command} {input}: {}",
                stderr(&result)
            );
        }
        for native in [false, true] {
            let mut command = vec!["run", input];
            if native {
                command.push("--native");
            }
            let failure = cli(root, &command);
            let report = stderr(&failure);
            assert_eq!(failure.status.code(), Some(1), "{command:?}: {report}");
            assert_eq!(stdout(&failure), "3\n", "{command:?}: {report}");
            assert!(
                report.contains("contract: requires line != 0 in shop.total"),
                "{command:?}: {report}"
            );
            if !native {
                let path = if input == "." { "src/core.spx" } else { input };
                assert!(report.contains(&format!("source: {path}:")), "{report}");
            }

            command.extend(["--", "a", "b"]);
            let success = cli(root, &command);
            assert_eq!(
                success.status.code(),
                Some(7),
                "{command:?}: {}",
                stderr(&success)
            );
            assert_eq!(stdout(&success), "3\n150\n", "{command:?}");
            assert_eq!(stderr(&success), "", "{command:?}");
        }
        let build = cli(root, &["build", input, "--target", "web", "-o", "web"]);
        assert!(build.status.success(), "{input}: {}", stderr(&build));
        assert_eq!(
            node(root, page),
            "[\"7\",\"3\\n150\\n\",\"\"]\n[\"semaprax.contract.v1/1\",\"\",\"\"]\n",
            "{input}"
        );
    }
}

#[test]
fn imported_pinned_clock_requires_a_fixed_time_before_main_runs() {
    let app = r#"module shop.app;
use function @id("shop.ordinary") from shop.core as ordinary;
use function @id("shop.pinned") from shop.core as pinned;

permit { clock.pinned, clock.read, process.stdout.write }

@id("shop.main")
fn main() -> i64 uses { clock.pinned, clock.read, process.stdout.write } {
    let first = ordinary();
    println(string_from_i64(first));
    let second = pinned();
    println(string_from_i64(second));
    0
}
"#;
    let core = r#"module shop.core;
permit { clock.pinned, clock.read }

@id("shop.ordinary")
fn ordinary() -> i64 uses { clock.read } { clock_read() }

@id("shop.pinned")
fn pinned() -> i64 uses { clock.pinned, clock.read } { clock_read() }
"#;
    let fixture = project("program-imported-pinned-clock", app, core);
    let root = fixture.root.path();
    let fmt = cli(root, &["fmt", "."]);
    assert!(fmt.status.success(), "{}", stderr(&fmt));
    let evidence = cli(root, &["run", ".", "--fixed-clock-ms", "5", "--json"]);
    assert!(evidence.status.success(), "{}", stderr(&evidence));
    let report: serde_json::Value = serde_json::from_slice(&evidence.stdout).unwrap();
    assert_eq!(report["provider_mode"], "pinned_clock");
    for time in ["0", "1700000000123", "253402300799999"] {
        let run = cli(root, &["run", ".", "--fixed-clock-ms", time]);
        assert!(run.status.success(), "{}", stderr(&run));
        assert_eq!(stdout(&run), format!("{time}\n{time}\n"));
    }
    // Even the first, unrestricted call must not print on refusal.
    for args in [
        &["run", "."][..],
        &["run", ".", "--native"],
        &["run", ".", "--native", "--fixed-clock-ms", "1"],
        &["run", ".", "--fixed-clock-ms", "253402300800000"],
    ] {
        let run = cli(root, args);
        assert_eq!(run.status.code(), Some(2), "{args:?} {}", stderr(&run));
        assert!(stdout(&run).is_empty(), "{args:?} {}", stdout(&run));
        assert!(
            stderr(&run).contains("SPX-E164"),
            "{args:?} {}",
            stderr(&run)
        );
    }
}
