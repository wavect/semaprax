//! Native execution of a lexical dependency graph (#4156).
use super::{command_available, Fixture};
use semaprax::{codegen, format, graph, parse};
use std::path::Path;

const GRAPH: &str = r#"module app.main;

@id("task.seed")
fn seed(x: i64) -> i64 { x }

@id("task.left")
fn left(x: i64) -> i64 { x + 1 }

@id("task.right")
fn right(x: i64) -> i64 { x + 2 }

@id("task.combine")
fn combine(a: i64, b: i64) -> i64 { a * 10 + b }

@id("task.main")
fn main() -> i64 {
    tasks {
        let root = seed(2);
        let a = left(root);
        let b = right(root);
        let answer = combine(a, b);
        join answer
    }
}
"#;

// Test-only C instrumentation: both siblings must enter before either can
// continue. The timed wait turns serial execution into a bounded failure.
#[cfg(unix)]
const PROBE: &str = r#"#include <pthread.h>
#include <stdatomic.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>
static pthread_mutex_t probe_mutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t probe_cond = PTHREAD_COND_INITIALIZER;
static int probe_arrivals;
static atomic_int probe_seed, probe_left, probe_right, probe_settled, probe_combine;
static void probe_sibling(atomic_int *entry) {
    if (atomic_load(&probe_seed) != 1 || atomic_fetch_add(entry, 1) != 0) abort();
    struct timespec deadline;
    if (clock_gettime(CLOCK_REALTIME, &deadline)) abort();
    deadline.tv_sec += 5;
    if (pthread_mutex_lock(&probe_mutex)) abort();
    ++probe_arrivals;
    if (pthread_cond_broadcast(&probe_cond)) abort();
    while (probe_arrivals < 2) {
        if (pthread_cond_timedwait(&probe_cond, &probe_mutex, &deadline)) abort();
    }
    if (pthread_mutex_unlock(&probe_mutex)) abort();
    atomic_fetch_add(&probe_settled, 1);
}
static void probe_report(void) {
    if (atomic_load(&probe_seed) != 1 || atomic_load(&probe_left) != 1 ||
        atomic_load(&probe_right) != 1 || atomic_load(&probe_settled) != 2 ||
        atomic_load(&probe_combine) != 1) abort();
}
"#;

#[cfg(unix)]
fn inject_entry(c: &mut String, id: &str, body: &str) {
    let hex: String = id.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
    let symbol = format!("spx_decl_{hex}(");
    let suffix = "int64_t *spx_result_out) {";
    let start = c
        .match_indices(&symbol)
        .map(|(index, _)| index)
        .find(|&index| {
            let tail = &c[index..];
            matches!((tail.find(suffix), tail.find(';')), (Some(body), Some(end)) if body < end)
        })
        .expect("function definition in emitted C");
    let offset = c[start..].find(suffix).unwrap() + start + suffix.len();
    c.insert_str(offset, &format!("\n    {body}\n"));
}

