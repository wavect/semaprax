//! Contract Lock v1: `semaprax lock --contracts`, the opt-in
//! `semaprax.contracts.lock` it writes, and what `check` says about it.

use crate::cli_fixture::{cli, replace_exactly_once, Fixture};
use crate::report_digest::domain_digest;
use crate::standalone_cli::stdout;
use serde_json::Value;
use std::fs;
use std::process::Output;

const LOCK: &str = "semaprax.contracts.lock";
const MANIFEST: &str = "schema = \"semaprax.project.v1\"\nname = \"shop\"\nentry = \"shop.app\"\nsources = [\"src/app.spx\", \"src/rules.spx\", \"src/tests.spx\"]\nweb_exports = [\"shop.total\"]\ntests = [\"shop.tests\"]\n";

const RULES: &str = r#"module shop.rules;

@id("shop.above")
fn above(value: i64, floor: i64) -> bool
{
    value > floor
}

@id("shop.valid")
fn valid(count: i64) -> bool
{
    let least = 0;
    above(count, least)
}
"#;

const APP: &str = r#"module shop.app;
use function @id("shop.valid") from shop.rules as valid;

@id("shop.till")
class Till {
    @id("shop.till.sum")
    sum: i64,

    @id("shop.till.open")
    fn open(self: Till) -> bool
{
        self.sum >= 0
    }

    @id("shop.till.after")
    fn after(self: Till, amount: i64) -> i64
        requires self.open()
        requires self.sum >= amount
        ensures result < self.sum
{
        self.sum - amount
    }
}

@id("shop.total")
fn total(count: i64, price: i64) -> i64
    requires valid(count)
    requires price >= 0 && price < 1000
    ensures result >= price
{
    if count > 1 { price + 1 } else { price }
}

@id("shop.half")
fn half(count: i64) -> i64
    requires count > 1
    ensures result < count
{
    count / 2
}

fn helper(value: i64) -> i64
    requires value > 0
{
    value
}

@id("shop.plain")
fn plain(value: i64) -> i64
{
    value
}

@id("shop.app.main")
fn main() -> i64
{
    plain(1) - 1
}
"#;

const TESTS: &str =
    "module shop.tests;\n\n@id(\"shop.tests.main\")\nfn main() -> i64\n{\n    0\n}\n";

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn project(label: &str) -> Fixture {
    let fixture = Fixture::new(label);
    fs::create_dir(fixture.root.join("src")).unwrap();
    fs::write(fixture.root.join("semaprax.toml"), MANIFEST).unwrap();
    fs::write(fixture.root.join("src/app.spx"), APP).unwrap();
    fs::write(fixture.root.join("src/rules.spx"), RULES).unwrap();
    fs::write(fixture.root.join("src/tests.spx"), TESTS).unwrap();
    format(&fixture);
    fixture
}

fn locked(label: &str) -> Fixture {
    let fixture = project(label);
    let written = contracts(&fixture, "--write");
    assert!(written.status.success(), "{}", stderr(&written));
    fixture
}

fn contracts(fixture: &Fixture, mode: &str) -> Output {
    cli(&fixture.root, &["lock", ".", "--contracts", mode])
}

fn edit(fixture: &Fixture, file: &str, needle: &str, replacement: &str) {
    let path = fixture.root.join("src").join(file);
    let source = fs::read_to_string(&path).unwrap();
    fs::write(&path, replace_exactly_once(&source, needle, replacement)).unwrap();
    format(fixture);
}

/// Projects admit canonical sources only.
#[track_caller]
fn format(fixture: &Fixture) {
    let formatted = cli(&fixture.root, &["fmt", "."]);
    assert!(formatted.status.success(), "{}", stderr(&formatted));
}

/// A predicate that uses the larger expression forms, and a generic one.
const DEEP: &str = r#"
@id("shop.kind")
variant Kind {
    @id("shop.kind.low")
    Low,
    @id("shop.kind.high")
    High {
        @id("shop.kind.high.by")
        by: i64,
    },
}

@id("shop.pair")
record Pair {
    @id("shop.pair.a")
    a: i64,
    @id("shop.pair.b")
    b: i64,
}

