// Set SEMAPRAX_INLINE_BUILDER to the matching absolute SDK builder and run
// cargo test --test preview -- --include-ignored for the real preview comparison.
#![forbid(unsafe_code)]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{env, fs};

const HOST: &str = include_str!("../../../examples/calculator-rust/inline-safe/src/main.rs");
const PREVIEW: &[&str] = &["preview", "--rust-api"];
const BUILDER: &str = "SEMAPRAX_INLINE_BUILDER";

fn run(mut command: Command, input: &[u8]) -> Output {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = env::temp_dir().join(format!(
        "semaprax-inline-preview-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    fs::create_dir(&root).unwrap();
    let mut child = command
        .current_dir(&root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    let empty = fs::read_dir(&root).unwrap().next().is_none();
    fs::remove_dir_all(root).unwrap();
    assert!(empty, "preview wrote files");
    output
}

fn inline(args: &[&str], input: &[u8], builder: Option<&Path>) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_semaprax-inline"));
    command.env_clear().args(args);
    if let Some(path) = builder {
        command.env(BUILDER, path);
    }
    run(command, input)
}

fn refused(output: Output, diagnostic: &str) {
    let error = String::from_utf8(output.stderr).unwrap();
    assert_eq!(output.status.code(), Some(1), "{error}");
    assert!(output.stdout.is_empty());
    assert!(error.contains(diagnostic), "{error}");
    assert!(!error.contains("PRIVATE_MARKER") && !error.contains("cargo:"));
}

#[test]
fn preview_rejects_bad_input_without_a_builder() {
    for host in [
        "fn main() {}".to_owned(),
        "fn broken( PRIVATE_MARKER".to_owned(),
        format!("{HOST}\nsemaprax! {{}}"),
        HOST.replace("source r#", "source include_str!(\"PRIVATE_MARKER\"); r#"),
        HOST.replace("semaprax! {", "#[cfg(unix)] semaprax! {"),
    ] {
        refused(inline(PREVIEW, host.as_bytes(), None), "SPX-INLINE002");
    }
    refused(inline(PREVIEW, &[0xff], None), "SPX-INLINE002");
    let mut oversized = HOST.as_bytes().to_vec();
    oversized.resize(17 * 1024 * 1024 + 1, b' ');
    refused(inline(PREVIEW, &oversized, None), "SPX-INLINE002");
}

#[test]
fn preview_requires_exact_arguments_and_an_absolute_builder() {
    for args in [
        &["preview"][..],
        &["preview", "--rust-api", "--output", "sdk"],
        &["preview", "--rust-api", "--export", "math.apply"],
        &["preview", "--rust-api", "--rust-api"],
    ] {
        let out = inline(args, b"", None);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty() && !out.stderr.is_empty());
    }
    for builder in [None, Some(Path::new("PRIVATE_MARKER"))] {
        refused(inline(PREVIEW, HOST.as_bytes(), builder), "SPX-INLINE001");
    }
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn preview_matches_the_sdk_and_maps_redacted_failures() {
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let builder = Path::new(&path);
    assert!(builder.is_absolute());
    let source = HOST
        .split_once("source r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    let mut direct = Command::new(builder);
    direct.env_clear().args([
        "preview",
        "--stdin",
        "--rust-api",
        "--diagnostic-json",
        "--export",
        "math.apply",
        "--import",
        "host.double",
        "--capability",
        "host.math",
    ]);
    let reference = run(direct, source.as_bytes());
    assert!(
        reference.status.success() && reference.stderr.is_empty(),
        "{reference:?}"
    );
    let api = std::str::from_utf8(&reference.stdout).unwrap();
    assert!(api.contains("capabilities [host.math]\n"));
    assert!(api.contains("export math.apply named::apply "));
    assert!(api.contains("import host.double Callbacks.double "));

    let preview = |host: &str| inline(PREVIEW, host.as_bytes(), Some(builder));
    // The Rust host is syntax only. Neither external module resolution nor
    // expansion of a compile-time error may happen when reviewing this API.
    for host in [
        HOST.to_owned(),
        format!("{HOST}\nmod absent; compile_error!(\"PRIVATE_MARKER\");"),
    ] {
        let out = preview(&host);
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        assert_eq!(out.stdout, reference.stdout);
    }

    let missing = HOST.replace("capabilities [\"host.math\"]", "capabilities []");
    refused(preview(&missing), "SPX-INLINE003");
    let broken = HOST
        .replace("twice(value) + 2", "twice(value) +")
        .replace("calculator.inline_math", "calculator.PRIVATE_MARKER");
    refused(
        preview(&broken),
        "SPX-INLINE003 <stdin>:28:1 (SEMAPRAX 20:1) SPX-P201",
    );
}
