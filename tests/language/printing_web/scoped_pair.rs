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
    let slot = "struct spx_pair_scope *pair_scope;";
    assert_eq!(c.matches(slot).count(), 1);
    let plain = PAIR.replace(
        "let pair = parallel(twice(n), next(1));\n    pair.left * 10 + pair.right",
        "twice(n) * 10 + next(1)",
    );
    let serial = codegen::emit_c(&parse(&plain, path).unwrap()).unwrap();
    assert!(!serial.contains("spx_pair_scope"));
    for tls in ["_Thread_local", "thread_local", "__thread"] {
        assert!(
            !c.contains(tls),
            "unexpected TLS in standalone pair C: {tls}"
        );
    }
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
    if (mode() == 'F' || (mode() == 'R' && attempts == 2)) return EAGAIN;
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
            .replace("pthread_create(", "create_probe(")
            .replace("pthread_join(", "join_probe(")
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

/// Bend #2382, reduced to one split. Compare serial, bound and unbound dispatch.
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
    // Check the summand and execution thread on every entry. With reuse
    // refused (R), only the first right call should run on a worker.
    let bind = "spx_ctx.pair_scope = &spx_scope;";
    let clear = "spx_ctx.pair_scope = NULL;";
    assert_eq!(c.matches(clear).count(), 1);
    assert_eq!(c.matches(bind).count(), 1);
    let binding = r#"
    struct spx_context zero = {0};
    if (!spx_context_is_canonical_zero(&zero)) abort();
    zero.pair_scope = &spx_scope;
    if (spx_context_is_canonical_zero(&zero)) abort();
    spx_ctx.pair_scope = mode() == 'U' ? NULL : &spx_scope;
"#;
    let entry = r#"
    int index = atomic_fetch_add(spx_param_0 > 0 ? &left_entries : &right_entries, 1);
    int expected = atoi(getenv("PAIR_TAKEN")) == 1 ? 17 : 32 - index;
    if (spx_param_0 != expected && spx_param_0 != -expected) abort();
    int on_worker = spx_param_0 < 0 && mode() != 'S' && (mode() != 'R' || index == 0);
    if (on_worker == on_entry_thread) abort();
    // Serial fallback uses the caller context. Worker contexts must never inherit its scope.
    if ((spx_ctx->pair_scope != NULL) != (on_entry_thread && mode() != 'U')) abort();
"#;
    let instrumented = c
        .replace(walk, &format!("{walk}\n    spx_param_0 = atoi(getenv(\"PAIR_TAKEN\")); spx_param_1 = mode() != 'S';"))
        .replace(leaf, &format!("{leaf}{entry}"))
        .replace(bind, binding)
        .replace("pthread_create(", "create_probe(")
        .replace("pthread_join(", "join_probe(")
        .replace("int main(void) {", "int main(void) { on_entry_thread = 1; alarm(15); if (atexit(report)) abort();");
    let fixture = Fixture::new(source);
    let exe = fixture.root.join("pair-reachability");
    let probe =
        format!("{DISPATCH_PROBE}static _Thread_local int on_entry_thread;\n{instrumented}");
    codegen::compile_native_executable(&probe, &exe).unwrap();

    // Independent word arithmetic without the source's split or remainder.
    let expected = (1..=32)
        .rev()
        .fold(1_u32, |acc, n| acc.wrapping_mul(31).wrapping_add(n));
    for taken in [0, 1, 32] {
        let bound = taken.min(2);
        // Unbound calls retain one fresh worker per split. Refuse only
        // attempt two so any retry during the remaining splits is visible.
        for (mode, attempts, joins) in [
            ("S", 0, 0),
            ("W", bound, bound),
            ("U", taken, taken),
            ("R", bound, taken.min(1)),
        ] {
            let out = std::process::Command::new(&exe)
                .env("PAIR_MODE", mode)
                .env("PAIR_TAKEN", taken.to_string())
                .output()
                .unwrap();
            assert!(out.status.success(), "{mode}/{taken} {out:?}");
            assert_eq!(out.stdout, format!("{expected}\n").as_bytes());
            assert_eq!(
                out.stderr,
                format!("dispatch={attempts},{joins},{taken},{taken}\n").as_bytes(),
                "{mode}/{taken}"
            );
        }
    }
    std::fs::remove_file(exe).unwrap();
    fixture.cleanup();
}

