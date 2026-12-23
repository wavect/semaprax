//! Record Invariants v1 in a Project: `check`, `run`, `test`, and every engine.

use crate::cli_fixture::{replace_exactly_once, Fixture};
use crate::project_runtime::{compile_and_run_c, run_internal_wasm};
use crate::standalone_cli::{stderr, stdout};
use semaprax::{codegen, project, wasm};
use std::fs;
use std::process::Command;

/// A public scalar export may not reach a record, with or without clauses, so the
/// one export stands apart.
const MANIFEST: &str = "schema = \"semaprax.project.v1\"\nname = \"invariant\"\nentry = \"inv.main\"\nsources = [\"src/app.spx\", \"src/main.spx\", \"src/rules.spx\", \"src/tests.spx\"]\nweb_exports = [\"inv.zero\"]\ntests = [\"inv.tests\"]\n";

const RULES: &str = r#"module inv.rules;

@id("inv.valid")
fn valid(count: i64) -> bool
{
    count < 100
}

@id("inv.twice")
fn twice(value: i64) -> i64
{
    value * 2
}

@id("inv.zero")
fn zero() -> i64
{
    0
}
"#;

/// Clauses call an imported and a local function. A literal, an update and a
/// field assignment each contain an imported call, whose identity the check
/// moves one step deeper.
const APP: &str = r#"module inv.app;
use function @id("inv.valid") from inv.rules as valid;
use function @id("inv.twice") from inv.rules as twice;

@id("inv.positive")
fn positive(value: i64) -> bool
{
    value > 0
}

@id("inv.line")
record Line {
    @id("inv.line.count")
    count: i64,
    @id("inv.line.price")
    price: i64,
}
    requires valid(count)
    requires positive(price)

@id("inv.made")
fn made(count: i64, price: i64) -> i64
{
    let line = Line { count: twice(count), price: price };
    line.count * line.price
}

@id("inv.raised")
fn raised(price: i64) -> i64
{
    let line = Line { count: 1, price: 1 };
    let raised = line with { price: twice(price) };
    raised.count * raised.price
}

@id("inv.set")
fn set(count: i64) -> i64
{
    let mut line = Line { count: 1, price: 3 };
    line.count = twice(count);
    line.count * line.price
}
"#;

const MAIN: &str = r#"module inv.main;
use function @id("inv.made") from inv.app as made;
use function @id("inv.raised") from inv.app as raised;
use function @id("inv.set") from inv.app as set;

@id("inv.main")
fn main() -> i64
{
    made(5, 2) + raised(4) + set(2)
}
"#;

const TESTS: &str = r#"module inv.tests;
use function @id("inv.made") from inv.app as made;
use function @id("inv.set") from inv.app as set;

@id("inv.tests.main")
fn main() -> i64
{
    made(5, 2) - 20 + set(2) - 12
}
"#;

fn project(label: &str, app: &str, main: &str) -> Fixture {
    let fixture = Fixture::new(label);
    fs::create_dir(fixture.root.join("src")).unwrap();
    fs::write(fixture.root.join("semaprax.toml"), MANIFEST).unwrap();
    for (file, source) in [
        ("app.spx", app),
        ("main.spx", main),
        ("rules.spx", RULES),
        ("tests.spx", TESTS),
    ] {
        let path = fixture.root.join("src").join(file);
        let program = semaprax::parse(source, &path).unwrap();
        fs::write(path, semaprax::format::canonical(&program)).unwrap();
    }
    fixture
}

fn cli(fixture: &Fixture, arguments: &[&str]) -> std::process::Output {
    crate::cli_fixture::cli(fixture.root.path(), arguments)
}

fn succeeds(fixture: &Fixture, arguments: &[&str]) -> String {
    let output = cli(fixture, arguments);
    assert!(
        output.status.success(),
        "{arguments:?}: {}{}",
        stdout(&output),
        stderr(&output)
    );
    stdout(&output).to_owned()
}

#[test]
fn a_project_with_a_record_invariant_checks_runs_and_tests_on_every_engine() {
    let fixture = project("record-invariant", APP, MAIN);
    succeeds(&fixture, &["check"]);
    assert_eq!(succeeds(&fixture, &["run"]).trim(), "40");
    succeeds(&fixture, &["test"]);
    project::with_authenticated_project(&fixture.root.join("semaprax.toml"), |snapshot| {
        snapshot.check()?;
        let returned = |value| project::ProjectExecutionOutcome::Returned(value);
        let options = project::ProjectExecutionOptions::default();
        assert_eq!(snapshot.execute_entry(&options)?.outcome(), &returned(40));
        assert_eq!(snapshot.execute_test(&options)?.outcome(), &returned(0));
        let emit = |program| codegen::emit_hir_c(program).map_err(|error| vec![error]);
        let entry = emit(snapshot.entry_program())?;
        for optimization in ["-O0", "-O2"] {
            compile_and_run_c(&entry, fixture.root.path(), optimization, "40");
        }
        compile_and_run_c(
            &emit(snapshot.test_program())?,
            fixture.root.path(),
            "-O1",
            "0",
        );
        let entry = wasm::emit_resolved_module(snapshot.entry_program());
        run_internal_wasm(
            &entry.map_err(|error| vec![error])?,
            fixture.root.path(),
            40,
        );
        run_internal_wasm(&snapshot.test_wasm_module()?, fixture.root.path(), 0);
        snapshot.build_web(&fixture.root.join("web"))?;
        Ok(())
    })
    .unwrap();
}