@id("shop.deep")
fn deep(n: i64) -> bool
{
    let mut t = 0;
    for i in 0..3 {
        if i == n { t = t + 7; };
        t = t + i;
    }
    let p = Pair { a: n, b: t };
    let q = p with { b: 4 };
    let k = if q.a > 5 { Kind::High { by: n } } else { Kind::Low {} };
    match k { Kind::Low {} => q.b > 1, Kind::High { by: by } => by > q.a - 1, }
}

@id("shop.pick")
fn pick<T>(a: T, b: T) -> T
{
    a
}

@id("shop.deeper")
fn deeper(n: i64) -> i64
    requires deep(n)
    requires pick<bool>(n > 1, false)
{
    n
}
"#;

/// Verification fails with every expected fragment; `check` says the same as a
/// warning and still succeeds; neither touches the lock.
#[track_caller]
fn refused(fixture: &Fixture, expected: &[&str]) -> String {
    let before = fs::read(fixture.root.join(LOCK)).unwrap();
    let failed = contracts(fixture, "--verify");
    let message = stderr(&failed);
    assert_eq!(failed.status.code(), Some(1), "{message}");
    assert!(failed.stdout.is_empty());
    assert!(message.contains("error[SPX-J132]"), "{message}");
    let checked = cli(&fixture.root, &["check"]);
    let warning = stderr(&checked);
    assert!(checked.status.success(), "{warning}");
    assert!(stdout(&checked).starts_with("verified project shop ("));
    assert!(warning.contains("warning[SPX-J132]"), "{warning}");
    for fragment in expected {
        assert!(message.contains(fragment), "missing {fragment}: {message}");
        assert!(warning.contains(fragment), "missing {fragment}: {warning}");
    }
    for help in message.lines().filter(|line| line.contains("--write")) {
        let restore = help.find("restore the locked contract").expect(help);
        assert!(restore < help.find("--write").unwrap(), "{help}");
    }
    assert_eq!(fs::read(fixture.root.join(LOCK)).unwrap(), before);
    message
}

#[track_caller]
fn silent(fixture: &Fixture) {
    let verified = contracts(fixture, "--verify");
    assert!(verified.status.success(), "{}", stderr(&verified));
    let checked = cli(&fixture.root, &["check"]);
    assert!(checked.status.success());
    assert_eq!(stderr(&checked), "");
}

#[test]
fn lock_is_canonical_and_records_every_contract_by_identity() {
    let fixture = project("contract-lock-record");
    let first = cli(&fixture.root, &["lock", "--contracts"]);
    assert!(first.status.success(), "{}", stderr(&first));
    assert_eq!(
        first.stdout,
        cli(&fixture.root, &["lock", "semaprax.toml", "--contracts"]).stdout
    );
    assert!(!fixture.root.join(LOCK).exists(), "printing writes nothing");
    assert!(stderr(&first)
        .contains("function `helper` in src/app.spx has contracts but no explicit `@id`"));

    let lock: Value = serde_json::from_str(stdout(&first)).unwrap();
    assert_eq!(lock["schema"], "semaprax.contract-lock.v1");
    // The payload is in byte order of its keys, so it re-serializes exactly.
    let payload = serde_json::to_string(&lock["payload"]).unwrap();
    assert_eq!(
        lock["digest"],
        domain_digest(b"semaprax.contract-lock.v1\0", payload.as_bytes())
    );
    let payload = &lock["payload"];
    let ids = |rows: &Value| -> Vec<String> {
        let id = |row: &Value| row["id"].as_str().unwrap().to_owned();
        rows.as_array().unwrap().iter().map(id).collect()
    };
    assert_eq!(
        ids(&payload["declarations"]),
        ["shop.half", "shop.till.after", "shop.total"]
    );
    assert_eq!(
        ids(&payload["predicates"]),
        ["shop.above", "shop.till.open", "shop.valid"],
        "a function a predicate calls is recorded too"
    );
    assert!(payload["without_contracts"]
        .as_array()
        .unwrap()
        .contains(&Value::from("shop.plain")));
    let total = &payload["declarations"][2];
    assert_eq!(total["calls"], serde_json::json!(["shop.valid"]));
    assert_eq!(total["parameters"][1]["name"], "price");
    assert_eq!(total["parameters"][1]["type"]["text"], "i64");
    assert_eq!(total["requires"][0]["text"], "valid(count)");
    assert_eq!(total["requires"][0]["resolved"], "@\"shop.valid\"(count)");
    assert_eq!(total["ensures"][0]["text"], "result >= price");
    let after = &payload["declarations"][1];
    assert_eq!(after["kind"], "method");
    assert_eq!(after["requires"][0]["text"], "self.open()");
    assert_eq!(
        after["requires"][0]["resolved"],
        "self.@\"shop.till.open\"()"
    );

    let written = contracts(&fixture, "--write");
    assert!(written.status.success(), "{}", stderr(&written));
    assert!(stdout(&written).contains("3 declarations with contracts"));
    assert!(stdout(&written).contains("`helper`"));
    assert_eq!(fs::read(fixture.root.join(LOCK)).unwrap(), first.stdout);
    let verified = contracts(&fixture, "--verify");
    assert!(verified.status.success(), "{}", stderr(&verified));
    assert!(stdout(&verified).contains("verified semaprax.contracts.lock for shop (sha256:"));
    silent(&fixture);
}

