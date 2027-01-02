//! WebAssembly backend and package regressions.
//!
//! One harness binary for the whole Wasm-facing test surface: the browser and
//! owned packages, the scalar and text export profiles, the internal-string
//! profiles and their web consumers, and the ordinary arithmetic lanes. Each
//! module below was its own integration test binary, and every one statically
//! linked the compiler, so the family cost nine executables to express one
//! subject. The modules stay independent: each owns a distinct fixture root
//! and asserts only over its own session.
//!
//! `mod` in a test crate root resolves against `tests/`, so each module names
//! its file explicitly, and a relocated body reaches shared fixtures through
//! `../`.

#[path = "wasm/backend_blockers.rs"]
mod backend_blockers;
#[path = "support/backend_tools.rs"]
mod backend_tools;
#[path = "wasm/build_wording.rs"]
mod build_wording;
#[path = "support/calculator_project.rs"]
mod calculator_project;
#[path = "wasm/cleanup_growth.rs"]
mod cleanup_growth;
#[path = "wasm/core_probe.rs"]
mod core_probe;
#[path = "wasm/legacy_web.rs"]
mod legacy_web;
#[allow(
    dead_code,
    reason = "Shared digest helpers; this harness uses only sha256_hex."
)]
#[path = "support/sha256.rs"]
mod sha256;
#[path = "support/temp_dir.rs"]
mod temp_dir;

#[path = "wasm/calculator_profiles.rs"]
mod calculator_profiles;
#[path = "wasm/internal_strings_v1.rs"]
mod internal_strings_v1;
#[path = "wasm/internal_strings_web_v1.rs"]
mod internal_strings_web_v1;
#[path = "wasm/kernel_receipt.rs"]
mod kernel_receipt;
#[path = "wasm/law_runtime_structured.rs"]
mod law_runtime_structured;
#[path = "wasm/legacy_string_admission_v1.rs"]
mod legacy_string_admission_v1;
#[path = "wasm/legacy_vec_admission_v1.rs"]
mod legacy_vec_admission_v1;
#[path = "wasm/owned.rs"]
mod owned;
#[path = "wasm/owned_vec_web_v1.rs"]
mod owned_vec_web_v1;
#[path = "wasm/program_growth.rs"]
mod program_growth;
#[path = "wasm/readme_web_package_commands.rs"]
mod readme_web_package_commands;
#[path = "wasm/scalar_browser_ci_contract.rs"]
mod scalar_browser_ci_contract;
#[path = "wasm/scalar_exports_v1.rs"]
mod scalar_exports_v1;
#[path = "wasm/scalar_local_layout.rs"]
mod scalar_local_layout;
#[path = "wasm/target_gaps.rs"]
mod target_gaps;
#[path = "wasm/text_exports_v1.rs"]
mod text_exports_v1;
#[path = "wasm/usize_multiplication_v1.rs"]
mod usize_multiplication_v1;
#[path = "wasm/web_package.rs"]
mod web_package;

// Share the exact current-source custody receiver with the library test crate.
use semaprax::digest_hex;
#[path = "../src/source_reflows_merge/main_e177_final_inputs.rs"]
pub(crate) mod main_e177_final_inputs;
#[path = "../src/source_reflows_merge/next_big_batch_inputs.rs"]
pub(crate) mod next_big_batch_inputs;
#[path = "../src/workspace_graph/identity_resolution/base/cache_billing/main7f8_reader.rs"]
mod source_binding_reader;
#[path = "../src/source_reflows/ci_inputs.rs"]
mod source_reflows;
pub(crate) use source_reflows::current_source_epoch::next_before as replay_before_943;
#[path = "support/main44_wasm_entries.rs"]
mod source_reflows_merge;

// Use the same real allocator/registry as the library and workspace test images.
#[allow(dead_code, unused_imports)]
#[path = "../src/test_allocation_observer/backing.rs"]
mod test_allocation_observer;
