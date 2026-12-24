//! Records and classes inside the bodies of scalar web exports: the
//! interpreter, native C and the web package under Node agree.

use crate::cli_fixture::{replace_exactly_once, Fixture};
use crate::project_runtime::compile_and_run_c;
use crate::record_invariants::native_failure;
use crate::standalone_cli::{stderr, stdout};
use semaprax::{codegen, project};
use std::fs;
use std::process::Command;

const APP: &str = r#"module shop.app;

@id("shop.valid")
fn valid(count: i64) -> bool
{
    count < 100
}

@id("shop.line")
record Line {
    @id("shop.line.count")
    count: i64,
    @id("shop.line.price")
    price: i64,
}
    requires valid(count)
    requires price > 0

@id("shop.order")
record Order {
    @id("shop.order.line")
    line: Line,
    @id("shop.order.express")
    express: bool,
}

@id("shop.till")
class Till {
    @id("shop.till.sum")
    sum: i64,

    @id("shop.till.after")
    fn after(self: Till, amount: i64) -> i64
{
        self.sum + amount
    }

    @id("shop.till.priced")
    fn priced(self: Till, order: Order) -> i64
{
        let base = order.line.count * order.line.price;
        if order.express { self.sum + base + 5 } else { self.sum + base }
    }
}

@id("shop.vip")
class Vip : Till {
    @id("shop.vip.bonus")
    bonus: i64,

    @id("shop.vip.after")
    fn after(self: Vip, amount: i64) -> i64
{
        super.after(amount) - self.bonus
    }
}

@id("shop.total")
fn total(count: i64, price: i64) -> i64
{
    let line = Line { count: 1, price: price };
    let order = Order { line: line with { count: count }, express: count > 5 };
    let till = Till { sum: 0 };
    till.priced(order)
}

@id("shop.sum")
fn sum(steps: i64) -> i64
{
    let mut line = Line { count: 0, price: 2 };
    let mut left = steps;
    while left > 0 {
        line.count = line.count + left;
        left = left - 1;
    }
    line.count * line.price
}

@id("shop.paid")
fn paid(sum: i64, amount: i64) -> i64
{
    let vip = Vip { sum: sum, bonus: 3 };
    let till: Till = vip;
    vip.after(amount) * 10 + till.after(amount)
}

@id("shop.graded")
fn graded(count: i64, price: i64) -> i64
{
    let line = Line { count: count, price: price };
    let base = match line.count {
        0 => 0 - 1,
        1 | 2 => 10,
        many if many > 50 => many,
        _ => match line { Line { count: seen, price: paid } => seen + paid, },
    };
    let best = match price > 4 {
        true => Line { count: 2, price: price },
        _ => line,
    };
    base * 100 + best.count
}

@id("shop.fixed")
fn fixed() -> i64
{
    total(6, 7)
}
"#;

const MAIN: &str = r#"module shop.main;
use function @id("shop.total") from shop.app as total;
use function @id("shop.sum") from shop.app as sum;
use function @id("shop.paid") from shop.app as paid;
use function @id("shop.graded") from shop.app as graded;

@id("shop.main")
fn main() -> i64
{
    total(3, 4) * 1000 + sum(4) * 10 + paid(1, 2) + graded(3, 4) * 100000
}
"#;

const TESTS: &str = "module shop.tests;\nuse function @id(\"shop.fixed\") from shop.app as fixed;\n\n@id(\"shop.tests.main\")\nfn main() -> i64\n{\n    fixed() - 47\n}\n";

pub(crate) fn project(label: &str, app: &str, main: &str, exports: &str) -> Fixture {
    let fixture = Fixture::new(label);
    fs::create_dir(fixture.root.join("src")).unwrap();
    let manifest = format!("schema = \"semaprax.project.v1\"\nname = \"shop\"\nentry = \"shop.main\"\nsources = [\"src/app.spx\", \"src/main.spx\", \"src/tests.spx\"]\nweb_exports = [{exports}]\ntests = [\"shop.tests\"]\n");
    fs::write(fixture.root.join("semaprax.toml"), manifest).unwrap();
    for (file, source) in [("app.spx", app), ("main.spx", main), ("tests.spx", TESTS)] {
        let path = fixture.root.join("src").join(file);
        let program = semaprax::parse(source, &path).unwrap();
        fs::write(path, semaprax::format::canonical(&program)).unwrap();
    }
    fixture
}

const EXPORTS: &str =
    "\"shop.fixed\", \"shop.graded\", \"shop.main\", \"shop.paid\", \"shop.sum\", \"shop.total\"";

/// 3 * 4 is 12, twice the sum 4 + 3 + 2 + 1 is 20, 0 * 10 + 3 is 3, and the
/// grade is (3 + 4) * 100 + 3.
const RETURNED: i64 = 70_312_203;

