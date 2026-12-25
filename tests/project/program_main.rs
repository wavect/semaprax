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
    let fixture = Fixture::new(label);
    let source = fixture.root.join("src");
    fs::create_dir(&source).unwrap();
    fs::write(fixture.root.join("semaprax.toml"), MANIFEST).unwrap();
    for (name, text) in [("app", app), ("core", core), ("tests", TESTS)] {
        fs::write(source.join(format!("{name}.spx")), text).unwrap();
    }
    fixture
}

/// `LOUD_CORE` without its effect.
fn quiet_core() -> String {
    let core = replace_exactly_once(LOUD_CORE, "permit { process.stdout.write }\n\n", "");
    let end = core.find("\n@id(\"shop.say\")").unwrap();
    core[..end].to_owned()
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
    assert!(stderr(&again).contains("SPX-I307"), "{}", stderr(&again));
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
    match own line {
        Line { n, note } => match own note { Some(x) => n + string_len(x), None => n, },
    }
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
    if n > 0 { Row { n: n, note: Some("tea") } } else { Row { n: n, note: None } }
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
    for command in [&["test"][..], &["build", "--target", "web"]] {
        let refused = cli(root, command);
        assert_eq!(refused.status.code(), Some(1), "{command:?}");
        let report = stderr(&refused);
        assert!(
            report.contains("this Project runs as one program: `semaprax check`"),
            "{command:?}: {report}"
        );
    }
    assert!(!root.join("shop-web").exists());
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