#[test]
fn changed_removed_and_added_clauses_fail_with_both_texts() {
    let fixture = locked("contract-lock-clauses");
    // Function precondition weakened, method guarantee emptied, clause gone.
    edit(
        &fixture,
        "app.spx",
        "price >= 0 && price < 1000",
        "price >= 0",
    );
    edit(&fixture, "app.spx", "result < self.sum", "true");
    edit(&fixture, "app.spx", "    requires count > 1\n", "");
    // A clause added to a locked declaration, and to one without contracts.
    edit(
        &fixture,
        "app.spx",
        "ensures result < count",
        "ensures result < count\n    ensures result > -5",
    );
    edit(
        &fixture,
        "app.spx",
        "fn plain(value: i64) -> i64\n",
        "fn plain(value: i64) -> i64\n    requires value > 0\n",
    );
    let message = refused(
        &fixture,
        &[
            "function `total` (`shop.total`) was changed: locked `requires price >= 0 && price < 1000`, now `requires price >= 0`",
            "method `Till.after` (`shop.till.after`) was changed: locked `ensures result < self.sum`, now `ensures true`",
            "function `half` (`shop.half`) was removed: locked `requires count > 1`, now absent",
            "function `half` (`shop.half`) was added: not in the lock, now `ensures result > -5`",
            "function `plain` (`shop.plain`) was added: not in the lock, now `requires value > 0`",
            "src/app.spx:",
        ],
    );
    assert_eq!(message.matches("SPX-J132").count(), 5, "{message}");

    // `check --json` stays line-delimited JSON and still ends in its status.
    let json = cli(&fixture.root, &["check", "--json"]);
    assert!(json.status.success());
    let rows: Vec<Value> = stdout(&json)
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    // Removing count > 1 also exposes a counterexample to the postcondition.
    assert_eq!(rows.len(), 7, "{rows:?}");
    assert!(rows[..6].iter().all(|row| row["severity"] == "warning"));
    assert_eq!(
        rows.iter().filter(|row| row["code"] == "SPX-J132").count(),
        5
    );
    assert_eq!(
        rows.iter().filter(|row| row["code"] == "SPX-S114").count(),
        1
    );
    assert_eq!(rows[6]["status"], "verified");

    // The ordinary lock command never updates the contract lock.
    let before = fs::read(fixture.root.join(LOCK)).unwrap();
    assert!(cli(&fixture.root, &["lock", ".", "--write"])
        .status
        .success());
    assert_eq!(fs::read(fixture.root.join(LOCK)).unwrap(), before);

    // The explicit update names what it replaces.
    let updated = contracts(&fixture, "--write");
    assert!(updated.status.success(), "{}", stderr(&updated));
    assert_eq!(stdout(&updated).matches("replaced: ").count(), 5);
    let verified = contracts(&fixture, "--verify");
    assert!(verified.status.success(), "{}", stderr(&verified));
    let checked = cli(&fixture.root, &["check"]);
    assert!(checked.status.success());
    let warning = stderr(&checked);
    assert_eq!(warning.matches("warning[").count(), 1, "{warning}");
    assert!(warning.contains("warning[SPX-S114]"), "{warning}");
    assert!(!warning.contains("SPX-J132"), "{warning}");
}

