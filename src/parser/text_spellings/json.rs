//! The type `Json` and its functions, provided as source
//! (`docs/JSON-VALUE-V1.md`).
//!
//! ```text
//! record Json { text: string, nodes: Vec<i64> }
//! ```
//!
//! `text` is the compact text of the value. `nodes` has three numbers for each value
//! and each key, in the order of the text: where it starts, where it ends, and the
//! node behind it and all that it holds. The key of a member stands in front of its
//! value. So a part is found without reading the text again, and a part as a value
//! of its own is a slice of both. The functions are ordinary source, so every engine
//! gives the same bytes. `json_values` reads the spellings `v["a"][0]` and
//! `v.push(x);` as calls of them.
//!
//! A file that declares a type `Json` keeps it, and none of this is provided there.

use super::split::Function;
use crate::lexer::{Token, TokenKind};

mod parse;
mod read;
mod write;

/// The name of the record.
pub(in crate::parser) const NAME: &str = "Json";

/// The record, which stands behind the functions that a file gets.
pub(super) const RECORD: &str = r#"
@id("MODULE.Json")
record Json {
    @id("MODULE.Json.text")
    text: string,
    @id("MODULE.Json.nodes")
    nodes: Vec<i64>,
}
"#;

fn word(tokens: &[Token], index: usize) -> Option<&str> {
    match tokens.get(index).map(|token| &token.kind) {
        Some(TokenKind::Ident(word)) => Some(word),
        _ => None,
    }
}

/// Whether the file has a type `Json` of its own: a declaration, an import or a
/// type parameter.
pub(in crate::parser) fn declared(tokens: &[Token]) -> bool {
    (1..tokens.len()).any(|index| {
        if word(tokens, index) != Some(NAME) {
            return false;
        }
        let declares = [
            "record",
            "struct",
            "class",
            "variant",
            "enum",
            "resource",
            "protocol",
            "interface",
            "type",
            "as",
        ];
        if word(tokens, index - 1).is_some_and(|before| declares.contains(&before)) {
            return true;
        }
        // `fn first<K, Json>(…)`
        let mut open = index - 1;
        while open > 1 && matches!(tokens[open].kind, TokenKind::Comma | TokenKind::Ident(_)) {
            open -= 1;
        }
        tokens[open].kind == TokenKind::Lt
            && open >= 2
            && word(tokens, open - 2)
                .is_some_and(|before| before == "fn" || declares[..7].contains(&before))
    })
}

/// The first place that names the type `Json`: `v: Json`, `-> Json`,
/// `borrow Json`, `Vec<Json>`.
pub(super) fn named(tokens: &[Token]) -> Option<&Token> {
    (1..tokens.len())
        .find(|index| {
            word(tokens, *index) == Some(NAME)
                && (matches!(
                    tokens[index - 1].kind,
                    TokenKind::Colon | TokenKind::Arrow | TokenKind::Lt
                ) || matches!(word(tokens, index - 1), Some("borrow" | "own")))
        })
        .map(|index| &tokens[index])
}

/// Whether the compiler provides the function `name` for the type.
pub(in crate::parser) fn holds(name: &str) -> bool {
    FUNCTIONS.iter().any(|(provided, _, _)| *provided == name)
}