const BOUND: &str =
    include_str!("../../../benchmarks/bend2-law-v1/fixtures/pair-binding-v1/bound.spx");

#[test]
fn pair_binding_preserves_multiple_uses_and_the_canonical_graph() {
    let path = Path::new("pricing.spx");
    for (name, source) in ["serial", "projected", "inline", "bound"].into_iter().zip([
        include_str!("../../../benchmarks/bend2-law-v1/fixtures/pair-binding-v1/serial.spx"),
        include_str!("../../../benchmarks/bend2-law-v1/fixtures/pair-binding-v1/projected.spx"),
        include_str!("../../../benchmarks/bend2-law-v1/fixtures/pair-binding-v1/inline.spx"),
        BOUND,
    ]) {
        let checked = semaprax::check(source, path).unwrap();
        let canonical = format::canonical(&checked);
        let again = semaprax::check(&canonical, path).unwrap();
        assert_eq!(format::canonical(&again), canonical);
        eprintln!(
            "OPT3385 {}",
            serde_json::json!({"input": name, "canonical": canonical})
        );
    }
    default_prints(BOUND, 105, "");
    let program = parse(BOUND, path).unwrap();
    let text = format::canonical(&program);
    assert_eq!(text.matches("parallel(net(cents), tax(cents))").count(), 1);
    assert!(text.contains("let (goods, fee) = parallel("), "{text}");
    assert!(!text.contains("_if"), "{text}");
    let projected =
        include_str!("../../../benchmarks/bend2-law-v1/fixtures/pair-binding-v1/projected.spx");
    let explicit = parse(projected, path).unwrap();
    let expanded = format::canonical(&explicit);
    assert!(expanded.contains("let pair = parallel("), "{expanded}");
    assert!(
        expanded.contains("let goods = pair.left;") && expanded.contains("let fee = pair.right;"),
        "{expanded}"
    );
    assert_eq!(
        graph::to_json(&explicit).unwrap(),
        graph::to_json(&parse(&expanded, path).unwrap()).unwrap()
    );
    assert!(!text.contains("SpxScopedPair"));
    let again = parse(&text, path).unwrap();
    assert_eq!(format::canonical(&again), text);
    let json = graph::to_json(&program).unwrap();
    assert_eq!(json, graph::to_json(&again).unwrap());
    for id in [
        "pricing.net",
        "pricing.tax",
        "pricing.main",
        "pricing.scoped_pair.left",
        "pricing.scoped_pair.right",
    ] {
        assert!(json.contains(id));
    }
    let c = codegen::emit_c(&program).unwrap();
    assert_eq!(
        c.matches("spx_status = spx_scoped_pair(spx_ctx,").count(),
        1
    );
}

fn bound_pair() -> String {
    PAIR.replace("let pair =", "let (a, b) =")
        .replace("pair.left", "a")
        .replace("pair.right", "b")
}

#[test]
fn pair_binding_avoids_capture_and_respects_function_shadowing() {
    let path = Path::new("pair.spx");
    let source = bound_pair()
        .replace("let n =", "let _if1 =")
        .replace("twice(n)", "twice(_if1)")
        .replace("(a, b)", "(_if2, b)")
        .replace("a * 10", "_if2 * 10");
    let program = semaprax::check(&source, path).unwrap();
    let text = format::canonical(&program);
    assert!(text.contains("let _if3 = parallel("), "{text}");
    semaprax::check(&text, path).unwrap();

    let local =
        bound_pair() + "\n@id(\"swap\") fn parallel(x: i64, y: i64) -> (i64, i64) { (y, x) }\n";
    default_prints(&local, 24, "");
    let imported = bound_pair().replace(
        "module app.main;",
        "module app.main;\nuse function @id(\"shop.swap\") from shop.core as parallel;",
    );
    assert_eq!(parse(&imported, path).unwrap_err().code, "SPX-P106");
    let typed = imported.replace("(a, b) =", "(a, b): (i64, i64) =");
    for source in [&local, &typed] {
        let p = parse(source, path).unwrap();
        assert!(!p
            .types
            .iter()
            .any(|ty| ty.name == semaprax::ast::SCOPED_PAIR));
        let mut calls = 0;
        p.functions
            .iter()
            .find(|f| f.name == "main")
            .unwrap()
            .body
            .visit_calls(&mut |name, _| {
                if name == "parallel" {
                    calls += 1;
                }
            });
        assert_eq!(calls, 1);
    }
}

