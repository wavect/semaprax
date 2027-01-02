//! Native physical lifetime of concurrent readers of buffers and records (#4186, #4211),
//! including a reader prefix ahead of one ownership transfer (#4216).
use semaprax::{format, graph, hir, parse};
use serde_json::{json, Value};

fn program(failing: bool) -> String {
    let example = include_str!("../../../examples/task-captures.spx");
    let (reader, rest) = example.split_once("@id(\"task_captures.add\")").unwrap();
    let (add, _) = rest.split_once("@id(\"task_captures.split_sum\")").unwrap();
    let mut source = format!("{reader}@id(\"task_captures.add\"){add}");
    // All three folds read 14, 0, 1. In the failure case the first divides by
    // zero on its second byte and the second overflows on its third.
    if failing {
        let (_, fold) = reader.split_once("@id").unwrap();
        source += &format!("@id{fold}")
            .replace("sum", "divide")
            .replace("total + value", "total / value");
        source += &format!("@id{fold}")
            .replace("sum", "overflow")
            .replace("total = 0;", "total = 9223372036854775793;");
    }
    let (first, second) = if failing {
        ("divide", "overflow")
    } else {
        ("sum", "sum")
    };
    source += &format!(
        r#"@id("app.main")
fn main() -> i64
{{
    let input = [99u8, 14u8, 0u8, 1u8, 77u8];
    let owner = bytes_copy(array_as_slice(input));
    let view = bytes_as_slice(owner);
    let window = byte_range(view, 1usize, 4usize);
    tasks {{
        let a = {first}(window);
        let b = {second}(window);
        let c = sum(window);
        let d = add(a, b);
        let e = add(d, c);
        join e
    }}
}}
"#
    );
    source
}

/// The field path that `record_program` lends to its readers.
fn lent_field(nested: bool) -> &'static str {
    if nested {
        "owner.left.payload"
    } else {
        "owner.payload"
    }
}

/// `program` with the lent buffer inside a caller-owned record (#4211). The
/// flat record makes one allocation. The nested one makes three equal ones,
/// the lent leaf first, and the caller retains both siblings.
fn record_program(failing: bool, nested: bool) -> String {
    let records = include_str!("../../../scripts/verification_audit/ownership/flat_helper.spx");
    let (_, records) = records.split_once("@id(\"audit.leaf\")").unwrap();
    let end = if nested {
        "@id(\"audit.make\")"
    } else {
        "@id(\"audit.envelope\")"
    };
    let (records, _) = records.split_once(end).unwrap();
    let owner = if nested {
        "Envelope { left: Leaf { payload: bytes_copy(array_as_slice(input)), marker: 1 }, right: Leaf { payload: bytes_copy(array_as_slice(input)), marker: 2 }, trailing: bytes_copy(array_as_slice(input)) }"
    } else {
        "Leaf { payload: bytes_copy(array_as_slice(input)), marker: 1 }"
    };
    let mut source = program(failing);
    for (from, to) in [
        (
            "@id(\"app.main\")",
            format!("@id(\"audit.leaf\"){records}@id(\"app.main\")"),
        ),
        (
            "let owner = bytes_copy(array_as_slice(input));",
            format!("let owner = {owner};"),
        ),
        (
            "bytes_as_slice(owner)",
            format!("bytes_as_slice({})", lent_field(nested)),
        ),
    ] {
        assert_eq!(source.matches(from).count(), 1, "{from}\n{source}");
        source = source.replace(from, &to);
    }
    source
}

