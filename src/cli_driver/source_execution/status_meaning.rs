//! What a failure status means, in words. The browser playground compiles this
//! file too (`crates/semaprax-playground`), so it names only the public library.

/// One plain sentence ahead of the status of a failed run: what failed and,
/// where the detail has it, the place. The status and the detail follow it
/// unchanged. The generated C `main` prints the same sentence without a
/// place (`native_scalar_runtime/public_failure.c`, `spx_failure_meaning`).
pub(crate) fn failure_sentence(domain: &str, code: u64, detail: &str) -> String {
    let meaning = meaning_with(domain, code, detail);
    let Some(what) = (meaning.strip_prefix(" (")).and_then(|rest| rest.strip_suffix(')')) else {
        return String::new();
    };
    let place = (detail.lines())
        .find_map(|line| line.strip_prefix("  source: "))
        .map_or_else(String::new, |source| format!(" at {source}"));
    format!("error: {what}{place}\n")
}

/// [`status_meaning`], but a loop check, a `requires` of the compiler, as what
/// the author wrote.
pub(crate) fn meaning_with(domain: &str, code: u64, detail: &str) -> &'static str {
    let invariant = |line: &str| line.starts_with("  contract: invariant ");
    if (domain, code) == ("semaprax.contract.v1", 1) && detail.lines().any(invariant) {
        return " (a loop `invariant` was false)";
    }
    status_meaning(domain, code)
}

/// The sentence and the reading of a failed single-file run. Its output limit
/// is the profile's own (`source_command::OUTPUT_BYTES`), which the shared
/// table below does not state.
pub(crate) fn single_file_meaning(domain: &str, code: u64, detail: &str) -> (String, String) {
    let sentence = failure_sentence(domain, code, detail);
    let meaning = meaning_with(domain, code, detail);
    if (domain, code) != ("semaprax.command-output.v1", 1) {
        return (sentence, meaning.to_owned());
    }
    let own = semaprax::source_command::OUTPUT_MEANING;
    (format!("error: {own}\n"), format!(" ({own})"))
}

/// A plain-language reading of a compiler-owned failure status, so a reader
/// does not need the status registry to learn that `arithmetic.v1/4` is a
/// division by zero.
pub(crate) fn status_meaning(domain: &str, code: u64) -> &'static str {
    match (domain, code) {
        ("semaprax.arithmetic.v1", 1) => " (addition overflow)",
        ("semaprax.arithmetic.v1", 2) => " (subtraction overflow)",
        ("semaprax.arithmetic.v1", 3) => " (multiplication overflow)",
        ("semaprax.arithmetic.v1", 4) => " (division by zero)",
        ("semaprax.arithmetic.v1", 5) => " (division overflow)",
        ("semaprax.arithmetic.v1", 6) => " (remainder by zero)",
        ("semaprax.arithmetic.v1", 7) => " (remainder overflow)",
        ("semaprax.arithmetic.v1", 8) => " (negation overflow)",
        ("semaprax.contract.v1", 1) => " (a `requires` precondition was false)",
        ("semaprax.contract.v1", 2) => " (an `ensures` postcondition was false)",
        // The generated C says the same (`public_failure.c`).
        ("semaprax.vec.v1", 1) => {
            " (vec_push beyond capacity: the vector is full; `vec_reserve_exact` or a larger `vec_with_capacity` makes room, and `v.push(x)` on a `let mut v` makes it itself up to 16777216 scalars or 1048576 texts)"
        }
        ("semaprax.vec.v1", 2) => " (vector index out of bounds)",
        ("semaprax.vec.v1", 3) => {
            " (vector allocation failure: no memory, or a capacity over the limit of 16777216 scalars, 1048576 texts or 8192 byte strings or rows)"
        }
        ("semaprax.map.v1" | "semaprax.map.v2", 1) => {
            " (a new key in a map or set that is full; create it with a larger capacity)"
        }
        ("semaprax.map.v1" | "semaprax.map.v2", 2) => {
            " (the map has no such key, or an entry number is out of range; `contains_key` asks first, and `get_or` gives a value instead)"
        }
        ("semaprax.map.v1", 3) => " (a `Map<string, i64>` holds at most 1048576 entries)",
        ("semaprax.map.v2", 3) => {
            " (a set, or a map other than `Map<string, i64>`, holds at most 65536 entries)"
        }
        ("semaprax.box.v1", 1) => " (box allocation failure)",
        ("semaprax.allocation.v1", 1) => " (the host has no memory for a value)",
        ("semaprax.runtime.v1", 2) => " (a List holds at most 8192 items)",
        ("semaprax.runtime.v1", 3) => " (a joined text holds at most 16777216 bytes)",
        ("semaprax.runtime.v1", 4) => {
            " (a program makes at most 1048576 nodes of recursive variants)"
        }
        ("semaprax.text.v1", 1) => " (text offset or index out of range)",
        ("semaprax.text.v1", 2) => " (text slice bound splits a UTF-8 character)",
        ("semaprax.text.v1", 3) => " (file text is not valid UTF-8)",
        ("semaprax.convert.v1", 1) => " (conversion out of range)",
        ("semaprax.convert.v1", 2) => " (conversion of NaN)",
        ("semaprax.command-output.v1", 1) => {
            " (one run may write at most 65536 bytes to stdout and stderr together)"
        }
        ("semaprax.string-format.v1", 1) => " (checked literal formatting failed)",
        ("semaprax.filesystem.v1", 1) => " (invalid relative file path)",
        ("semaprax.filesystem.v1", 2) => " (file not found)",
        ("semaprax.filesystem.v1", 4) => {
            " (file too large or too many file operations; file_read_text takes 1048576 bytes a file, one run 64 operations)"
        }
        ("semaprax.filesystem.v1", 5) => " (file I/O failure)",
        ("semaprax.filesystem.v1", 6) => " (file access denied)",
        ("semaprax.filesystem.v1", 7) => " (not a regular file)",
        _ => "",
    }
}
