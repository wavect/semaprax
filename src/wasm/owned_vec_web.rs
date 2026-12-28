//! `Vec` support for generated Web packages.
//!
//! `browser_runtime.js` stays unchanged for every module that imports none of
//! [`IMPORT_NAMES`]. A module that does gets [`splice`]d runtime text: the same
//! byte and String runtime, whose table also stores the vector's leaves, plus
//! the imports of `owned_vec_runtime.js`. A module that imports
//! [`BOX_IMPORT_NAMES`] gets [`splice_box`]: a `Box` of one scalar. A module that
//! imports [`OWNER_IMPORT_NAMES`] also gets [`splice_owners`]: rows of two `Bytes`
//! and one scalar, the consuming iterators of `Vec<Bytes>` and of those rows, and
//! a `Box` that owns `Bytes`.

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

/// Imports of `declared_owners.cjs` that the Web package supplies.
pub(super) const OWNER_IMPORT_NAMES: [&str; 11] = [
    "spx_vec_record_push_v2",
    "spx_iter_bytes_into_v2",
    "spx_iter_bytes_next_v2",
    "spx_iter_bytes_drop_v2",
    "spx_iter_record_into_v3",
    "spx_iter_record_next_v3",
    "spx_iter_record_drop_v3",
    "spx_box_new_v2",
    "spx_box_get_v2",
    "spx_box_into_inner_v2",
    "spx_box_drop_v2",
];

/// Adds the import table of `declared_owners.cjs`, which the caller supplies with
/// its `LAYOUT`, to the one in `text`.
pub(super) fn link_owners(text: &str) -> String {
    const IMPORTS: &str = "  return {\n    ...payload,\n";
    assert_eq!(text.matches(IMPORTS).count(), 1, "Vec runtime marker moved");
    text.replacen(
        IMPORTS,
        &format!("{IMPORTS}    ...createOwnerImports({{ payload, vectors, iterators, mint, renew, vector, bytesOf, release, output, invariant }}),\n"),
        1,
    )
}

/// Adds the imports of `declared_owners.cjs` to runtime text of [`splice`].
/// `boxes` and `records` are the compiler's limits of live boxes and of the
/// elements of a vector of records.
pub(super) fn splice_owners(runtime: &str, boxes: usize, records: u64) -> String {
    let runtime = replace(runtime, BOX_FAILURE);
    format!(
        "{}\nconst LAYOUT = Object.freeze({{ boxes: {boxes}, records: {records}n }});\n{}",
        link_owners(&runtime),
        include_str!("declared_owners.cjs")
    )
}

/// Imports of a `Box` of one scalar, which [`splice_box`] supplies.
pub(super) const BOX_IMPORT_NAMES: [&str; 4] = [
    "spx_box_new",
    "spx_box_get",
    "spx_box_into_inner",
    "spx_box_drop",
];

/// A marker that occurs once in the runtime, with or without the text of
/// [`splice`], and its replacement. The limit is `MAX_LIVE_ALLOCATIONS` of
/// `src/box_ops.rs`.
const BOXES: (&str, &str) = (
    "  const byteImports = Object.freeze({\n",
    "  const boxes = new Map();\n  let nextBox = 1n;\n  const boxOf = (handle, tag) => {\n    const held = typeof handle === \"bigint\" ? boxes.get(handle) : undefined;\n    if (held === undefined || held.tag !== tag) throw new Error(\"SEMAPRAX Box handle invariant\");\n    return held;\n  };\n  const byteImports = Object.freeze({\n    spx_box_new: (tag, bits) => {\n      if (!Number.isInteger(tag) || tag < 1 || tag > 8 || typeof bits !== \"bigint\") throw new Error(\"SEMAPRAX Box tag invariant\");\n      if (boxes.size >= 4096) return 0n;\n      const handle = nextBox++;\n      boxes.set(handle, { tag, bits });\n      return handle;\n    },\n    spx_box_get: (handle, tag) => boxOf(handle, tag).bits,\n    spx_box_into_inner: (handle, tag) => {\n      const held = boxOf(handle, tag);\n      boxes.delete(handle);\n      return held.bits;\n    },\n    spx_box_drop: handle => {\n      if (typeof handle !== \"bigint\" || !boxes.delete(handle)) throw new Error(\"SEMAPRAX stale Box drop\");\n    },\n",
);
/// Wire status 17 is the `semaprax.box.v1` failure.
const BOX_FAILURE: (&str, &str) = (
    "    spx_contract_fail: code => {\n",
    "    spx_contract_fail: code => {\n      if (code === 17) throw new SpxSemanticFailure(\"semaprax.box.v1\", 1, \"SEMAPRAX Box allocation failure\");\n",
);

/// Adds the imports of a `Box` of one scalar to generated Web runtime text.
pub(super) fn splice_box(runtime: &str) -> String {
    let text = replace(runtime, BOXES);
    if text.contains(BOX_FAILURE.1) {
        return text;
    }
    replace(&text, BOX_FAILURE)
}

fn replace(text: &str, (marker, replacement): (&str, &str)) -> String {
    assert_eq!(text.matches(marker).count(), 1, "Web runtime marker moved");
    text.replacen(marker, replacement, 1)
}
