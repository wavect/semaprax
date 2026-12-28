//! `vec_reverse`, `vec_index_of_*`, `vec_sum_*` and `vec_string_at`, provided functions of
//! `split` (`docs/TEXT-TOOLKIT-V1.md`, provided functions).
//!
//! A type parameter of a function stands for a value or an owned vector, never
//! for the element of a borrowed one, so a function that only reads its vector
//! has one name for each element type. `method_calls::values` picks it.

use crate::ast::Type;

use super::split::Function;

pub(in crate::parser) const REVERSE: &str = "vec_reverse";
pub(in crate::parser) const REVERSE_STRING: &str = "vec_reverse_string";

/// `day.names[i]`: a copy, because a view lends a vector that a name holds.
pub(in crate::parser) const STRING_AT: &str = "vec_string_at";

/// The function that finds a value in a vector of `element`.
pub(in crate::parser) fn index_of(element: &Type) -> Option<&'static str> {
    Some(match element {
        Type::I64 => "vec_index_of_i64",
        Type::F64 => "vec_index_of_f64",
        Type::Char => "vec_index_of_char",
        Type::String => "vec_index_of_string",
        _ => return None,
    })
}

/// The function that adds up a vector of `element`.
pub(in crate::parser) fn sum(element: &Type) -> Option<&'static str> {
    Some(match element {
        Type::I64 => "vec_sum_i64",
        Type::F64 => "vec_sum_f64",
        _ => return None,
    })
}

/// The function that copies a vector of `element`.
pub(in crate::parser) fn copied(element: &Type) -> Option<&'static str> {
    Some(match element {
        Type::I64 => "vec_copied_i64",
        Type::F64 => "vec_copied_f64",
        Type::Bool => "vec_copied_bool",
        Type::Char => "vec_copied_char",
        Type::String => "vec_copied_string",
        _ => return None,
    })
}

/// The function that compares two vectors of `element`.
pub(in crate::parser) fn equal(element: &Type) -> Option<&'static str> {
    Some(match element {
        Type::I64 => "vec_equal_i64",
        Type::Usize => "vec_equal_usize",
        Type::U8 => "vec_equal_u8",
        Type::F64 => "vec_equal_f64",
        Type::Bool => "vec_equal_bool",
        Type::Char => "vec_equal_char",
        Type::String => "vec_equal_string",
        _ => return None,
    })
}

/// The function that writes a vector of `element` as `[1, 2]`.
pub(in crate::parser) fn text(element: &Type) -> Option<&'static str> {
    Some(match element {
        Type::I64 => "vec_text_i64",
        Type::Usize => "vec_text_usize",
        Type::F64 => "vec_text_f64",
        Type::Bool => "vec_text_bool",
        Type::Char => "vec_text_char",
        Type::String => "vec_text_string",
        Type::Named { name, arguments } if name == "Vec" => match arguments.as_slice() {
            [Type::I64] => "vec_text_rows_i64",
            [Type::Usize] => "vec_text_rows_usize",
            [Type::F64] => "vec_text_rows_f64",
            [Type::Bool] => "vec_text_rows_bool",
            [Type::Char] => "vec_text_rows_char",
            _ => return None,
        },
        _ => return None,
    })
}

/// The elements in the other order, in the same storage.
const REVERSE_SOURCE: &str = r#"
@id("MODULE.vec_reverse")
fn vec_reverse<T>(values: own Vec<T>) -> Vec<T>
{
    let mut turned = values;
    let mut low = 0usize;
    let mut high = vec_len<T>(turned);
    while low + 1usize < high {
        high = high - 1usize;
        let first = vec_get<T>(turned, low);
        let last = vec_get<T>(turned, high);
        turned = vec_set<T>(turned, low, last);
        turned = vec_set<T>(turned, high, first);
        low = low + 1usize;
    }
    turned
}
"#;

/// A text cannot be read out of its vector, so this one copies each.
const REVERSE_STRING_SOURCE: &str = r#"
@id("MODULE.vec_reverse_string")
fn vec_reverse_string(values: own Vec<string>) -> Vec<string>
{
    let mut at = vec_len<string>(values);
    let mut turned = vec_with_capacity<string>(at);
    while at > 0usize {
        at = at - 1usize;
        turned = vec_push<string>(turned, string_from_str(vec_str_at(values, at)));
    }
    turned
}
"#;

