//! A value for which the host has no memory ends the call with a status.
//! Every allocation of a run fails once, and each such run frees all it holds.

use crate::backend::Binary;
use crate::backend_tools::command_available;
use crate::long_writes::COUNTER;
use crate::runtime_limits::resolve;
use semaprax::codegen;

const STATUS: &str = "semaprax.allocation.v1/1";

/// Every constructor, with owners in a loop, a branch, a record, a callee and
/// an argument that waits for the next one.
const SOURCE: &str = r#"module app.main;

@id("app.pair")
record Pair {
    @id("app.pair.left") left: string,
    @id("app.pair.right") right: string,
}

@id("app.join")
fn join(left: string, right: string) -> string
{
    let mark = "-";
    left + mark + right
}

@id("app.pick")
fn pick(n: i64) -> string
{
    let kept = "kept";
    if n > 1 {
        let inner = string_from_i64(n);
        string_concat(inner, kept)
    } else {
        kept
    }
}

@id("main")
fn main() -> i64
{
    let mut text = "  start";
    for i in 0..3 {
EXIT        let part = string_from_i64(i);
        text += part;
        0
    }
    let copy = text;
    let trimmed = string_trim(copy);
    let head = string_slice(trimmed, 0, 3);
    let view = string_as_str(trimmed);
    let same = string_from_str(view);
    let pair = Pair { left: join(pick(1), pick(2)), right: string_from_char('x') };
    let size = string_from_usize(7usize);
    let all = join(head + same, size);
    string_len(all) + string_len(pair.left) + string_len(pair.right)
}
"#;

/// `COUNTER` with a `malloc` that fails the allocation number `SPX_TEST_FAIL`.
fn failing_counter() -> String {
    let allocate = "void *found = malloc(size);";
    assert!(COUNTER.contains(allocate));
    counter_with_failure_index().replace(
        allocate,
        "if (spx_test_left && --spx_test_left == 0) return NULL; void *found = malloc(size);",
    )
}

fn counter_with_failure_index() -> String {
    let start = "atexit(spx_test_report);";
    assert!(COUNTER.contains(start));
    let counter = COUNTER.replace(
        start,
        r#"atexit(spx_test_report);
#ifdef _MSC_VER
char at[32];
size_t length = 0;
if (getenv_s(&length, at, sizeof at, "SPX_TEST_FAIL") == 0 && length) spx_test_left = atol(at);
#else
const char *at = getenv("SPX_TEST_FAIL");
if (at) spx_test_left = atol(at);
#endif
"#,
    );
    counter.replace(
        "static long spx_test_live;",
        "static long spx_test_live, spx_test_left;",
    )
}

#[test]
fn a_string_without_memory_ends_with_a_status_and_frees_every_owner() {
    if !command_available("clang") {
        return;
    }
    // An early `continue` selects the exact cleanup routes.
    let skip = "        if i == 1 { continue; } else { }\n";
    every_failed_allocation_is_reported("text_memory", &SOURCE.replace("EXIT", ""));
    every_failed_allocation_is_reported("text_memory_exact", &SOURCE.replace("EXIT", skip));
}

/// Exercise the doubling loop from #2993 with a bounded 256-byte result.
/// Refuse each real request in turn instead of exhausting the host.
#[test]
fn a_doubling_text_reports_each_failed_request_and_releases_the_old_text() {
    if !command_available("clang") {
        return;
    }
    let source = r#"module app.main;
@id("main") fn main() -> i64 {
    let mut text = "x";
    for i in 0..8 {
        let twin = string_from_str(string_as_str(text));
        text += twin;
    }
    string_len(text)
}
"#;
    every_failed_allocation_is_reported("text_memory_doubling", source);
}

/// Maps, sets and `Bytes`, whose storage and copies need memory too.
const COLLECTIONS: &str = include_str!("text_memory/collections.spx");

