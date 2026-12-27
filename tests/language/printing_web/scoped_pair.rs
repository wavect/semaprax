//! Two scalar calls, one lexical join (#3078).
use super::{default_fails, default_prints, ARITHMETIC};
use semaprax::{codegen, format, graph, parse};
use std::path::Path;

const PAIR: &str = r#"module app.main;

@id("double")
fn twice(x: i64) -> i64 { x * 2 }

@id("step")
fn next(x: i64) -> i64
    requires x > 0
    ensures result > x
{ x + 1 }

@id("main")
fn main() -> i64 {
    let n = 2;
    let pair = parallel(twice(n), next(1));
    pair.left * 10 + pair.right
}
"#;

#[test]
fn ordered_results_and_stable_graph() {
    default_prints(PAIR, 42, "");
    let path = Path::new("pair.spx");
    let program = parse(PAIR, path).unwrap();
    let text = format::canonical(&program);
    assert!(text.contains("parallel(twice(n), next(1))"), "{text}");
    assert!(!text.contains("SpxScopedPair"));
    let again = parse(&text, path).unwrap();
    assert_eq!(format::canonical(&again), text);
    let json = graph::to_json(&program).unwrap();
    assert_eq!(json, graph::to_json(&again).unwrap());
    assert!(json.contains("app.main.scoped_pair.left"));
    assert!(json.contains("app.main.scoped_pair.right"));
    let c = codegen::emit_c(&program).unwrap();
    assert!(c.contains("spx_status = spx_scoped_pair(spx_ctx,"));
}

#[test]
fn an_imported_parallel_call_keeps_its_function_identity_after_formatting() {
    use semaprax::ast::{ModuleUseKind, SCOPED_PAIR};

    // shop.make returns Row { left: a + b }. Rewriting this to a scoped
    // pair would silently change p.left from 42 to 17 (#3131).
    let source = r#"module shop.app;
use type @id("shop.row") from shop.core as Row;
use function @id("shop.make") from shop.core as parallel;

@id("shop.id") fn pass(x: i64) -> i64 { x }
@id("shop.main") fn main() -> i64 {
    let p = parallel(pass(17), pass(25));
    p.left
}
"#;
    let path = Path::new("app.spx");
    let text = semaprax::formatted_in_project(source, path).unwrap();
    assert!(text.contains("parallel(pass(17), pass(25))"), "{text}");
    assert_eq!(semaprax::formatted_in_project(&text, path).unwrap(), text);
    for input in [source, text.as_str()] {
        let program = parse(input, path).unwrap();
        assert!(!program.types.iter().any(|ty| ty.name == SCOPED_PAIR));
        let import = program
            .module_uses
            .iter()
            .find(|u| u.kind == ModuleUseKind::Function && u.alias == "parallel")
            .unwrap();
        assert_eq!(import.target_module, "shop.core");
        assert_eq!(import.persistent_id, "shop.make");
        let main = program
            .functions
            .iter()
            .find(|f| f.stable_id == "shop.main")
            .unwrap();
        let mut calls = 0;
        main.body.visit_calls(&mut |name, _| {
            if name == import.alias {
                calls += 1;
            }
        });
        assert_eq!(calls, 1);
    }
}

#[test]
fn choose_first_failure_and_keep_the_second_diagnostic_when_alone() {
    let both = PAIR
        .replace("x * 2", "1 / x")
        .replace("n = 2", "n = 0")
        .replace("next(1)", "next(0)");
    default_fails(&both, ARITHMETIC, "semaprax.arithmetic.v1 4");
    default_fails(
        &PAIR.replace("next(1)", "next(0)"),
        ["requires x > 0"; 2],
        "semaprax.contract.v1 1",
    );
    default_fails(
        &PAIR.replace("result > x", "result < x"),
        ["ensures result < x"; 2],
        "semaprax.contract.v1 2",
    );
}

#[test]
fn reject_nested_work_effects_and_noncopy_signatures() {
    for source in [
        PAIR.replace("next(1)", "next(twice(1))"),
        PAIR.replace("x * 2", "twice(x)"),
        PAIR.replace("x * 2", "println(\"side effect\"); x"),
        PAIR.replace("twice(x: i64)", "twice(x: own string)"),
        PAIR.replace(", next(1)", ""),
        PAIR.replace("x * 2", "let mut n = x; n += 1; n"),
    ] {
        let diagnostic = parse(&source, Path::new("pair.spx")).unwrap_err();
        assert_eq!(diagnostic.code, "SPX-P198", "{source}\n{diagnostic:?}");
    }
}