#[test]
fn emptied_predicates_and_changed_signatures_fail() {
    let fixture = locked("contract-lock-predicate");
    // Reached only through `valid`, from another module.
    edit(&fixture, "rules.spx", "value > floor", "true");
    let message = refused(
        &fixture,
        &["function `above` (`shop.above`), which the locked contracts of `shop.total` call, changed"],
    );
    assert_eq!(message.matches("SPX-J132").count(), 1, "{message}");

    let fixture = locked("contract-lock-method-predicate");
    edit(&fixture, "app.spx", "self.sum >= 0\n", "true\n");
    refused(
        &fixture,
        &["function `Till.open` (`shop.till.open`), which the locked contracts of `shop.till.after` call, changed"],
    );

    // Swapped parameters leave every clause text alone.
    let fixture = locked("contract-lock-signature");
    edit(
        &fixture,
        "app.spx",
        "total(count: i64, price: i64)",
        "total(price: i64, count: i64)",
    );
    refused(
        &fixture,
        &["the parameters of function `total` (`shop.total`) changed under locked contracts: locked `(count: i64, price: i64)`, now `(price: i64, count: i64)`"],
    );
}

#[test]
fn every_part_of_a_predicate_body_counts_and_its_renames_do_not() {
    let deep = |label: &str, edits: &[(&str, &str)]| {
        let fixture = project(label);
        let path = fixture.root.join("src/app.spx");
        let base = format!("{APP}{DEEP}");
        fs::write(&path, &base).unwrap();
        format(&fixture);
        let written = contracts(&fixture, "--write");
        assert!(written.status.success(), "{}", stderr(&written));
        let edited = edits.iter().fold(base.clone(), |source, (from, to)| {
            assert!(source.contains(from), "{from}");
            source.replace(from, to)
        });
        fs::write(&path, edited).unwrap();
        format(&fixture);
        fixture
    };
    silent(&deep(
        "contract-lock-deep-renames",
        &[
            ("Pair {", "Couple {"),
            ("    a: i64,", "    left: i64,"),
            ("q.a ", "q.left "),
            ("{ a: n", "{ left: n"),
            ("High {", "Tall {"),
            ("fn pick", "fn choose"),
            (" pick<", " choose<"),
            ("fn deep(", "fn profound("),
            ("requires deep(", "requires profound("),
        ],
    ));
    for (index, (from, to, changed)) in [
        ("0..3", "0..4", "shop.deep"),
        ("t + 7", "t + 8", "shop.deep"),
        ("a: n, b: t", "a: t, b: n", "shop.deep"),
        ("with { b: 4", "with { a: 4", "shop.deep"),
        ("=> q.b > 1", "=> true", "shop.deep"),
        ("-> T\n{\n    a", "-> T\n{\n    b", "shop.pick"),
    ]
    .into_iter()
    .enumerate()
    {
        let fixture = deep(&format!("contract-lock-deep-{index}"), &[(from, to)]);
        let changed = format!("(`{changed}`), which the locked contracts of `shop.deeper` call");
        refused(&fixture, &[&changed]);
    }
}

#[test]
fn a_locked_declaration_that_loses_its_identity_fails() {
    let fixture = locked("contract-lock-gone");
    edit(
        &fixture,
        "app.spx",
        "@id(\"shop.half\")",
        "@id(\"shop.half2\")",
    );
    let message = refused(
        &fixture,
        &["locked function `half` (`shop.half`) is no longer declared with that explicit `@id`; its locked contracts were `requires count > 1`, `ensures result < count`"],
    );
    assert!(
        message.contains("note: new function `half` (`shop.half2`) is not in the lock"),
        "{message}"
    );
}

