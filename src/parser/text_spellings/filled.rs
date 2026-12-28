//! `[0; n]` and `[[false; w]; h]` as `vec_filled_i64(0, n)` and
//! `vec_filled_rows_bool(false, w, h)`, and the check of
//! `let (a, b) = line.split(",");` as `list_fits_names(count, names)`: provided
//! functions of `split` (`docs/LIST-SYNTAX-V1.md`, a list of equal elements).
//!
//! A loop calls no generic function, so each element type has its own name.

use crate::ast::Type;

use super::split::Function;

/// Fails unless a list has as many elements as names stand for it.
pub(in crate::parser) const FITS: &str = "list_fits_names";

const FITS_SOURCE: &str = r#"
@id("MODULE.list_fits_names")
fn list_fits_names(elements: usize, names: usize) -> i64
    requires elements == names
{
    0
}
"#;

macro_rules! filled {
    ($name:literal, $parameter:literal, $element:literal, $value:literal) => {
        concat!(
            "\n@id(\"MODULE.",
            $name,
            "\")\nfn ",
            $name,
            "(value: ",
            $parameter,
            ", count: usize) -> Vec<",
            $element,
            ">\n{\n    let mut filled = vec_with_capacity<",
            $element,
            ">(count);\n    let mut made = 0usize;\n    while made < count {\n        filled = vec_push<",
            $element,
            ">(filled, ",
            $value,
            ");\n        made = made + 1usize;\n    }\n    filled\n}\n",
        )
    };
}

macro_rules! filled_rows {
    ($name:literal, $element:literal) => {
        concat!(
            "\n@id(\"MODULE.",
            $name,
            "\")\nfn ",
            $name,
            "(value: ",
            $element,
            ", width: usize, count: usize) -> Vec<Vec<",
            $element,
            ">>\n{\n    let mut rows = vec_with_capacity<Vec<",
            $element,
            ">>(count);\n    let mut made = 0usize;\n    while made < count {\n        let mut row = vec_with_capacity<",
            $element,
            ">(width);\n        let mut at = 0usize;\n        while at < width {\n            row = vec_push<",
            $element,
            ">(row, value);\n            at = at + 1usize;\n        }\n        rows = vec_push<Vec<",
            $element,
            ">>(rows, row);\n        made = made + 1usize;\n    }\n    rows\n}\n",
        )
    };
}

/// The functions of an element type: of a list and of a list of lists.
pub(in crate::parser) fn of(element: &Type) -> Option<(&'static str, Option<&'static str>)> {
    Some(match element {
        Type::I64 => ("vec_filled_i64", Some("vec_filled_rows_i64")),
        Type::F64 => ("vec_filled_f64", Some("vec_filled_rows_f64")),
        Type::Bool => ("vec_filled_bool", Some("vec_filled_rows_bool")),
        Type::Char => ("vec_filled_char", Some("vec_filled_rows_char")),
        Type::Usize => ("vec_filled_usize", None),
        Type::String | Type::Str => ("vec_filled_string", None),
        // `[None; n]` of a declared `Vec<Option<S>>` (#3055).
        Type::Named { name, arguments } if name == "Option" => match arguments.as_slice() {
            [Type::I64] => ("vec_filled_option_i64", None),
            [Type::F64] => ("vec_filled_option_f64", None),
            [Type::Bool] => ("vec_filled_option_bool", None),
            [Type::Char] => ("vec_filled_option_char", None),
            [Type::Usize] => ("vec_filled_option_usize", None),
            _ => return None,
        },
        _ => return None,
    })
}

/// The function of a list of the lists that `name` makes.
pub(in crate::parser) fn rows(name: &str) -> Option<&'static str> {
    [Type::I64, Type::F64, Type::Bool, Type::Char]
        .iter()
        .filter_map(of)
        .find(|(list, _)| *list == name)?
        .1
}

pub(super) const FUNCTIONS: [Function; 16] = [
    (FITS, "", FITS_SOURCE),
    (
        "vec_filled_i64",
        "",
        filled!("vec_filled_i64", "i64", "i64", "value"),
    ),
    (
        "vec_filled_f64",
        "",
        filled!("vec_filled_f64", "f64", "f64", "value"),
    ),
    (
        "vec_filled_usize",
        "",
        filled!("vec_filled_usize", "usize", "usize", "value"),
    ),
    (
        "vec_filled_bool",
        "",
        filled!("vec_filled_bool", "bool", "bool", "value"),
    ),
    (
        "vec_filled_char",
        "",
        filled!("vec_filled_char", "char", "char", "value"),
    ),
    (
        "vec_filled_string",
        "",
        filled!(
            "vec_filled_string",
            "borrow str",
            "string",
            "string_from_str(value)"
        ),
    ),
    (
        "vec_filled_rows_i64",
        "",
        filled_rows!("vec_filled_rows_i64", "i64"),
    ),
    (
        "vec_filled_rows_f64",
        "",
        filled_rows!("vec_filled_rows_f64", "f64"),
    ),
    (
        "vec_filled_rows_bool",
        "",
        filled_rows!("vec_filled_rows_bool", "bool"),
    ),
    (
        "vec_filled_rows_char",
        "",
        filled_rows!("vec_filled_rows_char", "char"),
    ),
    (
        "vec_filled_option_i64",
        "",
        filled!(
            "vec_filled_option_i64",
            "Option<i64>",
            "Option<i64>",
            "value"
        ),
    ),
    (
        "vec_filled_option_f64",
        "",
        filled!(
            "vec_filled_option_f64",
            "Option<f64>",
            "Option<f64>",
            "value"
        ),
    ),
    (
        "vec_filled_option_bool",
        "",
        filled!(
            "vec_filled_option_bool",
            "Option<bool>",
            "Option<bool>",
            "value"
        ),
    ),
    (
        "vec_filled_option_char",
        "",
        filled!(
            "vec_filled_option_char",
            "Option<char>",
            "Option<char>",
            "value"
        ),
    ),
    (
        "vec_filled_option_usize",
        "",
        filled!(
            "vec_filled_option_usize",
            "Option<usize>",
            "Option<usize>",
            "value"
        ),
    ),
];
