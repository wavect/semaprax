//! One table of the method and function spellings that other languages use on
//! text, vectors and maps, each with the compiler-owned form that does the
//! work. The receiver helps of `hints` and `text_methods` keep their own
//! entries; this table answers where they had only "call a compiler-owned
//! function", and before a nearest-name guess such as `string_len` for
//! `string_lines`.

/// What the method is called on.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Receiver {
    Text,
    Vector,
    Map,
}

/// Walking a text by a separator: no split or lines exists for a single file.
const SPLIT: &str = "there is no split for a single file: walk the text with `let found = \
                     string_find(text, sep, start);` and `string_slice(text, start, end)` in a \
                     `while start < string_len(text)` loop, where `found < 0` means the rest; a \
                     Project imports `split` from `std.text.ops`";
const LINES: &str = "there is no line iterator: walk the text with `let found = string_find(text, \
                     \"\\n\", start);` and `string_trim(string_slice(text, start, end))` in a `while \
                     start < string_len(text)` loop, where `found < 0` means the last line";
const MAP_KEYS: &str = "write `for (k, v) in m { … }`, or `map_key_at(m, i)` and \
                        `map_value_at(m, i)` for `i < map_len(m)`";

/// Receiver, the spellings, and the form to write. `{T}` is the element type
/// of the vector.
const TABLE: &[(Receiver, &[&str], &str)] = &[
    (
        Receiver::Text,
        &["split", "split_whitespace", "words"],
        SPLIT,
    ),
    (
        Receiver::Text,
        &["lines", "split_lines", "splitlines"],
        LINES,
    ),
    (
        Receiver::Vector,
        &["sort_by", "sort_by_key", "sorted_by", "sortBy"],
        "write `v = vec_sort_by<{T}>(v, \"field:asc\");` for a flat record, with `:desc` for the \
         other order and up to eight comma-separated keys; a vector of Copy scalars is `v = \
         vec_sort<{T}>(v);`",
    ),
    (
        Receiver::Vector,
        &["sort", "sorted"],
        "write `v = vec_sort<{T}>(v);` for Copy scalars, or `v = vec_sort_by<{T}>(v, \
         \"field:asc\");` for a flat record",
    ),
    (
        Receiver::Vector,
        &["contains", "includes", "index_of", "indexOf", "find"],
        "there is no vector search: compare in a loop, as in `for x in v { if x == wanted { found \
         = true; } }`",
    ),
    (
        Receiver::Vector,
        &["insert", "unshift", "push_front"],
        "a vector grows only at its end: `v = vec_push<{T}>(v, x);` on a `let mut` name",
    ),
    (
        Receiver::Vector,
        &["keys", "values", "iter", "enumerate"],
        "write `for x in v { … }`, or `for i in 0usize..vec_len<{T}>(v) { … }` with `v[i]`",
    ),
    (
        Receiver::Map,
        &["len", "length", "size", "count"],
        "write `map_len(m)`, a `usize`",
    ),
    (
        Receiver::Map,
        &["contains", "contains_key", "has", "includes", "has_key"],
        "write `map_has(m, key)`",
    ),
    (
        Receiver::Map,
        &["get", "at", "lookup"],
        "write `m[key]`, which fails when the key is missing, or `map_get_or(m, key, fallback)`",
    ),
    (
        Receiver::Map,
        &["insert", "set", "put", "push"],
        "write `m[key] = value;` on a `let mut` name, or `m = map_set(m, key, value);`; `m = \
         map_add(m, key, n);` adds to an `i64` value and inserts a missing key",
    ),
    (
        Receiver::Map,
        &["keys", "values", "items", "entries", "iter"],
        MAP_KEYS,
    ),
];

/// The form to write for `receiver.method(…)`, with `element` for `{T}`.
pub(super) fn method(receiver: Receiver, method: &str, element: &str) -> Option<String> {
    TABLE
        .iter()
        .find(|(family, names, _)| *family == receiver && names.contains(&method))
        .map(|(_, _, form)| form.replace("{T}", element))
}

/// The help of a method call on a map.
pub(super) fn map_help(name: &str) -> String {
    match method(Receiver::Map, name, "") {
        Some(form) => format!("maps have no methods; {form}"),
        None => "maps have no methods; call a compiler-owned `map_*` function with the map as \
                 its argument, such as `map_len(m)`, `map_has(m, key)` or `map_get_or(m, key, \
                 fallback)`"
            .to_owned(),
    }
}

/// An unknown function that spells one of the text entries, such as
/// `string_lines(text)` or `split(text, sep)`. A nearest-name guess would
/// offer `string_len`.
pub(super) fn function(name: &str) -> Option<&'static str> {
    let bare = ["string_", "str_", "text_"]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .unwrap_or(name);
    TABLE
        .iter()
        .find(|(family, names, _)| *family == Receiver::Text && names.contains(&bare))
        .map(|(_, _, form)| *form)
}

/// `return;` in a function that has a result reads as a value named `return`.
pub(super) const BARE_RETURN: &str = "`return` needs the value here: write `return 42;`, or end \
                                      the function with the value as its last expression";

/// `string == str`: the two text types never compare with each other.
pub(super) const TEXT_EQUALITY: &str = "comparing `string` with `str`: copy the view with \
                                        `string_from_str(view)` to compare two `string` values, \
                                        or borrow the text with `string_as_str(name)` to compare \
                                        two `str` views";

/// The rows the verifier leaves for the whole list: an arity refusal gains
/// the signature it was measured against, a refused `string_format` field the
/// fields there are, and `println` is not reported as
/// unknown when its argument is itself refused, since the refusal of the
/// argument is the one edit to make.
pub(in crate::source_verify) fn settle(
    program: &dyn crate::ast::program_source::ProgramSource,
    diagnostics: &mut Vec<crate::diagnostic::Diagnostic>,
) {
    let refused: Vec<(usize, usize)> = diagnostics
        .iter()
        .filter(|row| row.severity.is_error() && !is_unknown_println(row))
        .filter_map(|row| row.span.map(|span| (span.start, span.end)))
        .collect();
    diagnostics.retain(|row| {
        let Some(span) = row.span.filter(|_| is_unknown_println(row)) else {
            return true;
        };
        !refused
            .iter()
            .any(|(start, end)| span.start <= *start && *end <= span.end)
    });
    for row in diagnostics.iter_mut() {
        if row.code == "SPX-T204" && row.help.is_none() {
            row.help = if row.message == FIELD_REFUSAL {
                Some(super::foreign_functions::FORMAT_FIELDS.to_owned())
            } else {
                arity_help(program, &row.message)
            };
        }
    }
}

/// A `string_format` template with a field it does not take.
const FIELD_REFUSAL: &str = crate::literal_format::ScanError::InvalidBrace.message();

fn is_unknown_println(row: &crate::diagnostic::Diagnostic) -> bool {
    row.code == "SPX-T203" && row.message == "unknown function `println`"
}

/// The signature of the function an arity refusal names, as a hole report
/// shows it; a method or an unlisted name gains nothing.
fn arity_help(
    program: &dyn crate::ast::program_source::ProgramSource,
    message: &str,
) -> Option<String> {
    let (name, rest) = message.strip_prefix('`')?.split_once('`')?;
    if !rest.starts_with(" expects ") {
        return None;
    }
    let functions = program.functions();
    let declared = functions.iter().find(|function| function.name == name);
    crate::name_suggestions::function_line(name, declared)
        .map(|line| format!("pass the arguments of its signature:\n    {line}"))
}