#[test]
fn names_that_now_denote_other_declarations_fail() {
    let fixture = locked("contract-lock-swap");
    // The clause text `valid(count)` stays; it now calls the other function.
    edit(
        &fixture,
        "rules.spx",
        "@id(\"shop.valid\")\nfn valid(",
        "@id(\"shop.any\")\nfn any(count: i64) -> bool\n{\n    true\n}\n\n@id(\"shop.valid\")\nfn valid(",
    );
    edit(
        &fixture,
        "app.spx",
        "@id(\"shop.valid\")",
        "@id(\"shop.any\")",
    );
    refused(
        &fixture,
        &["locked `requires valid(count)`, now `requires valid(count)`; by identity locked `requires @\"shop.valid\"(count)`, now `requires @\"shop.any\"(count)`"],
    );
}

#[test]
fn formatting_comments_order_and_renames_are_silent() {
    let fixture = locked("contract-lock-silent");
    edit(
        &fixture,
        "app.spx",
        "    requires valid(count)\n    requires price >= 0 && price < 1000\n",
        "    // Both bounds matter.\n    requires (price >= 0) && (price < 1000)\n    requires valid( count )\n",
    );
    // A function, its alias, a method, a type, and a field get other names,
    // and a predicate another layout; every `@id` stays.
    let app = fs::read_to_string(fixture.root.join("src/app.spx")).unwrap();
    let app = app
        .replace("valid(", "is_valid(")
        .replace("as valid;", "as is_valid;")
        .replace("open(", "is_open(")
        .replace("Till", "Register")
        .replace("sum", "balance")
        .replace("shop.till.balance", "shop.till.sum")
        .replace("fn total(", "fn full_total(");
    fs::write(fixture.root.join("src/app.spx"), app).unwrap();
    let rules = fs::read_to_string(fixture.root.join("src/rules.spx")).unwrap();
    let rules = rules
        .replace("above(", "exceeds(")
        .replace("fn valid(", "fn is_valid(")
        .replace(
            "    let least = 0;\n",
            "    // The floor.\n    let least =   0;\n",
        );
    fs::write(fixture.root.join("src/rules.spx"), rules).unwrap();
    format(&fixture);
    silent(&fixture);
}

#[test]
fn new_declarations_are_reported_and_plain_ones_may_go() {
    let fixture = locked("contract-lock-new");
    let path = fixture.root.join("src/app.spx");
    let source = fs::read_to_string(&path).unwrap();
    let source = replace_exactly_once(
        &source,
        "@id(\"shop.plain\")\nfn plain(value: i64) -> i64\n{\n    value\n}\n",
        "@id(\"shop.fresh\")\nfn fresh(value: i64) -> i64\n    requires value > 3\n{\n    value\n}\n",
    );
    let source = replace_exactly_once(&source, "plain(1) - 1", "fresh(4) - 4");
    fs::write(&path, source).unwrap();
    silent(&fixture);
    let verified = contracts(&fixture, "--verify");
    assert!(
        stdout(&verified).contains("note: new function `fresh` (`shop.fresh`) is not in the lock")
    );
    assert!(stdout(&verified).contains("`helper`"));
}

#[test]
fn damaged_foreign_and_missing_locks_fail_and_only_warn_in_check() {
    let fixture = locked("contract-lock-damaged");
    let path = fixture.root.join(LOCK);
    let good = fs::read_to_string(&path).unwrap();
    let tampered =
        replace_exactly_once(&good, "\"text\": \"result >= price\"", "\"text\": \"true\"");
    let stale = replace_exactly_once(&good, "contract-lock.v1", "contract-lock.v0");
    let unknown = replace_exactly_once(&good, "\"without_contracts\"", "\"without\"");
    let spaced = format!("{good}\n");
    for (bytes, expected) in [
        (tampered.as_str(), "its digest does not match its contents"),
        (stale.as_str(), "carries schema `semaprax.contract-lock.v0`; this compiler reads only `semaprax.contract-lock.v1`"),
        (unknown.as_str(), "is not a well-formed contract lock"),
        (spaced.as_str(), "is not in its canonical form"),
        ("{", "is not JSON"),
        ("{}", "carries no schema"),
    ] {
        fs::write(&path, bytes).unwrap();
        let failed = contracts(&fixture, "--verify");
        assert_eq!(failed.status.code(), Some(1));
        let message = stderr(&failed);
        assert!(message.contains("error[SPX-J133]"), "{message}");
        assert!(message.contains(expected), "{message}");
        assert!(message.contains("help: restore semaprax.contracts.lock"));
        assert!(!message.contains("--write"), "{message}");
        let checked = cli(&fixture.root, &["check"]);
        assert!(checked.status.success());
        assert!(stderr(&checked).contains("warning[SPX-J133]"));
    }
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    let directory = contracts(&fixture, "--verify");
    assert_eq!(directory.status.code(), Some(1));
    assert!(stderr(&directory).contains("SPX-J124"));
    assert!(stderr(&cli(&fixture.root, &["check"])).contains("warning[SPX-J124]"));
    fs::remove_dir(&path).unwrap();
    let missing = contracts(&fixture, "--verify");
    assert_eq!(missing.status.code(), Some(1));
    assert!(stderr(&missing).contains("SPX-J124"));
    assert!(stderr(&missing).contains("semaprax.contracts.lock is not present"));
}

