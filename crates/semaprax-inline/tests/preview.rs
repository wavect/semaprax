// Set SEMAPRAX_INLINE_BUILDER to the matching absolute SDK builder and run
// cargo test --test preview -- --include-ignored for the real preview comparison.
#![forbid(unsafe_code)]

mod owned_utf8;
mod shared_module;
mod state;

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
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn bound_paths_stay_local_to_the_rust_caller_and_preserve_sdk_diagnostics() {
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let preview = |host: &str| inline(PREVIEW, host.as_bytes(), Some(Path::new(&path)));
    // No Rust host function is defined in this input. Preview must never
    // resolve or evaluate the path, or include it in the SDK response.
    let bound = CALLBACK.replace("infallible;", "infallible bind crate::local::double;");
    let reference = preview(CALLBACK);
    let output = preview(&bound);
    assert!(reference.status.success() && reference.stderr.is_empty());
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{output:?}"
    );
    assert_eq!(output.stdout, reference.stdout);
    let wrong = bound.replace("twice(value) + 2", "twice(value) + missing");
    refused(preview(&wrong), "SPX-INLINE003 <stdin>:6:24 ");
    refused(
        preview(&bound.replace("uses { host.math }", "")),
        "SPX-INLINE003",
    );
}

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

const JSON_PREVIEW: &[&str] = &["preview", "--rust-api", "--diagnostic-json"];

fn json_failure(
    output: Output,
    code: &str,
    sdk: Option<&str>,
    rust: Option<(usize, usize)>,
    semaprax: Option<(usize, usize)>,
) {
    use serde_json::json;
    let position = |(line, column)| json!({"line": line, "column": column});
    let expected = json!({
        "schema": "semaprax.inline-diagnostic.v1",
        "code": code,
        "sdk_code": sdk,
        "rust": rust.map(position),
        "semaprax": semaprax.map(position),
    });
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert_eq!(
        String::from_utf8(output.stderr).unwrap(),
        format!("{expected}\n")
    );
}

#[test]
fn json_diagnostic_rejects_bad_flags_without_entering_report_mode() {
    for args in [
        &["preview", "--diagnostic-json"][..],
        &["preview", "--diagnostic-json", "--rust-api"],
        &[
            "preview",
            "--rust-api",
            "--diagnostic-json",
            "--diagnostic-json",
        ],
        &[
            "preview",
            "--rust-api",
            "--diagnostic-json",
            "--output",
            "sdk",
        ],
    ] {
        let out = inline(args, b"", None);
        assert_eq!(out.status.code(), Some(2), "{out:?}");
        assert!(out.stdout.is_empty());
        assert!(out.stderr.starts_with(b"usage: semaprax-inline preview"));
    }
}

