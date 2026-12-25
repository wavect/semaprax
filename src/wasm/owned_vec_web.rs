//! `Vec` support for generated Web packages.
//!
//! `browser_runtime.js` stays unchanged for every module that imports none of
//! [`IMPORT_NAMES`]. A module that does gets [`splice`]d runtime text: the same
//! byte and String runtime, whose table also stores the vector's leaves, plus
//! the imports of `owned_vec_runtime.js`. Rows of two `Bytes` and one scalar,
//! the consuming iterators of `Vec<Bytes>` and those rows, and `Box` have no Web
//! implementation; the inventory refuses them by shape.

/// Imports `createOwnedVecImports` supplies, in its declaration order.
pub(super) const IMPORT_NAMES: [&str; 35] = [
    "spx_vec_with_capacity_v2",
    "spx_vec_push_v2",
    "spx_vec_len_v2",
    "spx_vec_capacity_v2",
    "spx_vec_get_v2",
    "spx_vec_drop_v2",
    "spx_vec_reserve_exact_v2",
    "spx_vec_set_v2",
    "spx_vec_clear_v2",
    "spx_vec_leaf_new_v1",
    "spx_vec_leaf_push_v1",
    "spx_vec_leaf_clone_at_v1",
    "spx_vec_leaf_replace_v1",
    "spx_vec_leaf_reserve_v1",
    "spx_vec_leaf_sort_v1",
    "spx_vec_leaf_field_read_v1",
    "spx_vec_leaf_into_iter_v1",
    "spx_vec_leaf_iter_next_v1",
    "spx_vec_leaf_iter_drop_v1",
    "spx_vec_leaf_row_len_v1",
    "spx_vec_leaf_cell_v1",
    "spx_vec_pop_v1",
    "spx_vec_sort_v3",
    "spx_vec_sort_by_v1",
    "spx_vec_unique_by_v1",
    "spx_vec_update_field_v1",
    "spx_vec_with_capacity",
    "spx_vec_push",
    "spx_vec_len",
    "spx_vec_capacity",
    "spx_vec_get",
    "spx_vec_drop",
    "spx_vec_reserve_exact",
    "spx_vec_set",
    "spx_vec_clear",
];

pub(super) const RUNTIME: &str = include_str!("owned_vec_runtime.js");

/// `(marker, replacement)` pairs; each marker occurs once in the runtime.
///
/// A vector may hold 1,048,576 texts, so the live-entry ceiling rises from the
/// 16 (or 64) of a program without one to that and 65,536 more. The ceiling of
/// their bytes stays, and a caller can still lower both.
const EDITS: [(&str, &str); 3] = [
    (
        "    options.maxOwnedByteEntries === undefined && formatSelected ? 64 : options.maxOwnedByteEntries,\n    formatSelected ? 64 : 16, \"owned-byte-entry\");",
        "    options.maxOwnedByteEntries, 1114112, \"owned-byte-entry\");",
    ),
    (
        "  const byteImports = Object.freeze({\n",
        "  const release = carrier => {\n    const decoded = decode(carrier);\n    resolve(decoded);\n    entries.delete(decoded.token);\n  };\n  const byteImports = Object.freeze({\n    ...createOwnedVecImports({ decode, resolve, allocate, release, output: toolkitOutput }),\n",
    ),
    (
        "    spx_contract_fail: code => {\n",
        "    spx_contract_fail: code => {\n      if (code >= 13 && code <= 15) throw new SpxSemanticFailure(\"semaprax.vec.v1\", code - 12, \"SEMAPRAX owned Vec failure\");\n",
    ),
];

/// Adds the owned-payload `Vec` imports to generated Web runtime text.
pub(super) fn splice(runtime: &str) -> String {
    let mut text = runtime.to_owned();
    for (marker, replacement) in EDITS {
        assert_eq!(text.matches(marker).count(), 1, "Web runtime marker moved");
        text = text.replacen(marker, replacement, 1);
    }
    text.push('\n');
    text.push_str(RUNTIME);
    text
}
