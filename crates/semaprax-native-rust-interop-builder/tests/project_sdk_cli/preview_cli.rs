use super::{binary, stderr, TestRoot};
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Output, Stdio};

const MIXED: &str = include_str!("../../../../examples/calculator-rust/functions/math.spx");
const ARGS: &[&str] = &[
    "--stdin",
    "--export",
    "calculator.apply",
    "--import",
    "host.double",
    "--import",
    "host.adjust",
    "--capability",
    "host.math",
];

fn preview(args: &[&str], input: &[u8]) -> Output {
    let dir = TestRoot::new();
    let mut command = binary();
    for tool in [
        "CLANG",
        "RUSTC",
        "SEMAPRAX_ARCHIVER",
        "SEMAPRAX_LINKER",
        "SEMAPRAX_VCTOOLS",
    ] {
        command.env_remove(tool);
    }
    let mut child = command
        .current_dir(&dir.0)
        .arg("preview")
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    assert_eq!(std::fs::read_dir(&dir.0).unwrap().count(), 0);
    output
}

fn success(args: &[&str], input: &str) -> String {
    let result = preview(args, input.as_bytes());
    assert_eq!(result.status.code(), Some(0), "{}", stderr(&result));
    assert!(result.stderr.is_empty());
    String::from_utf8(result.stdout).unwrap()
}

#[test]
fn preview_cli_mixed_and_collision_without_tools() {
    let mut args = ARGS.to_vec();
    args.push("--json");
    let bytes = success(&args, MIXED);
    args.swap(4, 6);
    assert_eq!(bytes, success(&args, MIXED));
    let api: Value = serde_json::from_str(&bytes).unwrap();
    assert_eq!(bytes, format!("{api}\n"));
    assert_eq!(api.as_object().unwrap().len(), 8);
    assert_eq!(api["schema"], "semaprax.native-rust-sdk-preview.v1");
    assert_eq!(api["module"], "calculator.functions");
    assert_eq!(api["capabilities"], json!(["host.math"]));
    for field in ["descriptor_digest", "source_revision"] {
        let digest = api[field]
            .as_str()
            .unwrap()
            .strip_prefix("sha256:")
            .unwrap();
        assert_eq!(digest.len(), 64);
        assert!(digest.bytes().all(|b| b.is_ascii_hexdigit()));
    }
    let target = api["target_triple"].as_str().unwrap();
    assert!(!target.is_empty());
    assert_eq!(
        api["exports"],
        json!([{
            "id":"calculator.apply",
            "encoded":"pub fn spx_calculator_dot_apply(&mut self,arg_0: i64)->Result<i64,NativeRustSdkCallError>",
            "direct":"pub fn apply(&mut self,arg_0: i64)->Result<i64,NativeRustSdkCallError>",
            "callback":"pub fn apply_callback(&mut self)->impl FnMut(i64,)->Result<i64,NativeRustSdkCallError> + '_"
        }])
    );
    assert_eq!(
        api["imports"],
        json!([
            {"id":"host.adjust","encoded":"fn spx_host_dot_adjust(&mut self,arg_0: i64)->NativeRustSdkImportResult<i64>;",
            "failure_domain":"host.math.v1","host":{"name":"adjust","functions":"FnMut(i64,)->Result<i64,ImportError>","callbacks":"FnMut(i64,)->NativeRustSdkImportResult<i64>"}},
            {"id":"host.double","encoded":"fn spx_host_dot_double(&mut self,arg_0: i64)->NativeRustSdkImportResult<i64>;",
            "failure_domain":null,"host":{"name":"double","functions":"FnMut(i64,)->i64","callbacks":"FnMut(i64,)->NativeRustSdkImportResult<i64>"}}
        ])
    );
    let plain = success(ARGS, MIXED);
    assert!(plain.starts_with(&format!(
        "calculator.functions ({target})\ncapabilities [host.math]\n"
    )));
    assert!(plain.contains("  failure status \"host.math.v1\"\n"));
    assert!(plain.contains("  Functions.adjust  FnMut(i64,)->Result<i64,ImportError>\n"));
    assert!(plain.contains("  Callbacks.double  FnMut(i64,)->NativeRustSdkImportResult<i64>\n"));
    for key in ["encoded", "direct", "callback"] {
        assert!(plain.contains(api["exports"][0][key].as_str().unwrap()));
    }

    let mut host_args = [ARGS, &["--rust-host"]].concat();
    let host = success(&host_args, MIXED);
    assert_eq!(
        host,
        r#"use semaprax_generated_native_rust_sdk::{NativeRustSdkImportResult, NativeRustSdkImports};

pub struct Host;

impl NativeRustSdkImports for Host {
    fn spx_host_dot_adjust(&mut self,arg_0: i64)->NativeRustSdkImportResult<i64> {
        let _ = arg_0;
        NativeRustSdkImportResult::HostFailure
    }
    fn spx_host_dot_double(&mut self,arg_0: i64)->NativeRustSdkImportResult<i64> {
        let _ = arg_0;
        NativeRustSdkImportResult::HostFailure
    }
}
"#
    );
    host_args.swap(4, 6);
    assert_eq!(host, success(&host_args, MIXED));

    let varied = MIXED
        .replace("twice(value: i64)", "twice()")
        .replace("adjust(value: i64)", "adjust(value: i64, positive: bool)")
        .replace("adjust(twice(value))", "adjust(twice(), value > 0)");
    let varied_host = success(&host_args, &varied);
    assert!(varied_host.contains("fn spx_host_dot_double(&mut self)->NativeRustSdkImportResult<i64> {\n        NativeRustSdkImportResult::HostFailure"));
    assert!(varied_host.contains("fn spx_host_dot_adjust(&mut self,arg_0: i64, arg_1: bool)->NativeRustSdkImportResult<i64> {\n        let _ = arg_0;\n        let _ = arg_1;"));

    // Neither import can use its short name. The encoded trait is complete
    // and canonically ordered even when both stable IDs end in "adjust".
    host_args[6] = "other.adjust";
    let ambiguous = MIXED.replace("host.double", "other.adjust");
    assert_eq!(
        success(&host_args, &ambiguous),
        host.replace("spx_host_dot_double", "spx_other_dot_adjust")
    );
    let empty = r#"module words;
@id("words.answer") fn answer() -> i64 { 42 }
@id("words.main") fn main() -> i64 { 0 }
"#;
    assert_eq!(
        success(&["--rust-host", "--stdin", "--export", "words.answer"], empty),
        "use semaprax_generated_native_rust_sdk::NativeRustSdkImports;\n\npub struct Host;\n\nimpl NativeRustSdkImports for Host {\n}\n"
    );

    args[6] = "host.apply";
    let collision = success(&args, &MIXED.replace("host.double", "host.apply"));
    let api: Value = serde_json::from_str(&collision).unwrap();
    let export = &api["exports"][0];
    assert_eq!(export.get("direct"), Some(&Value::Null));
    assert_eq!(export.get("callback"), Some(&Value::Null));
    assert!(export["encoded"].is_string());
    assert!(api["imports"]
        .as_array()
        .unwrap()
        .iter()
        .all(|i| i.get("host") == Some(&Value::Null) && i["encoded"].is_string()));
}