/// A function before every one that it calls.
pub(super) const FUNCTIONS: [Function; 64] = [
    ("json_get", "", read::JSON_GET_SOURCE),
    ("json_has", "", read::JSON_HAS_SOURCE),
    ("json_field", "", read::JSON_FIELD_SOURCE),
    ("json_has_key", "", read::JSON_HAS_KEY_SOURCE),
    ("json_item", "", read::JSON_ITEM_SOURCE),
    ("json_in_range", "", read::JSON_IN_RANGE_SOURCE),
    ("json_len", "", read::JSON_LEN_SOURCE),
    ("json_keys", "", read::JSON_KEYS_SOURCE),
    ("json_kind", "", read::JSON_KIND_SOURCE),
    ("json_part", "", read::JSON_PART_SOURCE),
    ("json_object", "", write::JSON_OBJECT_SOURCE),
    ("json_array", "", write::JSON_ARRAY_SOURCE),
    ("json_bool", "", write::JSON_BOOL_SOURCE),
    ("json_i64", "", write::JSON_I64_SOURCE),
    ("json_f64", "", write::JSON_F64_SOURCE),
    ("json_string", "", write::JSON_STRING_SOURCE),
    ("json_with", "", write::JSON_WITH_SOURCE),
    ("json_set_text", "", write::JSON_SET_TEXT_SOURCE),
    ("json_set_nodes", "", write::JSON_SET_NODES_SOURCE),
    ("json_find", "", read::JSON_FIND_SOURCE),
    ("json_and", "", write::JSON_AND_SOURCE),
    ("json_push_text", "", write::JSON_PUSH_TEXT_SOURCE),
    ("json_joined", "", write::JSON_JOINED_SOURCE),
    ("json_push_nodes", "", write::JSON_PUSH_NODES_SOURCE),
    ("json_opens", "", read::JSON_OPENS_SOURCE),
    ("json_is_array", "", read::JSON_IS_ARRAY_SOURCE),
    ("json_is_object", "", read::JSON_IS_OBJECT_SOURCE),
    ("json_spliced", "", write::JSON_SPLICED_SOURCE),
    ("json_moved", "", write::JSON_MOVED_SOURCE),
    ("json_value", "", write::JSON_VALUE_SOURCE),
    ("json_must", "", read::JSON_MUST_SOURCE),
    ("json_parse", "", parse::JSON_PARSE_SOURCE),
    ("json_twice", "", parse::JSON_TWICE_SOURCE),
    ("json_fault", "", parse::JSON_FAULT_SOURCE),
    ("json_reason", "", parse::JSON_REASON_SOURCE),
    ("json_past_space", "", parse::JSON_PAST_SPACE_SOURCE),
    ("json_plain_end", "", parse::JSON_PLAIN_END_SOURCE),
    ("json_has_word", "", parse::JSON_HAS_WORD_SOURCE),
    ("json_digits_end", "", parse::JSON_DIGITS_END_SOURCE),
    ("json_string_end", "", parse::JSON_STRING_END_SOURCE),
    ("json_plain_number", "", parse::JSON_PLAIN_NUMBER_SOURCE),
    ("json_plain_string", "", parse::JSON_PLAIN_STRING_SOURCE),
    ("json_quoted", "", parse::JSON_QUOTED_SOURCE),
    ("json_null", "", write::JSON_NULL_SOURCE),
    ("json_plain", "", write::JSON_PLAIN_SOURCE),
    ("json_is_valid_json", "", read::JSON_IS_VALID_JSON_SOURCE),
    ("json_string_at", "", read::JSON_STRING_AT_SOURCE),
    ("json_as_string", "", read::JSON_AS_STRING_SOURCE),
    ("json_unquoted", "", parse::JSON_UNQUOTED_SOURCE),
    ("json_unit", "", parse::JSON_UNIT_SOURCE),
    ("json_i64_at", "", read::JSON_I64_AT_SOURCE),
    ("json_as_i64", "", read::JSON_AS_I64_SOURCE),
    ("json_f64_at", "", read::JSON_F64_AT_SOURCE),
    ("json_as_f64", "", read::JSON_AS_F64_SOURCE),
    ("json_text", "", read::JSON_TEXT_SOURCE),
    ("json_cut", "", read::JSON_CUT_SOURCE),
    ("json_bool_at", "", read::JSON_BOOL_AT_SOURCE),
    ("json_as_bool", "", read::JSON_AS_BOOL_SOURCE),
    ("json_byte", "", parse::JSON_BYTE_SOURCE),
    ("json_is_string", "", read::JSON_IS_STRING_SOURCE),
    ("json_is_i64", "", read::JSON_IS_I64_SOURCE),
    ("json_is_number", "", read::JSON_IS_NUMBER_SOURCE),
    ("json_is_bool", "", read::JSON_IS_BOOL_SOURCE),
    ("json_next", "", read::JSON_NEXT_SOURCE),
];
