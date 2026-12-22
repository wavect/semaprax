//! Live-entry limit of the generated Web runtime.
//!
//! `browser_runtime.js` admits 16 live owned `Bytes` and `string` values, or 64
//! with a literal format. A program that can hold more gets its own derived
//! limit, and with it a fixed bound on the bytes those values hold together.
//! Every other program keeps its runtime bytes.

use crate::hir::ResolvedProgram;

/// Most live values any generated Web runtime admits.
const MAX_ENTRIES: u32 = 65_536;
/// Most payload bytes held at once where the derived limit applies: 64 MiB.
const MAX_LIVE_BYTES: u32 = 67_108_864;

const LIMIT: &str = "    options.maxOwnedByteEntries === undefined && formatSelected ? 64 : options.maxOwnedByteEntries,\n    formatSelected ? 64 : 16, \"owned-byte-entry\");\n";
const REFUSE: &str = "    if (entries.size >= maxLiveEntries) throw new Error(\"SEMAPRAX owned Bytes live entry limit exceeded\");\n";
const FORMAT_REFUSE: &str = "      if (bytes.byteLength > 65536 || entries.size >= maxLiveEntries ";
const STORE: &str = "    entries.set(token, owned);\n";
const DROP: &str = "      resolve(decoded);\n      entries.delete(decoded.token);\n";

pub(super) fn raise(runtime: String, program: &ResolvedProgram) -> String {
    let limit = super::aggregate::live_entry_bound(program, MAX_ENTRIES);
    let functions = program
        .functions
        .iter()
        .chain(program.function_instances.iter().map(|item| &item.function));
    let formats = crate::literal_format::functions_use(functions);
    if limit <= if formats { 64 } else { 16 } {
        return runtime;
    }
    let edits = [
        (
            LIMIT,
            format!("    options.maxOwnedByteEntries, {limit}, \"owned-byte-entry\");\n  const maxLiveBytes = {MAX_LIVE_BYTES};\n  let liveBytes = 0;\n"),
        ),
        (
            REFUSE,
            format!("{REFUSE}    if (bytes.byteLength > maxLiveBytes - liveBytes) throw new Error(\"SEMAPRAX owned Bytes live byte limit exceeded\");\n"),
        ),
        (
            FORMAT_REFUSE,
            format!("{FORMAT_REFUSE}|| bytes.byteLength > maxLiveBytes - liveBytes "),
        ),
        (
            STORE,
            format!("{STORE}    liveBytes += owned.byteLength;\n"),
        ),
        (
            DROP,
            "      liveBytes -= resolve(decoded).byteLength;\n      entries.delete(decoded.token);\n".to_owned(),
        ),
    ];
    let mut text = runtime;
    for (marker, replacement) in edits {
        assert_eq!(text.matches(marker).count(), 1, "Web runtime marker moved");
        text = text.replacen(marker, &replacement, 1);
    }
    text
}
