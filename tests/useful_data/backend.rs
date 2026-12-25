//! Native binaries own their scratch directories until the last invocation.
use crate::temp_dir::TempDir;
use semaprax::{codegen, project};
use std::path::{Path, PathBuf};
use std::process::Command;

pub(super) struct Binary {
    _dir: TempDir,
    pub(super) executable: PathBuf,
}

impl Binary {
    fn build(label: &str, source: &str, compile: impl FnOnce(&Path, &Path)) -> Self {
        let dir = TempDir::new(label);
        let input = dir.join("program.c");
        let executable = dir.join(format!("program{}", std::env::consts::EXE_SUFFIX));
        std::fs::write(&input, source).unwrap();
        compile(&input, &executable);
        Self {
            _dir: dir,
            executable,
        }
    }

    pub(super) fn program(label: &str, source: &str, optimization: Option<&str>) -> Self {
        // The large-frame call-depth corpus needs the 8 MiB host stack
        // specified in SELF-TAIL-CALLS-V1, including its refusal probes.
        let flags: &[&str] = if cfg!(target_env = "msvc") && label.starts_with("frame_") {
            &["-Wl,/STACK:8388608"]
        } else {
            &[]
        };
        Self::with_flags(label, source, optimization, flags)
    }

    pub(super) fn with_flags(
        label: &str,
        source: &str,
        optimization: Option<&str>,
        extra: &[&str],
    ) -> Self {
        Self::build(label, source, |input, executable| {
            let output = Command::new("clang")
                .arg("-std=c11")
                .args(optimization)
                .args(["-Wall", "-Wextra", "-Werror"])
                .args(extra)
                .arg(input)
                .arg("-o")
                .arg(executable)
                .output()
                .unwrap();
            assert!(
                output.status.success(),
                "{label} clang {optimization:?} {extra:?} failed: {}",
                String::from_utf8_lossy(&output.stderr)
            );
        })
    }

    pub(super) fn probe(label: &str, source: &str, optimization: &str) -> Self {
        Self::build(label, source, |input, executable| {
            crate::native_probe::compile_native_probe(input, executable, optimization, label);
        })
    }

    pub(super) fn command(&self) -> Command {
        Command::new(&self.executable)
    }
}

// Only the Unix filesystem scenarios drive a callback harness.
#[cfg(unix)]
pub(super) fn run_callbacks(generated: &str, harness: &str) {
    let binary = Binary::program(
        "filesystem-callbacks",
        &format!("{generated}\n{harness}"),
        None,
    );
    let status = binary.command().status().unwrap();
    assert!(
        status.success(),
        "filesystem callback probe failed: {status}"
    );
}

fn run_returns_zero(path: &Path) {
    let output = Command::new(path).output().unwrap();
    assert!(output.status.success(), "{} failed", path.display());
    assert_eq!(
        String::from_utf8_lossy(&output.stdout).trim(),
        "0",
        "{} did not report success",
        path.display()
    );
}

pub(super) fn check_byte_project(root: &Path) {
    check_project(root, include_str!("byte_conformance.mjs"), |_| {});
}

/// Run the entry and test programs on the interpreter and native backends,
/// then run the test module with the project's Wasm imports.
pub(super) fn check_project(root: &Path, harness: &str, check_c: impl Fn(&str)) {
    let scratch = TempDir::new("project-conformance");
    project::with_authenticated_project(&root.join("semaprax.toml"), |snapshot| {
        snapshot.check()?;
        let options = project::ProjectExecutionOptions::default();
        assert_eq!(
            snapshot.execute_entry(&options)?.outcome(),
            &project::ProjectExecutionOutcome::Returned(0),
            "the entry failed on the interpreter"
        );
        assert_eq!(
            snapshot.execute_test(&options)?.outcome(),
            &project::ProjectExecutionOutcome::Returned(0),
            "conformance failed on the interpreter"
        );
        for (role, program) in [
            ("entry", snapshot.entry_program()),
            ("tests", snapshot.test_program()),
        ] {
            let c = codegen::emit_hir_c(program).map_err(|error| vec![error])?;
            check_c(&c);
            for optimization in ["-O0", "-O2"] {
                let binary = Binary::program(role, &c, Some(optimization));
                run_returns_zero(&binary.executable);
            }
        }
        let wasm = snapshot.test_wasm_module()?;
        let wasm_path = scratch.join("tests.wasm");
        std::fs::write(&wasm_path, wasm).unwrap();
        let script = scratch.join("tests.mjs");
        std::fs::write(&script, harness).unwrap();
        let node = Command::new("node")
            .arg(script.file_name().unwrap())
            .current_dir(scratch.path())
            .output()
            .unwrap();
        assert!(
            node.status.success(),
            "Node conformance closure failed: {}",
            String::from_utf8_lossy(&node.stderr)
        );
        Ok(())
    })
    .unwrap();
}

pub(super) fn copy_project(example: &Path, label: &str, module: &str) -> TempDir {
    let root = TempDir::new(label);
    std::fs::create_dir(root.join("src")).unwrap();
    for relative in [
        "semaprax.toml",
        "src/app.spx",
        "src/core.spx",
        module,
        "src/tests.spx",
    ] {
        std::fs::copy(example.join(relative), root.join(relative)).unwrap();
    }
    root
}

pub(super) fn run_facade(bytes: &[u8], script: &str, id: &str) -> std::process::Output {
    let dir = TempDir::new("filesystem-wasm");
    let module = dir.join("program.wasm");
    let facade = dir.join("facade.mjs");
    std::fs::write(&module, bytes).unwrap();
    std::fs::write(&facade, script).unwrap();
    Command::new("node")
        .arg(facade)
        .arg(module)
        .arg(crate::native_names::named("spx_data_", id))
        .output()
        .unwrap()
}