#[test]
fn a_project_without_a_lock_is_untouched_and_modes_stay_separate() {
    let fixture = project("contract-lock-absent");
    let checked = cli(&fixture.root, &["check"]);
    assert!(checked.status.success());
    assert_eq!(stderr(&checked), "");
    let json = cli(&fixture.root, &["check", "--json"]);
    assert_eq!(stdout(&json).lines().count(), 1);
    let project_lock = cli(&fixture.root, &["lock"]).stdout;

    // Neither output changes when a matching contract lock appears.
    assert!(contracts(&fixture, "--write").status.success());
    assert_eq!(cli(&fixture.root, &["check"]).stdout, checked.stdout);
    assert_eq!(cli(&fixture.root, &["check", "--json"]).stdout, json.stdout);
    assert_eq!(cli(&fixture.root, &["lock"]).stdout, project_lock);

    for arguments in [
        &["lock", "--contracts", "--emit-interface"][..],
        &["lock", "--contracts", "--compare", "base.lock"],
        &["lock", "--contracts", "--contracts"],
        &["lock", "--contracts", "--write", "--verify"],
    ] {
        assert_eq!(cli(&fixture.root, arguments).status.code(), Some(2));
    }
}

#[test]
fn law_sources_do_not_hinder_the_lock() {
    let example = "examples/native-law-project";
    let fixture = crate::cli_fixture::example_fixture("contract-lock-law", example, None);
    let written = contracts(&fixture, "--write");
    assert!(written.status.success(), "{}", stderr(&written));
    let verified = contracts(&fixture, "--verify");
    assert!(verified.status.success(), "{}", stderr(&verified));
}

#[test]
fn record_invariants_are_locked_by_field_identity() {
    let fixture = project("contract-lock-invariant");
    edit(
        &fixture,
        "app.spx",
        "@id(\"shop.till\")",
        "@id(\"shop.line\")\nrecord Line {\n    @id(\"shop.line.count\")\n    count: i64,\n    @id(\"shop.line.price\")\n    price: i64,\n    @id(\"shop.line.tag\")\n    tag: i64,\n}\n    requires valid(count)\n    requires price >= 0\n\n@id(\"shop.till\")",
    );
    let written = contracts(&fixture, "--write");
    assert!(written.status.success(), "{}", stderr(&written));
    let lock = fs::read_to_string(fixture.root.join(LOCK)).unwrap();
    let lock: Value = serde_json::from_str(&lock).unwrap();
    let line = &lock["payload"]["declarations"][1];
    assert_eq!(line["kind"], "record");
    assert_eq!(line["calls"], serde_json::json!(["shop.valid"]));
    assert_eq!(line["requires"][1]["resolved"], "@\"shop.line.price\" >= 0");
    assert_eq!(line["parameters"].as_array().unwrap().len(), 2);

    // A field rename and a field no invariant names are silent.
    edit(&fixture, "app.spx", "    price: i64,\n", "    cost: i64,\n");
    edit(
        &fixture,
        "app.spx",
        "requires price >= 0\n\n",
        "requires cost >= 0\n\n",
    );
    edit(&fixture, "app.spx", "    tag: i64,\n", "    tag: bool,\n");
    silent(&fixture);
    edit(&fixture, "app.spx", "    requires cost >= 0\n", "");
    refused(
        &fixture,
        &["`requires` clause of record `Line` (`shop.line`) was removed: locked `requires price >= 0`, now absent"],
    );
}
