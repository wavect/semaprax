//! Real, Node-hosted evidence that the Core Wasm physical adapter's fixture
//! endpoint (byte-reversal, matching `spx_pg_wasm_endpoint_reverse_bytes_v1`
//! — see `src/public_generic_abi/wasm/provider.rs`) executes for real
//! against a genuine `WebAssembly.Memory` instance, not a Rust-hosted
//! stand-in. This is deliberately narrower than the full carrier protocol —
//! see `src/public_generic_abi/wasm/reverse_probe.mjs`'s own header comment
//! and docs/PUBLIC-GENERIC-CARRIER-V1.md#core-wasm-physical-adapter-issue-155
//! for exactly what this proves and what it does not: the full
//! handle/registry/sticky-settlement protocol is exercised in Rust against
//! `WasmProvider` instead (`src/public_generic_abi/wasm/provider/tests.rs`),
//! which this small standalone Node script has no access to.
//!
//! Known limitation, stated once here rather than hidden in prose: this is
//! local evidence on whatever host this round ran on, gated on `node` being
//! on `PATH` (skips otherwise, matching this repository's existing Node-
//! hosted Wasm test convention in `src/wasm/aggregate/tests/owned_buffer.rs`
//! and `src/wasm/aggregate_range_tests.rs`). It is not hosted CI evidence.

use super::temp_dir::TempDir;
use super::toolchain::node_available;
use std::fs;
use std::process::Command;

fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn hex_decode(hex: &str) -> Vec<u8> {
    (0..hex.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap())
        .collect()
}

fn reverse_probe() -> TempDir {
    let root = TempDir::new("wasm-reverse");
    fs::write(
        root.join("reverse_probe.mjs"),
        semaprax::public_generic_abi::wasm::probe::REVERSE_PROBE_MJS,
    )
    .unwrap();
    root
}

fn run_probe(leaves: &[&[u8]]) -> serde_json::Value {
    let root = reverse_probe();
    // Use --file to avoid ARG_MAX on large leaves (70k bytes => 140k hex
    // chars exceeds Linux's 128k argv limit, surfacing as "Argument list
    // too long" on ubuntu-latest). Writing hexes to a JSON array file and
    // passing the path keeps the command line small and preserves empty
    // leaves (hex "" would be lost with a line-per-hex text file).
    let leaves_file = root.join("leaves.json");
    let hexes = leaves
        .iter()
        .map(|leaf| hex_encode(leaf))
        .collect::<Vec<_>>();
    fs::write(&leaves_file, serde_json::to_string(&hexes).unwrap()).unwrap();
    let mut command = Command::new("node");
    command
        .current_dir(root.path())
        .args(["reverse_probe.mjs", "--file", "leaves.json"]);
    let output = command.output().unwrap();
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn real_webassembly_memory_reverses_every_leaf_and_zeroes_on_release() {
    if !node_available() {
        return;
    }
    let leaves: [&[u8]; 3] = [b"hello", b"", b"a-longer-owned-leaf-payload"];
    let parsed = run_probe(&leaves);
    assert_eq!(parsed["ok"], serde_json::Value::Bool(true));
    let results = parsed["results"].as_array().unwrap();
    assert_eq!(results.len(), leaves.len());
    for (leaf, entry) in leaves.iter().zip(results) {
        let reversed = hex_decode(entry["reversedHex"].as_str().unwrap());
        let expected: Vec<u8> = leaf.iter().rev().copied().collect();
        assert_eq!(reversed, expected);
    }
    // The script itself already asserts the arena is fully zeroed after
    // every leaf's release (throwing and failing the process otherwise);
    // reaching here is additional confirmation the process exited clean.
}

#[test]
fn real_webassembly_memory_grows_across_a_page_boundary() {
    if !node_available() {
        return;
    }
    // One page is 65536 bytes; force a real `memory.grow` call.
    let big_leaf = vec![0xab_u8; 70_000];
    let parsed = run_probe(&[&big_leaf]);
    assert_eq!(parsed["ok"], serde_json::Value::Bool(true));
    let results = parsed["results"].as_array().unwrap();
    let pages = results[0]["pages"].as_u64().unwrap();
    assert!(pages >= 2, "expected a real page grow, got {pages} pages");
    let reversed = hex_decode(results[0]["reversedHex"].as_str().unwrap());
    let expected: Vec<u8> = big_leaf.iter().rev().copied().collect();
    assert_eq!(reversed, expected);
}

#[test]
fn probe_rejects_being_run_with_no_leaves() {
    if !node_available() {
        return;
    }
    let root = reverse_probe();
    let output = Command::new("node")
        .current_dir(root.path())
        .arg("reverse_probe.mjs")
        .output()
        .unwrap();
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("requires at least one hex-encoded leaf"),
        "{stderr}"
    );
}