#[test]
fn preview_cli_refuses_authority_bytes_and_extra_flags() {
    let root = TestRoot::new();
    let path = root.0.join("secret");
    let secret = path.to_str().unwrap();
    for tail in [
        &["--output", secret][..],
        &["--manifest-path", secret],
        &["--json", "--json"],
        &["--rust-host", "--rust-host"],
        &["--rust-host", "--json"],
        &["--json", "--rust-host"],
        &["--rust-host", "--output", secret],
        &["--capability", "host.math"],
        &["--import", "calculator.apply"],
        &["--stdin"],
        &["--extra"],
        &[secret],
    ] {
        let output = preview(&[ARGS, tail].concat(), b"");
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert_eq!(
            stderr(&output),
            "SPX-B112: invalid Native Rust SDK preview options\n"
        );
    }
    let output = binary()
        .arg("source")
        .args(ARGS)
        .args(["--output", secret, "--rust-host"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert_eq!(
        stderr(&output),
        "SPX-B112: invalid Native Rust SDK source options\n"
    );
    assert!(!path.exists());
    for bytes in [&b""[..], &b"secret\xff"[..]] {
        let output = preview(ARGS, bytes);
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert_eq!(
            stderr(&output),
            "SPX-B112: expected bounded UTF-8 source on stdin\n"
        );
    }
    for args in [
        ARGS[..7].to_vec(),
        [&ARGS[..7], &["--rust-host"]].concat(),
        [ARGS, &["--json", "--capability", "secret.extra"]].concat(),
    ] {
        let output = preview(&args, MIXED.as_bytes());
        assert_eq!(output.status.code(), Some(1));
        assert!(output.stdout.is_empty());
        assert_eq!(
            stderr(&output),
            "SPX-B107: Native Rust SDK preview failed\n"
        );
    }
}