#[test]
fn pair_binding_keeps_shape_checks_and_first_failure() {
    let path = Path::new("pair.spx");
    for names in ["(a, b, c)", "(_, b)", "(mut a, b)"] {
        let source = bound_pair().replace("(a, b)", names);
        assert_eq!(parse(&source, path).unwrap_err().code, "SPX-P106");
    }
    for source in [
        bound_pair().replace(", next(1)", ""),
        bound_pair().replace("next(1)", "next(twice(1))"),
    ] {
        assert_eq!(parse(&source, path).unwrap_err().code, "SPX-P198");
    }
    let right = bound_pair().replace("next(1)", "next(0)");
    default_fails(&right, ["requires x > 0"; 2], "semaprax.contract.v1 1");
    let both = right.replace("x * 2", "1 / x").replace("n = 2", "n = 0");
    default_fails(&both, ARITHMETIC, "semaprax.arithmetic.v1 4");
}

#[cfg(unix)]
#[test]
fn pair_binding_right_finishes_first_without_reordering_results_or_failures() {
    use super::{command_available, Fixture};
    use std::process::Command;

    if !command_available("clang") {
        return;
    }
    // Hold the first call until the second has returned. An unavailable
    // worker must not accidentally pass this overlap control via fallback.
    let prefix = r#"#include <stdatomic.h>
#include <unistd.h>
#include <stdlib.h>
static atomic_int done;
static void check_done(void) { if (atomic_load(&done) != 1) abort(); }
"#;
    let both = bound_pair()
        .replace("x * 2", "1 / x")
        .replace("n = 2", "n = 0")
        .replace("next(1)", "next(0)");
    for (source, status) in [(BOUND, 0), (both.as_str(), 71)] {
        let p = parse(source, Path::new("pair.spx")).unwrap();
        let c = codegen::emit_c(&p).unwrap();
        let worker = "job->input, &job->result);";
        let parent = "            spx_status_token status = first(ctx, x, a);";
        for site in [worker, parent, "int main(void) {"] {
            assert_eq!(c.matches(site).count(), 1);
        }
        let c = c
            .replace(worker, &format!("{worker} atomic_fetch_add(&done, 1);"))
            .replace(
                parent,
                &format!("while (!atomic_load(&done)) {{}}\n{parent}"),
            )
            .replace(
                "int main(void) {",
                "int main(void) { alarm(15); if (atexit(check_done)) abort();",
            );
        let mut fixture = Fixture::new(source);
        let path = fixture.write("probe.c", format!("{prefix}{c}"));
        let exe = fixture.root.join("binding");
        for level in ["-O0", "-O2"] {
            let build = Command::new("clang")
                .args(["-std=c11", level, "-pthread"])
                .arg(&path)
                .arg("-o")
                .arg(&exe)
                .output()
                .unwrap();
            assert!(build.status.success(), "{build:?}");
            let out = Command::new(&exe).output().unwrap();
            assert_eq!(out.status.code(), Some(status), "{out:?}");
            if status == 0 {
                assert_eq!(out.stdout, b"105\n");
                assert!(out.stderr.is_empty());
            } else {
                assert!(out.stdout.is_empty());
                assert_eq!(
                    out.stderr,
                    b"SEMAPRAX checked arithmetic failure: invalid division\n"
                );
            }
            std::fs::remove_file(&exe).unwrap();
        }
        fixture.cleanup();
    }
}

#[test]
fn pair_binding_compacts_in_order_and_keeps_comments_and_generated_names() {
    use semaprax::ast::{ExprKind, Statement};
    let path = Path::new("pair.spx");
    let source = bound_pair()
        .replace("let (a, b)", "// first\n    let (a, // inside\n        b)")
        .replace(
            "a * 10 + b",
            "// joined\n    let (c, d) = parallel(twice(a), next(b)); // second\n    c * 10 + d",
        );
    let source = source + "// after main\n";
    let (p, text) = semaprax::parse_canonical(&source, path).unwrap();
    let (q, again) = semaprax::parse_canonical(&text, path).unwrap();
    assert_eq!(text, again);
    assert_eq!(graph::to_json(&p).unwrap(), graph::to_json(&q).unwrap());
    assert_eq!(text.matches(" = parallel(").count(), 2);
    assert!(text.contains("let (a, b) = parallel(twice(n), next(1));"));
    assert!(text.contains("let (c, d) = parallel(twice(a), next(b));"));
    let comments: Vec<_> = text
        .lines()
        .filter_map(|line| line.trim().strip_prefix("// "))
        .collect();
    assert_eq!(
        comments,
        ["first", "inside", "joined", "second", "after main"]
    );
    for program in [&p, &q] {
        let ExprKind::Block { statements, .. } = &program.functions.last().unwrap().body.kind
        else {
            panic!("main block")
        };
        assert_eq!(
            statements.iter().map(Statement::name).collect::<Vec<_>>(),
            ["n", "_if1", "a", "b", "_if2", "c", "d"]
        );
    }
}

