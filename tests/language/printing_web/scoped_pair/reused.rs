//! Failure selection and settlement on a reused native worker (#3501).
#![cfg(unix)]

use super::super::{command_available, Fixture};
use super::DISPATCH_PROBE;
use semaprax::{codegen, parse};
use std::path::Path;
use std::process::Command;

#[test]
fn reused_worker_drains_right_failure_before_publishing_the_first_failure() {
    if !command_available("clang") {
        return;
    }
    let source = r#"module app.main;

@id("pair.divide")
fn divide(x: i64) -> i64 { 12 / x }

@id("pair.next")
fn next(x: i64) -> i64 requires x > 1 { x }

@id("pair.walk")
fn walk(x: i64, y: i64) -> i64 {
    let a = parallel(divide(2), next(5));
    let b = parallel(divide(4), next(3));
    let c = parallel(divide(x), next(y));
    a.left + a.right + b.left + b.right + c.left + c.right
}

@id("main")
fn main() -> i64 { walk(6, 1) }
"#;
    let program = parse(source, Path::new("reused.spx")).unwrap();
    let c = codegen::emit_c(&program).unwrap();
    let walk = "int64_t spx_param_0, int64_t spx_param_1, int64_t *spx_result_out) {";
    let leaf = "int64_t spx_param_0, int64_t *spx_result_out) {";
    let returned = "job->input, &job->result);";
    let publish = "if (status != SPX_STATUS_SUCCESS) return spx_public_failure";
    for site in [walk, returned, publish, "int main(void) {"] {
        assert_eq!(c.matches(site).count(), 1, "{site}");
    }
    assert_eq!(c.matches(leaf).count(), 2);

    // Left inputs are even, right inputs odd. Count returns separately from
    // entries. The failing call must be the second return on its thread.
    let probe = r#"
static _Thread_local int jobs;
static atomic_int completed;
static void returned_from_right(int input, int failed) {
    int index = atomic_fetch_add(&completed, 1);
    if (input != 5 - 2 * index || failed != (input == 1)) abort();
    if (++jobs != (input == 1 ? 2 : 1)) abort();
}
"#;
    let instrumented = c
        .replace(
            walk,
            &format!("{walk} if (getenv(\"PAIR_BOTH\")[0] == '1') spx_param_0 = 0;"),
        )
        .replace(
            leaf,
            &format!(
                "{leaf} atomic_fetch_add(spx_param_0 % 2 ? &right_entries : &left_entries, 1);"
            ),
        )
        .replace(
            returned,
            &format!(
                "{returned} returned_from_right(job->input, job->status != SPX_STATUS_SUCCESS);"
            ),
        )
        .replace("pthread_create(", "create_probe(")
        .replace("pthread_join(", "join_probe(")
        .replace("int main(void) {", "int main(void) { alarm(15);")
        .replace(
            publish,
            &format!("if (atomic_load(&completed) != 3) abort(); report(); {publish}"),
        );
    let fixture = Fixture::new(source);
    let exe = fixture.root.join("pair-reused");
    codegen::compile_native_executable(&format!("{DISPATCH_PROBE}{probe}{instrumented}"), &exe)
        .unwrap();
    let right =
        "SEMAPRAX contract failure\n  contract: requires x > 1 in pair.next\n  arguments: x = 1\n";
    let left = "SEMAPRAX checked arithmetic failure: invalid division\n";
    for (both, status, diagnostic) in [("0", 70, right), ("1", 71, left)] {
        let out = Command::new(&exe)
            .env("PAIR_MODE", "W")
            .env("PAIR_BOTH", both)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(status), "{both} {out:?}");
        assert!(out.stdout.is_empty());
        assert_eq!(
            out.stderr,
            format!("dispatch=2,2,3,3\n{diagnostic}").as_bytes()
        );
    }
    std::fs::remove_file(exe).unwrap();
    fixture.cleanup();
}
