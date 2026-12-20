//! Owned and borrowed data ABI: byte records and variants, borrowed strings,
//! owned UTF-8 and usize products, across the interpreter, native and Wasm
//! backends.

// `owned_npm_publication` is shared with the `project` harness and reaches
// `full_toolchain` through `crate::`, so this root provides it too. Both are
// Windows-only there, and `full_toolchain` reaches `native_rust_cargo` via
// `super::`, which resolves here at the crate root.
#[path = "support/backend_tools.rs"]
mod backend_tools;
#[cfg(windows)]
#[path = "support/full_toolchain.rs"]
mod full_toolchain;
#[cfg(windows)]
#[path = "support/native_rust_cargo.rs"]
mod native_rust_cargo;
#[path = "support/native_symbols.rs"]
mod native_symbols;
#[allow(
    dead_code,
    reason = "this harness only publishes; the project harness uses the verification helpers"
)]
#[path = "support/owned_npm_publication.rs"]
mod owned_npm_publication;
#[path = "support/temp_dir.rs"]
mod temp_dir;
#[path = "support/temp_source.rs"]
mod temp_source;

#[path = "owned_data/backend.rs"]
mod backend;
#[path = "owned_data/borrowed_str.rs"]
mod borrowed_str;
#[path = "owned_data/borrowed_str_native.rs"]
mod borrowed_str_native;
#[path = "owned_data/browser_fixture.rs"]
mod browser_fixture;
#[path = "owned_data/byte_record_algebra.rs"]
mod byte_record_algebra;
#[path = "owned_data/byte_record_interpreter.rs"]
mod byte_record_interpreter;
#[path = "owned_data/byte_record_native.rs"]
mod byte_record_native;
#[path = "owned_data/byte_record_wasm.rs"]
mod byte_record_wasm;
#[path = "owned_data/byte_variant_cleanup_graph.rs"]
mod byte_variant_cleanup_graph;
#[path = "owned_data/byte_variant_frontend_hir.rs"]
mod byte_variant_frontend_hir;
#[path = "owned_data/byte_variant_interpreter.rs"]
mod byte_variant_interpreter;
#[path = "owned_data/byte_variant_native.rs"]
mod byte_variant_native;
#[path = "owned_data/byte_variant_wasm.rs"]
mod byte_variant_wasm;
#[path = "owned_data/compiler_owned_two_owned_result_runtime.rs"]
mod compiler_owned_two_owned_result_runtime;
#[path = "owned_data/concrete_generic_owned_record_update.rs"]
mod concrete_generic_owned_record_update;
#[path = "owned_data/generic_owned_expression_runtime.rs"]
mod generic_owned_expression_runtime;
#[path = "owned_data/generic_owned_function_runtime.rs"]
mod generic_owned_function_runtime;
#[path = "owned_data/generic_owned_variant_runtime.rs"]
mod generic_owned_variant_runtime;
#[path = "owned_data/generic_two_owned_variant_runtime.rs"]
mod generic_two_owned_variant_runtime;
#[path = "owned_data/internal_owned_slice_boundary.rs"]
mod internal_owned_slice_boundary;
#[path = "owned_data/interpreter.rs"]
mod interpreter;
#[path = "owned_data/nested_generic_owned_record_frontend_hir.rs"]
mod nested_generic_owned_record_frontend_hir;
#[path = "owned_data/nested_generic_owned_record_runtime.rs"]
mod nested_generic_owned_record_runtime;
#[path = "owned_data/nested_owned_record_frontend_hir.rs"]
mod nested_owned_record_frontend_hir;
#[path = "owned_data/nested_owned_record_runtime.rs"]
mod nested_owned_record_runtime;
#[path = "owned_data/nested_owned_record_update_frontend_hir.rs"]
mod nested_owned_record_update_frontend_hir;
#[path = "owned_data/owned_bounded_box_runtime.rs"]
mod owned_bounded_box_runtime;
#[path = "owned_data/owned_bounded_vec_runtime.rs"]
mod owned_bounded_vec_runtime;
#[path = "owned_data/vec_result_length.rs"]
mod vec_result_length;
#[path = "owned_data/owned_leaf_vec.rs"]
mod owned_leaf_vec;
#[path = "owned_data/owned_record_vec_runtime.rs"]
mod owned_record_vec_runtime;
#[path = "owned_data/projected_bytes_borrowed_call_native.rs"]
mod projected_bytes_borrowed_call_native;
#[path = "owned_data/public_utf8_api.rs"]
mod public_utf8_api;
#[path = "owned_data/settlement.rs"]
mod settlement;
#[path = "owned_data/useful_data_usize.rs"]
mod useful_data_usize;
#[path = "owned_data/usize_mul.rs"]
mod usize_mul;

#[path = "owned_data/owned_box_bytes_runtime.rs"]
mod owned_box_bytes_runtime;

#[path = "owned_data/owned_vec_bytes_runtime.rs"]
mod owned_vec_bytes_runtime;

#[path = "owned_data/owned_iterator_payloads.rs"]
mod owned_iterator_payloads;

#[path = "owned_data/vec_loop_renewal.rs"]
mod vec_loop_renewal;

#[path = "owned_data/vec_sort.rs"]
mod vec_sort;

#[path = "owned_data/copy_record_vec.rs"]
mod copy_record_vec;
#[path = "owned_data/owned_collection_outcome.rs"]
mod owned_collection_outcome;

#[path = "owned_data/nested_collection_record.rs"]
mod nested_collection_record;

#[path = "owned_data/projected_string_views.rs"]
mod projected_string_views;

#[path = "owned_data/owned_nested_outcome.rs"]
mod owned_nested_outcome;

#[path = "owned_data/scoped_vec_field_native.rs"]
mod scoped_vec_field_native;

#[path = "owned_data/bulk_utf8.rs"]
mod bulk_utf8;

#[path = "owned_data/lexical_exits.rs"]
mod lexical_exits;

#[path = "owned_data/byte_helper_renewal.rs"]
mod byte_helper_renewal;

#[path = "owned_data/static_utf8.rs"]
mod static_utf8;
