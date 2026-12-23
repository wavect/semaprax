//! Live-value limits of the generated Web runtime.
//!
//! `browser_runtime.js` admits 16 live owned `Bytes` and `string` values, or 64
//! with a literal format, and 16 live maps and sets. A program that can hold
//! more gets its own derived limit, and with it a fixed bound on what those
//! values hold together. A program with an owned-payload `Vec` always gets the
//! payload bound, and so does one that prints, whose texts may be longer. Every
//! other program keeps its runtime bytes.

use crate::hir::ResolvedProgram;

/// Most live values of either kind any generated Web runtime admits.
const MAX_ENTRIES: u32 = 65_536;
/// Most `Bytes` and `string` payload held at once: 64 MiB.
const MAX_LIVE_BYTES: u32 = 67_108_864;
/// Most map and set entries held at once: what 16 full collections hold.
const MAX_COLLECTION_ENTRIES: u32 = 1_048_576;

const LIMIT: &str = "    options.maxOwnedByteEntries === undefined && formatSelected ? 64 : options.maxOwnedByteEntries,\n    formatSelected ? 64 : 16, \"owned-byte-entry\");\n";
const LIMIT_END: &str = ", \"owned-byte-entry\");\n";
const REFUSE: &str = "    if (entries.size >= maxLiveEntries) throw new Error(\"SEMAPRAX owned Bytes live entry limit exceeded\");\n";
const FORMAT_REFUSE: &str = "      if (bytes.byteLength > 65536 || entries.size >= maxLiveEntries ";
const STORE: &str = "    entries.set(token, owned);\n";
const DROP: &str = "      resolve(decoded);\n      entries.delete(decoded.token);\n";
/// The release function `owned_vec_web` adds.
const VEC_DROP: &str = "    resolve(decoded);\n    entries.delete(decoded.token);\n";

const COLLECTION_LIMIT: &str =
    "boundedLimit(options.maxOwnedCollections, 16, \"owned-collection\");\n";
const COLLECTION_FULL: &str =
    "    if (!position.found && map.size === map.capacity) return failure(1);\n";
const COLLECTION_INSERT: &str = "    else collectionInsert(map, position.index, entry);\n";
const COLLECTION_REMOVE: &str = "    if (op === 4) { if (position.found) collectionBytes -= ";
const COLLECTION_DROP: &str = "    collections.delete(token);\n";

/// Entries that hold every `Vec` a program can have live, for the native table:
/// the call depth bounds them, so no engine has a limit of its own. Some
/// operations keep an input until their result exists.
pub(crate) fn live_vec_bound(program: &ResolvedProgram) -> u32 {
    let live = super::aggregate::live_entry_bounds(program, MAX_ENTRIES).vectors;
    (live + 8).next_multiple_of(64)
}

/// `uses_owned_vec` says whether `owned_vec_web` already extended `runtime`.
pub(super) fn raise(runtime: String, program: &ResolvedProgram, uses_owned_vec: bool) -> String {
    let bounds = super::aggregate::live_entry_bounds(program, MAX_ENTRIES);
    let functions = program
        .functions
        .iter()
        .chain(program.function_instances.iter().map(|item| &item.function));
    let formats = crate::literal_format::functions_use(functions);
    let mut text = runtime;
    let raised = !uses_owned_vec && bounds.values > if formats { 64 } else { 16 };
    if raised {
        let limit = bounds.values;
        let derived = format!("    options.maxOwnedByteEntries, {limit}, \"owned-byte-entry\");\n");
        replace(&mut text, LIMIT, &derived);
    }
    if raised || uses_owned_vec || super::aggregate::text_output::writes(program) {
        bound_payload(&mut text);
    }
    if uses_owned_vec {
        replace(
            &mut text,
            VEC_DROP,
            "    liveBytes -= resolve(decoded).byteLength;\n    entries.delete(decoded.token);\n",
        );
    }
    if bounds.collections > 16 {
        raise_collections(&mut text, bounds.collections);
    }
    text
}

fn bound_payload(text: &mut String) {
    after(
        text,
        LIMIT_END,
        &format!("  const maxLiveBytes = {MAX_LIVE_BYTES};\n  let liveBytes = 0;\n"),
    );
    after(text, REFUSE, "    if (bytes.byteLength > maxLiveBytes - liveBytes) throw new Error(\"SEMAPRAX owned Bytes live byte limit exceeded\");\n");
    after(
        text,
        FORMAT_REFUSE,
        "|| bytes.byteLength > maxLiveBytes - liveBytes ",
    );
    after(text, STORE, "    liveBytes += owned.byteLength;\n");
    replace(
        text,
        DROP,
        "      liveBytes -= resolve(decoded).byteLength;\n      entries.delete(decoded.token);\n",
    );
}

fn raise_collections(text: &mut String, limit: u32) {
    replace(
        text,
        COLLECTION_LIMIT,
        &format!(
            "boundedLimit(options.maxOwnedCollections, {limit}, \"owned-collection\");\n  const maxCollectionEntries = {MAX_COLLECTION_ENTRIES};\n  let collectionEntries = 0;\n"
        ),
    );
    after(text, COLLECTION_FULL, "    if (!position.found && collectionEntries >= maxCollectionEntries) throw new Error(\"SEMAPRAX collection entry limit exceeded\");\n");
    replace(
        text,
        COLLECTION_INSERT,
        "    else { collectionInsert(map, position.index, entry); collectionEntries++; }\n",
    );
    replace(
        text,
        COLLECTION_REMOVE,
        "    if (op === 4) { if (position.found) collectionEntries--; if (position.found) collectionBytes -= ",
    );
    after(
        text,
        COLLECTION_DROP,
        "    collectionEntries -= map.size;\n",
    );
}

fn after(text: &mut String, marker: &str, addition: &str) {
    replace(text, marker, &format!("{marker}{addition}"));
}

fn replace(text: &mut String, marker: &str, replacement: &str) {
    assert_eq!(text.matches(marker).count(), 1, "Web runtime marker moved");
    *text = text.replacen(marker, replacement, 1);
}