#[cfg(unix)]
#[test]
fn generated_children_rendezvous_and_settle_even_on_failure() {
    use super::{command_available, Fixture};
    if !command_available("clang") {
        return;
    }
    // A real rendezvous, independent of relative scheduling and CPU speed.
    // The alarm is only a deadlock guard. Each child must run exactly once.
    let prefix = r#"#include <stdatomic.h>
#include <unistd.h>
#include <stdlib.h>
static atomic_int arrivals;
static atomic_int settled;
static void meet(void) {
    if (atomic_fetch_add(&arrivals, 1) >= 2) abort();
    while (atomic_load(&arrivals) != 2) {}
}
"#;
    let signature = "int64_t spx_param_0, int64_t *spx_result_out) {";
    for fails in [false, true] {
        let source = if fails {
            PAIR.replace("x * 2", "1 / x")
                .replace("n = 2", "n = 0")
                .replace("next(1)", "next(0)")
        } else {
            PAIR.to_owned()
        };
        let program = parse(&source, Path::new("pair.spx")).unwrap();
        let c = codegen::emit_c(&program).unwrap();
        assert_eq!(c.matches(signature).count(), 2);
        let c = c.replace(signature, &format!("{signature}\n    meet();"))
            .replace("int main(void) {", "int main(void) { alarm(15);")
            .replace("job->input, &job->result);", "job->input, &job->result); atomic_store(&settled, 1);")
            .replace("if (status != SPX_STATUS_SUCCESS) return spx_public_failure", "if (!atomic_load(&settled)) abort(); if (status != SPX_STATUS_SUCCESS) return spx_public_failure");
        assert!(c.contains("if (!atomic_load(&settled))"));
        let fixture = Fixture::new(&source);
        let exe = fixture.root.join("pair");
        codegen::compile_native_executable(&format!("{prefix}{c}"), &exe).unwrap();
        let output = std::process::Command::new(&exe).output().unwrap();
        std::fs::remove_file(exe).unwrap();
        fixture.cleanup();
        if fails {
            // The executable exposes the native arithmetic status directly.
            // The CLI maps it to exit 1 in the parity test above.
            assert_eq!(output.status.code(), Some(71), "{output:?}");
            assert_eq!(
                output.stderr,
                b"SEMAPRAX checked arithmetic failure: invalid division\n"
            );
            assert!(output.stdout.is_empty());
        } else {
            assert!(output.status.success(), "{output:?}");
            assert_eq!(output.stdout, b"42\n");
        }
    }
}

#[cfg(unix)]
const DISPATCH_PROBE: &str = r#"#include <errno.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
static int attempts, joins, live;
static atomic_int left_entries, right_entries;
static int mode(void) { return getenv("PAIR_MODE")[0]; }
static int create_probe(pthread_t *worker, const pthread_attr_t *attr,
                        void *(*call)(void *), void *input) {
    ++attempts;
    if (live) abort();
    if (mode() == 'F') return EAGAIN;
    int rc = pthread_create(worker, attr, call, input);
    if (!rc) ++live;
    return rc;
}
static int join_probe(pthread_t worker, void **result) {
    if (live != 1) abort();
    ++joins;
    int rc = pthread_join(worker, result);
    if (!rc) --live;
    return rc;
}
static void report(void) {
    if (live) abort();
    fprintf(stderr, "dispatch=%d,%d,%d,%d\n", attempts, joins,
            atomic_load(&left_entries), atomic_load(&right_entries));
}
"#;

/// Count actual attempts, joins and body entries separately. A failed
/// pthread_create has no child to drain. The sequential arm disables the
/// worker guard and otherwise uses exactly the same generated C.
#[cfg(unix)]
#[test]
fn scoped_worker_exhaustion_preserves_serial_order_without_replaying_children() {
    use super::{command_available, Fixture};
    if !command_available("clang") {
        return;
    }
    let probe = DISPATCH_PROBE;
    let right = PAIR.replace("requires x > 0", "requires x > 1");
    let both = right.replace("x * 2", "1 / x").replace("n = 2", "n = 0");
    let twice = PAIR.replace(
        "pair.left * 10 + pair.right",
        "let other = parallel(twice(n), next(1));\n    pair.left * 10 + other.right",
    );
    for (source, status, pairs) in [(twice, 0, 2), (right, 70, 1), (both, 71, 1)] {
        let program = parse(&source, Path::new("pair.spx")).unwrap();
        let c = codegen::emit_c(&program).unwrap();
        let signature = "int64_t spx_param_0, int64_t *spx_result_out) {";
        assert_eq!(c.matches(signature).count(), 2);
        // Only the right child takes 1, including on the failing paths.
        let instrumented = c
            .replace(signature, &format!("{signature}\n    atomic_fetch_add(spx_param_0 == 1 ? &right_entries : &left_entries, 1);"))
            .replace("if (ctx->trace == NULL && sizeof(struct spx_context)", "if (mode() != 'S' && ctx->trace == NULL && sizeof(struct spx_context)")
            .replace("pthread_create(&worker,", "create_probe(&worker,")
            .replace("pthread_join(worker,", "join_probe(worker,")
            .replace("int main(void) {", "int main(void) { alarm(15); if (atexit(report)) abort();");
        let fixture = Fixture::new(&source);
        let exe = fixture.root.join("pair-exhaustion");
        codegen::compile_native_executable(&format!("{probe}{instrumented}"), &exe).unwrap();
        let mut reference = None;
        for mode in ["S", "F", "W"] {
            let out = std::process::Command::new(&exe)
                .env("PAIR_MODE", mode)
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(status), "{mode} {out:?}");
            assert_eq!(out.stdout, if status == 0 { "42\n" } else { "" }.as_bytes());
            let attempts = if mode == "S" { 0 } else { pairs };
            let joins = if mode == "W" { pairs } else { 0 };
            let rights = if status == 71 && mode != "W" {
                0
            } else {
                pairs
            };
            let counts = format!("dispatch={attempts},{joins},{pairs},{rights}\n");
            let stderr = String::from_utf8(out.stderr).unwrap();
            let diagnostic = stderr
                .strip_suffix(&counts)
                .unwrap_or_else(|| panic!("{mode} {stderr}"));
            match status {
                0 => assert!(diagnostic.is_empty()),
                70 => assert!(diagnostic.contains("requires x > 1")),
                _ => assert_eq!(
                    diagnostic,
                    "SEMAPRAX checked arithmetic failure: invalid division\n"
                ),
            }
            assert_eq!(
                reference.get_or_insert_with(|| diagnostic.to_owned()),
                diagnostic
            );
        }
        std::fs::remove_file(exe).unwrap();
        fixture.cleanup();
    }
}