/// The same elements in a vector of its own.
macro_rules! copied_source {
    ($element:literal) => {
        concat!(
            "\n@id(\"MODULE.vec_copied_",
            $element,
            "\")\nfn vec_copied_",
            $element,
            "(values: borrow Vec<",
            $element,
            ">) -> Vec<",
            $element,
            ">\n{\n    let mut copy = vec_with_capacity<",
            $element,
            ">(vec_len<",
            $element,
            ">(values));\n    for value in values {\n        copy = vec_push<",
            $element,
            ">(copy, value);\n    }\n    copy\n}\n"
        )
    };
}

const COPIED_STRING_SOURCE: &str = r#"
@id("MODULE.vec_copied_string")
fn vec_copied_string(values: borrow Vec<string>) -> Vec<string>
{
    let size = vec_len<string>(values);
    let mut copy = vec_with_capacity<string>(size);
    let mut at = 0usize;
    while at < size {
        copy = vec_push<string>(copy, string_from_str(vec_str_at(values, at)));
        at = at + 1usize;
    }
    copy
}
"#;

/// The same length and equal elements, read up to the first difference.
macro_rules! equal_source {
    ($element:literal, $read:literal) => {
        concat!(
            "\n@id(\"MODULE.vec_equal_",
            $element,
            "\")\nfn vec_equal_",
            $element,
            "(values: borrow Vec<",
            $element,
            ">, others: borrow Vec<",
            $element,
            ">) -> bool\n{\n    let size = vec_len<",
            $element,
            ">(values);\n    let mut at = 0usize;\n    if size == vec_len<",
            $element,
            ">(others) {\n        while at < size && ",
            $read,
            "(values, at) == ",
            $read,
            "(others, at) {\n            at = at + 1usize;\n        }\n        at == size\n    } else {\n        false\n    }\n}\n"
        )
    };
}

/// `[1, 2, 3]`: each element as a line prints it.
macro_rules! text_source {
    ($element:literal) => {
        concat!(
            "\n@id(\"MODULE.vec_text_",
            $element,
            "\")\nfn vec_text_",
            $element,
            "(values: borrow Vec<",
            $element,
            ">) -> string\n{\n    let mut text = \"[\";\n    for value in values {\n        \
             if string_len(text) > 1 {\n            text = text + \", \";\n        }\n        \
             text = text + string_format(\"{}\", value);\n    }\n    text + \"]\"\n}\n"
        )
    };
}

/// `[[1, 2], [3]]`: each row as `text_source` writes it.
macro_rules! text_rows_source {
    ($element:literal) => {
        concat!(
            "\n@id(\"MODULE.vec_text_rows_",
            $element,
            "\")\nfn vec_text_rows_",
            $element,
            "(rows: borrow Vec<Vec<",
            $element,
            ">>) -> string\n{\n    let mut text = \"[\";\n    for row in rows {\n        \
             if string_len(text) > 1 {\n            text = text + \", \";\n        }\n        \
             text = text + \"[\";\n        let mut first = true;\n        \
             for value in row {\n            \
             if !first {\n                text = text + \", \";\n            }\n            \
             first = false;\n            \
             text = text + string_format(\"{}\", value);\n        }\n        \
             text = text + \"]\";\n    }\n    text + \"]\"\n}\n"
        )
    };
}

/// `["a", "b"]`: a text stands in quotes, as in a literal, so that `["a, b"]`
/// is one element.
const TEXT_STRING_SOURCE: &str = r#"
@id("MODULE.vec_text_string")
fn vec_text_string(values: borrow Vec<string>) -> string
{
    let mut text = "[";
    for value in values {
        if string_len(text) > 1 {
            text = text + ", ";
        }
        text = text + "\"";
        for c in value {
            if c == '"' || c == '\\' {
                text = text + "\\";
            }
            if c == '\n' {
                text = text + "\\n";
            } else {
                text = text + string_from_char(c);
            }
        }
        text = text + "\"";
    }
    text + "]"
}
"#;

