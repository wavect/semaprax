//! `build --target wasm --certify` and the claims of its receipt. The proof side
//! is `proofs/kernel-stack/codec/test_certificate.py`.
use crate::sha256::sha256_hex;
use crate::temp_dir::TempDir;
use serde_json::{json, Value};
use std::path::Path;
use std::process::{Command, Output};

const PROVED: &str = include_str!("../../proofs/kernel-stack/codec/difference.spx");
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
    // The receipt holds the canonical text, not the text of the file.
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
    let recursive = json!([{
        "name": "semaprax_main", "status": "uncertified", "reason": "`app.f` is recursive"
    }]);
    for (function, exports) in [
        (
            "fn f(n: i64) -> i64\n    requires n > 0\n    ensures result == n\n{\n    n\n}\n",
            json!([{"name": "semaprax_main", "status": "claimed"}]),
        ),
        (
            "fn f(n: i64) -> i64\n{\n    if n < 1 { 0 } else { 1 + f(n - 1) }\n}\n",
            recursive.clone(),
        ),
        (
            "fn f(n: i64) -> i64\n    requires n < 1 || f(n - 1) > 0\n{\n    1\n}\n",
            recursive,
        ),
    ] {
        let source = format!("module app;\n\n@id(\"app.f\")\n{function}\n{entry}");
        let (receipt, _) = certified(&source, &[]);
        assert_eq!(receipt["exports"], exports, "{function}");
    }
    let (receipt, module) = certified(PROVED, &["--export", "app.distance"]);
    let exports = receipt["exports"].as_array().unwrap();
    assert!(!exports.is_empty());
    for export in exports {
        assert_eq!(export["status"], "uncertified");
        assert!(export["reason"].is_string());
    }
    // Three i64 locals per function hold the operands of inline arithmetic.
    let inline_locals = [1, 0x7e, 1, 0x7e, 1, 0x7e];
    assert!(!module.windows(6).any(|bytes| bytes == inline_locals));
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
