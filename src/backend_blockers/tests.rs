//! Refusals of lifted closure bodies. Checking admits no body that an emitter
//! refuses by itself, so these tests forge the refusal where the real emitters
//! hand over each lifted body. Authored refusals are in
//! `tests/wasm/backend_blockers.rs`.

use std::cell::Cell;

use super::*;

thread_local! {
    static FORGE: Cell<bool> = const { Cell::new(false) };
}

struct Forging;

impl Forging {
    fn start() -> Self {
        FORGE.set(true);
        Self
    }
}

impl Drop for Forging {
    fn drop(&mut self) {
        FORGE.set(false);
    }
}

pub(super) fn forged<T>(
    function: &ResolvedFunction,
    emitted: Result<T, Diagnostic>,
) -> Result<T, Diagnostic> {
    if FORGE.get() && function.id.as_str().starts_with(hir::closure::ID_PREFIX) {
        return Err(Diagnostic::error(
            "FORGED",
            "forged refusal of a closure body",
            function.body.span,
        ));
    }
    emitted
}

const SOURCE: &str = r#"module app.closures;
@id("app.apply") fn apply(op: fn(i64) -> i64, n: i64) -> i64 { op(n) }
@id("app.pairs") fn pairs(seed: i64) -> i64 {
    let local = fn(a: i64, b: i64) -> i64 { a * b + seed };
    apply(fn(v: i64) -> i64 { v + seed }, seed) + local(seed, 2)
}
@id("app.stray") fn stray(n: i64) -> i64 { apply(fn(v: i64) -> i64 { v - n }, n) }
@id("app.cycle") fn cycle(n: i64) -> i64 { if n == 0 { pairs(0) } else { cycle(n - 1) } }
@id("app.left") fn left(n: i64) -> i64 { pairs(n) }
@id("app.main") fn main() -> i64 { left(1) + cycle(2) }
"#;

fn report(source: &str, target: Target) -> Value {
    let program = crate::parse(source, "closures.spx").unwrap();
    let revision = crate::graph::revision(&program);
    let run = || explain(&program, &revision, "app.main", target, None, 1 << 16).unwrap();
    let explained = run();
    assert_eq!(explained.decision, Decision::Blocked);
    assert_eq!(explained.report, run().report);

    // The ordinary emitter stops at one of the refusals, at the same place.
    let refusal = match target {
        Target::Native => crate::codegen::emit_c_for_build(&program)
            .map(drop)
            .unwrap_err(),
        _ => crate::wasm::emit_module(&program).map(drop).unwrap_err(),
    };
    let report: Value = serde_json::from_str(&explained.report).unwrap();
    let rows = report["source"]["blockers"].as_array().unwrap();
    assert!(rows.iter().any(|row| row["code"] == refusal.code
        && row["message"] == &*refusal.message
        && row["location"]["start"] == refusal.span.unwrap().start));
    report
}

/// The blocker of the closure that is written as `text`.
fn row<'a>(report: &'a Value, source: &str, text: &str) -> &'a Value {
    let start = source.find(text).unwrap();
    let rows = report["source"]["blockers"].as_array().unwrap();
    rows.iter()
        .find(|row| row["closure"]["created"]["start"] == start)
        .unwrap()
}

#[test]
fn refused_closure_bodies_have_their_parent_and_both_paths() {
    let _forging = Forging::start();
    for target in [Target::Native, Target::CoreWasm] {
        let report = report(SOURCE, target);
        let source = &report["source"];
        assert_eq!(source["blockers"].as_array().unwrap().len(), 3);
        assert_eq!(source["routes_complete"], true);
        assert_eq!(source["detach"].as_array().unwrap().len(), 2);

        let passed = row(&report, SOURCE, "fn(v: i64) -> i64 { v + seed }");
        let local = row(&report, SOURCE, "fn(a: i64");
        assert_ne!(passed["id"], local["id"]);
        for (row, callers) in [
            (
                passed,
                &["app.main", "app.cycle", "app.pairs", "app.apply"][..],
            ),
            (local, &["app.main", "app.cycle", "app.pairs"][..]),
        ] {
            let mut path = callers.to_vec();
            path.push(row["id"].as_str().unwrap());
            assert_eq!(row["reach"], "entry");
            assert_eq!(row["path"], json!(path));
            assert_eq!(row["routes"].as_array().unwrap().len(), 2);
            let closure = &row["closure"];
            assert_eq!(closure["id"], row["id"]);
            assert_eq!(closure["parent"], "app.pairs");
            assert_eq!(closure["refused"], "body");
            assert_eq!(
                closure["construction"],
                json!(["app.main", "app.cycle", "app.pairs"])
            );
            assert_eq!(closure["application"], row["path"]);
        }

        let stray = row(&report, SOURCE, "fn(v: i64) -> i64 { v - n }");
        assert_eq!(stray["reach"], "unreached");
        assert_eq!(stray["closure"]["parent"], "app.stray");
        assert_eq!(stray["closure"]["construction"], Value::Null);
        assert_eq!(stray["path"], Value::Null);
    }
}

#[test]
fn a_closure_that_shares_its_call_with_another_stays_unknown() {
    let _forging = Forging::start();
    // The entry now creates both closures that `apply` can receive.
    let source = SOURCE.replace("cycle(2) }", "cycle(2) + stray(3) }");
    for target in [Target::Native, Target::CoreWasm] {
        let report = report(&source, target);
        for text in [
            "fn(v: i64) -> i64 { v + seed }",
            "fn(v: i64) -> i64 { v - n }",
        ] {
            let row = row(&report, &source, text);
            assert_eq!(row["reach"], "unknown");
            assert_eq!(row["path"], Value::Null);
            assert!(row["closure"]["construction"].is_array());
            assert_eq!(row["closure"]["application"], Value::Null);
        }
        assert_eq!(row(&report, &source, "fn(a: i64")["reach"], "entry");
    }
}
