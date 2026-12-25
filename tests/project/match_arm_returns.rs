//! `return` inside a `match` arm in a scalar Project, beside calls, records and
//! imports: the interpreter, native C and Core Wasm agree on every arm form.

use crate::cli_fixture::replace_exactly_once;
use crate::scalar_outcomes::{on_every_engine, project_with_tests};
use crate::standalone_cli::stderr;

const PARTS: &str = r#"module shop.parts;

@id("shop.half")
fn half(value: i64) -> i64
{
    match value { 0 => { return 0; }, other => other / 2, }
}
"#;

const MAIN: &str = r#"module shop.main;
use function @id("shop.half") from shop.parts as half;

@id("shop.guarded")
fn guarded(count: i64) -> i64
{
    let least = half(4);
    match count { 0 => { return 0 - 1; }, 1 | 2 => { return half(count) + 10; }, many if many > 50 => { return many * least; }, odd if odd % 2 == 1 => odd * 1000, other => { let next = other + 1; return next; }, }
}

@id("shop.nested")
fn nested(left: i64, right: i64) -> i64
{
    match left { 1 => match right { 1 => { return 11; }, 2 | 3 => half(right) + 20, seen => { return seen * 1000; }, }, 2 => if right > 4 { return half(right); } else { 5 }, _ => half(left), }
}

@id("shop.looped")
fn looped(limit: i64) -> i64
{
    let mut at = 0;
    let mut sum = 0;
    while at < limit {
        at = at + 1;
        match at { 2 | 3 => { continue; }, 6 => { return sum * 100 + half(8); }, odd if odd % 2 == 1 => { sum = sum + half(odd); 0 }, _ => { sum = sum + 10; 0 }, }
    }
    sum
}

@id("shop.main")
fn main() -> i64
{
    guarded(2) * 1000000 + nested(1, 2) * 10000 + looped(9)
}
"#;

const TESTS: &str = r#"module shop.tests;
use function @id("shop.half") from shop.parts as half;

@id("shop.tests.main")
fn main() -> i64
{
    half(0)
}
"#;

const EXPORTS: &str = "\"shop.guarded\", \"shop.looped\", \"shop.main\", \"shop.nested\"";

const CALLS: &str = r#"same("shop.main", [], 11211204n);
same("shop.guarded", [0n], -1n);
same("shop.guarded", [1n], 10n);
same("shop.guarded", [2n], 11n);
same("shop.guarded", [51n], 102n);
same("shop.guarded", [5n], 5000n);
same("shop.guarded", [6n], 7n);
same("shop.nested", [1n, 1n], 11n);
same("shop.nested", [1n, 3n], 21n);
same("shop.nested", [1n, 9n], 9000n);
same("shop.nested", [2n, 8n], 4n);
same("shop.nested", [2n, 4n], 5n);
same("shop.nested", [0n, 4n], 0n);
same("shop.nested", [9n, 4n], 4n);
same("shop.looped", [0n], 0n);
same("shop.looped", [4n], 10n);
same("shop.looped", [5n], 12n);
same("shop.looped", [6n], 1204n);
"#;

#[test]
fn every_arm_form_returns_on_every_engine() {
    let fixture = project_with_tests("match-returns", PARTS, MAIN, TESTS, EXPORTS);
    on_every_engine(&fixture, 11_211_204, CALLS);
}

const PAIR: &str = r#"
@id("shop.pair")
record Pair {
    @id("shop.pair.left")
    left: i64,
    @id("shop.pair.right")
    right: Option<i64>,
}
"#;

const OTHERS: &str = r#"module shop.main;
use function @id("shop.half") from shop.parts as half;
use type @id("shop.pair") from shop.parts as Pair;

@id("shop.meter")
class Meter {
    @id("shop.meter.count")
    count: i64,
    @id("shop.meter.read")
    fn read(self: Meter) -> i64
    {
        match self.count { 1 => { return half(6); }, _ => self.count, }
    }
}

@id("shop.bounded")
fn bounded(count: i64) -> i64
    requires count > 0
    ensures result < 100
{
    match count { 1 => { return half(8); }, _ => count, }
}

@id("shop.maybe")
fn maybe(count: i64) -> Option<i64>
{
    match count { 1 => { return Option<i64>::Some { value: half(10) }; }, _ => Option<i64>::None {}, }
}

@id("shop.sought")
fn sought(least: i64) -> i64
{
    let mut at = 0;
    while true {
        at = at + 1;
        if half(at) > least { break; } else { 0 };
        0
    }
    at
}

@id("shop.picked")
fn picked(count: i64) -> i64
{
    let pair = Pair { left: count, right: if count > 1 { Option<i64>::Some { value: 7 } } else { Option<i64>::None {} } };
    match pair.right { Option::Some { value } => { return half(pair.left * value); }, Option::None {} => pair.left, }
}

@id("shop.all")
fn all(count: i64) -> i64
{
    let meter = Meter { count: count };
    let some = match maybe(count) { Option::Some { value } => value, Option::None {} => 0, };
    meter.read() * 1000 + bounded(count) * 100 + some * 10 + sought(count) + picked(count) * 10000
}

@id("shop.main")
fn main() -> i64
{
    all(1)
}
"#;

#[test]
fn exits_beside_methods_contracts_records_and_loops_run_on_every_engine() {
    let exports = "\"shop.all\", \"shop.main\"";
    let parts = format!("{PARTS}{PAIR}");
    let fixture = project_with_tests("match-returns-others", &parts, OTHERS, TESTS, exports);
    let calls = "same(\"shop.all\", [1n], 13454n);\nsame(\"shop.all\", [5n], 175512n);\nassert.equal(runtime.call(\"shop.all\", 100n).ok, false);\n";
    on_every_engine(&fixture, 13_454, calls);
}

/// Exactly one arm supplies the binding. All other arms leave the function.
#[test]
fn a_return_from_an_arm_preserves_only_the_continuing_path() {
    let main = replace_exactly_once(
        MAIN,
        "    let least = half(4);\n",
        "    let least = match count { 3 => { return 1; }, _ => 2, };\n",
    );
    let fixture = project_with_tests("match-returns-before", PARTS, &main, TESTS, EXPORTS);
    on_every_engine(
        &fixture,
        11_211_204,
        &format!("{CALLS}same(\"shop.guarded\", [3n], 1n);\n"),
    );

    let ambiguous = replace_exactly_once(
        &main,
        "3 => { return 1; }, _ => 2,",
        "3 => { return 1; }, 4 => 2, _ => 3,",
    );
    // A returning tail match enables lexical exits, but they still cannot
    // cross the initializer. With a plain tail the parser rejects the exit.
    let plain = replace_exactly_once(
        &ambiguous,
        MAIN.lines()
            .find(|line| line.starts_with("    match count "))
            .unwrap(),
        "    least",
    );
    // Write directly because project_with_tests parses before writing.
    for (source, code) in [(&ambiguous, "SPX-T312"), (&plain, "SPX-P106")] {
        std::fs::write(fixture.root.join("src/main.spx"), source).unwrap();
        let checked = crate::cli_fixture::cli(fixture.root.path(), &["check"]);
        assert!(!checked.status.success());
        let report = stderr(&checked);
        assert!(report.contains(code), "{report}");
    }
}