/// `program`, or the nested `record_program`, with two readers ahead of one
/// transfer of a different buffer (#4216). The caller allocates the lent buffer
/// first and the transferred one second. Every buffer holds five bytes, so the
/// scope joins 14 + 0 + 1 twice and then the length. `late` selects a failure
/// after the readers: 1 divides by zero inside the owning callee, 2 in the last
/// row, after the callee has returned.
#[cfg(unix)]
fn prefix_program(failing: bool, late: u8, nested: bool) -> String {
    let mut source = if nested {
        record_program(failing, true)
    } else {
        program(failing)
    };
    if failing {
        // Both readers are the failing folds, so the plain one has no caller.
        let start = source.find("@id(\"task_captures.sum\")").unwrap();
        let end = source.find("@id(\"task_captures.add\")").unwrap();
        source.replace_range(start..end, "");
    }
    let moved = if nested {
        "owner.right.payload"
    } else {
        "moved"
    };
    let length = "i64_from_usize(byte_len(view))";
    let (consumed, last) = match late {
        0 => (length.to_string(), "add"),
        1 => (format!("1 / ({length} - 5)"), "add"),
        _ => (format!("{length} - 5"), "ratio"),
    };
    let mut edits = vec![
        ("let c = sum(window);", format!("let c = size({moved});")),
        ("let e = add(d, c);", format!("let e = {last}(d, c);")),
    ];
    if !nested {
        edits.push((
            "let view = bytes_as_slice(owner);",
            "let moved = bytes_copy(array_as_slice(input));\n    let view = bytes_as_slice(owner);"
                .to_string(),
        ));
    }
    for (from, to) in edits {
        assert_eq!(source.matches(from).count(), 1, "{from}\n{source}");
        source = source.replace(from, &to);
    }
    source += &format!(
        r#"
@id("task_captures.size")
fn size(input: own Bytes) -> i64
{{
    let view = bytes_as_slice(input);
    {consumed}
}}
"#
    );
    if last == "ratio" {
        source += r#"
@id("task_captures.ratio")
fn ratio(a: i64, b: i64) -> i64
{
    a / b
}
"#;
    }
    source
}

/// Both argument orders use a parent seed and a preceding checked scalar task.
/// The failing readers compete: division by zero precedes addition overflow.
#[cfg(unix)]
fn seeded_program(failing: bool, prefix: bool, first: bool) -> String {
    let mut source = if prefix {
        prefix_program(failing, 0, false)
    } else {
        program(failing)
    };
    let initial = if failing { "9223372036854775793" } else { "0" };
    for name in if failing {
        vec!["divide", "overflow", "sum"]
    } else {
        vec!["sum"]
    } {
        let signature = format!("fn {name}(view: borrow Slice<u8>)");
        let changed = if first {
            format!("fn {name}(seed: i64, view: borrow Slice<u8>)")
        } else {
            format!("fn {name}(view: borrow Slice<u8>, seed: i64)")
        };
        if source.contains(&signature) {
            source = source.replace(&signature, &changed);
        }
    }
    source = source
        .replace("let mut total = 0;", "let mut total = seed;")
        .replace(
            "let mut total = 9223372036854775793;",
            "let mut total = seed;",
        );
    let arg = |seed: &str| {
        if first {
            format!("{seed}, window")
        } else {
            format!("window, {seed}")
        }
    };
    for (name, seed) in [
        ("divide", "parent_seed"),
        ("overflow", "prior"),
        ("sum", "prior"),
    ] {
        source = source.replace(
            &format!("{name}(window)"),
            &format!("{name}({})", arg(seed)),
        );
    }
    if !failing {
        source = source.replace(
            &format!("let a = sum({})", arg("prior")),
            &format!("let a = sum({})", arg("parent_seed")),
        );
    }
    // In the failing case the third reader must still succeed, while the two
    // competing failures use equal large seeds and fail at the second/third load.
    if failing && !prefix {
        source = source.replace(
            &format!("sum({})", arg("prior")),
            &format!("sum({})", arg("0")),
        );
    }
    source = source.replace("    tasks {", &format!("    let parent_seed = {initial};\n    tasks {{\n        let prior = seed(parent_seed);"));
    source.push_str("\n@id(\"task_captures.seed\") fn seed(value: i64) -> i64 { value }\n");
    source
}

#[test]
fn shared_owner_results_and_first_failure_agree() {
    super::default_prints(&program(false), 45, "");
    super::default_fails(
        &program(true),
        super::ARITHMETIC,
        "semaprax.arithmetic.v1 4",
    );
}

#[test]
fn record_owner_results_and_first_failure_agree() {
    for nested in [false, true] {
        super::default_prints(&record_program(false, nested), 45, "");
        super::default_fails(
            &record_program(true, nested),
            super::ARITHMETIC,
            "semaprax.arithmetic.v1 4",
        );
    }
}