#[test]
fn scalar_web_exports_use_records_and_classes_inside_their_bodies() {
    let fixture = project("scalar-web-records", APP, MAIN, EXPORTS);
    let root = fixture.root.path();
    for command in ["check", "run", "test"] {
        let output = crate::cli_fixture::cli(root, &[command]);
        assert!(output.status.success(), "{command}: {}", stderr(&output));
        if command == "run" {
            assert_eq!(stdout(&output).trim(), RETURNED.to_string());
        }
    }
    project::with_authenticated_project(&fixture.root.join("semaprax.toml"), |snapshot| {
        let c = codegen::emit_hir_c(snapshot.entry_program()).map_err(|error| vec![error])?;
        for optimization in ["-O0", "-O2"] {
            compile_and_run_c(&c, root, optimization, &RETURNED.to_string());
        }
        snapshot.build_web(&fixture.root.join("web"))?;
        Ok(())
    })
    .unwrap();
    let web = fixture.root.join("web");
    // No record enters the public descriptor.
    let descriptor = fs::read_to_string(web.join("semaprax.scalar-exports.json")).unwrap();
    for name in [
        "shop.line",
        "shop.order",
        "shop.till",
        "shop.vip",
        "shop.till.priced",
    ] {
        assert!(!descriptor.contains(name), "{name}");
    }
    fs::write(
        web.join("verify.mjs"),
        r#"import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { instantiateBytes } from "./semaprax.bindings.js";
const runtime = await instantiateBytes(await readFile("./app.wasm"));
const returned = (value) => ({ok:true,value});
const violated = {ok:false,status:{schema:"semaprax.status.v1",domain_id:"semaprax.contract.v1",code:1}};
assert.deepEqual(runtime.call("shop.main"), returned(70312203n));
assert.deepEqual(runtime.call("shop.fixed"), returned(47n));
assert.deepEqual(runtime.call("shop.total", 3n, 4n), returned(12n));
assert.deepEqual(runtime.call("shop.sum", 4n), returned(20n));
assert.deepEqual(runtime.call("shop.graded", 0n, 9n), returned(-98n));
assert.deepEqual(runtime.call("shop.graded", 2n, 9n), returned(1002n));
assert.deepEqual(runtime.call("shop.graded", 60n, 1n), returned(6060n));
assert.deepEqual(runtime.call("shop.graded", 7n, 5n), returned(1202n));
assert.deepEqual(runtime.call("shop.graded", 100n, 5n), violated);
assert.deepEqual(runtime.call("shop.paid", 1n, 2n), returned(3n));
// A held invariant after many violated ones: a refused call leaves no frame.
for (let round = 0; round < 20000; round += 1) {
  assert.deepEqual(runtime.call("shop.total", 100n, 4n), violated);
}
assert.deepEqual(runtime.call("shop.total", 3n, 0n), violated);
assert.deepEqual(runtime.call("shop.sum", 20n), violated);
assert.deepEqual(runtime.call("shop.total", 99n, 4n), returned(401n));
"#,
    )
    .unwrap();
    let node = Command::new("node")
        .arg("verify.mjs")
        .current_dir(&web)
        .output()
        .unwrap();
    assert!(node.status.success(), "{}", stderr(&node));
}

/// The calls that the web package refuses also fail on the other engines.
#[test]
fn a_violated_invariant_of_a_web_export_fails_on_the_other_engines() {
    for (label, call) in [
        ("count", "total(100, 4)"),
        ("price", "total(3, 0)"),
        ("loop", "sum(20)"),
    ] {
        let main = replace_exactly_once(MAIN, "total(3, 4) * 1000", call);
        let fixture = project(&format!("scalar-web-records-{label}"), APP, &main, EXPORTS);
        let run = crate::cli_fixture::cli(fixture.root.path(), &["run"]);
        assert!(!run.status.success(), "{label}");
        assert!(
            stderr(&run).contains(" in shop.line#invariant"),
            "{}",
            stderr(&run)
        );
        project::with_authenticated_project(&fixture.root.join("semaprax.toml"), |snapshot| {
            let c = codegen::emit_hir_c(snapshot.entry_program()).map_err(|error| vec![error])?;
            let native = native_failure(&c, &fixture);
            assert!(native.contains(" in shop.line#invariant"), "{native}");
            Ok(())
        })
        .unwrap();
    }
}

/// Each refusal names the declaration or the function, and a rewrite.
#[test]
fn a_refused_web_export_names_the_use_and_the_rewrite() {
    let state = "@id(\"shop.state\")\nvariant State {\n    @id(\"shop.state.open\")\n    Open {\n        @id(\"shop.state.open.sum\")\n        sum: i64,\n    },\n}\n\n@id(\"shop.fixed\")\n";
    let team = "@id(\"shop.team\")\nrecord Team {\n    @id(\"shop.team.name\")\n    name: string,\n    @id(\"shop.team.seats\")\n    seats: i64,\n}\n\n@id(\"shop.fixed\")\n";
    for (label, declaration, body, expected) in [
        (
            "variant",
            state,
            "let state = State::Open { sum: 1 };\n    match state { State::Open { sum } => sum, }",
            [
                "variant `shop.state` is reached through function `shop.fixed`",
                "scalar code",
            ],
        ),
        (
            "string",
            team,
            "let team = Team { name: \"ab\", seats: 2 };\n    team.seats",
            [
                "`shop.team` is reached through function `shop.fixed`",
                "Copy scalars",
            ],
        ),
    ] {
        let app = replace_exactly_once(APP, "@id(\"shop.fixed\")\n", declaration);
        let app = replace_exactly_once(&app, "    total(6, 7)", &format!("    {body}"));
        let fixture = project(
            &format!("scalar-web-refused-{label}"),
            &app,
            MAIN,
            "\"shop.fixed\"",
        );
        let checked = crate::cli_fixture::cli(fixture.root.path(), &["check"]);
        assert!(!checked.status.success(), "{label}");
        let report = stderr(&checked);
        assert!(report.contains("SPX-W115"), "{label}: {report}");
        for text in expected {
            assert!(report.contains(text), "{label}: {report}");
        }
    }
}
