//! Private allocation-kernel physical evidence, not compiler/codec recovery.
use crate::physical;
use std::fs;

const RUNTIME: &str =
    include_str!("../../src/codegen/native_emit/checked_string_allocation/runtime.c");
const STDIO: &str = include_str!("../support/native_fixture_stdio.c");
const PROBE: &str = include_str!("checked_string_allocation/probe.c");

#[test]
fn private_checked_string_kernel_recovers_each_physical_allocation_at_o0_o2() {
    let root = physical::reserve("checked-string-kernel");
    let source = root.join("probe.c");
    fs::write(&source, format!("{STDIO}\n{RUNTIME}\n{PROBE}")).unwrap();
    physical::run(
        &root,
        "probe",
        false,
        &[],
        b"checked-string-kernel-v1: ok\n",
    );
    fs::remove_dir_all(root).unwrap();
}