#[test]
fn a_collection_or_bytes_without_memory_ends_with_the_same_status() {
    if !command_available("clang") {
        return;
    }
    let skip = COLLECTIONS.replace("// EXIT", "if i == 1 { continue; } else { }");
    every_failed_allocation_is_reported("collection_memory", COLLECTIONS);
    every_failed_allocation_is_reported("collection_memory_exact", &skip);
}

/// The first 256 even keys fill the single ring. An interior odd key
/// requires both directory arrays and a second ring for the split. Count
/// only those requests for injection, but keep the ledger for every owner.
#[test]
fn a_failed_map_chunk_split_releases_the_directory_and_owned_values() {
    if !command_available("clang") {
        return;
    }
    let source = r#"module app.main;
@id("main") fn main() -> i64 {
    let mut held = map_new<i64, string>(257usize);
    for i in 0..256 {
        held = map_set<i64, string>(held, i * 2, "kept");
    }
    held = map_set<i64, string>(held, 255, "split");
    string_len(map_get_or<i64, string>(held, 255, ""))
}
"#;
    let c = codegen::emit_hir_c(&resolve(source)).unwrap();
    let chunks = include_str!("../../src/codegen/native_emit/map_chunks.c");
    assert_eq!(c.matches(chunks).count(), 1);
    let observed = chunks.replace("malloc(", "spx_test_chunk_malloc(");
    let probe = r#"
static void *spx_test_chunk_malloc(size_t size) {
    if (spx_test_live < 256) abort();
    if (spx_test_left && --spx_test_left == 0) return NULL;
    return malloc(size);
}
"#;
    let program = format!(
        "{}{probe}{}",
        counter_with_failure_index(),
        c.replace(chunks, &observed)
    );
    for optimization in ["-O0", "-O2"] {
        let binary = Binary::program("map_chunk_memory", &program, Some(optimization));
        for at in 1..=4 {
            let out = binary
                .command()
                .env("SPX_TEST_FAIL", at.to_string())
                .output()
                .unwrap();
            let stderr = String::from_utf8_lossy(&out.stderr);
            let report = crate::long_writes::without_live_report(&stderr)
                .unwrap_or_else(|| panic!("{optimization} {at}: {out:?}"));
            if at == 4 {
                assert!(out.status.success(), "{out:?}");
                assert!(report.is_empty(), "{out:?}");
                assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "5");
            } else {
                assert_eq!(out.status.code(), Some(73), "{out:?}");
                assert!(report.contains(STATUS), "{out:?}");
                assert!(out.stdout.is_empty(), "{out:?}");
            }
        }
    }
}

/// The vectors of this plan contradict each other, so its points share no exit.
#[test]
fn a_function_without_a_common_release_order_frees_every_owner_too() {
    if !command_available("clang") {
        return;
    }
    let c = every_failed_allocation_is_reported("text_memory_opposing", OPPOSING);
    assert!(c.contains("== NULL) { spx_status = spx_string_memory_failure_v1(spx_ctx); {"));
}

const OPPOSING: &str =
    include_str!("../../src/cleanup_plan/unplanned_release/opposing_variants.spx");

fn every_failed_allocation_is_reported(label: &str, source: &str) -> String {
    let c = codegen::emit_hir_c(&resolve(source)).unwrap();
    assert!(!c.contains("allocation failed"), "{label}");
    let binary = Binary::program(label, &format!("{}{c}", failing_counter()), Some("-O0"));
    let mut failed = 0;
    for at in 1..600 {
        let out = binary
            .command()
            .env("SPX_TEST_FAIL", at.to_string())
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&out.stderr);
        assert!(
            crate::long_writes::without_live_report(&stderr).is_some(),
            "{label} {at}: {out:?}"
        );
        if out.status.code() == Some(0) {
            break;
        }
        assert_eq!(out.status.code(), Some(73), "{label} {at}: {stderr}");
        assert!(stderr.contains(STATUS), "{label} {at}: {stderr}");
        assert!(out.stdout.is_empty(), "{label} {at}: {out:?}");
        failed = at;
    }
    assert!((8..599).contains(&failed), "{label}: {failed}");
    c
}

