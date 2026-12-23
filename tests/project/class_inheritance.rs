//! A class that extends another class, in a Project and on every engine.

use crate::cli_fixture::{replace_exactly_once, Fixture};
use crate::project_runtime::{compile_and_run_c, run_internal_wasm};
use crate::record_invariants::{native_failure, wasm_status};
use crate::standalone_cli::{stderr, stdout};
use semaprax::{codegen, project, wasm};
use std::fs;

const RULES: &str = r#"module till.rules;

@id("till.twice")
fn twice(value: i64) -> i64
{
    value * 2
}

@id("till.small")
fn small(value: i64) -> bool
{
    value < 100
}

@id("till.zero")
fn zero() -> i64
{
    0
}
"#;

/// The contract and the bodies of the base class name functions that a module
/// which only imports the class cannot see.
const BASE: &str = r#"
@id("till.till")
class Till {
    @id("till.till.sum")
    sum: i64,

    @id("till.till.after")
    fn after(self: Till, amount: i64) -> i64
        requires small(self.sum)
{
        self.sum + rounded(amount)
    }

    @id("till.till.again")
    fn again(self: Till) -> i64
{
        self.after(twice(1))
    }
}

@id("till.rounded")
fn rounded(value: i64) -> i64
{
    value
}
"#;

/// Overrides `after`, inherits `again`, and adds a member.
const DERIVED: &str = r#"
@id("till.vip")
class Vip : Till {
    @id("till.vip.bonus")
    bonus: i64,

    @id("till.vip.after")
    fn after(self: Vip, amount: i64) -> i64
{
        super.after(twice(amount)) + self.bonus
    }
}

@id("till.total")
fn total(sum: i64, amount: i64) -> i64
{
    let vip = Vip { sum: sum, bonus: 2 };
    let till: Till = vip;
    vip.after(amount) * 100 + vip.again() * 10 + till.after(amount) + vip.sum
}
"#;

const MAIN: &str = r#"module till.main;
use function @id("till.total") from till.vip as total;

@id("till.main")
fn main() -> i64
{
    total(1, 3)
}
"#;

const TESTS: &str = r#"module till.tests;
use function @id("till.total") from till.vip as total;

@id("till.tests.main")
fn main() -> i64
{
    total(1, 3) - 935
}
"#;

const IMPORTS: &str = "use function @id(\"till.small\") from till.rules as small;\nuse function @id(\"till.twice\") from till.rules as twice;\n";

fn one_module() -> Vec<(&'static str, String)> {
    vec![(
        "vip.spx",
        format!("module till.vip;\n{IMPORTS}{BASE}{DERIVED}"),
    )]
}

fn two_modules() -> Vec<(&'static str, String)> {
    let twice = "use function @id(\"till.twice\") from till.rules as twice;\n";
    let till = "use type @id(\"till.till\") from till.till as Till;\n";
    vec![
        ("till.spx", format!("module till.till;\n{IMPORTS}{BASE}")),
        (
            "vip.spx",
            format!("module till.vip;\n{twice}{till}{DERIVED}"),
        ),
    ]
}

fn project(label: &str, classes: &[(&str, String)], main: &str) -> Fixture {
    let fixture = Fixture::new(label);
    fs::create_dir(fixture.root.join("src")).unwrap();
    let mut sources = vec![
        ("main.spx", main),
        ("rules.spx", RULES),
        ("tests.spx", TESTS),
    ];
    sources.extend(classes.iter().map(|(file, text)| (*file, text.as_str())));
    sources.sort_unstable();
    let listed = sources
        .iter()
        .map(|(file, _)| format!("\"src/{file}\""))
        .collect::<Vec<_>>();
    let manifest = format!("schema = \"semaprax.project.v1\"\nname = \"till\"\nentry = \"till.main\"\nsources = [{}]\nweb_exports = [\"till.zero\"]\ntests = [\"till.tests\"]\n", listed.join(", "));
    fs::write(fixture.root.join("semaprax.toml"), manifest).unwrap();
    for (file, source) in sources {
        let path = fixture.root.join("src").join(file);
        let program = semaprax::parse(source, &path).unwrap();
        fs::write(path, semaprax::format::canonical(&program)).unwrap();
    }
    fixture
}

fn runs(fixture: &Fixture, expected: i64) {
    let root = fixture.root.path();
    for command in ["check", "run"] {
        let output = crate::cli_fixture::cli(root, &[command]);
        assert!(output.status.success(), "{command}: {}", stderr(&output));
        if command == "run" {
            assert_eq!(stdout(&output).trim(), expected.to_string());
        }
    }
    project::with_authenticated_project(&fixture.root.join("semaprax.toml"), |snapshot| {
        snapshot.check()?;
        let entry = codegen::emit_hir_c(snapshot.entry_program()).map_err(|error| vec![error])?;
        for optimization in ["-O0", "-O2"] {
            compile_and_run_c(&entry, root, optimization, &expected.to_string());
        }
        let entry = wasm::emit_resolved_module(snapshot.entry_program());
        run_internal_wasm(&entry.map_err(|error| vec![error])?, root, expected);
        Ok(())
    })
    .unwrap();
}

