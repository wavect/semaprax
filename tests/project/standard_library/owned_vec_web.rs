//! Runs a package closure on the runtime text `build_web` generates for a
//! module that imports the owned-payload Vec family.

use std::path::Path;
use std::process::Command;

#[expect(
    dead_code,
    reason = "std.text.ops uses only Vec imports. web_import_inventory tests the owner and Box extensions"
)]
#[path = "../../../src/wasm/owned_vec_web.rs"]
mod runtime;

pub(super) fn run(scratch: &Path, role: &str, module: &[u8], expected: i64) {
    let sha = module_sha256(module);
    let text = runtime::splice(include_str!("../../../src/wasm/browser_runtime.js"))
        .replace("__SEMAPRAX_OWNED_EXPORTS__", "Object.freeze({})")
        .replace("__SEMAPRAX_WASM_SHA256__", &sha);
    let names = serde_json::to_string(&runtime::IMPORT_NAMES[..]).unwrap();
    std::fs::write(scratch.join("owned-vec-runtime.mjs"), text).unwrap();
    std::fs::write(scratch.join("owned-vec.wasm"), module).unwrap();
    std::fs::write(
        scratch.join("owned-vec.mjs"),
        format!(
            r#"import assert from "node:assert/strict";
import {{ readFile }} from "node:fs/promises";
import {{ instantiateBytes }} from "./owned-vec-runtime.mjs";
const bytes = await readFile("./owned-vec.wasm");
const imported = WebAssembly.Module.imports(await WebAssembly.compile(bytes)).map(item => item.name);
const family = new Set({names});
assert.ok(imported.some(name => family.has(name)), "closure must use the owned Vec family");
assert.ok(imported.filter(name => name.startsWith("spx_vec_")).every(name => family.has(name)));
const {{ instance }} = await instantiateBytes(bytes);
for (let round = 0; round < 4; round++) assert.equal(instance.exports.semaprax_main(), {expected}n);
"#
        ),
    )
    .unwrap();
    let node = Command::new("node")
        .arg("owned-vec.mjs")
        .current_dir(scratch)
        .output()
        .unwrap();
    assert!(
        node.status.success(),
        "{role} closure failed on the generated Web runtime: {}",
        String::from_utf8_lossy(&node.stderr)
    );
}

fn module_sha256(module: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(module)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
