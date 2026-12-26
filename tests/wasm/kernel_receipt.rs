//! `build --target wasm --certify` and the claims of its receipt. The proof side
//! is `proofs/kernel-stack/codec/test_certificate.py`.
use crate::sha256::sha256_hex;
use crate::temp_dir::TempDir;
use serde_json::{json, Value};
use std::path::Path;
use std::process::{Command, Output};

const PROVED: &str = include_str!("../../proofs/kernel-stack/codec/difference.spx");
/// Lean accepts two of three exports of this module. `sum` is outside the profile.
const MODULES: &str = include_str!("../../proofs/kernel-stack/codec/modules.spx");
/// Lean accepts every export of this one, with loops, early exits and recursion.
const STATEMENTS: &str = include_str!("../../proofs/kernel-stack/codec/statements.spx");
/// The module that Lean accepted for `PROVED`.
const PROVED_MODULE: &str = "d97f8dac2a7bdbd43fdcd948ca53035d8779d700bfecf0f98a5b03bd50a8e1d7";

fn build(root: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_semaprax"))
        .current_dir(root)
        .args(["build", "case.spx", "-o", "web"])
        .args(arguments)
        .output()
        .unwrap()
}

/// The receipt of `source` and the bytes of its module.
fn certified(source: &str, arguments: &[&str]) -> (Value, Vec<u8>) {
    let root = TempDir::new("kernel-receipt");
    std::fs::write(root.join("case.spx"), source).unwrap();
    let mut all = vec!["--target", "wasm", "--certify"];
    all.extend(arguments);
    let built = build(&root, &all);
    let error = String::from_utf8_lossy(&built.stderr);
    assert!(built.status.success(), "{error}");
    let receipt = std::fs::read(root.join("web/app.wasm.receipt.json")).unwrap();
    let module = std::fs::read(root.join("web/app.wasm")).unwrap();
    root.close().unwrap();
    (serde_json::from_slice(&receipt).unwrap(), module)
}

#[test]
fn a_kernel_module_gets_the_receipt_of_the_proved_file() {
    // The receipt holds the text that `fmt` prints, not the text of the file.
    let (receipt, module) = certified(&PROVED.replace("    ", "  "), &[]);
    assert_eq!(receipt["schema"], "semaprax.wasm-kernel-receipt.v1");
    assert_eq!(receipt["source"], PROVED);
    assert_eq!(receipt["graph"]["schema"], "semaprax.graph.v10");
    let digest = sha256_hex(&module);
    assert_eq!(digest.trim_start_matches("sha256:"), PROVED_MODULE);
    assert_eq!(
        receipt["module"],
        json!({"sha256": PROVED_MODULE, "bytes": module.len()})
    );
    assert_eq!(
        receipt["exports"],
        json!([{"name": "semaprax_main", "status": "claimed"}])
    );
}

#[test]
fn an_export_outside_the_profile_is_uncertified_with_a_reason() {
    let entry = "@id(\"app.main\")\nfn main() -> i64\n{\n    f(3)\n}\n";
    let claimed = json!([{"name": "semaprax_main", "status": "claimed"}]);
    let uncertified = |reason: &str| {
        json!([{
            "name": "semaprax_main", "status": "uncertified",
            "reason": format!("`app.f` {reason}")
        }])
    };
    for (function, exports) in [
        (
            "fn f(n: i64) -> i64\n    requires n > 0\n    ensures result == n\n{\n    n\n}\n",
            claimed.clone(),
        ),
        (
            "fn f(n: i64) -> i64\n{\n    if n < 1 { 0 } else { 1 + f(n - 1) }\n}\n",
            claimed.clone(),
        ),
        (
            "fn f(n: i64) -> i64\n    requires n < 1 || f(n - 1) > 0\n{\n    1\n}\n",
            claimed.clone(),
        ),
        (
            "fn f(n: i64) -> i64\n{\n    if n < 1 { 0 } else { f(n - 1) }\n}\n",
            claimed.clone(),
        ),
        (
            "fn f(n: i64) -> i64\n{\n    let mut t = 0;\n    t = if n < 1 { let a = n * 2; a + 1 } else { n };\n    t\n}\n",
            claimed,
        ),
        (
            "fn f(n: i64) -> i64\n{\n    let half = 0.5;\n    if half < 1.0 { n } else { 0 }\n}\n",
            uncertified("uses a type other than `i64` and `bool`"),
        ),
    ] {
        let source = format!("module app;\n\n@id(\"app.f\")\n{function}\n{entry}");
        let (receipt, _) = certified(&source, &[]);
        assert_eq!(receipt["exports"], exports, "{function}");
    }
    let (receipt, module) = certified(PROVED, &["--export", "app.distance"]);
    let distance = "spx_scalar_6170702e64697374616e6365";
    assert_eq!(
        receipt["exports"],
        json!([{"name": distance, "status": "claimed"}])
    );
    // Three i64 locals per function hold the operands of inline arithmetic.
    let inline_locals = [1, 0x7e, 1, 0x7e, 1, 0x7e];
    assert!(!module.windows(6).any(|bytes| bytes == inline_locals));
}