/// `after(3)` is 1 + 6 + 2, `again` calls the base method with 2, and the
/// upcast value calls the base method: 9 * 100 + 3 * 10 + 4 + 1.
#[test]
fn a_derived_class_runs_in_one_and_in_two_modules_on_every_engine() {
    for (label, classes) in [("one", one_module()), ("two", two_modules())] {
        let fixture = project(&format!("inheritance-{label}"), &classes, MAIN);
        runs(&fixture, 935);
        let tested = crate::cli_fixture::cli(fixture.root.path(), &["test"]);
        assert!(tested.status.success(), "{label}: {}", stderr(&tested));
        project::with_authenticated_project(&fixture.root.join("semaprax.toml"), |snapshot| {
            let c = codegen::emit_hir_c(snapshot.test_program()).map_err(|error| vec![error])?;
            compile_and_run_c(&c, fixture.root.path(), "-O1", "0");
            run_internal_wasm(&snapshot.test_wasm_module()?, fixture.root.path(), 0);
            Ok(())
        })
        .unwrap();
    }
}

/// The base class keeps its contract when another module extends it.
#[test]
fn an_inherited_contract_fails_on_every_engine() {
    let main = replace_exactly_once(MAIN, "total(1, 3)", "total(100, 3)");
    for (label, classes) in [("one", one_module()), ("two", two_modules())] {
        let fixture = project(&format!("inheritance-fails-{label}"), &classes, &main);
        let run = crate::cli_fixture::cli(fixture.root.path(), &["run"]);
        assert!(!run.status.success(), "{label}");
        let expected = "contract: requires small(self.sum) in till.till.after";
        assert!(stderr(&run).contains(expected), "{}", stderr(&run));
        project::with_authenticated_project(&fixture.root.join("semaprax.toml"), |snapshot| {
            let c = codegen::emit_hir_c(snapshot.entry_program()).map_err(|error| vec![error])?;
            let native = native_failure(&c, &fixture);
            assert!(native.contains(" in till.till.after"), "{native}");
            let entry = wasm::emit_resolved_module(snapshot.entry_program());
            let failed = wasm_status(&entry.map_err(|error| vec![error])?, &fixture);
            assert!(failed.starts_with("contract:"), "{label}: {failed}");
            Ok(())
        })
        .unwrap();
    }
}

/// Three classes in three modules. The last one imports each ancestor.
#[test]
fn a_chain_of_three_classes_crosses_three_modules() {
    let mut classes = two_modules();
    classes.push((
        "gold.spx",
        r#"module till.gold;
use type @id("till.till") from till.till as Till;
use type @id("till.vip") from till.vip as Vip;

@id("till.gold")
class Gold : Vip {
    @id("till.gold.gift")
    gift: i64,

    @id("till.gold.after")
    fn after(self: Gold, amount: i64) -> i64
{
        super.after(amount) + self.gift
    }
}

@id("till.gold.total")
fn gold_total(sum: i64) -> i64
{
    let gold = Gold { sum: sum, bonus: 2, gift: 5 };
    gold.after(3) * 10 + gold.again()
}
"#
        .to_owned(),
    ));
    let main = "module till.main;\nuse function @id(\"till.gold.total\") from till.gold as total;\n\n@id(\"till.main\")\nfn main() -> i64\n{\n    total(1)\n}\n";
    // 1 + 6 + 2 + 5 is 14, and the inherited `again` gives 3.
    runs(&project("inheritance-chain", &classes, main), 143);

    // Without the import the ancestor has no name in the last module.
    let gold = classes.last_mut().unwrap();
    gold.1 = replace_exactly_once(
        &gold.1,
        "use type @id(\"till.till\") from till.till as Till;\n",
        "",
    );
    let fixture = project("inheritance-chain-missing", &classes, main);
    let checked = crate::cli_fixture::cli(fixture.root.path(), &["check"]);
    assert!(!checked.status.success());
    assert!(
        stderr(&checked).contains("SPX-G172"),
        "{}",
        stderr(&checked)
    );
}

/// A module that imports a class also imports the classes it extends.
#[test]
fn importing_a_derived_class_alone_names_the_missing_base_import() {
    let vip = "use type @id(\"till.vip\") from till.vip as Vip;\n";
    let base = "use type @id(\"till.till\") from till.till as Till;\n";
    let main = |uses: &str| {
        format!("module till.main;\n{uses}\n@id(\"till.main\")\nfn main() -> i64\n{{\n    let vip = Vip {{ sum: 1, bonus: 2 }};\n    vip.again() * 10 + vip.after(3)\n}}\n")
    };
    let alone = project("class-import-alone", &two_modules(), &main(vip));
    let refused = crate::cli_fixture::cli(alone.root.path(), &["check"]);
    assert!(!refused.status.success());
    let report = stderr(&refused);
    assert!(
        report.contains("SPX-G172") && report.contains(base.trim_end()),
        "{report}"
    );
    let both = project(
        "class-import-both",
        &two_modules(),
        &main(&format!("{base}{vip}")),
    );
    let run = crate::cli_fixture::cli(both.root.path(), &["run"]);
    // The inherited `again` calls the base `after`: 1 + 2. Then 1 + 6 + 2.
    assert_eq!(stdout(&run).trim(), "39", "{}", stderr(&run));
}
