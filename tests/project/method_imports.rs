//! Class methods that call functions of other modules, on every engine.

use crate::cli_fixture::{replace_exactly_once, Fixture};
use crate::project_runtime::{compile_and_run_c, run_internal_wasm};
use crate::record_invariants::wasm_status;
use crate::standalone_cli::{stderr, stdout};
use semaprax::{codegen, project, wasm};
use std::fs;

const MANIFEST: &str = "schema = \"semaprax.project.v1\"\nname = \"till\"\nentry = \"till.main\"\nsources = [\"src/base.spx\", \"src/main.spx\", \"src/rules.spx\", \"src/tests.spx\", \"src/till.spx\"]\nweb_exports = [\"till.zero\"]\ntests = [\"till.tests\"]\n";

const BASE: &str = r#"module till.base;

@id("till.scaled")
fn scaled(value: i64, factor: i64) -> i64
{
    value * factor
}

@id("till.zero")
fn zero() -> i64
{
    0
}
"#;

/// Reaches `till.base`, which the class does not import.
const RULES: &str = r#"module till.rules;
use function @id("till.scaled") from till.base as scaled;

@id("till.valid")
fn valid(value: i64) -> bool
{
    scaled(value, 2) < 200
}

@id("till.twice")
fn twice(value: i64) -> i64
{
    scaled(value, 2)
}
"#;

/// Imported calls in a precondition, a postcondition, a `let`, a branch, and
/// the argument of a method call.
const TILL: &str = r#"module till.till;
use function @id("till.valid") from till.rules as valid;
use function @id("till.twice") from till.rules as twice;

@id("till.till")
class Till {
    @id("till.till.sum")
    sum: i64,

    @id("till.till.after")
    fn after(self: Till, amount: i64) -> i64
        requires valid(self.sum)
        ensures valid(result)
{
        let doubled = twice(amount);
        if valid(doubled) { self.sum + doubled } else { twice(doubled) }
    }

    @id("till.till.again")
    fn again(self: Till) -> i64
{
        self.after(twice(1))
    }
}

@id("till.total")
fn total(sum: i64, amount: i64) -> i64
{
    let till = Till { sum: sum };
    till.after(amount) + till.again()
}
"#;

const MAIN: &str = r#"module till.main;
use function @id("till.total") from till.till as total;

@id("till.main")
fn main() -> i64
{
    total(10, 5)
}
"#;

const TESTS: &str = r#"module till.tests;
use function @id("till.total") from till.till as total;

@id("till.tests.main")
fn main() -> i64
{
    total(10, 5) - 34
}
"#;

fn project(label: &str, main: &str) -> Fixture {
    let fixture = Fixture::new(label);
    fs::create_dir(fixture.root.join("src")).unwrap();
    fs::write(fixture.root.join("semaprax.toml"), MANIFEST).unwrap();
    for (file, source) in [
        ("base.spx", BASE),
        ("main.spx", main),
        ("rules.spx", RULES),
        ("till.spx", TILL),
        ("tests.spx", TESTS),
    ] {
        let path = fixture.root.join("src").join(file);
        let program = semaprax::parse(source, &path).unwrap();
        fs::write(path, semaprax::format::canonical(&program)).unwrap();
    }
    fixture
}

#[test]
fn class_methods_call_imported_functions_on_every_engine() {
    let fixture = project("method-imports", MAIN);
    let root = fixture.root.path();
    for (command, expected) in [("check", None), ("run", Some("34")), ("test", None)] {
        let output = crate::cli_fixture::cli(root, &[command]);
        assert!(output.status.success(), "{command}: {}", stderr(&output));
        if let Some(expected) = expected {
            assert_eq!(stdout(&output).trim(), expected);
        }
    }
    project::with_authenticated_project(&fixture.root.join("semaprax.toml"), |snapshot| {
        snapshot.check()?;
        let emit = |program| codegen::emit_hir_c(program).map_err(|error| vec![error]);
        let entry = emit(snapshot.entry_program())?;
        for optimization in ["-O0", "-O2"] {
            compile_and_run_c(&entry, root, optimization, "34");
        }
        compile_and_run_c(&emit(snapshot.test_program())?, root, "-O1", "0");
        let entry = wasm::emit_resolved_module(snapshot.entry_program());
        run_internal_wasm(&entry.map_err(|error| vec![error])?, root, 34);
        run_internal_wasm(&snapshot.test_wasm_module()?, root, 0);
        Ok(())
    })
    .unwrap();
}

