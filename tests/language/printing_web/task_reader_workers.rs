//! Shared byte readers on the native queue: overlap, pointer identity and the
//! schedules without a second thread (#4146).
#![cfg(unix)]
use super::{command_available, Fixture};
use semaprax::{codegen, parse};

const SOURCE: &str = include_str!("../../../examples/task-captures.spx");

// Test-only C instrumentation. With workers, both readers must enter before
// either continues, and a timed wait turns serial execution into a bounded
// failure. In the other modes both readers must run on the caller's thread.
const PROBE: &str = r#"#if defined(__linux__) && !defined(_GNU_SOURCE)
#define _GNU_SOURCE 1
#endif
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <time.h>
#include <unistd.h>
static pthread_mutex_t probe_mutex = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t probe_cond = PTHREAD_COND_INITIALIZER;
static pthread_t probe_caller;
static const uint8_t *probe_root;
static uint64_t probe_length;
static int probe_entered;
static atomic_int probe_roots, probe_left, probe_right, probe_adds;
static atomic_int probe_attempts, probe_created, probe_joined;
static int probe_create(pthread_t *thread, const pthread_attr_t *attributes,
                        void *(*start)(void *), void *argument) {
    atomic_fetch_add(&probe_attempts, 1);
    if (PROBE_MODE == PROBE_DENIED) return 11;
    int error = pthread_create(thread, attributes, start, argument);
    if (!error) atomic_fetch_add(&probe_created, 1);
    return error;
}
static int probe_join(pthread_t thread, void **result) {
    int error = pthread_join(thread, result);
    if (!error) atomic_fetch_add(&probe_joined, 1);
    return error;
}
#define pthread_create probe_create
#define pthread_join probe_join
static void probe_split(const uint8_t *ptr, uint64_t len) {
    if (atomic_fetch_add(&probe_roots, 1) || !ptr || len != 4) abort();
    probe_root = ptr;
    probe_length = len;
    probe_caller = pthread_self();
}
static void probe_reader(const uint8_t *ptr, uint64_t len) {
    uint64_t middle = probe_length / 2;
    if (atomic_load(&probe_roots) != 1 || len != middle) abort();
    if (ptr == probe_root) atomic_fetch_add(&probe_left, 1);
    else if (ptr == probe_root + middle) atomic_fetch_add(&probe_right, 1);
    else abort();
    if (PROBE_MODE != PROBE_WORKERS && !pthread_equal(probe_caller, pthread_self())) abort();
    struct timespec deadline;
    if (clock_gettime(CLOCK_REALTIME, &deadline)) abort();
    deadline.tv_sec += 5;
    if (pthread_mutex_lock(&probe_mutex)) abort();
    ++probe_entered;
    if (pthread_cond_broadcast(&probe_cond)) abort();
    while (PROBE_MODE == PROBE_WORKERS && probe_entered < 2)
        if (pthread_cond_timedwait(&probe_cond, &probe_mutex, &deadline)) abort();
    if (pthread_mutex_unlock(&probe_mutex)) abort();
}
static void probe_report(void) {
    int attempts = atomic_load(&probe_attempts), created = atomic_load(&probe_created);
    if (atomic_load(&probe_roots) != 1 || probe_entered != 2 ||
        atomic_load(&probe_left) != PROBE_LEFT ||
        atomic_load(&probe_right) != 2 - PROBE_LEFT ||
        atomic_load(&probe_adds) != 2 || atomic_load(&probe_joined) != created) abort();
    if (PROBE_MODE == PROBE_WORKERS ? created < 1 : created != 0) abort();
    if (PROBE_MODE == PROBE_SINGLE && attempts != 0) abort();
    if (PROBE_MODE == PROBE_DENIED && attempts != 1) abort();
}
"#;

#[derive(Clone, Copy)]
enum Mode {
    Workers,
    Single,
    Denied,
}

pub(super) fn inject_entry(c: &mut String, id: &str, body: &str) {
    let hex: String = id.as_bytes().iter().map(|b| format!("{b:02x}")).collect();
    let symbol = format!("spx_decl_{hex}(");
    let suffix = "int64_t *spx_result_out) {";
    let offset = c
        .match_indices(&symbol)
        .find_map(|(start, _)| {
            let tail = &c[start..];
            let body = tail.find(suffix)?;
            (body < tail.find(';')?).then_some(start + body + suffix.len())
        })
        .expect("function definition in emitted C");
    c.insert_str(offset, &format!("\n    {body}\n"));
}

/// Run `source` with probes. `left` of its two readers take the first half.
fn check(source: &str, left: usize, mode: Mode) {
    if !command_available("clang") {
        return;
    }
    let mut c = codegen::emit_c(&parse(source, "task-readers.spx").unwrap()).unwrap();
    assert!(c.contains("#define SPX_SCOPED_WORKER 1\n"));
    // The owned scope in this example stays serial, so this is the reader scope.
    assert_eq!(c.matches("spx_status = spx_task_dispatch(").count(), 1);
    inject_entry(
        &mut c,
        "task_captures.split_sum",
        "probe_split(spx_param_0.ptr, spx_param_0.len);",
    );
    inject_entry(
        &mut c,
        "task_captures.sum",
        "probe_reader(spx_param_0.ptr, spx_param_0.len);",
    );
    // Both scopes of the example end in `add`, the first one after the readers.
    inject_entry(
        &mut c,
        "task_captures.add",
        "if (atomic_load(&probe_left) + atomic_load(&probe_right) != 2) abort();\n    atomic_fetch_add(&probe_adds, 1);",
    );
    assert_eq!(c.matches("int main(void) {").count(), 1);
    c = c.replace(
        "int main(void) {",
        "int main(void) { alarm(15); if (atexit(probe_report)) abort();",
    );
    let (mode, workers) = match mode {
        Mode::Workers => ("PROBE_WORKERS", 4),
        Mode::Single => ("PROBE_SINGLE", 1),
        Mode::Denied => ("PROBE_DENIED", 4),
    };
    let settings = format!(
        "#define PROBE_WORKERS 0\n#define PROBE_SINGLE 1\n#define PROBE_DENIED 2\n\
         #define PROBE_MODE {mode}\n#define PROBE_LEFT {left}\n#define SPX_TASK_WORKERS {workers}\n"
    );
    let fixture = Fixture::new(source);
    let exe = fixture.root.join("task-readers");
    codegen::compile_native_executable(&format!("{settings}{PROBE}{c}"), &exe).unwrap();
    let output = std::process::Command::new(&exe).output().unwrap();
    std::fs::remove_file(exe).unwrap();
    fixture.cleanup();
    assert!(output.status.success(), "{mode} {left}: {output:?}");
    assert_eq!(output.stdout, b"42\n", "{mode} {left}");
    assert!(output.stderr.is_empty(), "{mode} {left}: {output:?}");
}

/// Both readers take the same view. Each half of the input sums to 21.
fn repeated() -> String {
    let source = SOURCE.replace("sum(right)", "sum(left)");
    assert_ne!(source, SOURCE);
    source
}

#[test]
fn shared_readers_overlap_on_the_original_bytes_and_join() {
    check(SOURCE, 1, Mode::Workers);
    check(&repeated(), 2, Mode::Workers);
}

#[test]
fn one_worker_runs_each_shared_reader_once_on_the_caller() {
    check(SOURCE, 1, Mode::Single);
    check(&repeated(), 2, Mode::Single);
}

#[test]
fn denied_worker_start_runs_each_shared_reader_once_on_the_caller() {
    check(SOURCE, 1, Mode::Denied);
    check(&repeated(), 2, Mode::Denied);
}