#[test]
fn json_diagnostic_redacts_host_configuration_and_unrecognized_child_errors() {
    let bad = inline(JSON_PREVIEW, b"fn PRIVATE_MARKER(", None);
    json_failure(bad, "SPX-INLINE002", None, None, None);
    let absent = inline(JSON_PREVIEW, HOST.as_bytes(), None);
    json_failure(absent, "SPX-INLINE001", None, None, None);

    // This executable rejects the SDK's --stdin grammar with plain usage text.
    // The parent must neither copy that text nor invent an SDK location.
    let incompatible = Path::new(env!("CARGO_BIN_EXE_semaprax-inline"));
    let child = inline(JSON_PREVIEW, HOST.as_bytes(), Some(incompatible));
    json_failure(child, "SPX-INLINE003", None, None, None);
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn json_diagnostic_preserves_sdk_preview_and_maps_repeated_contracts_and_locals() {
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let builder = Path::new(&path);
    let preview = |host: &str| inline(JSON_PREVIEW, host.as_bytes(), Some(builder));
    let plain = inline(PREVIEW, CALLBACK.as_bytes(), Some(builder));
    let report = preview(CALLBACK);
    for out in [&plain, &report] {
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        assert!(out.stdout.starts_with(b"Rust API inline.math "));
    }
    assert_eq!(report.stdout, plain.stdout);

    let contract = CALLBACK.replace(
        "uses { host.math } {",
        "uses { host.math }\n        requires (value >= 0)\n        requires (value <= missing_limit)\n    {",
    );
    let local = CALLBACK.replace(
        "twice(value) + 2",
        "let doubled = twice(value);\n        let adjusted = doubled + missing_limit;\n        adjusted",
    );
    for (host, column, generated) in [(contract, 28, 89), (local, 34, 104)] {
        json_failure(
            preview(&host),
            "SPX-INLINE003",
            Some("SPX-T202"),
            Some((7, column)),
            Some((12, generated)),
        );
    }
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn json_diagnostic_counts_utf8_scalars_and_omits_cooked_rust_positions() {
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let raw = HOST.replace("twice(value) + 2", r#"string_len("雪") + missing_limit"#);
    let (prefix, rest) = raw.split_once("source r#\"").unwrap();
    let (source, suffix) = rest.split_once("\"#;").unwrap();
    let literal = serde_json::to_string(source).unwrap();
    let cooked = format!("{prefix}source {literal};{suffix}");
    for (host, rust) in [(raw, Some((27, 23))), (cooked, None)] {
        json_failure(
            inline(JSON_PREVIEW, host.as_bytes(), Some(Path::new(&path))),
            "SPX-INLINE003",
            Some("SPX-T202"),
            rust,
            Some((19, 23)),
        );
    }
}

mod starter {
    mod library;

    use super::*;
    use std::path::PathBuf;

    const HELPER: &str = env!("CARGO_MANIFEST_DIR");

    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = env::temp_dir().join(format!(
                "inline-starter-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            Self(dir)
        }

        fn command(&self) -> Command {
            let mut cmd = Command::new(env!("CARGO_BIN_EXE_semaprax-inline"));
            cmd.env_clear().current_dir(&self.0).arg("new");
            cmd
        }

        fn create(&self, dest: &str, helper: &Path) -> Output {
            self.command()
                .args([dest, "--helper"])
                .arg(helper)
                .output()
                .unwrap()
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn assert_project(dir: &Path, helper: &Path, caller: &str) {
        let template = Path::new(HELPER).join("../../examples/calculator-rust/inline-functions");
        for (subdir, count) in [("", 4), ("src", 1), ("bridge", 3), ("bridge/src", 1)] {
            let path = dir.join(subdir);
            assert!(path.symlink_metadata().unwrap().is_dir());
            assert_eq!(fs::read_dir(path).unwrap().count(), count);
        }
        for file in [
            "Cargo.toml",
            "Cargo.lock",
            "src/main.rs",
            "bridge/Cargo.toml",
            "bridge/build.rs",
            "bridge/src/lib.rs",
        ] {
            let source = if file == "src/main.rs" { caller } else { file };
            let mut expected = fs::read_to_string(template.join(source)).unwrap();
            if file == "bridge/Cargo.toml" {
                expected = expected.replace(
                    r#""../../../../crates/semaprax-inline""#,
                    &serde_json::to_string(helper.to_str().unwrap()).unwrap(),
                );
            }
            let actual = dir.join(file);
            assert!(actual.symlink_metadata().unwrap().is_file());
            assert_eq!(fs::read_to_string(actual).unwrap(), expected, "{file}");
        }
    }

    #[test]
    fn starter_generates_exact_files_with_a_quoted_local_dependency() {
        let scratch = Scratch::new();
        #[cfg(unix)]
        let name = r#"helper "quoted" \ 雪"#;
        #[cfg(not(unix))]
        let name = "helper 'quoted' 雪";
        let helper = scratch.0.join(name);
        fs::create_dir_all(helper.join("src")).unwrap();
        for file in ["Cargo.toml", "src/lib.rs"] {
            fs::copy(Path::new(HELPER).join(file), helper.join(file)).unwrap();
        }
        for dest in ["first project", "second project"] {
            let out = scratch.create(dest, &helper);
            assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
            assert_eq!(out.stdout, b"created inline Rust project\n");
            assert_project(&scratch.0.join(dest), &helper, "src/main.rs");
        }
        assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 3);
    }

    #[test]
    fn starter_callbacks_copies_the_bound_caller_without_tools_and_preserves_edits() {
        let scratch = Scratch::new();
        let create = || {
            scratch
                .command()
                .env("PATH", scratch.0.join("no-tools"))
                .args(["my callbacks", "--helper", HELPER, "--callbacks"])
                .output()
                .unwrap()
        };
        let out = create();
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        assert_eq!(out.stdout, b"created inline Rust project\n");
        let project = scratch.0.join("my callbacks");
        assert_project(&project, Path::new(HELPER), "bound.rs");

        let caller = project.join("src/main.rs");
        fs::write(&caller, "// local host edits").unwrap();
        refused(create(), "SPX-INLINE005");
        assert_eq!(fs::read_to_string(caller).unwrap(), "// local host edits");
        assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 1);
    }

    #[test]
    fn starter_callbacks_requires_a_single_trailing_flag_after_the_helper() {
        let scratch = Scratch::new();
        for args in [
            &["--callbacks"][..],
            &["fresh", "--callbacks"],
            &["fresh", "--helper", "--callbacks"],
            &["--callbacks", "--helper", HELPER],
            &["--callbacks", "fresh", "--helper", HELPER],
            &["fresh", "--callbacks", "--helper", HELPER],
            &["fresh", "--helper", "--callbacks", HELPER],
            &["fresh", "--helper", "relative", "--callbacks"],
            &["fresh", "--helper", HELPER, "--callbacks", "--callbacks"],
            &["fresh", "--helper", HELPER, "--callbacks", "extra"],
            &["fresh", "--helper", HELPER, "--callbacks", "--bindings"],
        ] {
            let out = scratch.command().args(args).output().unwrap();
            assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
            assert!(out.stdout.is_empty() && !out.stderr.is_empty());
            assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 0);
        }
    }

    #[test]
    fn starter_preserves_existing_destinations_and_refuses_bad_helpers() {
        let scratch = Scratch::new();
        let helper = Path::new(HELPER);
        let empty = scratch.0.join("empty");
        let file = scratch.0.join("file");
        fs::create_dir(&empty).unwrap();
        fs::write(&file, "preserve").unwrap();
        for dest in ["empty", "file", "file/child"] {
            refused(scratch.create(dest, helper), "SPX-INLINE005");
        }
        #[cfg(unix)]
        for (name, target) in [("link", "empty"), ("dangling", "absent")] {
            let link = scratch.0.join(name);
            std::os::unix::fs::symlink(target, &link).unwrap();
            refused(scratch.create(name, helper), "SPX-INLINE005");
            assert_eq!(fs::read_link(link).unwrap(), Path::new(target));
        }
        assert_eq!(fs::read_dir(&empty).unwrap().count(), 0);
        assert_eq!(fs::read_to_string(&file).unwrap(), "preserve");
        let absent = scratch.0.join("absent");
        assert!(!absent.exists());
        let malformed = scratch.0.join("malformed");
        fs::create_dir(&malformed).unwrap();
        fs::copy(helper.join("Cargo.toml"), malformed.join("Cargo.toml")).unwrap();
        fs::write(malformed.join("src"), "preserve").unwrap();
        for invalid in [&absent, &empty, &file, &malformed] {
            refused(scratch.create("fresh", invalid), "SPX-INLINE005");
            assert!(!scratch.0.join("fresh").exists());
        }
    }

    #[test]
    fn starter_requires_exact_arguments_and_an_absolute_helper() {
        let scratch = Scratch::new();
        for args in [
            &[][..],
            &["fresh"],
            &["fresh", "--helper"],
            &["fresh", "--helper", "relative/path"],
            &["fresh", "--helper", ""],
            &["fresh", "--helper", "--other"],
            &["fresh", "--helper", HELPER, "--helper", HELPER],
            &["fresh", "--builder", HELPER],
            &["--helper", HELPER, "fresh"],
            &["--fresh", "--helper", HELPER],
            &["", "--helper", HELPER],
            &["fresh\nline", "--helper", HELPER],
        ] {
            let out = scratch.command().args(args).output().unwrap();
            assert_eq!(out.status.code(), Some(2), "{args:?}: {out:?}");
            assert!(out.stdout.is_empty() && !out.stderr.is_empty());
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let name = std::ffi::OsStr::from_bytes(b"fresh-\xff");
            let out = scratch
                .command()
                .arg(name)
                .args(["--helper", HELPER])
                .output()
                .unwrap();
            assert_eq!(out.status.code(), Some(2));
            assert!(out.stdout.is_empty() && !out.stderr.is_empty());
        }
        assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 0);
    }
}

const BINDINGS: &[&str] = &["preview", "--bindings"];
const JSON_BINDINGS: &[&str] = &["preview", "--bindings", "--diagnostic-json"];
const BOUND: &str = include_str!("../../../examples/calculator-rust/inline-functions/bound.rs");

#[test]
fn bindings_report_requires_one_mode_and_an_accepting_builder() {
    for args in [
        &["preview", "--bindings", "--rust-api"][..],
        &["preview", "--rust-api", "--bindings"],
        &["preview", "--bindings", "--bindings"],
        &["preview", "--diagnostic-json", "--bindings"],
        &[
            "preview",
            "--bindings",
            "--diagnostic-json",
            "--diagnostic-json",
        ],
    ] {
        let out = inline(args, b"", None);
        assert_eq!(out.status.code(), Some(2), "{args:?} {out:?}");
        assert!(out.stdout.is_empty() && out.stderr.starts_with(b"usage:"));
    }
    for (builder, code) in [
        (None, "SPX-INLINE001"),
        (
            Some(Path::new(env!("CARGO_BIN_EXE_semaprax-inline"))),
            "SPX-INLINE003",
        ),
    ] {
        json_failure(
            inline(JSON_BINDINGS, BOUND.as_bytes(), builder),
            code,
            None,
            None,
            None,
        );
    }
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn bindings_report_keeps_declaration_order_and_omits_unbound_imports() {
    use serde_json::json;
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let builder = Some(Path::new(&path));
    let expected = json!({
        "schema": "semaprax.inline-bindings.v1",
        "module": "math",
        "capabilities": ["host.math"],
        "bindings": [
            {"name":"twice","path":"crate::host::double","parameters":["i64"],"result":"i64","fallible":true},
            {"name":"notify","path":"crate::host::record","parameters":["i64"],"result":"unit","fallible":false}
        ]
    });
    let mut unbound = expected.clone();
    unbound["bindings"] = json!([]);
    let mut pure = unbound.clone();
    pure["capabilities"] = json!([]);
    for (host, report) in [(BOUND, expected), (CALLBACK, unbound), (BLOCK, pure)] {
        for args in [BINDINGS, JSON_BINDINGS] {
            let out = inline(args, host.as_bytes(), builder);
            assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
            assert_eq!(
                String::from_utf8(out.stdout).unwrap(),
                format!("{report}\n")
            );
        }
    }

    let bound = CALLBACK.replace("infallible;", "infallible bind crate::host::double;");
    let wrong = bound.replace("twice(value) + 2", "missing + 2");
    let error = inline(JSON_BINDINGS, wrong.as_bytes(), builder);
    json_failure(
        error,
        "SPX-INLINE003",
        Some("SPX-T202"),
        Some((6, 9)),
        Some((12, 50)),
    );
    refused(inline(BINDINGS, wrong.as_bytes(), builder), "SPX-INLINE003");
}

#[cfg(unix)]
#[test]
fn bindings_report_keeps_private_paths_out_of_builder_arguments_and_source() {
    let host = CALLBACK.replace(
        "infallible;",
        "infallible bind crate::host::private_marker;",
    );
    let doc = inspect_private_binding(&host, "path");
    assert_eq!(doc["bindings"][0]["path"], "crate::host::private_marker");
}

#[cfg(unix)]
#[test]
fn closure_preview_keeps_body_out_of_builder_arguments_and_source() {
    let host = CALLBACK.replace(
        "infallible;",
        "infallible bind { |x| crate::host::private_marker(x) };",
    );
    let doc = inspect_private_binding(&host, "closure");
    assert_eq!(doc["schema"], "semaprax.inline-bindings.v2");
    assert_eq!(
        doc["bindings"][0].get("path"),
        Some(&serde_json::Value::Null)
    );
}

#[cfg(unix)]
fn inspect_private_binding(host: &str, kind: &str) -> serde_json::Value {
    use std::os::unix::fs::PermissionsExt;
    let root = env::temp_dir().join(format!("inline-bindings-{kind}-{}", std::process::id()));
    fs::create_dir(&root).unwrap();
    let builder = root.join("inspect");
    fs::write(&builder, br#"#!/bin/sh
[ "$*" = "preview --stdin --rust-api --diagnostic-json --export math.apply --import math.twice --capability host.math" ] || exit 1
source=$(/bin/cat)
case "$source" in *private_marker*|*crate::*|*" bind "*) exit 1;; esac
case "$source" in *"import rust fn twice"*) printf 'SDK accepted\n';; *) exit 1;; esac
"#).unwrap();
    fs::set_permissions(&builder, fs::Permissions::from_mode(0o700)).unwrap();
    let api = inline(PREVIEW, host.as_bytes(), Some(&builder));
    let report = inline(BINDINGS, host.as_bytes(), Some(&builder));
    fs::remove_dir_all(root).unwrap();
    assert!(api.status.success() && api.stderr.is_empty(), "{api:?}");
    assert_eq!(api.stdout, b"SDK accepted\n");
    assert!(
        report.status.success() && report.stderr.is_empty(),
        "{report:?}"
    );
    serde_json::from_slice(&report.stdout).unwrap()
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn private_fn_keeps_transitive_callbacks_checked_and_reports_the_helper_location() {
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let preview = |host: &str| inline(PREVIEW, host.as_bytes(), Some(Path::new(&path)));
    let host = r#"semaprax! {
    mod math;
    permit { host.math }
    import rust fn twice(value: i64) -> i64 effects { host.math } failure infallible;
    private fn checked(x: i64) -> i64 uses { host.math } requires (x > 0) {
        twice(x)
    }
    fn apply(value: i64) -> i64 uses { host.math } { checked(value) + 2 }
}"#;
    let out = preview(host);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    let api = std::str::from_utf8(&out.stdout).unwrap();
    assert_eq!(api.matches("\nexport ").count(), 1);
    assert!(api.contains("export math.apply ") && api.contains("import math.twice "));
    assert!(!api.contains("math.checked"));
    // A direct Rust import requires its effects on the helper. Ordinary
    // calls may derive a missing uses clause from the permitted callee.
    refused(
        preview(&host.replace("uses { host.math } requires", "requires")),
        "SPX-B107",
    );
    let derived = preview(&host.replace("uses { host.math } { checked", "{ checked"));
    assert!(
        derived.status.success() && derived.stderr.is_empty(),
        "{derived:?}"
    );
    assert_eq!(derived.stdout, out.stdout);
    // An explicitly narrower caller must fail even with both effects
    // permitted and selected for the SDK.
    let both = host.replace("host.math", "host.audit, host.math");
    let complete = preview(&both);
    assert!(complete.status.success(), "{complete:?}");
    let narrow = both.replace(
        "uses { host.audit, host.math } { checked",
        "uses { host.audit } { checked",
    );
    refused(preview(&narrow), "SPX-E102");
    refused(
        preview(&host.replace("twice(x)", "missing")),
        "SPX-INLINE003 <stdin>:6:9 ",
    );
    refused(
        preview(&host.replace("requires (x > 0)", "requires (twice(x) > 0)")),
        "SPX-INLINE003",
    );
}

