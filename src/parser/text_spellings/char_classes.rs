//! `char_is_digit(c)`, `char_is_alpha(c)`, `char_is_alnum(c)`,
//! `char_is_whitespace(c)`, `char_is_upper(c)` and `char_is_lower(c)`, also
//! written `c.is_digit()` and in the spellings of other languages on a value
//! the source spells as `char`: functions the compiler provides as source
//! through the hook of [`super::split`] (`docs/TEXT-TOOLKIT-V1.md`, replace
//! and character classes).
//!
//! The classes are ASCII: `'é'` is in none of them. Whitespace is the space
//! and the five characters from tab to carriage return, as C's `isspace`.
//! `char_to_upper(c)` and `char_to_lower(c)`, also `c.to_uppercase()`, change
//! the ASCII letters and leave every other character.
//! No function calls another, so each is brought in alone.

use super::split::Function;

const DIGIT: &str = r#"
@id("MODULE.char_is_digit")
fn char_is_digit(c: char) -> bool { c >= '0' && c <= '9' }
"#;

const ALPHA: &str = r#"
@id("MODULE.char_is_alpha")
fn char_is_alpha(c: char) -> bool { c >= 'A' && c <= 'Z' || c >= 'a' && c <= 'z' }
"#;

const ALNUM: &str = r#"
@id("MODULE.char_is_alnum")
fn char_is_alnum(c: char) -> bool { c >= '0' && c <= '9' || c >= 'A' && c <= 'Z' || c >= 'a' && c <= 'z' }
"#;

const WHITESPACE: &str = r#"
@id("MODULE.char_is_whitespace")
fn char_is_whitespace(c: char) -> bool { c == ' ' || c >= '\t' && c <= '\r' }
"#;

const UPPER: &str = r#"
@id("MODULE.char_is_upper")
fn char_is_upper(c: char) -> bool { c >= 'A' && c <= 'Z' }
"#;

const LOWER: &str = r#"
@id("MODULE.char_is_lower")
fn char_is_lower(c: char) -> bool { c >= 'a' && c <= 'z' }
"#;

const TO_UPPER: &str = r#"
@id("MODULE.char_to_upper")
fn char_to_upper(c: char) -> char { if c >= 'a' && c <= 'z' { char_from_i64(i64_from_char(c) - 32) } else { c } }
"#;

const TO_LOWER: &str = r#"
@id("MODULE.char_to_lower")
fn char_to_lower(c: char) -> char { if c >= 'A' && c <= 'Z' { char_from_i64(i64_from_char(c) + 32) } else { c } }
"#;

/// One row for each method spelling. The hook skips a row whose function
/// the file holds already, so each source is brought in once.
pub(super) const FUNCTIONS: [Function; 40] = [
    ("char_is_digit", "is_digit", DIGIT),
    ("char_is_digit", "is_ascii_digit", DIGIT),
    ("char_is_digit", "isdigit", DIGIT),
    ("char_is_digit", "isDigit", DIGIT),
    ("char_is_digit", "is_numeric", DIGIT),
    ("char_is_alpha", "is_alpha", ALPHA),
    ("char_is_alpha", "is_alphabetic", ALPHA),
    ("char_is_alpha", "is_ascii_alphabetic", ALPHA),
    ("char_is_alpha", "isalpha", ALPHA),
    ("char_is_alpha", "isLetter", ALPHA),
    ("char_is_alnum", "is_alnum", ALNUM),
    ("char_is_alnum", "is_alphanumeric", ALNUM),
    ("char_is_alnum", "is_ascii_alphanumeric", ALNUM),
    ("char_is_alnum", "isalnum", ALNUM),
    ("char_is_alnum", "isLetterOrDigit", ALNUM),
    ("char_is_whitespace", "is_whitespace", WHITESPACE),
    ("char_is_whitespace", "is_ascii_whitespace", WHITESPACE),
    ("char_is_whitespace", "isspace", WHITESPACE),
    ("char_is_whitespace", "is_space", WHITESPACE),
    ("char_is_whitespace", "isWhitespace", WHITESPACE),
    ("char_is_upper", "is_upper", UPPER),
    ("char_is_upper", "is_uppercase", UPPER),
    ("char_is_upper", "is_ascii_uppercase", UPPER),
    ("char_is_upper", "isupper", UPPER),
    ("char_is_upper", "isUpperCase", UPPER),
    ("char_is_lower", "is_lower", LOWER),
    ("char_is_lower", "is_lowercase", LOWER),
    ("char_is_lower", "is_ascii_lowercase", LOWER),
    ("char_is_lower", "islower", LOWER),
    ("char_is_lower", "isLowerCase", LOWER),
    ("char_to_upper", "to_upper", TO_UPPER),
    ("char_to_upper", "to_uppercase", TO_UPPER),
    ("char_to_upper", "to_ascii_uppercase", TO_UPPER),
    ("char_to_upper", "upper", TO_UPPER),
    ("char_to_upper", "toUpperCase", TO_UPPER),
    ("char_to_lower", "to_lower", TO_LOWER),
    ("char_to_lower", "to_lowercase", TO_LOWER),
    ("char_to_lower", "to_ascii_lowercase", TO_LOWER),
    ("char_to_lower", "lower", TO_LOWER),
    ("char_to_lower", "toLowerCase", TO_LOWER),
];

/// The function that the method spelling `method` means on a `char`.
pub(in crate::parser) fn function(method: &str) -> Option<&'static str> {
    FUNCTIONS
        .iter()
        .find(|(_, spelled, _)| *spelled == method)
        .map(|(function, _, _)| *function)
}