/// The first index that holds `wanted`, or `-1` as `string_find` answers.
macro_rules! index_of_source {
    ($element:literal) => {
        concat!(
            r#"
@id("MODULE.vec_index_of_"#,
            $element,
            r#"")
fn vec_index_of_"#,
            $element,
            r#"(values: borrow Vec<"#,
            $element,
            r#">, wanted: "#,
            $element,
            r#") -> i64
{
    let size = vec_len<"#,
            $element,
            r#">(values);
    let mut at = 0usize;
    while at < size && vec_get<"#,
            $element,
            r#">(values, at) != wanted {
        at = at + 1usize;
    }
    if at < size { i64_from_usize(at) } else { -1 }
}
"#,
        )
    };
}

/// The same over the views of the texts.
const INDEX_OF_STRING_SOURCE: &str = r#"
@id("MODULE.vec_index_of_string")
fn vec_index_of_string(values: borrow Vec<string>, wanted: borrow str) -> i64
{
    let size = vec_len<string>(values);
    let mut at = 0usize;
    while at < size && vec_str_at(values, at) != wanted {
        at = at + 1usize;
    }
    if at < size { i64_from_usize(at) } else { -1 }
}
"#;

/// No elements add up to zero; an overflow fails as `+` does.
const SUM_I64_SOURCE: &str = r#"
@id("MODULE.vec_sum_i64")
fn vec_sum_i64(values: borrow Vec<i64>) -> i64
{
    let mut total = 0;
    for value in values {
        total = total + value;
    }
    total
}
"#;

/// Added from the first element on, so the rounding is the same everywhere.
const SUM_F64_SOURCE: &str = r#"
@id("MODULE.vec_sum_f64")
fn vec_sum_f64(values: borrow Vec<f64>) -> f64
{
    let mut total = 0.0;
    for value in values {
        total = total + value;
    }
    total
}
"#;

const STRING_AT_SOURCE: &str = r#"
@id("MODULE.vec_string_at")
fn vec_string_at(values: borrow Vec<string>, index: usize) -> string
{
    vec_clone_at<string>(values, index)
}
"#;

/// Name, the methods that `method_calls` reads for it, and source.
pub(super) const FUNCTIONS: [Function; 32] = [
    (REVERSE, "reverse", REVERSE_SOURCE),
    (REVERSE_STRING, "reverse", REVERSE_STRING_SOURCE),
    ("vec_index_of_i64", FIND, index_of_source!("i64")),
    ("vec_index_of_f64", FIND, index_of_source!("f64")),
    ("vec_index_of_char", FIND, index_of_source!("char")),
    ("vec_index_of_string", FIND, INDEX_OF_STRING_SOURCE),
    ("vec_sum_i64", "sum", SUM_I64_SOURCE),
    ("vec_sum_f64", "sum", SUM_F64_SOURCE),
    (STRING_AT, "", STRING_AT_SOURCE),
    ("vec_copied_i64", "clone", copied_source!("i64")),
    ("vec_copied_f64", "clone", copied_source!("f64")),
    ("vec_copied_bool", "clone", copied_source!("bool")),
    ("vec_copied_char", "clone", copied_source!("char")),
    ("vec_copied_string", "clone", COPIED_STRING_SOURCE),
    ("vec_equal_i64", "", equal_source!("i64", "vec_get<i64>")),
    (
        "vec_equal_usize",
        "",
        equal_source!("usize", "vec_get<usize>"),
    ),
    ("vec_equal_u8", "", equal_source!("u8", "vec_get<u8>")),
    ("vec_equal_f64", "", equal_source!("f64", "vec_get<f64>")),
    ("vec_equal_bool", "", equal_source!("bool", "vec_get<bool>")),
    ("vec_equal_char", "", equal_source!("char", "vec_get<char>")),
    (
        "vec_equal_string",
        "",
        equal_source!("string", "vec_str_at"),
    ),
    ("vec_text_i64", "", text_source!("i64")),
    ("vec_text_usize", "", text_source!("usize")),
    ("vec_text_f64", "", text_source!("f64")),
    ("vec_text_bool", "", text_source!("bool")),
    ("vec_text_char", "", text_source!("char")),
    ("vec_text_string", "", TEXT_STRING_SOURCE),
    ("vec_text_rows_i64", "", text_rows_source!("i64")),
    ("vec_text_rows_usize", "", text_rows_source!("usize")),
    ("vec_text_rows_f64", "", text_rows_source!("f64")),
    ("vec_text_rows_bool", "", text_rows_source!("bool")),
    ("vec_text_rows_char", "", text_rows_source!("char")),
];

const FIND: &str = "index_of|contains";
