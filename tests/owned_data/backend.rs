//! Backend drivers for owned data. Each external probe owns its files.
use crate::{backend_tools::command_available, temp_dir::TempDir, temp_source::write_temp};
use semaprax::interpreter::{self, InterpreterOptions};
use std::process::Command;

pub(super) fn interpret(source: &str, function: &str) -> interpreter::Interpretation {
    let path = write_temp(source);
    interpreter::interpret(&path, function, &[], &InterpreterOptions::default()).unwrap()
}

pub(super) fn execute(generated: &str, probe: &str, optimization: &str) -> std::process::Output {
    execute_in(&std::env::temp_dir(), generated, probe, optimization)
}

pub(super) fn execute_in(
    parent: &std::path::Path,
    generated: &str,
    probe: &str,
    optimization: &str,
) -> std::process::Output {
    let root = TempDir::new_in(parent, "owned-native");
    let executable = compile_probe(&root, generated, probe, optimization);
    Command::new(&executable)
        .current_dir(root.path())
        .output()
        .unwrap()
}

pub(super) fn compile_probe(
    root: &TempDir,
    generated: &str,
    probe: &str,
    optimization: &str,
) -> std::path::PathBuf {
    let source = root.join("probe.c");
    let executable = root.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&source, format!("{generated}\n{probe}")).unwrap();
    let compiled = Command::new("clang")
        .args([
            "-std=c11",
            optimization,
            "-Wall",
            "-Wextra",
            "-Werror",
            "-DSPX_NO_ENTRY_WRAPPER",
        ])
        .arg(&source)
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "clang failed at {optimization}: {}",
        String::from_utf8_lossy(&compiled.stderr)
    );
    executable
}

pub(super) fn compile_and_run(source: &str, probe: &str, optimization: &str) {
    let executed = execute(source, probe, optimization);
    assert!(
        executed.status.success(),
        "probe failed at {optimization}: {executed:?}"
    );
}

pub(super) fn run_web(source: &str, filename: &str, case: &str, script: &str) {
    if !command_available("node") {
        return;
    }
    let program = semaprax::parse(source, std::path::Path::new(filename)).unwrap();
    let web = WebProbe::build(&program);
    let output = web.run(script);
    assert!(
        output.status.success(),
        "{case}: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

pub(super) fn generic_backend(name: &str) -> bool {
    let available = command_available(name);
    assert!(
        available || std::env::var_os("SEMAPRAX_REQUIRE_GENERIC_OWNED_BACKENDS").is_none(),
        "generic ownership tests require {name}"
    );
    available
}

pub(super) fn generic_backends() -> (bool, bool) {
    (generic_backend("clang"), generic_backend("node"))
}

pub(super) struct WebProbe(TempDir);

impl WebProbe {
    pub(super) fn build(program: &semaprax::ast::Program) -> Self {
        let web = Self(TempDir::new("owned-web"));
        semaprax::wasm::build_web(program, &web.root()).unwrap();
        std::fs::write(web.root().join("package.json"), "{\"type\":\"module\"}\n").unwrap();
        web
    }

    pub(super) fn root(&self) -> std::path::PathBuf {
        self.0.join("web")
    }

    pub(super) fn run(&self, script: impl AsRef<[u8]>) -> std::process::Output {
        self.run_with_args(script, &[])
    }

    pub(super) fn run_with_args(
        &self,
        script: impl AsRef<[u8]>,
        args: &[&str],
    ) -> std::process::Output {
        let root = self.root();
        std::fs::write(root.join("probe.mjs"), script).unwrap();
        Command::new("node")
            .arg("probe.mjs")
            .args(args)
            .current_dir(root)
            .output()
            .unwrap()
    }
}

pub(super) fn wasm_bulk_memory_counts(bytes: &[u8]) -> (usize, usize) {
    let mut copies = 0;
    let mut grows = 0;
    for payload in wasmparser::Parser::new(0).parse_all(bytes) {
        if let wasmparser::Payload::CodeSectionEntry(body) = payload.unwrap() {
            let mut operators = body.get_operators_reader().unwrap();
            while !operators.eof() {
                match operators.read().unwrap() {
                    wasmparser::Operator::MemoryCopy { .. } => copies += 1,
                    wasmparser::Operator::MemoryGrow { .. } => grows += 1,
                    _ => {}
                }
            }
        }
    }
    (copies, grows)
}

pub(super) fn assert_no_memory_copy(bytes: &[u8]) {
    assert_eq!(
        wasm_bulk_memory_counts(bytes).0,
        0,
        "owned variants must not use memory.copy"
    );
}

pub(super) fn reject_invalid_tag(source: &str, probe: &str, optimization: &str) {
    let result = execute(source, probe, optimization);
    assert!(
        !result.status.success(),
        "invalid tag returned at {optimization}"
    );
    assert!(
        String::from_utf8_lossy(&result.stderr).contains("invalid owned variant parameter tag"),
        "expected the tag check, got {result:?}"
    );
}

/// Count payloads only inside the generated copy and drop functions. Calibrate
/// after the probe so the first invocation still starts with a fresh allocator.
pub(super) fn check_byte_ownership(generated: &str, probe: &str, optimization: &str) {
    let source = format!(
        "{}\n{generated}\n#undef malloc\n#undef free\n#define main spx_test_probe",
        include_str!("byte_observer.h")
    );
    let probe = format!(
        "{probe}\n#undef main\n{}",
        include_str!("byte_observer_check.c")
    );
    compile_and_run(&source, &probe, optimization);
}
