//! Method spellings on text that the parser does not rewrite
//! (`docs/METHOD-CALLS-V1.md`).

use super::method_table::Receiver;

/// Names that other languages define differently, each with every function that
/// could be meant.
fn ambiguous(owned: bool, method: &str) -> Option<&'static str> {
    Some(match (method, owned) {
        ("len" | "length" | "size", true) => {
            "`string_len(s)` counts UTF-8 bytes and `string_len_chars(s)` counts characters; \
             languages differ in what the length of a text is, so write the one you mean"
        }
        ("len" | "length" | "size", false) => {
            "`str_len_bytes(s)` counts UTF-8 bytes and `string_len_chars(string_from_str(s))` \
             counts characters; languages differ in what the length of a text is, so write the \
             one you mean"
        }
        ("find" | "index_of" | "indexOf", true) => {
            "`string_find(s, needle, 0)` returns the first byte offset, or `-1`; \
             `string_contains(s, needle)` only tests"
        }
        ("find" | "index_of" | "indexOf", false) => {
            "`string_find(string_from_str(s), needle, 0)` returns the first byte offset, or `-1`; \
             `str_contains(s, needle)` only tests"
        }
        ("trim" | "strip", true) => {
            "`string_trim(s)` removes ASCII whitespace at both ends and keeps other Unicode spaces"
        }
        ("trim" | "strip", false) => {
            "`string_trim(string_from_str(s))` removes ASCII whitespace at both ends and keeps \
             other Unicode spaces"
        }
        ("ends_with" | "endsWith" | "endswith" | "has_suffix", _) => {
            "write `string_ends_with(s, suffix)`; `s.ends_with(suffix)` is the same call on a \
             text the source spells"
        }
        _ => return None,
    })
}

pub(super) fn help(owned: bool, method: &str) -> String {
    let family = if owned {
        "strings"
    } else {
        "borrowed `str` views"
    };
    if let Some(choice) = ambiguous(owned, method) {
        return format!("{family} have no method `{method}`: {choice}");
    }
    let replacement = if owned {
        match method {
            "byte_len" => "string_len(s)",
            "char_count" | "len_chars" => "string_len_chars(s)",
            "is_empty" | "empty" => "string_is_empty(s)",
            "contains" | "includes" => "string_contains(s, needle)",
            "starts_with" | "startsWith" | "startswith" | "has_prefix" => {
                "string_starts_with(s, prefix)"
            }
            "concat" | "push_str" | "append" | "add" | "join" => "string_concat(a, b)",
            "as_str" | "borrow" | "view" => "string_as_str(binding)",
            "to_string" | "to_owned" | "clone" => "string_from_str(string_as_str(binding))",
            "to_upper" | "to_uppercase" | "toUpperCase" | "upper" => "string_to_upper(s)",
            "to_lower" | "to_lowercase" | "toLowerCase" | "lower" => "string_to_lower(s)",
            "as_bytes" | "bytes" | "to_bytes" => "let view = string_as_str(s); str_as_bytes(view)",
            _ => "",
        }
    } else {
        match method {
            "len_bytes" => "str_len_bytes(s)",
            "is_empty" | "empty" => "str_is_empty(s)",
            "contains" | "includes" => "str_contains(s, needle)",
            "starts_with" | "startsWith" | "startswith" | "has_prefix" => {
                "str_starts_with(s, prefix)"
            }
            "to_string" | "to_owned" | "clone" => "string_from_str(s)",
            "as_bytes" | "bytes" => "str_as_bytes(s)",
            _ => "",
        }
    };
    if replacement.is_empty() {
        if let Some(form) = super::method_table::method(Receiver::Text, method, "") {
            return format!("{family} have no method `{method}`; {form}");
        }
        return format!(
            "{family} have no method `{method}`; call a compiler-owned function with the value as \
             its argument"
        );
    }
    format!("write `{replacement}` with the compiler-owned function")
}

/// `Vec<element>` has `len`, `is_empty` and the statement `push` on a name
/// whose type the source spells.
pub(super) fn vector_help(element: &str, method: &str) -> String {
    match method {
        "len" | "length" | "size" | "count" => {
            format!("write `vec_len<{element}>(v)`, a `usize`, on a named vector")
        }
        "is_empty" | "empty" => format!("write `vec_len<{element}>(v) == 0usize`"),
        "push" | "append" | "add" | "push_back" => format!(
            "`push` needs a vector that a `let mut` name holds with its type spelled: `let mut \
             items: Vec<{element}> = [];` then `items.push(x);`, which makes room as it goes; a \
             vector field of a record is built in such a name first and the record is \
             constructed from it, as in `Name {{ items: items }}`"
        ),
        "pop" | "pop_back" => format!(
            "`v.pop();` drops the last element and `let x = v.pop();` takes it, each as a \
             statement of its own on a `let mut` name whose type is spelled; `v.last()` reads it. \
             An empty vector fails, so compare `vec_len<{element}>(v)` with `0usize` first"
        ),
        "last" => format!(
            "write `v[v.len() - 1]` on a named vector whose type is spelled, or \
             `vec_clone_at<{element}>(v, i)` for an element that owns a text"
        ),
        "get" | "at" | "nth" => format!(
            "write `v[i]` or `vec_get<{element}>(v, i)` for a Copy element; an index outside the \
             vector fails instead of returning an `Option`, so compare it with \
             `vec_len<{element}>(v)` first"
        ),
        _ => match super::method_table::method(Receiver::Vector, method, element) {
            Some(form) => format!("vectors have no method `{method}`; {form}"),
            None => match super::foreign_functions::statistic(method) {
                Some(form) => format!("this vector has no method `{method}`; {form}"),
                None => "vectors have no such method; call a compiler-owned `vec_*` function \
                         with the vector as its argument"
                    .to_owned(),
            },
        },
    }
}

/// A text spelling that did not normalize: the source does not spell the type
/// of its argument (`docs/SOURCE-SPELLINGS-V1.md`).
pub(super) fn spelling_help(name: &str) -> Option<&'static str> {
    Some(match name {
        "print" | "eprint" => {
            "`print(text);` writes one `string` or `str` whose type this file spells, without a \
             newline, and `eprint(text);` writes it to standard error: `let text: string = …;` \
             then `print(text);`; a number is `print(string_from_i64(n));`"
        }
        "eprintln" => {
            "`eprintln` prints one `string` or `str` whose type this file spells to standard \
             error, under `process.stderr.write`: `let text: string = …;` then `eprintln(text);`"
        }
        "string_to_upper" | "string_to_lower" => {
            "`string_to_upper(text)` and `string_to_lower(text)` change the ASCII letters of a \
             literal, a compiler text call, or a name whose type this file spells: `let text: \
             string = …;` then `string_to_upper(text)`"
        }
        "string_from_f64" => {
            "`string_from_f64(x)` prints the shortest text of an `f64` whose type this file spells: \
             `let x: f64 = …;` then `string_from_f64(x)`; two decimals are \
             `string_format(\"{:.2}\", x)`; an integer is `string_from_i64(n)`"
        }
        _ => return None,
    })
}
