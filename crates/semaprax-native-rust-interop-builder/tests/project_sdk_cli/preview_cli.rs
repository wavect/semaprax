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
        .env("PATH", "")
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
fn preview_cli_rust_callbacks_use_only_complete_checked_fields_without_tools() {
    let mut args = [ARGS, &["--rust-callbacks"]].concat();
    let callbacks = success(&args, MIXED);
    assert_eq!(
        callbacks,
        r#"use semaprax_generated_native_rust_sdk::{Callbacks, NativeRustSdkImportResult, NativeRustSdkImports};

pub fn callbacks() -> impl NativeRustSdkImports {
    Callbacks {
        adjust: |arg_0: i64| -> NativeRustSdkImportResult<i64> {
            let _ = arg_0;
            NativeRustSdkImportResult::HostFailure
        },
        double: |arg_0: i64| -> NativeRustSdkImportResult<i64> {
            let _ = arg_0;
            NativeRustSdkImportResult::HostFailure
        },
    }
}
"#
    );
    args.swap(4, 6);
    assert_eq!(callbacks, success(&args, MIXED));
    let varied = MIXED
        .replace("twice(value: i64)", "twice()")
        .replace("adjust(value: i64)", "adjust(value: i64, positive: bool)")
        .replace("adjust(twice(value))", "adjust(twice(), value > 0)");
    let fields = success(&args, &varied);
    assert!(fields.contains("double: || -> NativeRustSdkImportResult<i64> {\n            NativeRustSdkImportResult::HostFailure"));
    assert!(fields.contains("adjust: |arg_0: i64, arg_1: bool| -> NativeRustSdkImportResult<i64> {\n            let _ = arg_0;\n            let _ = arg_1;"));

    for id in [
        "other.adjust",
        "host.apply",
        "host.new",
        "host.type",
        "host.bad-name",
    ] {
        args[6] = id;
        let input = MIXED.replace("host.double", id);
        let refused = preview(&args, input.as_bytes());
        assert_eq!(refused.status.code(), Some(1));
        assert!(refused.stdout.is_empty());
        assert_eq!(stderr(&refused), "SPX-B112: --rust-callbacks requires imports with usable, unique Rust field names. Use --rust-host\n");
        assert!(
            success(&[&args[..ARGS.len()], &["--rust-host"]].concat(), &input)
                .contains("impl NativeRustSdkImports for Host")
        );
    }
    let missing = preview(
        &[&ARGS[..7], &["--rust-callbacks"]].concat(),
        MIXED.as_bytes(),
    );
    assert_eq!(missing.status.code(), Some(1));
    assert!(missing.stdout.is_empty());
    assert_eq!(
        stderr(&missing),
        "SPX-B107: Native Rust SDK preview failed\n"
    );
}

#[test]
fn preview_cli_rust_state_binds_every_field_to_the_checked_host() {
    let mut args = [ARGS, &["--rust-state"]].concat();
    let expected = r#"use semaprax_generated_native_rust_sdk::{Callbacks, NativeRustSdkImportResult, NativeRustSdkImports};

#[derive(Default)]
pub struct State {}

pub fn callbacks(state: &mut State) -> impl NativeRustSdkImports + '_ {
    Callbacks {
        adjust: |state: &mut State, arg_0: i64| -> NativeRustSdkImportResult<i64> {
            let _ = state;
            let _ = arg_0;
            NativeRustSdkImportResult::HostFailure
        },
        double: |state: &mut State, arg_0: i64| -> NativeRustSdkImportResult<i64> {
            let _ = state;
            let _ = arg_0;
            NativeRustSdkImportResult::HostFailure
        },
    }.with_state(state)
}
"#;
    assert_eq!(success(&args, MIXED), expected);
    args.swap(4, 6);
    assert_eq!(success(&args, MIXED), expected);

    let varied = MIXED
        .replace("twice(value: i64)", "twice()")
        .replace("adjust(value: i64)", "adjust(value: i64, positive: bool)")
        .replace("adjust(twice(value))", "adjust(twice(), value > 0)");
    let fields = success(&args, &varied);
    assert!(fields.contains("double: |state: &mut State| -> NativeRustSdkImportResult<i64> {\n            let _ = state;\n            NativeRustSdkImportResult::HostFailure"));
    assert!(fields.contains("adjust: |state: &mut State, arg_0: i64, arg_1: bool| -> NativeRustSdkImportResult<i64> {\n            let _ = state;\n            let _ = arg_0;\n            let _ = arg_1;"));

    // One unusable tail qualifies the whole host, including the other field.
    for (id, method) in [
        ("other.adjust", "spx_other_dot_adjust"),
        ("host.apply", "spx_host_dot_apply"),
        ("host.type", "spx_host_dot_type"),
    ] {
        args[6] = id;
        let qualified = expected
            .replace("Callbacks", "QualifiedCallbacks")
            .replace("adjust:", "spx_host_dot_adjust:")
            .replace("double:", &format!("{method}:"));
        let source = MIXED.replace("host.double", id);
        assert_eq!(success(&args, &source), qualified);
        args.swap(4, 6);
        assert_eq!(success(&args, &source), qualified);
        args.swap(4, 6);
    }
}