#[test]
fn each_export_has_its_own_claim() {
    let selected = ["app.distance", "app.mean", "app.near"];
    let arguments: Vec<_> = selected.iter().flat_map(|id| ["--export", id]).collect();
    let (receipt, _) = certified(MODULES, &arguments);
    let reason = "`app.sum` uses a type other than `i64` and `bool`";
    assert_eq!(
        receipt["exports"],
        json!([
            {"name": "spx_scalar_6170702e64697374616e6365", "status": "claimed"},
            {"name": "spx_scalar_6170702e6d65616e", "status": "uncertified", "reason": reason},
            {"name": "spx_scalar_6170702e6e656172", "status": "claimed"},
        ])
    );
    // `main` calls `sum`, until it does not.
    let entry = |source: &str| certified(source, &[]).0["exports"][0]["status"].clone();
    assert_eq!(entry(MODULES), "uncertified");
    assert_eq!(entry(&MODULES.replace("sum(0, 4), 3", "4, 3")), "claimed");
}

#[test]
fn statements_and_prints_are_claimed() {
    let selected = ["app.fib", "app.first", "app.gcd", "app.larger", "app.power"];
    let arguments: Vec<_> = selected.iter().flat_map(|id| ["--export", id]).collect();
    let (receipt, _) = certified(STATEMENTS, &arguments);
    // With the comments and the short forms of the file.
    assert_eq!(receipt["source"], STATEMENTS);
    for row in receipt["exports"].as_array().unwrap() {
        assert_eq!(row["status"], "claimed", "{row}");
    }
    let prints = "module app;\n\npermit { process.stdout.write }\n\n@id(\"app.half\")\n\
        fn half(n: f64) -> f64\n{\n    n / 2.0\n}\n\n@id(\"app.main\")\nfn main() -> i64\n{\n    \
        for i in 0..3 {\n        if i == 1 { println(\"{i}: {}\", i * i); }\n    }\n    0\n}\n";
    let (receipt, _) = certified(prints, &[]);
    assert_eq!(receipt["source"], prints);
    assert_eq!(
        receipt["exports"],
        json!([{"name": "semaprax_main", "status": "claimed"}])
    );
}

/// The identities of the graph are those of the text in the receipt.
#[test]
fn a_file_without_header_and_identities_has_the_receipt_of_its_text() {
    let short = "fn main() -> i64\n{\n    4\n}\n";
    let (receipt, _) = certified(short, &[]);
    assert_eq!(
        receipt["source"],
        format!("module case;\n\n@id(\"case.main\")\n{short}")
    );
    assert_eq!(receipt["graph"]["entrypoint"], "case.main");
}

#[test]
fn a_module_with_a_memory_has_no_claim() {
    let source = format!(
        "{PROVED}\n@id(\"app.first\")\nfn first(n: i64) -> Option<i64>\n{{\n    \
         if n > 0 {{ Option::Some {{ value: n }} }} else {{ Option::None {{}} }}\n}}\n"
    );
    let (receipt, _) = certified(&source, &[]);
    assert_eq!(
        receipt["exports"],
        json!([{
            "name": "semaprax_main", "status": "uncertified",
            "reason": "the module has a memory, a table or a start function"
        }])
    );
}

#[test]
fn certify_needs_a_source_file_and_the_wasm_target() {
    let root = TempDir::new("kernel-receipt-options");
    std::fs::write(root.join("case.spx"), PROVED).unwrap();
    for arguments in [
        &["--certify"][..],
        &["--certify", "--target", "web"],
        &["--certify", "--certify", "--target", "wasm"],
    ] {
        assert_eq!(build(&root, arguments).status.code(), Some(2));
    }
    // Without the option the package has no receipt.
    assert!(build(&root, &["--target", "wasm"]).status.success());
    assert!(!root.join("web/app.wasm.receipt.json").exists());
    root.close().unwrap();
}
