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

const BLOCK: &str = r#"semaprax! {
    mod math;
    fn add(a: i64, b: i64) -> i64 { a + b }
    fn keep(flag: bool) -> bool { flag }
}"#;

#[test]
fn scalar_block_rejects_unsupported_rust_before_builder_lookup() {
    // A valid block must make it through host validation to builder lookup.
    refused(inline(PREVIEW, BLOCK.as_bytes(), None), "SPX-INLINE001");
    for (from, to) in [
        ("mod math;", "mod crate::math;"),
        ("mod math;", "mod r#type;"),
        ("mod math;", "mod math; imports [];"),
        ("fn add", "fn main"),
        ("fn add", "fn spx_add"),
        ("fn add", "fn new"),
        ("fn add", "pub fn add"),
        ("fn keep", "fn add"),
        ("b: i64", "a: i64"),
        ("b: i64", "b: u64"),
        ("-> bool", "-> f64"),
        ("a + b", r#"include!("PRIVATE_MARKER")"#),
        ("a + b", "other::add(a, b)"),
    ] {
        let host = BLOCK.replace(from, to);
        refused(inline(PREVIEW, host.as_bytes(), None), "SPX-INLINE002");
    }
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn scalar_block_matches_explicit_sdk_exports_and_checks_semantics() {
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let builder = Path::new(&path);
    let mut direct = Command::new(builder);
    direct.env_clear().args([
        "preview",
        "--stdin",
        "--rust-api",
        "--diagnostic-json",
        "--export",
        "math.add",
        "--export",
        "math.keep",
    ]);
    let reference = run(
        direct,
        br#"module inline.math;

@id("math.add")
fn add(a: i64, b: i64) -> i64 { a + b }

@id("math.keep")
fn keep(flag: bool) -> bool { flag }

@id("math.main")
fn main() -> i64 { 0 }
"#,
    );
    assert!(
        reference.status.success() && reference.stderr.is_empty(),
        "{reference:?}"
    );
    let preview = |host: &str| inline(PREVIEW, host.as_bytes(), Some(builder));
    let out = preview(BLOCK);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    assert_eq!(out.stdout, reference.stdout);
    let api = std::str::from_utf8(&out.stdout).unwrap();
    assert!(api.starts_with("Rust API inline.math "));
    assert!(api.contains("\ncapabilities []\n"));
    assert!(api.contains("export math.add named::add {a:i64, b:i64} -> i64 "));
    assert!(api.contains("export math.keep named::keep {flag:bool} -> bool "));
    assert_eq!(api.matches("\nexport ").count(), 2);
    assert!(!api.contains("\nimport "));

    // The same diagnostic must identify the original Rust body and generated function.
    for (body, code) in [("false", "SPX-T103"), ("a +", "SPX-P201")] {
        let bad = preview(&BLOCK.replace("a + b", body));
        let error = String::from_utf8_lossy(&bad.stderr);
        assert!(
            error.contains(code) && error.contains("(SEMAPRAX 4:"),
            "{error}"
        );
        refused(bad, "SPX-INLINE003 <stdin>:3:");
    }
}

const CALLBACK: &str = r#"semaprax! {
    mod math;
    permit { host.math }
    import rust fn twice(value: i64) -> i64 effects { host.math } failure infallible;
    fn apply(value: i64) -> i64 uses { host.math } {
        twice(value) + 2
    }
}"#;

#[test]
fn callback_block_requires_explicit_authority_and_unambiguous_names() {
    refused(inline(PREVIEW, CALLBACK.as_bytes(), None), "SPX-INLINE001");
    let permit = "permit { host.math }";
    let effects = "effects { host.math }";
    let uses = "uses { host.math }";
    let failure = "failure infallible";
    for (from, to) in [
        (permit, ""),
        (permit, "permit {}"),
        (permit, "permit { host.math, host.math }"),
        (permit, "permit { host.math, host.audit }"),
        (effects, ""),
        (effects, "effects {}"),
        (effects, "effects { host.other }"),
        (effects, "effects { host.math, host.math }"),
        (uses, "uses {}"),
        (uses, "uses { host.other }"),
        (failure, ""),
        (failure, "failure status"),
        (failure, r#"failure status concat!("PRIVATE_MARKER")"#),
        ("fn twice", "fn host"),
        ("fn twice", "fn apply"),
        ("fn twice", "fn main"),
        ("fn twice", "fn spx_twice"),
        ("import rust fn", "import c fn"),
    ] {
        let host = CALLBACK.replace(from, to);
        refused(inline(PREVIEW, host.as_bytes(), None), "SPX-INLINE002");
    }
    let import = CALLBACK
        .lines()
        .find(|line| line.contains("import rust"))
        .unwrap();
    for imports in [String::new(), format!("{import}\n{import}")] {
        let host = CALLBACK.replace(import, &imports);
        refused(inline(PREVIEW, host.as_bytes(), None), "SPX-INLINE002");
    }
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn callback_block_matches_sdk_failure_policies_and_maps_the_original_body() {
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let builder = Path::new(&path);
    let preview = |host: &str| inline(PREVIEW, host.as_bytes(), Some(builder));
    let explicit = r#"module inline.math;

permit { host.math }

@id("math.host")
interface InlineHost permits { host.math } {
    @id("math.twice")
    import rust fn twice(value: i64) -> i64 effects { host.math } failure infallible;
}

@id("math.apply")
fn apply(value: i64) -> i64 uses { host.math } { twice (value) + 2 }

@id("math.main")
fn main() -> i64 { 0 }
"#;
    for (policy, expected) in [
        ("infallible", "infallible"),
        (r#"status "host.math.v1""#, "status(host.math.v1)"),
    ] {
        let mut direct = Command::new(builder);
        direct.env_clear().args([
            "preview",
            "--stdin",
            "--rust-api",
            "--diagnostic-json",
            "--export",
            "math.apply",
            "--import",
            "math.twice",
            "--capability",
            "host.math",
        ]);
        let reference = run(direct, explicit.replace("infallible", policy).as_bytes());
        assert!(
            reference.status.success() && reference.stderr.is_empty(),
            "{reference:?}"
        );
        let out = preview(&CALLBACK.replace("infallible", policy));
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        assert_eq!(out.stdout, reference.stdout);
        let api = std::str::from_utf8(&out.stdout).unwrap();
        assert!(api.contains("\ncapabilities [host.math]\n"));
        assert!(api.contains("export math.apply named::apply {value:i64} -> i64 "));
        assert!(api.contains(&format!(
            "import math.twice Callbacks.twice callback_args::twice {{value:i64}} -> i64 failure={expected}\n"
        )));
    }

    // The block cannot infer a function's authority from the imported signature.
    refused(
        preview(&CALLBACK.replace("uses { host.math }", "")),
        "SPX-INLINE003",
    );
    // T103 spans the complete block including the opening brace. The
    // other errors start at a concrete token on the next Rust line.
    for (expr, code, location) in [
        ("false", "SPX-T103", "<stdin>:5:52 (SEMAPRAX 12:48)"),
        ("missing + 2", "SPX-T202", "<stdin>:6:9 (SEMAPRAX 12:50)"),
        (
            "twice(false) + 2",
            "SPX-B107",
            "<stdin>:6:15 (SEMAPRAX 12:57)",
        ),
    ] {
        let bad = preview(&CALLBACK.replace("twice(value) + 2", expr));
        refused(bad, &format!("SPX-INLINE003 {location} {code}"));
    }
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn callback_contracts_keep_predicates_pure_and_map_repeated_clauses() {
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let preview = |host: &str| inline(PREVIEW, host.as_bytes(), Some(Path::new(&path)));
    let host = CALLBACK.replace(
        "uses { host.math } {",
        r#"uses { host.math }
        requires (value >= 0)
        requires (value <= 20)
        ensures (result >= 2)
        ensures (result <= 42)
    {"#,
    );
    let out = preview(&host);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let api = std::str::from_utf8(&out.stdout).unwrap();
    assert!(api.contains("\ncapabilities [host.math]\n"));
    assert!(api.contains("export math.apply named::apply {value:i64} -> i64 "));
    assert!(api.contains("import math.twice Callbacks.twice "));

    // Both unknown identifiers are at column 28, in different repeated clauses.
    for (predicate, invalid, line) in [
        ("value <= 20", "value <= missing_limit", 7),
        ("result <= 42", "result <= missing_limit", 9),
    ] {
        let bad = preview(&host.replace(predicate, invalid));
        let error = std::str::from_utf8(&bad.stderr).unwrap();
        assert!(error.contains("SPX-T202"), "{error}");
        assert!(!error.contains("missing_limit"));
        refused(bad, &format!("SPX-INLINE003 <stdin>:{line}:28 (SEMAPRAX "));
    }
    for (predicate, scalar) in [("value >= 0", "value"), ("result >= 2", "result")] {
        refused(preview(&host.replace(predicate, scalar)), "SPX-C101");
    }

    // The function's uses clause permits this callback in its body only.
    refused(
        preview(&host.replace("value <= 20", "twice(value) <= 40")),
        "SPX-INLINE003",
    );
}

#[test]
fn local_bindings_reject_malformed_statements_before_builder_lookup() {
    for body in [
        "let mut sum = a + b; sum",
        "let sum = ; sum",
        "let sum = a + b",
        "let sum = a + b;",
        "let sum = a + b; sum = 0; sum",
        r#"let sum = include!("PRIVATE_MARKER"); sum"#,
    ] {
        let host = BLOCK.replace("a + b", body);
        refused(inline(PREVIEW, host.as_bytes(), None), "SPX-INLINE002");
    }
    let predicate = BLOCK.replace("-> i64 {", "-> i64 requires (let sum = a + b; sum > 0) {");
    refused(inline(PREVIEW, predicate.as_bytes(), None), "SPX-INLINE002");
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn local_bindings_map_the_second_initializer_and_nested_tail_to_rust() {
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let preview = |host: &str| inline(PREVIEW, host.as_bytes(), Some(Path::new(&path)));
    let host = CALLBACK.replace(
        "twice(value) + 2",
        "let doubled = twice(value);
        let adjusted = doubled + 2;
        if doubled > 0 { adjusted } else { twice(1) }",
    );
    let out = preview(&host);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let api = std::str::from_utf8(&out.stdout).unwrap();
    assert!(api.contains("export math.apply named::apply {value:i64} -> i64 "));
    assert!(api.contains("import math.twice Callbacks.twice "));

    for (from, to, location) in [
        ("doubled + 2", "doubled + missing_limit", "7:34"),
        ("{ adjusted }", "{ missing_limit }", "8:26"),
    ] {
        let bad = preview(&host.replace(from, to));
        let error = std::str::from_utf8(&bad.stderr).unwrap();
        assert!(error.contains("SPX-T202"), "{error}");
        assert!(!error.contains("missing_limit"));
        refused(bad, &format!("SPX-INLINE003 <stdin>:{location} (SEMAPRAX "));
    }
}