/// Bend #2382, reduced to one split. The same loop runs all six paths.
#[cfg(unix)]
#[test]
fn reachable_pair_dispatches_only_on_taken_iterations() {
    use super::{command_available, Fixture};
    if !command_available("clang") {
        return;
    }
    // Opposite signs distinguish the two bodies in the probe. Division
    // truncates toward zero, so high(-n) == n - low(n), also for odd n.
    let source = r#"module app.dispatch;

@id("dispatch.low")
fn low(x: i64) -> i64 { x / 2 }

@id("dispatch.high")
fn high(x: i64) -> i64 { x / 2 - x }

@id("dispatch.walk")
fn walk(taken: i64, workers: i64) -> i64 {
    let mut acc = 1;
    for i in 0..32 {
        let n = 32 - i;
        let term = if taken == 32 || (taken == 1 && n == 17) {
            let other = 0 - n;
            if workers > 0 {
                let pair = parallel(low(n), high(other));
                pair.left + pair.right
            } else {
                low(n) + high(other)
            }
        } else { n };
        acc = (acc * 31 + term) % 4294967296;
    }
    acc
}

@id("dispatch.main")
fn main() -> i64 { walk(0, 0) }
"#;
    let program = parse(source, Path::new("dispatch.spx")).unwrap();
    let c = codegen::emit_c(&program).unwrap();
    // Supply runtime inputs at the two-argument entry, leaving the generated
    // loop, branch, arithmetic, dispatch guard and both calls untouched.
    let walk = "int64_t spx_param_0, int64_t spx_param_1, int64_t *spx_result_out) {";
    let leaf = "int64_t spx_param_0, int64_t *spx_result_out) {";
    assert_eq!(c.matches(walk).count(), 1);
    assert_eq!(c.matches(leaf).count(), 2);
    assert_eq!(
        c.matches("spx_status = spx_scoped_pair(spx_ctx,").count(),
        1
    );
    // Check the precise summand on each entry, too. Each right-hand
    // worker must have joined before the following split can start.
    let entry = r#"
    int index = atomic_fetch_add(spx_param_0 > 0 ? &left_entries : &right_entries, 1);
    int expected = atoi(getenv("PAIR_TAKEN")) == 1 ? 17 : 32 - index;
    if (spx_param_0 != expected && spx_param_0 != -expected) abort();
"#;
    let instrumented = c
        .replace(walk, &format!("{walk}\n    spx_param_0 = atoi(getenv(\"PAIR_TAKEN\")); spx_param_1 = mode() == 'W';"))
        .replace(leaf, &format!("{leaf}{entry}"))
        .replace("pthread_create(&worker,", "create_probe(&worker,")
        .replace("pthread_join(worker,", "join_probe(worker,")
        .replace("int main(void) {", "int main(void) { alarm(15); if (atexit(report)) abort();");
    let fixture = Fixture::new(source);
    let exe = fixture.root.join("pair-reachability");
    codegen::compile_native_executable(&format!("{DISPATCH_PROBE}{instrumented}"), &exe).unwrap();

    // Independent word arithmetic without the source's split or remainder.
    let expected = (1..=32)
        .rev()
        .fold(1_u32, |acc, n| acc.wrapping_mul(31).wrapping_add(n));
    for taken in [0, 1, 32] {
        for mode in ["S", "W"] {
            let out = std::process::Command::new(&exe)
                .env("PAIR_MODE", mode)
                .env("PAIR_TAKEN", taken.to_string())
                .output()
                .unwrap();
            let workers = if mode == "W" { taken } else { 0 };
            assert!(out.status.success(), "{mode}/{taken} {out:?}");
            assert_eq!(out.stdout, format!("{expected}\n").as_bytes());
            assert_eq!(
                out.stderr,
                format!("dispatch={workers},{workers},{taken},{taken}\n").as_bytes(),
                "{mode}/{taken}"
            );
        }
    }
    std::fs::remove_file(exe).unwrap();
    fixture.cleanup();
}