const BRANCH_ARMS: &str = r#"semaprax! {
    mod math;
    permit { host.events }
    import rust fn record(value: i64) -> ()
        effects { host.events }
        failure status "host.events.v1";
    import rust fn notify(value: i64) -> unit
        effects { host.events }
        failure infallible;
    fn apply(value: i64) -> i64 uses { host.events } {
        let result_value = if value == 0 { 40 } else {
            record(value);
            let adjusted = value + 1;
            if adjusted > 1 { notify(adjusted); adjusted } else { 0 }
        };
        result_value + 2
    }
}"#;

#[test]
fn branch_arm_statements_stay_local_to_conditional_bodies() {
    for replacement in [
        "adjusted = 0; adjusted",
        "notify!(adjusted); adjusted",
        "unknown(adjusted); adjusted",
        "notify(adjusted);",
        "let other = adjusted;",
        "{ notify(adjusted); adjusted }",
    ] {
        let host = BRANCH_ARMS.replace("notify(adjusted); adjusted", replacement);
        refused(inline(PREVIEW, host.as_bytes(), None), "SPX-INLINE002");
    }
    for clause in ["requires", "ensures"] {
        let host = BRANCH_ARMS.replace(
            "uses { host.events } {",
            &format!("uses {{ host.events }} {clause} (if true {{ let ok = true; ok }} else {{ false }}) {{"),
        );
        refused(inline(PREVIEW, host.as_bytes(), None), "SPX-INLINE002");
    }
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn branch_arm_preview_matches_lowered_unit_calls_and_checks_skipped_code() {
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let builder = Path::new(&path);
    let explicit = r#"module inline.math;

permit { host.events }

@id("math.host")
interface InlineHost permits { host.events } {
    @id("math.record")
    import rust fn record(value: i64) -> unit effects { host.events } failure status "host.events.v1";
    @id("math.notify")
    import rust fn notify(value: i64) -> unit effects { host.events } failure infallible;
}

@id("math.apply")
fn apply(value: i64) -> i64 uses { host.events } { let result_value = if value == 0 { 40 } else { let _ = record (value); let adjusted = value + 1; if adjusted > 1 { let _ = notify (adjusted); adjusted } else { 0 } }; result_value + 2 }

@id("math.main")
fn main() -> i64 { 0 }
"#;
    let mut direct = Command::new(builder);
    direct.env_clear().args([
        "preview",
        "--stdin",
        "--rust-api",
        "--diagnostic-json",
        "--export",
        "math.apply",
        "--import",
        "math.record",
        "--import",
        "math.notify",
        "--capability",
        "host.events",
    ]);
    let reference = run(direct, explicit.as_bytes());
    assert!(
        reference.status.success() && reference.stderr.is_empty(),
        "{reference:?}"
    );
    let preview = |host: &str| inline(PREVIEW, host.as_bytes(), Some(builder));
    let out = preview(BRANCH_ARMS);
    assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
    assert_eq!(out.stdout, reference.stdout);

    // The branch cannot execute, but the SDK must still resolve its bindings
    // and type-check the arguments of its nested unit call.
    let skipped = BRANCH_ARMS.replace("value == 0", "true");
    for (from, to, code, location) in [
        (
            "value + 1",
            "value + missing_limit",
            "SPX-T202",
            "<stdin>:13:36 ",
        ),
        (
            "notify(adjusted)",
            "notify(false)",
            "SPX-B107",
            "<stdin>:14:38 ",
        ),
    ] {
        let bad = preview(&skipped.replace(from, to));
        let error = String::from_utf8_lossy(&bad.stderr);
        assert!(error.contains(code) && error.contains(location), "{error}");
        assert!(!error.contains("missing_limit"));
        refused(bad, "SPX-INLINE003");
    }
}

const SOURCE_PREVIEW: &[&str] = &["preview", "--source"];
const JSON_SOURCE_PREVIEW: &[&str] = &["preview", "--source", "--diagnostic-json"];

#[test]
fn source_preview_rejects_mixed_options_bad_input_and_missing_or_refusing_builder() {
    for args in [
        &["preview", "--source", "--rust-api"][..],
        &["preview", "--rust-api", "--source"],
        &["preview", "--source", "--bindings"],
        &["preview", "--bindings", "--source"],
        &["preview", "--source", "--source"],
        &["preview", "--diagnostic-json", "--source"],
        &[
            "preview",
            "--source",
            "--diagnostic-json",
            "--diagnostic-json",
        ],
    ] {
        let out = inline(args, b"", None);
        assert_eq!(out.status.code(), Some(2), "{args:?} {out:?}");
        assert!(out.stdout.is_empty() && out.stderr.starts_with(b"usage:"));
    }
    for (input, builder, code) in [
        (&b"fn PRIVATE_MARKER("[..], None, "SPX-INLINE002"),
        (HOST.as_bytes(), None, "SPX-INLINE001"),
        (
            HOST.as_bytes(),
            Some(Path::new(env!("CARGO_BIN_EXE_semaprax-inline"))),
            "SPX-INLINE003",
        ),
    ] {
        json_failure(
            inline(JSON_SOURCE_PREVIEW, input, builder),
            code,
            None,
            None,
            None,
        );
    }
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn source_preview_lowers_nested_unit_calls_and_private_helpers_without_host_paths() {
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let host = r#"fn unrelated() { panic!("PRIVATE_MARKER"); }
semaprax! {
    mod math;
    permit { host.events }
    import rust fn record(value: i64) -> () effects { host.events }
        failure status "host.events.v1" bind crate::host::save;
    private fn checked(x: i64) -> i64 uses { host.events } {
        if x > 0 { record(x); let adjusted = x + 1; adjusted } else { 0 }
    }
    fn apply(value: i64) -> i64 uses { host.events } { checked(value) + 2 }
}"#;
    let expected = r#"module inline.math;

permit { host.events }

@id("math.host")
interface InlineHost permits { host.events } {
    @id("math.record")
    import rust fn record(value: i64) -> unit effects { host.events } failure status "host.events.v1";
}

@id("math.checked")
fn checked(x: i64) -> i64 uses { host.events } { if x > 0 { let _ = record (x); let adjusted = x + 1; adjusted } else { 0 } }

@id("math.apply")
fn apply(value: i64) -> i64 uses { host.events } { checked (value) + 2 }

@id("math.main")
fn main() -> i64 { 0 }
"#;
    for args in [SOURCE_PREVIEW, JSON_SOURCE_PREVIEW] {
        let out = inline(args, host.as_bytes(), Some(Path::new(&path)));
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        assert_eq!(String::from_utf8(out.stdout).unwrap(), expected);
    }
    let failure = semaprax_inline::write_source(host.as_bytes(), &mut [][..]).unwrap_err();
    assert!(failure
        .to_string()
        .starts_with("SPX-INLINE003 cannot write"));
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn source_preview_preserves_literal_bytes_and_withholds_rejected_source() {
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let builder = Some(Path::new(&path));
    let (prefix, rest) = HOST.split_once("source r#\"").unwrap();
    let (source, suffix) = rest.split_once("\"#;").unwrap();
    let crlf = source.trim_end_matches('\n').replace('\n', "\r\n");
    let literal = serde_json::to_string(&crlf).unwrap();
    let cooked = format!("{prefix}source {literal};{suffix}");
    for (host, expected) in [(HOST, source), (cooked.as_str(), crlf.as_str())] {
        let out = inline(SOURCE_PREVIEW, host.as_bytes(), builder);
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        assert_eq!(out.stdout, expected.as_bytes());
    }

    let bad = HOST.replace(
        "twice(value) + 2",
        r#"string_len("雪") + missing_limit // PRIVATE_MARKER"#,
    );
    refused(inline(SOURCE_PREVIEW, bad.as_bytes(), builder), "SPX-T202");
    json_failure(
        inline(JSON_SOURCE_PREVIEW, bad.as_bytes(), builder),
        "SPX-INLINE003",
        Some("SPX-T202"),
        Some((27, 23)),
        Some((19, 23)),
    );
}

#[test]
fn closure_preview_refuses_nonclosures_and_dollars_without_disclosing_tokens() {
    for body in ["PRIVATE_MARKER", "|x| PRIVATE_MARKER!($x)"] {
        let host = CALLBACK.replace("infallible;", &format!("infallible bind {{ {body} }};"));
        refused(inline(PREVIEW, host.as_bytes(), None), "SPX-INLINE002");
        json_failure(
            inline(JSON_BINDINGS, host.as_bytes(), None),
            "SPX-INLINE002",
            None,
            None,
            None,
        );
    }
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn closure_preview_preserves_sdk_and_source_and_reports_only_local_paths() {
    use serde_json::json;
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let preview = |args: &[&str], host: &str| {
        let out = inline(args, host.as_bytes(), Some(Path::new(&path)));
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let path_only = CALLBACK.replace("infallible;", "infallible bind crate::host::double;");
    let closure = path_only.replace("crate::host::double", "{ |x| x.saturating_mul(2) }");
    let mixed = BOUND.replace(
        "bind crate::host::double;",
        "bind { |x| crate::host::double(x) };",
    );
    for (original, changed) in [(path_only.as_str(), &closure), (BOUND, &mixed)] {
        for args in [PREVIEW, SOURCE_PREVIEW] {
            let actual = preview(args, changed);
            assert_eq!(actual, preview(args, original));
            assert!(!actual.contains("crate::") && !actual.contains("saturating_mul"));
        }
        let mut expected: serde_json::Value =
            serde_json::from_str(&preview(BINDINGS, original)).unwrap();
        assert_eq!(expected["schema"], "semaprax.inline-bindings.v1");
        assert_eq!(expected["bindings"][0]["path"], "crate::host::double");
        expected["schema"] = json!("semaprax.inline-bindings.v2");
        expected["bindings"][0]["path"] = json!(null);
        assert_eq!(preview(BINDINGS, changed), format!("{expected}\n"));
    }
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn closure_preview_maps_errors_after_a_multiline_closure_to_the_host() {
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let host = CALLBACK
        .replace(
            "infallible;",
            "infallible bind {\n        |x| x.saturating_mul(2)\n    };",
        )
        .replace("twice(value) + 2", "missing + 2");
    json_failure(
        inline(JSON_BINDINGS, host.as_bytes(), Some(Path::new(&path))),
        "SPX-INLINE003",
        Some("SPX-T202"),
        Some((8, 9)),
        Some((12, 50)),
    );
}

const OWNED_INLINE: &str = r#"semaprax! {
    mod packet;
    owned;
    fn size(input: &[u8]) -> u64 { byte_len(input) }
    private fn positive(n: i64) -> bool { n > 0 }
    fn length(text: &str) -> i64 { str_len_bytes(text) }
    fn copy(input: &[u8]) -> Vec<u8> { bytes_copy(input) }
    fn accept(n: i64, enabled: bool) -> bool { if enabled { positive(n) } else { false } }
}"#;

#[test]
fn owned_inline_rejects_unsupported_types_contracts_and_callbacks_locally() {
    for (from, to) in [
        ("&[u8]", "&mut [u8]"),
        ("&str", "String"),
        ("-> Vec<u8>", "-> &[u8]"),
        ("-> u64", "-> usize"),
        ("-> u64", "-> u64 requires (true)"),
        ("-> u64", "-> u64 ensures (true)"),
        ("owned;", "owned; permit { host.events }"),
        (
            "owned;",
            "owned; import rust fn record(x: i64) -> () effects { host.events } failure infallible;",
        ),
        ("owned;", ""),
    ] {
        let host = OWNED_INLINE.replace(from, to);
        assert_ne!(host, OWNED_INLINE);
        json_failure(
            inline(JSON_SOURCE_PREVIEW, host.as_bytes(), None),
            "SPX-INLINE002",
            None,
            None,
            None,
        );
    }
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn owned_inline_preview_matches_direct_sdk_and_keeps_private_helpers_in_source_only() {
    use serde_json::json;
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let builder = Path::new(&path);
    let source = br#"module inline.packet;

@id("packet.size")
fn size(input: borrow Slice<u8>) -> usize { byte_len (input) }

@id("packet.positive")
fn positive(n: i64) -> bool { n > 0 }

@id("packet.length")
fn length(text: borrow str) -> i64 { str_len_bytes (text) }

@id("packet.copy")
fn copy(input: borrow Slice<u8>) -> Bytes { bytes_copy (input) }

@id("packet.accept")
fn accept(n: i64, enabled: bool) -> bool { if enabled { positive (n) } else { false } }

@id("packet.main")
fn main() -> i64 { 0 }
"#;
    let ids = [
        "packet.accept",
        "packet.copy",
        "packet.length",
        "packet.size",
    ];
    let mut command = Command::new(builder);
    command
        .env_clear()
        .args(["preview-owned", "--stdin", "--diagnostic-json"]);
    for id in ids {
        command.args(["--export", id]);
    }
    let direct = run(command, source);
    assert!(
        direct.status.success() && direct.stderr.is_empty(),
        "{direct:?}"
    );
    let report: serde_json::Value = serde_json::from_slice(&direct.stdout).unwrap();
    assert_eq!(
        report["schema"],
        "semaprax.standalone-owned-rust-sdk-preview.v1"
    );
    let exports = report["exports"].as_array().unwrap();
    assert_eq!(
        exports
            .iter()
            .map(|row| row["id"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ids
    );
    let preview = |args: &[&str]| {
        let out = inline(args, OWNED_INLINE.as_bytes(), Some(builder));
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        out.stdout
    };
    assert_eq!(preview(SOURCE_PREVIEW), source.as_slice());
    assert_eq!(preview(PREVIEW), direct.stdout);
    assert_eq!(preview(JSON_PREVIEW), direct.stdout);
    let bindings = json!({
        "schema":"semaprax.inline-bindings.v1", "module":"packet",
        "capabilities":[], "bindings":[]
    });
    assert_eq!(preview(BINDINGS), format!("{bindings}\n").as_bytes());
}

#[test]
fn owned_inline_withholds_output_until_the_sdk_accepts_the_module() {
    let refusing_builder = Path::new(env!("CARGO_BIN_EXE_semaprax-inline"));
    for mode in [JSON_PREVIEW, JSON_SOURCE_PREVIEW, JSON_BINDINGS] {
        json_failure(
            inline(mode, OWNED_INLINE.as_bytes(), Some(refusing_builder)),
            "SPX-INLINE003",
            None,
            None,
            None,
        );
    }
}

const OWNED_VARIANTS: &str = r#"semaprax! {
    mod packet;
    owned;
    fn parse(input: &[u8], valid: bool) -> Result<Vec<u8>, i64> {
        if valid { Ok(bytes_copy(input)) } else { Err(-7) }
    }
    fn maybe(input: &[u8], keep: bool) -> Option<Vec<u8>> {
        if keep { Some(bytes_copy(input)) } else { None }
    }
    fn absent() -> Option<Vec<u8>> { None }
}"#;

#[test]
fn owned_inline_variants_refuse_wrong_types_constructors_and_unsafe_tokens_locally() {
    for (from, to) in [
        ("Option<Vec<u8>>", "Option<i64>"),
        ("Result<Vec<u8>, i64>", "Result<Vec<u8>, u64>"),
        ("Some(bytes_copy(input))", "Ok(bytes_copy(input))"),
        ("Err(-7)", "None"),
        ("Err(-7)", "Err(unsafe { -7 })"),
        (
            "Some(bytes_copy(input))",
            "Some(unsafe { bytes_copy(input) })",
        ),
    ] {
        let host = OWNED_VARIANTS.replace(from, to);
        assert_ne!(host, OWNED_VARIANTS);
        refused(inline(PREVIEW, host.as_bytes(), None), "SPX-INLINE002");
    }
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn owned_inline_variants_lower_tails_and_preserve_nested_rust_results() {
    use serde_json::json;
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let preview = |args: &[&str]| {
        let out = inline(args, OWNED_VARIANTS.as_bytes(), Some(Path::new(&path)));
        assert!(out.status.success() && out.stderr.is_empty(), "{out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    let source = preview(SOURCE_PREVIEW);
    let compact = source.split_whitespace().collect::<String>();
    for expected in [
        "fnabsent()->Option<Bytes>{Option<Bytes>::None{}}",
        "ifkeep{Option<Bytes>::Some{value:bytes_copy(input)}}else{Option<Bytes>::None{}}",
        "ifvalid{Result<Bytes,i64>::Ok{value:bytes_copy(input)}}else{Result<Bytes,i64>::Err{error:-7}}",
    ] {
        assert!(compact.contains(expected), "{source}");
    }
    let report: serde_json::Value = serde_json::from_str(&preview(PREVIEW)).unwrap();
    assert_eq!(
        report["schema"],
        "semaprax.standalone-owned-rust-sdk-preview.v1"
    );
    assert_eq!(
        report["exports"],
        json!([
            {"id":"packet.absent","signature":"pub fn spx_packet_dot_absent(&mut self)->Result<Option<Vec<u8>>,CallError>"},
            {"id":"packet.maybe","signature":"pub fn spx_packet_dot_maybe(&mut self,arg_0:&[u8],arg_1:bool)->Result<Option<Vec<u8>>,CallError>"},
            {"id":"packet.parse","signature":"pub fn spx_packet_dot_parse(&mut self,arg_0:&[u8],arg_1:bool)->Result<Result<Vec<u8>,i64>,CallError>"}
        ])
    );
}

#[test]
#[ignore = "requires SEMAPRAX_INLINE_BUILDER pointing to the matching SDK builder"]
fn owned_inline_maps_variant_payload_errors_after_unicode_comments() {
    let path = env::var_os(BUILDER).expect("set SEMAPRAX_INLINE_BUILDER");
    let option = "semaprax! { mod packet; owned; fn read(input: &[u8]) -> Option<Vec<u8>> { Some(bytes_copy(/* 雪🌍 */ missing)) } }";
    let result = option
        .replace("Option<Vec<u8>>", "Result<Vec<u8>, i64>")
        .replace("Some(", "Ok(");
    for (host, rust, lowered) in [(option, 100, 94), (result.as_str(), 103, 102)] {
        json_failure(
            inline(JSON_PREVIEW, host.as_bytes(), Some(Path::new(&path))),
            "SPX-INLINE003",
            Some("SPX-T202"),
            Some((1, rust)),
            Some((4, lowered)),
        );
    }
}