/// The imported call in a method's precondition, then in its postcondition.
#[test]
fn an_imported_contract_call_of_a_method_fails_on_every_engine() {
    for (label, arguments, clause) in [
        ("requires", "total(100, 5)", "requires valid(self.sum)"),
        ("ensures", "total(60, 45)", "ensures valid(result)"),
    ] {
        let main = replace_exactly_once(MAIN, "total(10, 5)", arguments);
        let fixture = project(&format!("method-imports-{label}"), &main);
        let run = crate::cli_fixture::cli(fixture.root.path(), &["run"]);
        assert!(!run.status.success(), "{label}");
        let expected = format!("contract: {clause} in till.till.after");
        assert!(stderr(&run).contains(&expected), "{}", stderr(&run));
        project::with_authenticated_project(&fixture.root.join("semaprax.toml"), |snapshot| {
            let c = codegen::emit_hir_c(snapshot.entry_program()).map_err(|error| vec![error])?;
            let native = crate::record_invariants::native_failure(&c, &fixture);
            assert!(native.contains(" in till.till.after"), "{native}");
            let entry = wasm::emit_resolved_module(snapshot.entry_program());
            let failed = wasm_status(&entry.map_err(|error| vec![error])?, &fixture);
            assert!(failed.starts_with("contract:"), "{label}: {failed}");
            Ok(())
        })
        .unwrap();
    }
}

/// Imported types in a method's signature and body, in a profile with owned
/// data. Such a profile links no class, so `check` is the whole pipeline.
/// `type_imports` runs such methods in a scalar Project.
#[test]
fn imported_types_in_a_method_signature_and_body_check() {
    let fixture = Fixture::new("method-imports-types");
    fs::create_dir(fixture.root.join("src")).unwrap();
    let manifest = "schema = \"semaprax.manifest.v1\"\n\n[package]\nname = \"purse\"\nversion = \"0.1.0\"\nprofile = \"owned-data-api.v1\"\n\n[modules]\nentry = \"purse.main\"\nsources = [\"src/coin.spx\", \"src/main.spx\", \"src/tests.spx\"]\ntests = [\"purse.tests\"]\n\n[exports]\nweb = []\n";
    fs::write(fixture.root.join("semaprax.toml"), manifest).unwrap();
    for (file, source) in [
        (
            "coin.spx",
            r#"module purse.coin;
@id("purse.coin") record Coin { @id("purse.coin.value") value: i64, }
@id("purse.zero") fn zero() -> i64 { 0 }
"#,
        ),
        (
            "main.spx",
            r#"module purse.main;
use type @id("purse.coin") from purse.coin as Coin;
@id("purse.purse") class Purse {
    @id("purse.purse.last") last: Coin,
    @id("purse.purse.sum") sum: i64,
    @id("purse.purse.after") fn after(self: Purse, coin: Coin) -> i64
        requires coin.value >= 0
    { self.sum + coin.value }
    @id("purse.purse.change") fn change(self: Purse, paid: i64) -> Coin
    { let coin: Coin = Coin { value: paid - self.sum }; coin }
}
@id("purse.main") fn main() -> i64 { 0 }
"#,
        ),
        (
            "tests.spx",
            "module purse.tests;\n@id(\"purse.tests.main\") fn main() -> i64 { 0 }\n",
        ),
    ] {
        let path = fixture.root.join("src").join(file);
        let program = semaprax::parse(source, &path).unwrap();
        fs::write(path, semaprax::format::canonical(&program)).unwrap();
    }
    let output = crate::cli_fixture::cli(fixture.root.path(), &["check"]);
    assert!(output.status.success(), "{}", stderr(&output));
}
