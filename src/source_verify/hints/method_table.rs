//! One table of the method and function spellings that other languages use on
//! text, vectors and maps, each with the compiler-owned form that does the
//! work. The receiver helps of `hints` and `text_methods` keep their own
//! entries; this table answers where they had only "call a compiler-owned
//! function", and before a nearest-name guess such as `string_len` for
//! `text_lines`.

/// What the method is called on.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Receiver {
    Text,
    Vector,
    Map,
    Char,
}

/// The provided functions of `docs/TEXT-TOOLKIT-V1.md`, split and lines. The
/// parser reads `text.split(sep)` and `text.lines()` itself where the source
/// spells the receiver as text; these entries answer every other receiver and
/// the other spellings.
const SPLIT: &str = "write `string_split(text, sep)`, a `Vec<string>` of every field with the \
                     empty ones; `text.split(sep)` is the same call on a named text";
/// Not `string_split(text, " ")` alone: two neighbouring spaces hold an empty
/// field, and a tab or a line end is no separator.
const WORDS: &str = "there is no split at runs of whitespace: write `let fields = \
                     string_split(text, \" \");` and skip the empty fields that two \
                     neighbouring spaces leave, as in `for field in fields { if \
                     string_len(field) > 0 { … } }`; a tab or a line end does not separate";
const LINES: &str = "write `string_lines(text)`, a `Vec<string>` of every line without its \
                     `\\n` or `\\r\\n`; `text.lines()` is the same call on a named text";
const PARSE: &str = "write `string_to_i64(text)`, an `Option<i64>` that is `None` unless the \
                     text is an optional `-` and digits only: `match string_to_i64(text) { \
                     Some(n) => n, None => fallback, }`";
const MAP_KEYS: &str = "write `for (k, v) in m { … }`, or `map_key_at(m, i)` and \
                        `map_value_at(m, i)` for `i < map_len(m)`";

/// Receiver, the spellings, and the form to write. `{T}` is the element type
/// of the vector.
const TABLE: &[(Receiver, &[&str], &str)] = &[
    (Receiver::Text, &["split"], SPLIT),
    (
        Receiver::Text,
        &["replace", "replace_all", "replaceAll"],
        "write `string_replace(text, from, to)`, which replaces every occurrence and reads \
         `text` without consuming it; `text.replace(from, to)` is the same call on a named text",
    ),
    (
        Receiver::Char,
        &["is_digit", "is_ascii_digit", "isdigit", "isDigit", "is_numeric"],
        "write `char_is_digit(c)`, true for `'0'` to `'9'`; `c.is_digit()` is the same call on a name declared `char`",
    ),
    (
        Receiver::Char,
        &["is_alpha", "is_alphabetic", "is_ascii_alphabetic", "isalpha", "isLetter"],
        "write `char_is_alpha(c)`, true for an ASCII letter; `c.is_alpha()` is the same call on a name declared `char`",
    ),
    (
        Receiver::Char,
        &["is_alnum", "is_alphanumeric", "is_ascii_alphanumeric", "isalnum", "isLetterOrDigit"],
        "write `char_is_alnum(c)`, true for an ASCII letter or digit; `c.is_alnum()` is the same call on a name declared `char`",
    ),
    (
        Receiver::Char,
        &["is_whitespace", "is_ascii_whitespace", "isspace", "is_space", "isWhitespace"],
        "write `char_is_whitespace(c)`, true for a space or tab to carriage return; `c.is_whitespace()` is the same call on a name declared `char`",
    ),
    (
        Receiver::Char,
        &["is_upper", "is_uppercase", "is_ascii_uppercase", "isupper", "isUpperCase"],
        "write `char_is_upper(c)`, true for `'A'` to `'Z'`; `c.is_upper()` is the same call on a name declared `char`",
    ),
    (
        Receiver::Char,
        &["is_lower", "is_lowercase", "is_ascii_lowercase", "islower", "isLowerCase"],
        "write `char_is_lower(c)`, true for `'a'` to `'z'`; `c.is_lower()` is the same call on a name declared `char`",
    ),
    (Receiver::Text, &["split_whitespace", "words"], WORDS),
    (
        Receiver::Text,
        &["repeat", "repeated", "times"],
        "write `string_repeat(text, count)`",
    ),
    (
        Receiver::Text,
        &["pad_left", "pad_start", "padStart", "rjust", "lpad"],
        "write `string_pad_left(text, width, fill)`, which puts `fill` in front as often as it \
         fits into `width` characters",
    ),
    (
        Receiver::Text,
        &["pad_right", "pad_end", "padEnd", "ljust", "rpad"],
        "write `string_pad_right(text, width, fill)`, which puts `fill` behind as often as it \
         fits into `width` characters",
    ),
    (
        Receiver::Text,
        &[
            "parse",
            "parse_int",
            "parseInt",
            "parse_i64",
            "to_int",
            "to_i64",
            "atoi",
            "i64_parse",
            "i64_from_string",
        ],
        PARSE,
    ),
    (
        Receiver::Vector,
        &["join"],
        "write `string_join(v, sep)` for a `Vec<string>`; `v.join(sep)` is the same call on a \
         named vector",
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
/// `lines(text)`, `text_lines(text)` or `split(text, sep)`. A nearest-name
/// guess would offer `string_len`. `string_split` and `string_lines`
/// themselves never arrive here: the parser provides them.
pub(super) fn function(name: &str) -> Option<&'static str> {
    let bare = ["string_", "str_", "text_", "char_"]
        .iter()
        .find_map(|prefix| name.strip_prefix(prefix))
        .unwrap_or(name);
    TABLE
        .iter()
        .find(|(family, names, _)| {
            matches!(family, Receiver::Text | Receiver::Char) && names.contains(&bare)
        })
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
/// the signature it was measured against, and `println` is not reported as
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
            row.help = arity_help(program, &row.message);
        }
    }
}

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