/// All points of a function share one exit, so a long function stays small.
#[test]
fn string_constructors_share_the_exit_for_missing_memory() {
    let lets = (0..300)
        .map(|at| format!("    let t{at} = \"{at}\";\n"))
        .collect::<String>();
    let source = format!(
        "module app.main;\n\n@id(\"main\")\nfn main() -> i64\n{{\n{lets}    string_len(t0)\n}}\n"
    );
    let c = codegen::emit_hir_c(&resolve(&source)).unwrap();
    assert_eq!(c.matches("spx_text_memory: ;").count(), 1);
    assert_eq!(c.matches("goto spx_text_memory;").count(), 300);
}

/// A streaming command with owners in a loop that ends an iteration early, in a
/// callee, and beside a `Bytes` that lives to the end.
const STREAM: &str = r#"module test.stream_memory;
permit { process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }

@id("mem.join")
fn join(left: string, right: string) -> string
{
    let mark = "-";
    left + mark + right
}

@id("mem.run")
fn run() -> i64
    uses { process.stdin.read, process.stdout.write }
{
    let mut reader = stdin_stream_open();
    while !stdin_stream_eof(reader) {
        reader = stdin_stream_next(reader);
        0
    }
    let kept = bytes_zeroed(16usize);
    let mut text = "start";
    for i in 0..3 {
        if i == 1 { continue; } else { }
        let part = string_from_i64(i);
        text += part;
    }
    let all = join(text, string_from_i64(7));
    let view = string_as_str(all);
    let copy = bytes_copy(str_as_bytes(view));
    let written = stdout_write(bytes_as_slice(copy));
    0
}
@id("main") fn main() -> i64 { 0 }
"#;

/// A Project command that reads standard input as a stream of text or data:
/// every allocation of a run fails once. The two of the process adapter leave
/// the sentence alone; each of the program names the allocation status below
/// it. No run ends the process early, and each frees all it holds.
#[test]
fn a_stream_command_without_memory_names_the_status_and_frees_every_owner() {
    if !command_available("clang") {
        return;
    }
    const SENTENCE: &str = "SEMAPRAX language command failed\n";
    let named = format!("{SENTENCE}  language status semaprax.status.v1/{STATUS}\n");
    type Emit = fn(
        &semaprax::hir::ResolvedProgram,
        &str,
    ) -> Result<String, semaprax::diagnostic::Diagnostic>;
    let profiles: [(&str, Emit); 2] = [
        (
            "stream_text_memory",
            codegen::emit_hir_c_with_stdin_stream_text,
        ),
        (
            "stream_data_memory",
            codegen::emit_hir_c_with_stdin_stream_data,
        ),
    ];
    for (label, emit) in profiles {
        let c = emit(&resolve(STREAM), "mem.run").unwrap();
        // No allocator and no site of this program ends the process.
        assert!(!c.contains("allocation failed"), "{label}");
        let binary = Binary::program(label, &format!("{}{c}", failing_counter()), Some("-O0"));
        let (mut adapter, mut program) = (0, 0);
        for at in 1..600 {
            let mut command = binary.command();
            command.env("SPX_TEST_FAIL", at.to_string());
            let (out, written) = crate::piped_command::run(&mut command, b"abc");
            let _ = written;
            let stderr = String::from_utf8_lossy(&out.stderr);
            let sent = crate::long_writes::without_live_report(&stderr)
                .unwrap_or_else(|| panic!("{label} {at}: {out:?}"));
            if out.status.code() == Some(0) {
                assert_eq!(out.stdout, b"start02-7", "{label} {at}");
                assert!(sent.is_empty(), "{label} {at}: {stderr}");
                break;
            }
            assert_eq!(out.status.code(), Some(2), "{label} {at}: {stderr}");
            assert!(out.stdout.is_empty(), "{label} {at}: {out:?}");
            if sent == SENTENCE {
                adapter += 1;
            } else {
                assert_eq!(sent, named, "{label} {at}");
                program += 1;
            }
        }
        assert_eq!(adapter, 2, "{label}");
        assert!((8..597).contains(&program), "{label}: {program}");
    }
}