#[test]
fn preview_cli_rust_state_refuses_empty_hosts_other_modes_and_builds() {
    let empty = br#"module words;
@id("words.answer") fn answer() -> i64 { 42 }
@id("words.main") fn main() -> i64 { 0 }
"#;
    let refused = preview(
        &["--rust-state", "--stdin", "--export", "words.answer"],
        empty,
    );
    assert_eq!(refused.status.code(), Some(1));
    assert!(refused.stdout.is_empty());
    assert_eq!(
        stderr(&refused),
        "SPX-B112: --rust-state requires at least one import\n"
    );
    let missing = preview(&[&ARGS[..7], &["--rust-state"]].concat(), MIXED.as_bytes());
    assert_eq!(missing.status.code(), Some(1));
    assert!(missing.stdout.is_empty());
    assert_eq!(
        stderr(&missing),
        "SPX-B107: Native Rust SDK preview failed\n"
    );
    refuse_callback_modes_and_builds("--rust-state");
}

#[test]
fn preview_cli_rust_callbacks_refuse_other_modes_and_builds() {
    refuse_callback_modes_and_builds("--rust-callbacks");
}

fn refuse_callback_modes_and_builds(flag: &str) {
    for mode in [
        "--rust-api",
        "--rust-named",
        "--rust-state",
        "--rust-callbacks",
        "--rust-host",
        "--json",
        "--call-plan",
    ] {
        for flags in [[mode, flag], [flag, mode]] {
            let result = preview(&[ARGS, &flags].concat(), b"");
            assert_eq!(result.status.code(), Some(2));
            assert!(result.stdout.is_empty());
            assert_eq!(
                stderr(&result),
                "SPX-B112: invalid Native Rust SDK preview options\n"
            );
        }
    }
    let root = TestRoot::new();
    let result = binary()
        .arg("source")
        .args(ARGS)
        .arg("--output")
        .arg(root.0.join("out"))
        .arg(flag)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(result.status.code(), Some(2));
    assert!(result.stdout.is_empty());
    assert_eq!(
        stderr(&result),
        "SPX-B112: invalid Native Rust SDK source options\n"
    );
    assert_eq!(std::fs::read_dir(&root.0).unwrap().count(), 0);
}

#[test]
fn preview_diagnostic_json_preserves_report_and_locates_parse_failure() {
    let source = "module secret; // café\r\n@id(\"secret.apply\") fn apply unexpected";
    let start = source.find("unexpected").unwrap();
    let expected = json!({
        "code": "SPX-P106",
        "schema": "semaprax.native-rust-sdk-diagnostic.v1",
        "span": {"end": source.len(), "start": start},
    });
    let report = [ARGS, &["--json"]].concat();
    let args = [&["--diagnostic-json"][..], report.as_slice()].concat();
    assert_eq!(success(&args, MIXED), success(&report, MIXED));
    let refused = preview(&args, source.as_bytes());
    assert_eq!(refused.status.code(), Some(1));
    assert!(refused.stdout.is_empty());
    assert_eq!(stderr(&refused), format!("{expected}\n"));
}