#[test]
fn record_captures_round_trip_and_replay_the_lent_path() {
    for (failing, nested) in [(false, false), (false, true), (true, false), (true, true)] {
        let source = record_program(failing, nested);
        let canonical = format::canonical(&parse(&source, "record-owner.spx").unwrap());
        let ast = parse(&canonical, "record-owner.spx").unwrap();
        assert_eq!(format::canonical(&ast), canonical);

        let (schema, path): (_, &[&str]) = if nested {
            (
                "semaprax.graph.v27",
                &["audit.envelope.left", "audit.leaf.payload"],
            )
        } else {
            ("semaprax.graph.v24", &["audit.leaf.payload"])
        };
        let document = graph::to_json(&ast).unwrap();
        graph::verify_json(&ast, &document).unwrap();
        for (from, to) in [
            (schema, "semaprax.graph.v23"),
            (
                r#"{"kind":"field","field":"audit.leaf.payload"}"#,
                r#"{"kind":"field","field":"audit.leaf.marker"}"#,
            ),
        ] {
            let forged = document.replacen(from, to, 1);
            assert_ne!(forged, document, "{from}");
            assert_eq!(
                graph::verify_json(&ast, &forged).unwrap_err()[0].code,
                "SPX-G411"
            );
        }

        let g: Value = serde_json::from_str(&document).unwrap();
        assert_eq!(g["schema"], schema);
        let main = g["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|node| node["id"] == "app.main")
            .unwrap();
        let tasks = main["task_scopes"][0]["tasks"].as_array().unwrap();
        assert_eq!(tasks.len(), 5);
        let window = &tasks[0]["capture"]["source"];
        for task in &tasks[..3] {
            let capture = &task["capture"];
            assert_eq!(capture["mode"], "borrow");
            assert_eq!(capture["source"], *window);
            assert_eq!(capture["borrow_end"]["expression"], task["call"]);
            assert_eq!(capture["borrow_end"]["phase"], "after");
            // A reader takes no owner, so it orders no cleanup.
            assert!(capture["cleanup_order"].is_null());
        }
        for task in &tasks[3..] {
            assert!(task.get("capture").is_none());
        }

        // Every loan below a record root names the lent leaf, never a sibling.
        let steps = path
            .iter()
            .map(|field| json!({"kind": "field", "field": field}))
            .collect::<Vec<_>>();
        let loans = main["loans"]["loans"].as_array().unwrap();
        let projected = loans
            .iter()
            .map(|loan| &loan["origin"]["projections"])
            .filter(|steps| **steps != json!([]))
            .collect::<Vec<_>>();
        assert!(!projected.is_empty(), "{loans:?}");
        assert!(projected.iter().all(|found| **found == json!(steps)));

        // The captured window resolves to that leaf through one range.
        let program = hir::resolve(&ast).unwrap();
        hir::validate(&program).unwrap();
        let (_, origin) = program
            .declarations
            .byte_slice_provenances()
            .find(|(id, _)| *window == id.as_str())
            .unwrap();
        let fields = path
            .iter()
            .map(|field| hir::PlaceProjection::Field(hir::DeclarationId::new(*field)))
            .collect::<Vec<_>>();
        assert_eq!(origin.projections, fields);
        assert_eq!(origin.projected_type, hir::ResolvedType::Bytes);
        assert_eq!(origin.ranges.len(), 1);
    }
}

#[test]
fn record_reader_conflicts_with_a_move_of_the_lent_field() {
    const SIZE: &str = r#"
@id("task_captures.size")
fn size(input: own Bytes) -> i64
{
    let view = bytes_as_slice(input);
    i64_from_usize(byte_len(view))
}
"#;
    // Replace one of the first two readers with a task that takes `field`.
    let moving = |nested: bool, row: &str, field: &str| {
        let source = record_program(false, nested);
        let reader = format!("let {row} = sum(window);");
        assert_eq!(source.matches(&reader).count(), 1);
        source.replace(&reader, &format!("let {row} = size({field});")) + SIZE
    };
    for nested in [false, true] {
        for row in ["a", "b"] {
            let source = moving(nested, row, lent_field(nested));
            let argument = |row: &str| {
                let start = source.find(&format!("let {row} = ")).unwrap();
                start + source[start..].find('(').unwrap() + 1
            };
            let errors = hir::resolve(&parse(&source, "conflict.spx").unwrap()).unwrap_err();
            let error = errors
                .iter()
                .find(|error| {
                    error.code == "SPX-T399"
                        && error.span.is_some_and(|span| span.start == argument("b"))
                })
                .unwrap_or_else(|| panic!("{errors:?}\n{source}"));
            assert_eq!(
                error.shown_related().next().unwrap().span.start,
                argument("a")
            );
        }
    }
    // A retained sibling is a different owner, so only the lent path conflicts.
    for row in ["a", "b"] {
        for field in ["owner.right.payload", "owner.trailing"] {
            let source = moving(true, row, field);
            hir::resolve(&parse(&source, "sibling.spx").unwrap())
                .unwrap_or_else(|errors| panic!("{errors:?}\n{source}"));
        }
    }
}

#[cfg(unix)]
mod native {
    use super::super::{command_available, task_reader_workers::inject_entry, Fixture};
    use semaprax::{codegen, parse};

    // Only the emitted translation unit sees the wrappers. The child process
    // alarm bounds joins as well as the rendezvous inside the byte reads.
    const PROBE: &str = r#"#if defined(__linux__) && !defined(_GNU_SOURCE)
#define _GNU_SOURCE 1
#endif
#include <errno.h>
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#define SPX_NO_ENTRY_WRAPPER 1
// The scalar seed can finish before another thread claims the first
// reader. Keep the requested capacity equal to the reader count in that
// case, so an extra speculative start cannot change the probe's accounting.
#define SPX_TASK_WORKERS (OFFSET ? READERS : 4)
static atomic_int attempts, started, joined, allocations, released, arrived, completed;
static atomic_int first_failed, moves, later;
// One executable serves both startup modes. The entry sets this before any
// generated code runs.
static int PARTIAL;
static pthread_t probe_parent;
// The last thread start is denied in the partial mode. Two readers then share
// the caller and three share it with one helper.
#define THREADS (PARTIAL ? READERS - 2 : READERS - 1)
// Byte owners in allocation order. The lent buffer is always the first; a
// record adds its retained siblings after it.
static uint8_t *owners[OWNERS];
static _Thread_local uint32_t node;
static atomic_int reads[3];
static const uint8_t payload[] = {99,14,0,1,77};

static void *probe_malloc(size_t size, const char *caller) {
    void *p = malloc(size);
    if (!strcmp(caller, "spx_bytes_copy")) {
        int index = atomic_fetch_add(&allocations, 1);
        // Every owner exists before the first worker and before any release.
        if (!p || size != sizeof payload || index >= OWNERS || attempts || released) abort();
        for (int i = 0; i < index; ++i) if (owners[i] == p) abort();
        owners[index] = p;
    }
    return p;
}

static void probe_free(void *p, const char *caller) {
    if (!strcmp(caller, "spx_bytes_drop")) {
        // A carrier emptied by a transfer holds nothing to release.
        if (MOVED && !p) return;
        // Leaves leave in the exact reverse of their construction, each once,
        // at its original address and with its original contents.
        int index = atomic_fetch_add(&released, 1);
        if (index >= OWNERS) abort();
        int slot = OWNERS - 1 - index;
        if (MOVED) {
            // The callee releases what it received, so a scope with a transfer
            // fixes only that each live buffer leaves once. The transferred
            // one leaves after its call began, or with the caller when an
            // earlier reader failed.
            for (slot = 0; slot < OWNERS && owners[slot] != p; ++slot) {}
            if (slot == OWNERS || (slot == 1 && moves != !FAILING)) abort();
        }
        if (allocations != OWNERS || !p || p != owners[slot] || completed != READERS ||
            joined != started || started != THREADS ||
            memcmp(p, payload, sizeof payload)) abort();
        owners[slot] = NULL;
    } else if (p) {
        for (int i = 0; i < OWNERS; ++i) if (p == owners[i]) abort();
    }
    free(p);
}

static int probe_create(pthread_t *thread, const pthread_attr_t *attr,
                        void *(*start)(void *), void *data) {
    int attempt = atomic_fetch_add(&attempts, 1);
    if (PARTIAL && attempt >= READERS - 2) return EAGAIN;
    int error = pthread_create(thread, attr, start, data);
    if (!error) ++started;
    return error;
}

static int probe_join(pthread_t thread, void **result) {
    int error = pthread_join(thread, result);
    if (!error) ++joined;
    return error;
}

static void probe_read(const uint8_t *address) {
    if (node >= READERS || allocations != OWNERS || released || moves) abort();
    int index = atomic_fetch_add(&reads[node], 1);
    if (index >= 3 || address != owners[0] + 1 + index) abort();
    // Retained siblings, and a buffer awaiting its transfer, stay allocated
    // and unchanged while readers run.
    for (int i = 1; i < OWNERS; ++i)
        if (!owners[i] || memcmp(owners[i], payload, sizeof payload)) abort();
    if (index == 1) {
        ++arrived;
        // Hold each claimant between loads. With one denied start the last
        // reader must wait for an earlier one to finish.
        while (arrived < (PARTIAL ? READERS - 1 : READERS)) sched_yield();
        if (FAILING && node != 0)
            while (!first_failed) sched_yield();
    }
}

#if MOVED
// Entry of the owning callee. The transfer happens once, on the parent, after
// every reader has settled and every helper has joined, and it hands over the
// caller's second allocation untouched.
static __attribute__((unused)) void probe_move(const uint8_t *p, uint64_t len) {
    if (atomic_fetch_add(&moves, 1) || FAILING || released ||
        !pthread_equal(probe_parent, pthread_self()) ||
        p != owners[1] || len != sizeof payload || memcmp(p, payload, sizeof payload) ||
        completed != READERS || joined != started || started != THREADS) abort();
}

// Entry of a scalar row behind the transfer. It runs on the parent, after the
// owning callee returned successfully.
static __attribute__((unused)) void probe_later(void) {
    if (moves != 1 || FAILING || LATE == 1 ||
        !pthread_equal(probe_parent, pthread_self())) abort();
    ++later;
}
#endif

#define malloc(size) probe_malloc((size), __func__)
#define free(ptr) probe_free((ptr), __func__)
#define pthread_create probe_create
#define pthread_join probe_join
"#;

    const ENTRY: &str = r#"
int main(int argc, char **argv) {
    (void)argv;
    PARTIAL = argc > 1;
    probe_parent = pthread_self();
    alarm(15);
    struct spx_status_entry entry;
    struct spx_context ctx = {0};
    int64_t result = -1;
    if (!spx_context_init(&ctx, 1, &entry, 1, NULL, NULL, NULL)) return 1;
    spx_status_token status = spx_decl_6170702e6d61696e(&ctx, &result);
    if (FAILING || LATE != 0) {
        const struct spx_normalized_status *failure = spx_status_resolve(&ctx, status);
        if (!failure || strcmp(failure->domain_id, "semaprax.arithmetic.v1") ||
            failure->code != SPX_STATUS_ARITHMETIC_DIVISION_BY_ZERO || result != -1) return 2;
    } else if (status != SPX_STATUS_SUCCESS || result != RESULT) return 3;
    if (attempts != READERS - 1 || allocations != OWNERS || released != OWNERS ||
        arrived != READERS || reads[0] != (FAILING ? 2 : 3) || reads[1] != 3 ||
        reads[2] != (READERS > 2 ? 3 : 0)) return 4;
    for (int i = 0; i < OWNERS; ++i) if (owners[i]) return 5;
    if (started != THREADS || joined != started || completed != READERS) return 6;
    // A reader failure leaves the transfer and every later row unexecuted.
    if (moves != (MOVED && !FAILING) || later != LATER) return 7;
    return 0;
}
"#;

    /// Build `source` once and run it under each startup mode. `owners` is the
    /// exact number of byte buffers its caller allocates and retains.
    fn probe(source: &str, owners: usize, failing: bool, partial_modes: &[bool]) {
        probe_scope(source, owners, failing, None, partial_modes);
    }

    /// `probe` for three readers, or with `moved` for a `prefix_program`: two
    /// readers, then one transfer of the caller's second buffer with that late
    /// failure mode. `owners` then counts the transferred buffer too.
    fn probe_scope(
        source: &str,
        owners: usize,
        failing: bool,
        moved: Option<u8>,
        partial_modes: &[bool],
    ) {
        if !command_available("clang") {
            return;
        }
        let late = moved.unwrap_or(0);
        let offset = usize::from(source.contains("@id(\"task_captures.seed\")"));
        let (readers, result) = if moved.is_some() { (2, 35) } else { (3, 45) };
        // Rows behind the transfer that start: both additions, or only the
        // first when the last row divides by zero.
        let later = match (moved, failing) {
            (Some(0), false) => 2,
            (Some(2), false) => 1,
            _ => 0,
        };
        let mut c = codegen::emit_c(&parse(source, "shared-owner.spx").unwrap()).unwrap();
        if moved.is_some() {
            inject_entry(
                &mut c,
                "task_captures.size",
                "probe_move(spx_param_0.ptr, spx_param_0.len);",
            );
            inject_entry(&mut c, "task_captures.add", "probe_later();");
        }
        assert_eq!(c.matches("spx_status = spx_task_dispatch(").count(), 1);
        let call = "spx_status_token status = invocation->call(&child, index, invocation->frame);";
        assert_eq!(c.matches(call).count(), 1);
        let c = c.replace(
            call,
            &format!(
                r#"node = index < OFFSET ? UINT32_MAX : index - OFFSET;
    {call}
    if (index >= OFFSET && index < READERS + OFFSET) {{
        unsigned slot = index - OFFSET;
        if (FAILING && slot < 2) {{
            const struct spx_normalized_status *failure = spx_status_resolve(&child, status);
            if (!failure || failure->code != (slot ? SPX_STATUS_ARITHMETIC_ADD_OVERFLOW
                                                   : SPX_STATUS_ARITHMETIC_DIVISION_BY_ZERO)) abort();
            if (!slot) first_failed = 1;
        }} else if (status != SPX_STATUS_SUCCESS) abort();
        ++completed;
    }} else if (index < OFFSET) {{
        if (status != SPX_STATUS_SUCCESS) abort();
    }} else if (FAILING || MOVED) abort();"#
            ),
        );
        // Only the readers ahead of a transfer may reach the queue.
        let mut instrumented = format!(
            "#define FAILING {}\n#define OWNERS {owners}\n#define READERS {readers}\n\
             #define MOVED {}\n#define LATE {late}\n#define LATER {later}\n\
             #define RESULT {result}\n#define OFFSET {offset}\n{PROBE}",
            u8::from(failing),
            u8::from(moved.is_some())
        );
        // Observe the actual byte_get payload load, including its index.
        let mut loads = 0;
        for line in c.lines() {
            if line.contains(".spx_payload.") && line.contains(").ptr[") {
                let (_, rhs) = line.split_once(" = ").unwrap();
                let load = rhs.strip_suffix(';').unwrap();
                instrumented.push_str(&format!("probe_read(&{load});\n"));
                loads += 1;
            }
            instrumented.push_str(line);
            instrumented.push('\n');
        }
        // One load per reader function: each failing fold, or the shared `sum`.
        assert_eq!(loads, if failing { readers } else { 1 });
        instrumented.push_str(ENTRY);
        let fixture = Fixture::new(source);
        let exe = fixture.root.join("shared-owner");
        codegen::compile_native_executable(&instrumented, &exe).unwrap();
        let outputs = partial_modes
            .iter()
            .map(|partial| {
                let mut command = std::process::Command::new(&exe);
                if *partial {
                    command.arg("partial");
                }
                (*partial, command.output().unwrap())
            })
            .collect::<Vec<_>>();
        std::fs::remove_file(exe).unwrap();
        fixture.cleanup();
        for (partial, output) in outputs {
            assert!(
                output.status.success(),
                "owners={owners} failing={failing} moved={moved:?} partial={partial} {output:?}"
            );
        }
    }

    /// Two readers overlap on the lent buffer before the caller hands a second
    /// buffer to `size` (#4216). A denied thread start runs both on the caller.
    /// A nested `Envelope` lends its left payload, transfers its right one and
    /// retains the trailing buffer.
    #[test]
    fn reader_prefix_joins_before_the_transfer_and_releases_once() {
        for (nested, owners) in [(false, 2), (true, 3)] {
            probe_scope(
                &super::prefix_program(false, 0, nested),
                owners,
                false,
                Some(0),
                &[false, true],
            );
        }
    }

    /// The first reader divides by zero while the second is still reading. The
    /// later overflow cannot replace it, the transfer never starts and the
    /// caller releases every buffer, including the one it did not hand over.
    #[test]
    fn reader_prefix_failure_keeps_the_untransferred_owner_with_the_caller() {
        for (nested, owners) in [(false, 2), (true, 3)] {
            probe_scope(
                &super::prefix_program(true, 0, nested),
                owners,
                true,
                Some(0),
                &[false],
            );
        }
    }

    /// Both readers succeed. The division by zero happens inside the owning
    /// callee, or in the last row after that callee returned. Either way the
    /// transferred buffer is not returned to the caller or released twice.
    #[test]
    fn failure_at_or_after_the_transfer_releases_each_buffer_once() {
        for late in [1, 2] {
            for (nested, owners) in [(false, 2), (true, 3)] {
                probe_scope(
                    &super::prefix_program(false, late, nested),
                    owners,
                    false,
                    Some(late),
                    &[false, true],
                );
            }
        }
    }

    /// One reader ahead of the transfer, or readers only behind it, leave the
    /// whole scope on the caller.
    #[test]
    fn single_reader_and_move_first_scopes_keep_the_serial_route() {
        let prefix = super::prefix_program(false, 0, false);
        let single = prefix.replace("let b = sum(window);", "let b = add(a, a);");
        let first = prefix
            .replace("let a = sum(window);", "let a = size(moved);")
            .replace("let c = size(moved);", "let c = sum(window);");
        for source in [single, first] {
            assert_ne!(source, prefix);
            let c = codegen::emit_c(&parse(&source, "serial-prefix.spx").unwrap()).unwrap();
            assert!(!c.contains("spx_status = spx_task_dispatch("), "{source}");
        }
    }

    #[test]
    fn oversized_owned_window_keeps_the_serial_route() {
        if !command_available("clang") {
            return;
        }
        let source = super::program(false)
            .replace("let input = [99u8, 14u8, 0u8, 1u8, 77u8];", "")
            .replace(
                "bytes_copy(array_as_slice(input))",
                "bytes_zeroed(65537usize)",
            )
            .replace("1usize, 4usize", "0usize, 65537usize");
        let c = codegen::emit_c(&parse(&source, "oversize.spx").unwrap()).unwrap();
        let dispatch = "spx_status = spx_task_dispatch(";
        assert_eq!(c.matches(dispatch).count(), 1);
        assert!(c.contains("spx_status = spx_task_serial("));
        let c = c.replace(dispatch, "abort(); spx_status = spx_task_dispatch(");
        let fixture = Fixture::new(&source);
        let exe = fixture.root.join("oversize-owner");
        codegen::compile_native_executable(&c, &exe).unwrap();
        let output = std::process::Command::new(&exe).output().unwrap();
        std::fs::remove_file(exe).unwrap();
        fixture.cleanup();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, b"0\n");
    }

    #[test]
    fn seeded_readers_join_and_release_after_full_partial_or_denied_startup() {
        for first in [false, true] {
            // Three readers prove partial startup; two before a transfer also
            // exercise denial of the sole helper and the caller-only fallback.
            probe(
                &super::seeded_program(false, false, first),
                1,
                false,
                &[false, true],
            );
            probe(
                &super::seeded_program(true, false, first),
                1,
                true,
                &[false],
            );
            probe_scope(
                &super::seeded_program(false, true, first),
                2,
                false,
                Some(0),
                &[false, true],
            );
            probe_scope(
                &super::seeded_program(true, true, first),
                2,
                true,
                Some(0),
                &[false],
            );
        }
    }

    #[test]
    fn owner_released_once_after_all_joins() {
        probe(&super::program(false), 1, false, &[false, true]);
        probe(&super::program(true), 1, true, &[false]);
    }

    /// A flat `Leaf` retains one buffer and a nested `Envelope` three (#4211).
    /// The view borrows the first. Each program is compiled once per outcome.
    #[test]
    fn record_owners_released_once_in_reverse_after_all_joins() {
        for (nested, owners) in [(false, 1), (true, 3)] {
            probe(
                &super::record_program(false, nested),
                owners,
                false,
                &[false, true],
            );
            probe(&super::record_program(true, nested), owners, true, &[false]);
        }
    }
}
