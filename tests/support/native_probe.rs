use crate::temp_dir::TempDir;
use std::path::Path;
use std::process::Command;

pub(crate) fn run_native_probe(generated: impl std::fmt::Display, probe: &str, label: &str) {
    with_native_probe(generated, probe, label, |executable, optimization| {
        let executed = Command::new(executable).output().unwrap();
        assert!(
            executed.status.success(),
            "{label} failed at {optimization}: {} stdout={} stderr={}",
            executed.status,
            String::from_utf8_lossy(&executed.stdout),
            String::from_utf8_lossy(&executed.stderr)
        );
    });
}

pub(crate) fn with_native_probe(
    generated: impl std::fmt::Display,
    probe: &str,
    label: &str,
    check: impl Fn(&Path, &str),
) {
    let dir = TempDir::new("native-probe");
    let source = dir.join("probe.c");
    let executable = dir.join(format!("probe{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&source, format!("{generated}\n{probe}")).unwrap();
    for optimization in ["-O0", "-O2"] {
        compile_native_probe(&source, &executable, optimization, label);
        check(&executable, optimization);
    }
}

pub(crate) fn compile_native_probe(
    source: &Path,
    executable: &Path,
    optimization: &str,
    label: &str,
) {
    let compiled = Command::new("clang")
        .args([
            "-std=c11",
            optimization,
            "-Wall",
            "-Wextra",
            "-Werror",
            "-DSPX_NO_ENTRY_WRAPPER",
        ])
        .arg(source)
        .arg("-o")
        .arg(executable)
        .output()
        .unwrap();
    assert!(
        compiled.status.success(),
        "{label} C failed at {optimization}: {}",
        String::from_utf8_lossy(&compiled.stderr)
    );
}