#[test]
fn preview_diagnostic_json_uses_null_for_missing_capability() {
    let args = [&ARGS[..7], &["--diagnostic-json"]].concat();
    let refused = preview(&args, MIXED.as_bytes());
    assert_eq!(refused.status.code(), Some(1));
    assert!(refused.stdout.is_empty());
    assert_eq!(
        stderr(&refused),
        "{\"code\":\"SPX-B107\",\"schema\":\"semaprax.native-rust-sdk-diagnostic.v1\",\"span\":null}\n"
    );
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
        &["--diagnostic-json", "--diagnostic-json"],
        &["--diagnostic-json", "--json", "--rust-host"],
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

#[test]
fn call_plan_binds_source_names_and_counts_each_reachable_occurrence() {
    let source = r#"module plan;
permit { host.math }
@id("host.math")
interface HostMath permits { host.math } {
    @id("host.double")
    import rust fn twice(value: i64) -> i64
        effects { host.math }
        failure infallible;
    @id("host.adjust")
    import rust fn adjust(right: i64, left: i64) -> i64
        effects { host.math }
        failure status "host.math.v1";
}
@id("private.helper")
fn helper(n: i64) -> i64 uses { host.math } { twice(n) }
@id("calculator.pure")
fn pure_value() -> bool { true }
@id("calculator.apply")
fn apply(left: i64, right: i64, enabled: bool) -> i64 uses { host.math } {
    if enabled && helper(left) > 0 {
        adjust(helper(right), helper(left))
    } else {
        helper(left)
    }
}
@id("calculator.main")
fn main() -> i64 { 0 }
"#;
    let mut args = ARGS.to_vec();
    args.extend(["--export", "calculator.pure", "--call-plan"]);
    let bytes = success(&args, source);
    args.swap(2, 10);
    args.swap(4, 6);
    assert_eq!(bytes, success(&args, source));
    *args.last_mut().unwrap() = "--json";
    let api: Value = serde_json::from_str(&success(&args, source)).unwrap();
    let plan: Value = serde_json::from_str(&bytes).unwrap();
    assert_eq!(bytes, format!("{plan}\n"));
    let arg = |index: u8, name: &str, ty: &str| json!({"rust": format!("arg_{index}"), "source": name, "type": ty});
    // Entry + lazy RHS + both nested arguments + adjust + else.
    assert_eq!(
        plan,
        json!({
            "schema": "semaprax.native-rust-sdk-call-plan.v1",
            "module": "plan",
            "source_revision": api["source_revision"],
            "descriptor_digest": api["descriptor_digest"],
            "target_triple": api["target_triple"],
            "capabilities": ["host.math"],
            "crossing_limit": 4096,
            "exports": [
                {"id":"calculator.apply","parameters":[arg(0,"left","i64"),arg(1,"right","i64"),arg(2,"enabled","bool")],"result":"i64","crossings_upper":6},
                {"id":"calculator.pure","parameters":[],"result":"bool","crossings_upper":1}
            ],
            "imports": [
                {"id":"host.adjust","parameters":[arg(0,"right","i64"),arg(1,"left","i64")],"result":"i64","failure_domain":"host.math.v1"},
                {"id":"host.double","parameters":[arg(0,"value","i64")],"result":"i64","failure_domain":null}
            ]
        })
    );
}

fn crossing_limit_fixture(mode: &str) -> String {
    use std::fmt::Write as _;
    let mut source = String::from(
        r#"module expansion;
permit { host.math }
@id("host.math")
interface HostMath permits { host.math } {
    @id("host.double")
    import rust fn twice(value: i64) -> i64
        effects { host.math }
        failure infallible;
}
@id("layer.step1")
fn layer_1(n: i64) -> i64 uses { host.math } { twice(n) }
"#,
    );
    // Each level calls the previous one twice and the host once. Level
    // twelve needs 4095 imports, leaving exactly one slot for entry.
    for i in 2..=12 {
        let prev = i - 1;
        writeln!(
            source,
            r#"@id("layer.step{i}")
fn layer_{i}(n: i64) -> i64 uses {{ host.math }} {{ twice(layer_{prev}(layer_{prev}(n))) }}"#
        )
        .unwrap();
    }
    source.push_str(
        r#"@id("over.limit")
fn over_limit(n: i64) -> i64 uses { host.math } { twice(layer_12(n)) }
@id("expansion.main")
fn main() -> i64 { 0 }
"#,
    );
    let args = [
        mode,
        "--stdin",
        "--export",
        "over.limit",
        "--export",
        "layer.step12",
        "--import",
        "host.double",
        "--capability",
        "host.math",
    ];
    success(&args, &source)
}

#[test]
fn call_plan_keeps_exact_limit_and_marks_one_more_inconclusive() {
    let plan: Value = serde_json::from_str(&crossing_limit_fixture("--call-plan")).unwrap();
    let exports = plan["exports"].as_array().unwrap();
    assert_eq!(exports.len(), 2);
    assert_eq!(exports[0]["id"], "layer.step12");
    assert_eq!(exports[0]["crossings_upper"], 4096);
    assert_eq!(exports[1]["id"], "over.limit");
    assert_eq!(exports[1].get("crossings_upper"), Some(&Value::Null));
}

#[test]
fn call_plan_refuses_conflicts_and_unadmitted_selection_before_publication() {
    let root = TestRoot::new();
    let output = root.0.join("forbidden");
    for tail in [
        &["--call-plan", "--call-plan"][..],
        &["--call-plan", "--json"],
        &["--json", "--call-plan"],
        &["--call-plan", "--rust-host"],
        &["--rust-host", "--call-plan"],
        &["--call-plan", "--output", output.to_str().unwrap()],
    ] {
        let refused = preview(&[ARGS, tail].concat(), b"");
        assert_eq!(refused.status.code(), Some(2));
        assert!(refused.stdout.is_empty());
        assert_eq!(
            stderr(&refused),
            "SPX-B112: invalid Native Rust SDK preview options\n"
        );
        assert!(!output.exists());
    }
    let missing_grant = preview(&[&ARGS[..7], &["--call-plan"]].concat(), MIXED.as_bytes());
    assert_eq!(missing_grant.status.code(), Some(1));
    assert!(missing_grant.stdout.is_empty());
    assert_eq!(
        stderr(&missing_grant),
        "SPX-B107: Native Rust SDK preview failed\n"
    );
}

#[test]
fn named_template_source_binds_fields_in_checked_order_without_tools() {
    let mut args = [ARGS, &["--rust-named"]].concat();
    let text = success(&args, MIXED);
    args.swap(4, 6);
    assert_eq!(success(&args, MIXED), text);
    let body = text
        .split_once("pub fn callbacks() -> impl NativeRustSdkImports {\n    Callbacks {\n")
        .unwrap()
        .1;
    let (adjust, double) = body
        .split_once("double: callback_args::double::bind(")
        .unwrap();
    assert!(adjust.contains("adjust: callback_args::adjust::bind("));
    for field in [adjust, double] {
        assert!(field.contains(concat!(
            "|args| -> NativeRustSdkImportResult<i64> {\n",
            "            let _: i64 = args.value;\n",
            "            NativeRustSdkImportResult::HostFailure\n",
            "        }),"
        )));
    }

    // Colliding tails require qualified names on both sides of each binding.
    let varied = MIXED
        .replace("host.adjust", "left.read")
        .replace("host.double", "right.read")
        .replace("twice(value: i64)", "twice()")
        .replace("adjust(value: i64)", "adjust(value: i64, positive: bool)")
        .replace("adjust(twice(value))", "adjust(twice(), value > 0)");
    args[4] = "left.read";
    args[6] = "right.read";
    let qualified = success(&args, &varied);
    args.swap(4, 6);
    assert_eq!(success(&args, &varied), qualified);
    assert!(qualified.contains(concat!(
        "    QualifiedCallbacks {\n",
        "        spx_left_dot_read: callback_args::spx_left_dot_read::bind(|args| -> NativeRustSdkImportResult<i64> {\n",
        "            let _: i64 = args.value;\n",
        "            let _: bool = args.positive;\n",
        "            NativeRustSdkImportResult::HostFailure\n",
        "        }),\n",
        "        spx_right_dot_read: callback_args::spx_right_dot_read::bind(|args| -> NativeRustSdkImportResult<i64> {\n",
        "            let _ = args;\n",
        "            NativeRustSdkImportResult::HostFailure\n",
        "        }),"
    )));
}

#[test]
fn named_template_source_refuses_empty_hosts_conflicts_and_builds() {
    let empty = br#"module words;
@id("words.answer") fn answer() -> i64 { 42 }
@id("words.main") fn main() -> i64 { 0 }
"#;
    let refused = preview(
        &["--rust-named", "--stdin", "--export", "words.answer"],
        empty,
    );
    assert_eq!(refused.status.code(), Some(1));
    assert!(refused.stdout.is_empty());
    assert_eq!(
        stderr(&refused),
        "SPX-B112: Native Rust SDK preview failed\n"
    );
    refuse_callback_modes_and_builds("--rust-named");
}

#[test]
fn rust_api_binds_checked_identity_and_canonical_order_without_tools() {
    let api: Value = serde_json::from_str(&success(&[ARGS, &["--json"]].concat(), MIXED)).unwrap();
    let mut args = [ARGS, &["--rust-api"]].concat();
    let text = success(&args, MIXED);
    args.swap(4, 6);
    assert_eq!(text, success(&args, MIXED));
    assert_eq!(
        text,
        format!(
            concat!(
                "Rust API calculator.functions {} {}\n",
                "capabilities [host.math]\n",
                "export calculator.apply named::apply {{value:i64}} -> i64 batch::apply crossings<=3 fresh<=1365\n",
                "import host.adjust Callbacks.adjust callback_args::adjust {{value:i64}} -> i64 failure=status(host.math.v1)\n",
                "import host.double Callbacks.double callback_args::double {{value:i64}} -> i64 failure=infallible\n"
            ),
            api["target_triple"].as_str().unwrap(),
            api["descriptor_digest"].as_str().unwrap()
        )
    );
}

#[test]
fn rust_api_escapes_fields_and_qualifies_all_imports_on_one_collision() {
    let mut args = [ARGS, &["--rust-api"]].concat();
    args[4] = "host.apply";
    let source = MIXED
        .replace("host.double", "host.apply")
        .replace("host.math.v1", "infallible")
        .replace("twice(value: i64)", "twice()")
        .replace("adjust(value: i64)", "adjust(dyn: i64, positive: bool)")
        .replace("apply(value: i64)", "apply(dyn: i64)")
        .replace("adjust(twice(value))", "adjust(twice(), dyn > 0)");
    let text = success(&args, &source);
    assert!(text.ends_with(concat!(
        "export calculator.apply named::spx_calculator_dot_apply {spx_64796e:i64} -> i64 batch::spx_calculator_dot_apply crossings<=3 fresh<=1365\n",
        "import host.adjust QualifiedCallbacks.spx_host_dot_adjust callback_args::spx_host_dot_adjust {spx_64796e:i64, positive:bool} -> i64 failure=status(infallible)\n",
        "import host.apply QualifiedCallbacks.spx_host_dot_apply callback_args::spx_host_dot_apply {} -> i64 failure=infallible\n"
    )), "{text}");
}

#[test]
fn rust_api_distinguishes_exact_capacity_from_inconclusive_bounds() {
    let text = crossing_limit_fixture("--rust-api");
    assert!(
        text.contains(concat!(
        "export layer.step12 named::step12 {n:i64} -> i64 batch::step12 crossings<=4096 fresh<=1\n",
        "export over.limit named::limit {n:i64} -> i64 batch::limit crossings=? fresh=?\n"
    )),
        "{text}"
    );
}

#[test]
fn rust_api_refuses_conflicts_builds_and_missing_grants() {
    refuse_callback_modes_and_builds("--rust-api");
    let missing = preview(&[&ARGS[..7], &["--rust-api"]].concat(), MIXED.as_bytes());
    assert_eq!(missing.status.code(), Some(1));
    assert!(missing.stdout.is_empty());
    assert_eq!(
        stderr(&missing),
        "SPX-B107: Native Rust SDK preview failed\n"
    );
}
