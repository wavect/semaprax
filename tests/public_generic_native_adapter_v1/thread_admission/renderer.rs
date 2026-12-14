//! Executes the admission matrix using the actual production C renderer.
//! The Python gate first requires exact source equality; it cannot substitute
//! a hand-assembled provider when the real renderer's output differs.
use std::fs;
use std::process::Command;

use semaprax::public_generic_abi::native::template::render_reference_provider;

use super::{native_binding, DESCRIPTOR_FIXTURE};

#[test]
fn actual_native_renderer_enforces_single_owner_and_reentrant_refusal() {
    let workspace = crate::temp_dir::TempDir::new("thread-admission");
    let provider = workspace.join("provider.c");
    fs::write(
        &provider,
        render_reference_provider(DESCRIPTOR_FIXTURE, &native_binding()),
    )
    .unwrap();
    let output = Command::new(std::env::var_os("PYTHON").unwrap_or_else(|| "python3".into()))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .arg("scripts/public_generic_settlement_threads.py")
        .arg("--generated-provider")
        .arg(&provider)
        .output()
        .expect("selected admission gate requires Python and a pthread-capable C11 compiler");
    assert!(
        output.status.success(),
        "stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}
