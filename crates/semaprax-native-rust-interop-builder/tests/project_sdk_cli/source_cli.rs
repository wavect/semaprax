use super::{absolute_missing, binary, effectful_tools_available, invoke, stderr};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::Write;
use std::path::Path;
use std::process::{Output, Stdio};

const CALLBACK: &[u8] = include_bytes!("../../../../examples/calculator-rust/callback.spx");
const SELECTION: &[&str] = &[
    "--export",
    "calculator.callback.apply",
    "--import",
    "calculator.callback.adjust",
];

fn build(output: &Path, selections: &[&str], source: &[u8]) -> Output {
    let mut child = binary()
        .args(["source", "--stdin"])
        .args(selections)
        .arg("--output")
        .arg(output)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(source).unwrap();
    child.wait_with_output().unwrap()
}

#[test]
fn source_requires_explicit_disjoint_bounded_selections() {
    let (_root, output) = absolute_missing("secret-path");
    let path = output.to_str().unwrap();
    let long = "x".repeat(129);
    for args in [
        vec!["--export", "a"],
        vec!["--stdin", "--import", "b"],
        vec!["--stdin", "--export", "a", "--stdin"],
        vec![
            "--stdin",
            "--export",
            "a",
            "--diagnostic-json",
            "--diagnostic-json",
        ],
        vec!["--stdin", "--export", "a", "--export", "a"],
        vec!["--stdin", "--export", "a", "--import", "a"],
        vec!["--stdin", "--export", "a", "--import", "b", "--import", "b"],
        vec![
            "--stdin",
            "--export",
            "a",
            "--capability",
            "c",
            "--capability",
            "c",
        ],
        vec!["--stdin", "--export", "a", "--manifest-path", path],
        vec!["--stdin", "--export", "a", "--output", path],
        vec!["--stdin", "--export", "a", "--capability"],
        vec!["--stdin", "--export", "a", "trailing"],
        vec!["--stdin", "--export", "a", "--import", ""],
        vec!["--stdin", "--export", "bad/id"],
        vec!["--stdin", "--export", long.as_str()],
    ] {
        let mut command = vec!["source"];
        command.extend(args);
        command.extend(["--output", path]);
        let result = invoke(&command);
        assert_eq!(result.status.code(), Some(2));
        assert!(result.stdout.is_empty());
        assert_eq!(
            stderr(&result),
            "SPX-B112: invalid Native Rust SDK source options\n"
        );
    }
    for tail in [&[][..], &["--output", "relative"][..]] {
        let mut command = vec!["source", "--stdin", "--export", "a"];
        command.extend_from_slice(tail);
        assert_eq!(invoke(&command).status.code(), Some(2));
    }
    assert!(!output.exists());
}

#[test]
fn source_refuses_invalid_input_and_unknown_selections_without_disclosure() {
    let (_root, output) = absolute_missing("secret-path");
    for bytes in [&[][..], &b"secret\xff"[..]] {
        let result = build(&output, SELECTION, bytes);
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stdout.is_empty());
        assert_eq!(
            stderr(&result),
            "SPX-B112: expected bounded UTF-8 source on stdin\n"
        );
    }
    let unsupported = br#"module secret;
@id("secret.double") fn double(x:f64)->f64 { x + x }
@id("secret.main") fn main()->i64 { 0 }
"#;
    let extra = [SELECTION, &["--capability", "secret.extra"]].concat();
    for (options, source) in [
        (&["--export", "secret.double"][..], &unsupported[..]),
        (SELECTION, &b"module secret; fn broken("[..]),
        (&["--export", "secret.unknown"][..], CALLBACK),
        (&["--export", "calculator.callback.apply"][..], CALLBACK),
        (
            &[
                "--export",
                "calculator.callback.apply",
                "--import",
                "secret.unknown",
            ][..],
            CALLBACK,
        ),
        (extra.as_slice(), CALLBACK),
    ] {
        let result = build(&output, options, source);
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stdout.is_empty());
        let message = stderr(&result);
        let code = message
            .strip_suffix(": Native Rust SDK source build failed\n")
            .unwrap();
        assert_eq!(code.len(), 8);
        assert!(code.starts_with("SPX-"));
        assert!(!output.exists());
    }
}

#[test]
fn source_diagnostic_json_locates_bad_argument_without_publishing() {
    let (_root, output) = absolute_missing("secret-path");
    let source = std::str::from_utf8(CALLBACK)
        .unwrap()
        .replace("apply(19, 23)", "// secret café\r\n    apply(true, 23)");
    let start = source.find("true").unwrap();
    let expected = serde_json::json!({
        "code": "SPX-T205",
        "schema": "semaprax.native-rust-sdk-diagnostic.v1",
        "span": {"end": start + "true".len(), "start": start},
    });
    let args = [SELECTION, &["--diagnostic-json"]].concat();
    for (options, message) in [
        (args.as_slice(), format!("{expected}\n")),
        (
            SELECTION,
            "SPX-T205: Native Rust SDK source build failed\n".to_owned(),
        ),
    ] {
        let result = build(&output, options, source.as_bytes());
        assert_eq!(result.status.code(), Some(1));
        assert!(result.stdout.is_empty());
        assert_eq!(stderr(&result), message);
        assert!(!output.exists());
    }
}

#[test]
fn configured_source_callback_binds_published_manifest_and_refuses_reuse() {
    if !effectful_tools_available() {
        return;
    }
    let (_root, output) = absolute_missing("callback-sdk");
    let result = build(&output, SELECTION, CALLBACK);
    assert!(result.status.success(), "{}", stderr(&result));
    assert!(result.stderr.is_empty());
    let json: serde_json::Value = serde_json::from_slice(&result.stdout).unwrap();
    assert_eq!(result.stdout, format!("{json}\n").as_bytes());
    assert_eq!(
        json.as_object().unwrap().keys().collect::<Vec<_>>(),
        ["crate_name", "manifest_digest", "schema", "target_triple"]
    );
    assert_eq!(json["schema"], "semaprax.native-rust-sdk-result.v1");
    assert_eq!(json["crate_name"], "semaprax-generated-native-rust-sdk");
    assert!(!json["target_triple"].as_str().unwrap().is_empty());
    let path = output.join("semaprax.native-rust-sdk.json");
    let manifest = fs::read(&path).unwrap();
    let mut digest = Sha256::new();
    digest.update(b"semaprax.native-rust-sdk.manifest.v1\0");
    digest.update(&manifest);
    let expected = format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(digest.finalize())
    );
    assert_eq!(json["manifest_digest"], expected);
    let again = build(&output, SELECTION, CALLBACK);
    assert_eq!(again.status.code(), Some(1));
    assert!(again.stdout.is_empty());
    assert_eq!(fs::read(path).unwrap(), manifest);
}
