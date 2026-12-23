//! `char_is_digit(c)`, `char_is_alpha(c)`, `char_is_alnum(c)`,
//! `char_is_whitespace(c)`, `char_is_upper(c)` and `char_is_lower(c)`, also
//! written `c.is_digit()` and in the spellings of other languages on a value
//! the source spells as `char`: functions the compiler provides as source
//! through the hook of [`super::split`] (`docs/TEXT-TOOLKIT-V1.md`, replace
//! and character classes).
//!
//! The classes are ASCII: `'é'` is in none of them. Whitespace is the space
//! and the five characters from tab to carriage return, as C's `isspace`.
//! No function calls another, so each is brought in alone.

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

/// The function, its method spellings and its source.
pub(in crate::parser) const ROWS: [(&str, &[&str], &str); 6] = [
    (
        "char_is_digit",
        &["is_digit", "is_ascii_digit", "isdigit", "isDigit", "is_numeric"],
        DIGIT,
    ),
    (
        "char_is_alpha",
        &["is_alpha", "is_alphabetic", "is_ascii_alphabetic", "isalpha", "isLetter", "is_letter"],
        ALPHA,
    ),
    (
        "char_is_alnum",
        &["is_alnum", "is_alphanumeric", "is_ascii_alphanumeric", "isalnum", "isLetterOrDigit"],
        ALNUM,
    ),
    (
        "char_is_whitespace",
        &["is_whitespace", "is_ascii_whitespace", "isspace", "is_space", "isWhitespace"],
        WHITESPACE,
    ),
    (
        "char_is_upper",
        &["is_upper", "is_uppercase", "is_ascii_uppercase", "isupper", "isUpperCase"],
        UPPER,
    ),
    (
        "char_is_lower",
        &["is_lower", "is_lowercase", "is_ascii_lowercase", "islower", "isLowerCase"],
        LOWER,
    ),
];

/// The function that the method spelling `method` means on a `char`.
pub(in crate::parser) fn function(method: &str) -> Option<&'static str> {
    ROWS.iter()
        .find(|(_, methods, _)| methods.contains(&method))
        .map(|(function, _, _)| *function)
}