#[test]
fn pair_binding_keeps_explicit_projections_and_other_discards_visible() {
    let path = Path::new("pair.spx");
    let named = bound_pair();
    let later = named.clone() + "\n@id(\"later\") fn later(_if1:i64)->i64 { _if1 }\n";
    for (source, expected) in [
        (
            PAIR.replace("let pair =", "let _if1 =")
                .replace("pair.", "_if1."),
            "_if1",
        ),
        (named.replace("let (a, b)", "7; let (a, b)"), "_if2"),
        (later, "_if2"),
    ] {
        let p = semaprax::check(&source, path).unwrap();
        let text = format::canonical(&p);
        assert!(
            text.contains(&format!("let {expected} = parallel(")),
            "{text}"
        );
        let again = semaprax::check(&text, path).unwrap();
        assert_eq!(format::canonical(&again), text);
        assert_eq!(graph::to_json(&p).unwrap(), graph::to_json(&again).unwrap());
    }
    let expanded = named.replace(
        "let (a, b) = parallel(twice(n), next(1));",
        "let _if1 = parallel(twice(n), next(1)); let a = _if1.left; let b = _if1.right;",
    );
    let p = semaprax::check(&expanded, path).unwrap();
    let text = format::canonical(&p);
    assert!(text.contains("let a = _if1.left;"), "{text}");
    assert!(text.contains("let b = _if1.right;"), "{text}");
    let tuple = named.replace("parallel(twice(n), next(1))", "(twice(n), next(1))");
    let p = semaprax::check(&tuple, path).unwrap();
    let text = format::canonical(&p);
    assert!(!text.contains("parallel("));
    assert_eq!(
        format::canonical(&semaprax::check(&text, path).unwrap()),
        text
    );
}

#[test]
fn pair_binding_revalidates_edited_projections_and_new_readers() {
    use semaprax::ast::{ExprKind, LetSyntax, Statement};
    let path = Path::new("pair.spx");
    let mut p = semaprax::check(&bound_pair(), path).unwrap();
    let canonical = format::canonical(&p);
    assert!(canonical.contains("let (a, b) = parallel("));
    for edit in 0..4 {
        let ExprKind::Block { statements, tail } = &mut p.functions.last_mut().unwrap().body.kind
        else {
            panic!("main block")
        };
        match edit {
            0 => {
                let Statement::Let { syntax, .. } = &mut statements[1] else {
                    panic!()
                };
                *syntax = LetSyntax::Authored;
            }
            1 => {
                let Statement::Let { value, .. } = &mut statements[2] else {
                    panic!()
                };
                let ExprKind::Project { field, .. } = &mut value.kind else {
                    panic!()
                };
                *field = "right".into();
            }
            2 => {
                let Statement::Let { value, .. } = &statements[2] else {
                    panic!()
                };
                **tail = value.clone();
            }
            _ => statements.swap(2, 3),
        }
        let visible = format::canonical(&p);
        assert!(visible.contains("let _if1 = parallel("), "{visible}");
        if edit == 2 {
            assert_eq!(visible.matches("_if1.left").count(), 2);
        }
        let repaired = semaprax::check(&visible, path).unwrap();
        assert_eq!(format::canonical(&repaired), visible);
        assert_eq!(
            graph::to_json(&p).unwrap(),
            graph::to_json(&repaired).unwrap()
        );
        p = semaprax::check(&canonical, path).unwrap();
        assert_eq!(format::canonical(&p), canonical);
    }
}

#[path = "scoped_pair/reused.rs"]
mod reused;

const COUNTDOWN_PAIR: &str = r#"module app.main;

@id("double")
fn twice(x: i64) -> i64 {
    let mut acc = x;
    let mut count = 3;
    while count > 0 {
        count = count - 1;
        acc = acc + count;
    }
    acc
}