#[cfg(unix)]
#[test]
fn native_graph_waits_for_both_siblings_before_combine_and_join() {
    if !command_available("clang") {
        return;
    }
    let path = Path::new("native-task-graph.spx");
    let program = parse(GRAPH, path).unwrap();
    let canonical = format::canonical(&program);
    let roundtrip = parse(&canonical, path).unwrap();
    assert_eq!(format::canonical(&roundtrip), canonical);
    // Source spans change during formatting. Binding identities and edges do not.
    let task_ids = |p| {
        let doc: serde_json::Value = serde_json::from_str(&graph::to_json(p).unwrap()).unwrap();
        let main = doc["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == "task.main")
            .unwrap();
        main["task_scopes"][0]["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|task| {
                (
                    task["id"].clone(),
                    task["dependencies"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|edge| edge["task"].clone())
                        .collect::<Vec<_>>(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(task_ids(&program), task_ids(&roundtrip));

    let mut c = codegen::emit_c(&program).unwrap();
    assert!(c.contains("#define SPX_SCOPED_WORKER 1"));
    assert!(c.contains("spx_status = spx_task_dispatch("));
    inject_entry(
        &mut c,
        "task.seed",
        "if (atomic_fetch_add(&probe_seed, 1)) abort();",
    );
    inject_entry(&mut c, "task.left", "probe_sibling(&probe_left);");
    inject_entry(&mut c, "task.right", "probe_sibling(&probe_right);");
    inject_entry(
        &mut c,
        "task.combine",
        "if (atomic_load(&probe_settled) != 2 || atomic_fetch_add(&probe_combine, 1)) abort();",
    );
    assert_eq!(c.matches("int main(void) {").count(), 1);
    c = c.replace(
        "int main(void) {",
        "int main(void) { alarm(15); if (atexit(probe_report)) abort();",
    );
    let fixture = Fixture::new(GRAPH);
    let exe = fixture.root.join("native-task-graph");
    codegen::compile_native_executable(&format!("{PROBE}{c}"), &exe).unwrap();
    let output = std::process::Command::new(&exe).output().unwrap();
    std::fs::remove_file(exe).unwrap();
    fixture.cleanup();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"34\n");
    assert!(output.stderr.is_empty(), "{output:?}");
}

#[test]
fn task_dispatch_rechecks_transitive_helpers_and_keeps_unbounded_loops_serial() {
    let source = GRAPH.replace(
        "fn left(x: i64) -> i64 { x + 1 }",
        "fn left(x: i64) -> i64 { inc(x) }\n@id(\"task.inc\") fn inc(x: i64) -> i64 { x + 1 }",
    );
    let emit = |text: &str| codegen::emit_c(&parse(text, "helper.spx").unwrap()).unwrap();
    assert!(emit(&source).contains("spx_status = spx_task_dispatch("));
    let unbounded = source.replace(
        "fn inc(x: i64) -> i64 { x + 1 }",
        "fn inc(x: i64) -> i64 { let mut n = 0; while n < x { n = n + 1; 0 } n + 1 }",
    );
    assert!(!emit(&unbounded).contains("spx_status = spx_task_dispatch("));
    super::default_prints(&unbounded, 34, "");
}

#[test]
fn native_task_graph_carries_typed_results_and_repeated_dependencies() {
    let source = r#"module app.typed;
@id("typed.positive") fn positive(x: i64) -> bool { x > 0 }
@id("typed.choose") fn choose(first: bool, second: bool) -> i64 {
    if first && second { 42 } else { 0 }
}
@id("typed.main") fn main() -> i64 {
    tasks { let test = positive(1); let choice = choose(test, test); join choice }
}
"#;
    let c = codegen::emit_c(&parse(source, "typed.spx").unwrap()).unwrap();
    assert!(!c.contains("spx_status = spx_task_dispatch("));
    assert!(!c.contains("spx_task_frame_"));
    super::default_prints(source, 42, "");

    // Both readers depend on `test` and may run in parallel. The first
    // reader still takes that same typed result in two argument slots.
    let branched = source.replace(
        "let choice = choose(test, test); join choice",
        "let choice = choose(test, test); let sibling = choose(test, test); join choice",
    );
    let c = codegen::emit_c(&parse(&branched, "typed-branch.spx").unwrap()).unwrap();
    assert!(c.contains("spx_status = spx_task_dispatch("));
    super::default_prints(&branched, 42, "");
}

const SPLIT: &str = r#"module split;
@id("split.leaf") fn leaf(seed: i64) -> i64 { seed }
@id("split.combine") fn combine(a: i64, b: i64) -> i64 { 3 * a + b }
@id("split.tree")
fn tree(depth: i64, seed: i64) -> i64
    requires depth >= 0 && depth <= 12
    decreases depth
{
    if depth == 0 { leaf(seed) } else {
        let smaller = depth - 1;
        let left_seed = seed * 2;
        let right_seed = left_seed + 1;
        tasks {
            let a = tree(smaller, left_seed);
            let b = tree(smaller, right_seed);
            let r = combine(a, b);
            join r
        }
    }
}
@id("split.main") fn main() -> i64 { tree(4, 1) }
"#;

fn emits_split(text: &str) -> bool {
    let source = parse(text, "split.spx").unwrap();
    codegen::emit_c(&source)
        .unwrap()
        .contains("spx_status = spx_split_dispatch(")
}

#[test]
fn nested_split_keeps_the_order_and_bounds_of_checked_source() {
    let parsed = parse(SPLIT, "split.spx").unwrap();
    let canonical = format::canonical(&parsed);
    assert_eq!(
        format::canonical(&parse(&canonical, "split.spx").unwrap()),
        canonical
    );
    assert!(emits_split(SPLIT));
    assert!(emits_split(&canonical));
    let graph: serde_json::Value = serde_json::from_str(&graph::to_json(&parsed).unwrap()).unwrap();
    let tree = graph["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|f| f["id"] == "split.tree")
        .unwrap();
    assert_eq!(
        tree["task_scopes"][0]["tasks"][2]["dependencies"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    // Each level weights a left child three times as much as a right child.
    super::default_prints(&canonical, 5056, "");
    for serial in [
        SPLIT.replace("depth <= 12", "depth <= 13"),
        SPLIT.replace("depth >= 0 && ", ""),
        SPLIT.replace("tree(smaller, right_seed)", "tree(smaller, a)"),
        SPLIT.replace("let smaller = depth - 1", "let smaller = depth - 2"),
    ] {
        assert!(!emits_split(&serial));
    }
}

#[test]
fn nested_split_keeps_selected_failure_and_worker_detail() {
    let right = SPLIT.replace("-> i64 { seed }", "-> i64 requires seed < 24 { seed }");
    assert!(emits_split(&right));
    super::default_fails(&right, ["requires seed < 24"; 2], "semaprax.contract.v1 1");
    let both = right.replace("{ seed }", "{ 1 / (seed - 16) }");
    assert!(emits_split(&both));
    super::default_fails(&both, super::ARITHMETIC, "semaprax.arithmetic.v1 4");
}

fn sequential_graph(length: usize) -> String {
    assert!((1..=32).contains(&length));
    let mut tasks = String::from("let s0 = seed(1); ");
    for i in 1..length {
        tasks.push_str(&format!("let s{i} = left(s{}); ", i - 1));
    }
    tasks.push_str(&format!("join s{}", length - 1));
    let (prefix, _) = GRAPH.split_once("@id(\"task.main\")").unwrap();
    format!("{prefix}@id(\"task.main\") fn main() -> i64 {{ tasks {{ {tasks} }} }}\n")
}

#[test]
fn singleton_and_maximum_length_chains_use_direct_calls() {
    for length in [1, 32] {
        let source = sequential_graph(length);
        let ast = parse(&source, "direct-chain.spx").unwrap();
        let canonical = format::canonical(&ast);
        let again = parse(&canonical, "direct-chain.spx").unwrap();
        assert_eq!(format::canonical(&again), canonical);
        let doc: serde_json::Value =
            serde_json::from_str(&graph::to_json(&again).unwrap()).unwrap();
        let main = doc["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["id"] == "task.main")
            .unwrap();
        assert_eq!(
            main["task_scopes"][0]["tasks"].as_array().unwrap().len(),
            length
        );
        let c = codegen::emit_c(&again).unwrap();
        assert!(!c.contains("spx_status = spx_task_dispatch("));
        assert!(!c.contains("spx_task_frame_"));
        super::default_prints(&canonical, length as i64, "");
    }
}

#[test]
fn direct_chain_preserves_the_first_failure_across_backends() {
    let source = sequential_graph(3)
        .replace(
            "fn left(x: i64) -> i64 { x + 1 }",
            "fn left(x: i64) -> i64 { 1 / (x - 1) }",
        )
        .replace("let s2 = left(s1)", "let s2 = right(s1)")
        .replace(
            "fn right(x: i64) -> i64 { x + 2 }",
            "fn right(x: i64) -> i64 { 9223372036854775807 + x }",
        );
    let c = codegen::emit_c(&parse(&source, "failing-chain.spx").unwrap()).unwrap();
    assert!(!c.contains("spx_status = spx_task_dispatch("));
    assert!(!c.contains("spx_task_frame_"));
    super::default_fails(&source, super::ARITHMETIC, "semaprax.arithmetic.v1 4");
}
