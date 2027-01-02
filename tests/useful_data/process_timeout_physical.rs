//! Physical registered-provider coverage for a settled timeout and continuation.
#![cfg(any(target_os = "macos", target_os = "linux"))]

use super::{Fixture, TIMEOUT_SOURCE};
use semaprax::interpreter::CommandEvaluationOutcome;
use semaprax::process_provider::registered::{HeldProcessTool, RegisteredProcessProvider};
use semaprax::process_provider::{ProcessFailure, ProcessOutput, ProcessProvider, ProcessRequest};
use std::fs::File;
use std::process::Command;

struct CountingProvider {
    inner: RegisteredProcessProvider,
    calls: Vec<(u64, Result<ProcessOutput, ProcessFailure>)>,
    settlements: usize,
}

impl ProcessProvider for CountingProvider {
    fn run(&mut self, request: &ProcessRequest) -> Result<ProcessOutput, ProcessFailure> {
        let result = self.inner.run(request);
        self.calls.push((request.tool(), result.clone()));
        result
    }

    fn settle(&mut self) -> Result<(), ProcessFailure> {
        self.settlements += 1;
        self.inner.settle()
    }
}

#[test]
fn registered_timeout_with_pipe_holding_descendant_continues_to_second_tool() {
    if !crate::backend_tools::command_available("clang") {
        return;
    }
    let fixture = Fixture::new();
    // Leave enough time for the helper to fork and record its descendant on a loaded host.
    let source = TIMEOUT_SOURCE.replace("100usize", "1500usize");
    let _ = fixture.emit_source(&source);
    let helper = fixture.0.join("helper.c");
    let binary = fixture.0.join("helper");
    std::fs::write(
        &helper,
        r#"
#define _POSIX_C_SOURCE 200809L
#include <errno.h>
#include <signal.h>
#include <sys/types.h>
#include <unistd.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
int main(int argc, char **argv) {
    if (argc != 1) return 90;
    if (!strcmp(argv[0], "second")) {
        // Observe cleanup at the next launch, before final settlement.
        FILE *marker = fopen("descendant.pid", "r");
        long child = 0;
        if (!marker || fscanf(marker, "%ld", &child) != 1 || fclose(marker) || child <= 0) return 96;
        if (kill((pid_t)child, 0) != -1 || errno != ESRCH) return 97;
        if (write(1, "A", 1) != 1 || write(2, "!", 1) != 1) return 91;
        return 7;
    }
    if (strcmp(argv[0], "timeout")) return 92;
    pid_t child = fork();
    if (child < 0) return 93;
    if (child == 0) { for (;;) pause(); }
    FILE *marker = fopen("descendant.pid", "w");
    if (!marker) return 94;
    if (fprintf(marker, "%ld\n", (long)child) < 0 || fclose(marker)) return 95;
    for (;;) pause();
}
"#,
    )
    .unwrap();
    let compiled = Command::new("clang")
        .args(["-std=c11", "-O2"])
        .arg(&helper)
        .arg("-o")
        .arg(&binary)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    let held = |name: &[u8]| {
        HeldProcessTool::new(
            File::open(&binary).unwrap(),
            File::open(fixture.0.join(".")).unwrap(),
            name.to_vec(),
            Vec::new(),
            |args| args.is_empty(),
        )
        .unwrap()
    };
    let mut provider = CountingProvider {
        inner: RegisteredProcessProvider::new([(7, held(b"timeout")), (8, held(b"second"))])
            .unwrap(),
        calls: Vec::new(),
        settlements: 0,
    };
    semaprax::project::with_authenticated_project(&fixture.0.join("semaprax.toml"), |snapshot| {
        let result =
            snapshot.execute_process_command(&Default::default(), &mut provider, 1_000_000)?;
        assert!(
            matches!(
                result.evaluation.outcome,
                CommandEvaluationOutcome::ReturnedBool(true)
            ),
            "{result:?}"
        );
        Ok(())
    })
    .unwrap();
    assert_eq!(provider.calls.len(), 2);
    assert_eq!(provider.calls[0].0, 7);
    assert_eq!(provider.calls[0].1, Err(ProcessFailure::TimedOut));
    assert_eq!(provider.calls[1].0, 8);
    let second = provider.calls[1].1.as_ref().unwrap();
    assert_eq!(
        second.termination,
        semaprax::process_provider::ProcessTermination::Exited(7)
    );
    assert_eq!(second.stdout, b"A");
    assert_eq!(second.stderr, b"!");
    assert_eq!(provider.settlements, 2);
}