@id("step")
fn next(x: i64) -> i64
    requires x > 0
    ensures result > x
{ x + 1 }

@id("main")
fn main() -> i64 {
    let pair = parallel(twice(2), next(1));
    pair.left * 10 + pair.right
}
"#;

#[test]
fn countdown_pair_formats_roundtrips_and_emits_worker() {
    let path = Path::new("countdown-pair.spx");
    for source in [
        COUNTDOWN_PAIR.to_owned(),
        COUNTDOWN_PAIR.replace(
            "let mut acc = x;\n    let mut count = 3;",
            "let mut count = 3;\n    let mut acc = x;",
        ),
        COUNTDOWN_PAIR.replace("let mut count = 3;", "let mut count = 0;"),
        COUNTDOWN_PAIR.replace("let mut count = 3;", "let mut count = 16777216;"),
    ] {
        let program = parse(&source, path).unwrap();
        let text = format::canonical(&program);
        let again = parse(&text, path).unwrap();
        assert_eq!(format::canonical(&again), text);
        assert_eq!(
            graph::to_json(&program).unwrap(),
            graph::to_json(&again).unwrap()
        );
        assert!(text.contains("parallel(twice(2), next(1))"), "{text}");
        let c = codegen::emit_c(&program).unwrap();
        assert!(c.contains("spx_status = spx_scoped_pair(spx_ctx,"));
        assert!(c.contains("struct spx_pair_scope *pair_scope;"));
    }
}

#[test]
fn countdown_pair_refuses_unbounded_or_nonleaf_shapes() {
    let path = Path::new("countdown-pair.spx");
    for source in [
        COUNTDOWN_PAIR.replace("let mut count = 3;", "let mut count = 16777217;"),
        COUNTDOWN_PAIR.replace("let mut count = 3;", "let mut count = -1;"),
        COUNTDOWN_PAIR.replace("let mut count = 3;", "let mut count = x;"),
        COUNTDOWN_PAIR.replace("let mut acc = x;", "let acc = x;"),
        COUNTDOWN_PAIR.replace("let mut acc = x;", "let mut acc = 1;"),
        COUNTDOWN_PAIR.replace("let mut count = 3;", "let mut acc = 3;"),
        COUNTDOWN_PAIR.replace("count > 0", "count >= 0"),
        COUNTDOWN_PAIR.replace("count = count - 1;", "count = count - 2;"),
        COUNTDOWN_PAIR.replace("acc = acc + count;", "acc = next(acc);"),
        COUNTDOWN_PAIR.replace(
            "acc = acc + count;",
            "acc = acc + count; count = count - 1;",
        ),
        COUNTDOWN_PAIR.replace("    acc\n}", "    acc + 1\n}"),
    ] {
        let diagnostic = parse(&source, path).unwrap_err();
        assert_eq!(diagnostic.code, "SPX-P198", "{source}\n{diagnostic:?}");
    }
}

#[test]
fn countdown_pair_executes_and_keeps_first_failure() {
    default_prints(COUNTDOWN_PAIR, 52, "");
    let left = COUNTDOWN_PAIR.replace("acc = acc + count;", "acc = acc / count;");
    default_fails(&left, ARITHMETIC, "semaprax.arithmetic.v1 4");
    let both = left.replace("next(1)", "next(0)");
    default_fails(&both, ARITHMETIC, "semaprax.arithmetic.v1 4");
    default_fails(
        &COUNTDOWN_PAIR.replace("next(1)", "next(0)"),
        ["requires x > 0"; 2],
        "semaprax.contract.v1 1",
    );
}

#[test]
fn countdown_pair_rechecks_the_resolved_worker_before_dispatch() {
    // Replace a parsed target after the pair has been recognized. The new
    // body is an ordinary legal loop, outside the worker admission rule.
    let path = Path::new("edited-pair.spx");
    let mut program = parse(COUNTDOWN_PAIR, path).unwrap();
    let mut ordinary = parse(
        &COUNTDOWN_PAIR
            .replace("count = count - 1", "count = count - 2")
            .replace("let pair = parallel(twice(2), next(1));", "")
            .replace("pair.left * 10 + pair.right", "twice(2)"),
        path,
    )
    .unwrap();
    std::mem::swap(
        &mut program.functions[0].body,
        &mut ordinary.functions[0].body,
    );
    let c = codegen::emit_c(&program).unwrap();
    assert!(!c.contains("spx_status = spx_scoped_pair(spx_ctx,"));
}
