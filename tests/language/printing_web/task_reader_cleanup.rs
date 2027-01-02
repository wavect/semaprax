//! Native physical lifetime of one owned buffer lent to concurrent readers (#4186).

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

#[test]
fn shared_owner_results_and_first_failure_agree() {
    super::default_prints(&program(false), 45, "");
    super::default_fails(
        &program(true),
        super::ARITHMETIC,
        "semaprax.arithmetic.v1 4",
    );
}

#[cfg(unix)]
mod native {
    use super::super::{command_available, Fixture};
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
#define SPX_TASK_WORKERS 4
static atomic_int attempts, started, joined, allocations, released, arrived, completed;
static atomic_int first_failed;
static uint8_t *owner;
static _Thread_local uint32_t node;
static atomic_int reads[3];
static const uint8_t payload[] = {99,14,0,1,77};

static void *probe_malloc(size_t size, const char *caller) {
    void *p = malloc(size);
    if (!strcmp(caller, "spx_bytes_copy")) {
        if (!p || size != sizeof payload || atomic_fetch_add(&allocations, 1)) abort();
        owner = p;
    }
    return p;
}

static void probe_free(void *p, const char *caller) {
    if (!strcmp(caller, "spx_bytes_drop")) {
        if (atomic_fetch_add(&released, 1) || p != owner || completed != 3 ||
            joined != started || started != (PARTIAL ? 1 : 2) ||
            memcmp(p, payload, sizeof payload)) abort();
        owner = NULL;
    } else if (p && p == owner) abort();
    free(p);
}

static int probe_create(pthread_t *thread, const pthread_attr_t *attr,
                        void *(*start)(void *), void *data) {
    int attempt = atomic_fetch_add(&attempts, 1);
    if (PARTIAL && attempt) return EAGAIN;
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
    if (node >= 3 || allocations != 1 || released) abort();
    int index = atomic_fetch_add(&reads[node], 1);
    if (index >= 3 || address != owner + 1 + index) abort();
    if (index == 1) {
        ++arrived;
        // Hold each claimant between loads. With one denied start the third
        // reader must wait for one of the first two to finish.
        while (arrived < (PARTIAL ? 2 : 3)) sched_yield();
        if (FAILING && node != 0)
            while (!first_failed) sched_yield();
    }
}

#define malloc(size) probe_malloc((size), __func__)
#define free(ptr) probe_free((ptr), __func__)
#define pthread_create probe_create
#define pthread_join probe_join
"#;

    const ENTRY: &str = r#"
int main(void) {
    alarm(15);
    struct spx_status_entry entry;
    struct spx_context ctx = {0};
    int64_t result = -1;
    if (!spx_context_init(&ctx, 1, &entry, 1, NULL, NULL, NULL)) return 1;
    spx_status_token status = spx_decl_6170702e6d61696e(&ctx, &result);
    if (FAILING) {
        const struct spx_normalized_status *failure = spx_status_resolve(&ctx, status);
        if (!failure || strcmp(failure->domain_id, "semaprax.arithmetic.v1") ||
            failure->code != SPX_STATUS_ARITHMETIC_DIVISION_BY_ZERO || result != -1) return 2;
    } else if (status != SPX_STATUS_SUCCESS || result != 45) return 3;
    if (attempts != 2 || allocations != 1 || released != 1 || arrived != 3 ||
        reads[0] != (FAILING ? 2 : 3) || reads[1] != 3 || reads[2] != 3) return 4;
    return 0;
}
"#;

    fn check(failing: bool, partial: bool) {
        if !command_available("clang") {
            return;
        }
        let source = super::program(failing);
        let c = codegen::emit_c(&parse(&source, "shared-owner.spx").unwrap()).unwrap();
        assert_eq!(c.matches("spx_status = spx_task_dispatch(").count(), 1);
        let call = "spx_status_token status = invocation->call(&child, index, invocation->frame);";
        assert_eq!(c.matches(call).count(), 1);
        let c = c.replace(
            call,
            &format!(
                r#"node = index;
    {call}
    if (index < 3) {{
        if (FAILING && index < 2) {{
            const struct spx_normalized_status *failure = spx_status_resolve(&child, status);
            if (!failure || failure->code != (index ? SPX_STATUS_ARITHMETIC_ADD_OVERFLOW
                                                   : SPX_STATUS_ARITHMETIC_DIVISION_BY_ZERO)) abort();
            if (!index) first_failed = 1;
        }} else if (status != SPX_STATUS_SUCCESS) abort();
        ++completed;
    }} else if (FAILING) abort();"#
            ),
        );
        let mut instrumented = format!(
            "#define FAILING {}\n#define PARTIAL {}\n{PROBE}",
            u8::from(failing),
            u8::from(partial)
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
        assert_eq!(loads, if failing { 3 } else { 1 });
        instrumented.push_str(ENTRY);
        let fixture = Fixture::new(&source);
        let exe = fixture.root.join("shared-owner");
        codegen::compile_native_executable(&instrumented, &exe).unwrap();
        let output = std::process::Command::new(&exe).output().unwrap();
        std::fs::remove_file(exe).unwrap();
        fixture.cleanup();
        assert!(
            output.status.success(),
            "failing={failing} partial={partial} {output:?}"
        );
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
    fn owner_released_once_after_all_joins() {
        check(false, false);
        check(false, true);
        check(true, false);
    }
}
