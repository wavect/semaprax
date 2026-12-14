use crate::temp_dir::TempDir;
use semaprax::{ast::Program, codegen, wasm};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub(super) fn write_corpus(source: &str) -> (TempDir, PathBuf) {
    let dir = TempDir::new("language-corpus");
    let path = dir.join("corpus.spx");
    std::fs::write(&path, source).unwrap();
    (dir, path)
}

pub(super) fn interpret_canonical(
    source: &str,
    function: &str,
) -> semaprax::interpreter::Interpretation {
    use semaprax::interpreter::{interpret, InterpreterOptions};
    let dir = TempDir::new("language-interpreter");
    let path = dir.join("corpus.spx");
    let program = semaprax::parse(source, &path).unwrap();
    std::fs::write(&path, semaprax::format::canonical(&program)).unwrap();
    interpret(&path, function, &[], &InterpreterOptions::default()).unwrap()
}

pub(super) fn run_native(program: &Program) -> Output {
    let dir = TempDir::new("language-native");
    let binary = dir.join(format!("program{}", std::env::consts::EXE_SUFFIX));
    codegen::build(program, &binary).unwrap();
    Command::new(binary).output().unwrap()
}

pub(super) fn verify_web(program: &Program, args: &[&str]) -> Output {
    let dir = TempDir::new("language-web");
    let web = dir.join("web");
    wasm::build_web(program, &web).unwrap();
    Command::new("node")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/verify-web.mjs"))
        .arg(web)
        .args(args)
        .output()
        .unwrap()
}

pub(super) fn assert_native_main_exit_at_o0_o2(generated: &str, label: &str, expected: i32) {
    let main_symbol = crate::native_names::declaration("app.main");
    let probe = format!(
        r#"
int main(void) {{
    struct spx_status_entry entries[UINT32_C(32)];
    struct spx_context context = {{0}};
    if (!spx_context_init(&context, UINT64_C(64), entries, UINT32_C(32), NULL, NULL, NULL)) return 10;
    int64_t result = 0;
    if ({main_symbol}(&context, &result) != SPX_STATUS_SUCCESS) return 11;
    return (int)result;
}}
"#,
    );
    crate::native_probe::with_native_probe(generated, &probe, label, |executable, optimization| {
        let executed = Command::new(executable).output().unwrap();
        assert_eq!(
            executed.status.code(),
            Some(expected),
            "{label} program exited unexpectedly at {optimization}: {}",
            String::from_utf8_lossy(&executed.stderr)
        );
    });
}