/// What a failing native binary writes to standard error.
pub(super) fn native_failure(c: &str, fixture: &Fixture) -> String {
    let (source, binary) = (fixture.root.join("entry.c"), fixture.root.join("entry"));
    fs::write(&source, c).unwrap();
    let compiled = Command::new("clang")
        .args(["-std=c11", "-Wall", "-Wextra", "-Werror", "-o"])
        .args([&binary, &source])
        .output()
        .unwrap();
    assert!(compiled.status.success(), "{}", stderr(&compiled));
    let native = Command::new(&binary).output().unwrap();
    assert!(!native.status.success(), "{}", stdout(&native));
    stderr(&native).to_owned()
}

/// The status that Core Wasm reports instead of returning.
pub(super) fn wasm_status(bytes: &[u8], fixture: &Fixture) -> String {
    let module = fixture.root.join("violating.wasm");
    fs::write(&module, bytes).unwrap();
    let output = Command::new("node")
        .arg("-e")
        .arg("const env={spx_add:(a,b)=>a+b,spx_sub:(a,b)=>a-b,spx_mul:(a,b)=>a*b,spx_div:(a,b)=>a/b,spx_rem:(a,b)=>a%b,spx_neg:a=>-a,spx_contract_fail:c=>{throw Error('contract:'+c)}};WebAssembly.instantiate(require('fs').readFileSync(process.argv[1]),{env}).then(({instance})=>console.log('returned:'+instance.exports.semaprax_main())).catch(error=>console.log(error.message));")
        .arg(&module)
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    stdout(&output).trim().to_owned()
}

#[test]
fn a_violating_production_is_a_contract_failure_on_every_engine() {
    for (label, from, to, clause) in [
        ("literal", "made(5, 2)", "made(5, 0)", "positive(price)"),
        ("update", "raised(4)", "raised(0)", "positive(price)"),
        ("assign", "set(2)", "set(50)", "valid(count)"),
    ] {
        let main = replace_exactly_once(MAIN, from, to);
        let fixture = project(&format!("record-invariant-{label}"), APP, &main);
        succeeds(&fixture, &["check"]);
        let run = cli(&fixture, &["run"]);
        let expected = format!("contract: requires {clause} in inv.line#invariant");
        assert!(!run.status.success(), "{label}");
        assert!(stderr(&run).contains(&expected), "{}", stderr(&run));
        project::with_authenticated_project(&fixture.root.join("semaprax.toml"), |snapshot| {
            let run = snapshot.execute_entry(&project::ProjectExecutionOptions::default())?;
            let project::ProjectExecutionOutcome::LanguageFailure(status) = run.outcome() else {
                panic!("{label}: {run:?}");
            };
            assert_eq!(status.domain_id(), "semaprax.contract.v1", "{label}");
            let c = codegen::emit_hir_c(snapshot.entry_program()).map_err(|error| vec![error])?;
            let native = native_failure(&c, &fixture);
            // C generated from linked HIR names a clause by identity, not by text.
            assert!(native.contains(" in inv.line#invariant"), "{native}");
            let entry = wasm::emit_resolved_module(snapshot.entry_program());
            let failed = wasm_status(&entry.map_err(|error| vec![error])?, &fixture);
            assert!(failed.starts_with("contract:"), "{label}: {failed}");
            Ok(())
        })
        .unwrap();
    }
}

/// A record with a `string` field has no production check, and a class body
/// may produce a checked record. Neither needs the lowering to be trusted.
#[test]
fn string_records_and_class_methods_check_in_a_project() {
    let app = replace_exactly_once(
        APP,
        "    line.count * line.price\n}\n\n@id(\"inv.raised\")\n",
        "    let till = Till { sum: 7 };\n    line.count * line.price + till.priced()\n}\n\n@id(\"inv.raised\")\n",
    );
    let app = replace_exactly_once(
        &app,
        "@id(\"inv.made\")\n",
        "@id(\"inv.team\")\nrecord Team {\n    @id(\"inv.team.name\")\n    name: string,\n    @id(\"inv.team.seats\")\n    seats: i64,\n}\n    requires string_len(name) >= 2\n    requires valid(seats)\n    requires match seats { 13 | 17 => false, other if other > 90 => valid(other), _ => true, }\n    requires if seats > 50 { let half = seats / 2; half < twice(seats) } else { true }\n\n@id(\"inv.till\")\nclass Till {\n    @id(\"inv.till.sum\")\n    sum: i64,\n\n    @id(\"inv.till.priced\")\n    fn priced(self: Till) -> i64\n{\n        let line = Line { count: twice(1), price: self.sum };\n        line.price\n    }\n}\n\n@id(\"inv.made\")\n",
    );
    let fixture = project("record-invariant-string", &app, MAIN);
    succeeds(&fixture, &["check"]);
    assert_eq!(succeeds(&fixture, &["run"]).trim(), "47");
}

/// Invariants belong to records alone; no other declaration can synthesize a
/// function that the workspace would have to derive.
#[test]
fn classes_and_variants_take_no_invariant() {
    for declaration in [
        "@id(\"inv.till\")\nclass Till {\n    @id(\"inv.till.sum\")\n    sum: i64,\n}\n    requires sum >= 0\n\n",
        "@id(\"inv.state\")\nvariant State {\n    @id(\"inv.state.on\")\n    On,\n}\n    requires true\n\n",
    ] {
        let fixture = project("record-invariant-other", APP, MAIN);
        let path = fixture.root.join("src/app.spx");
        let source = fs::read_to_string(&path).unwrap();
        let app = replace_exactly_once(
            &source,
            "@id(\"inv.made\")\n",
            &format!("{declaration}@id(\"inv.made\")\n"),
        );
        fs::write(path, app).unwrap();
        let checked = cli(&fixture, &["check"]);
        assert!(!checked.status.success());
        assert!(!stderr(&checked).contains("SPX-G173"), "{}", stderr(&checked));
    }
}
