//! Function names that other languages and their libraries use, each with the
//! form that does the work here. `hints::unknown_function` consults the table
//! after the exact names of the standard library and before a nearest-name
//! guess, which would offer `args_len` for `args`.
//!
//! To add a row: list the spellings, write the form as it goes into a file, and
//! name the effect when it has one. A row may name only what exists today; add
//! its form to the program of `tests/language/foreign_functions.rs`, which
//! verifies the forms as written. A function that gets one of these names
//! itself must leave the table.

const READ_FILE: &str = "write `file_read_text(path)` with a `str` path, as in \
                         `file_read_text(str\"notes.txt\")` or \
                         `file_read_text(string_as_str(name))`; it returns the whole file as a \
                         `string` and needs `fs.read` in `permit` and `uses`";
const WRITE_FILE: &str = "write `file_write_atomic(path, byte_len(path), data, byte_len(data))` \
                          over two byte views, such as `let path = str_as_bytes(name);` of a \
                          `str` name; `file_write_new` refuses an existing file. Both need \
                          `fs.write` and a Project whose profile admits it";
const ENVIRONMENT: &str = "write `env_get_or(\"NAME\", \"fallback\")`, a `string`, with \
                           `process.environment.read` in `permit` and `uses`; `semaprax test` \
                           answers it from `@given_env(\"NAME\", \"value\")`. A Project of the \
                           `environment-io.v1` profile finds the entry with `index_of` of \
                           `std.env` and reads `env_value_utf8(index)`";
const ARGUMENTS: &str = "write `arg_utf8(0usize)`, a `str`, for an index below `args_len()`; both \
                         need `process.args.read` in `permit` and `uses`";
const STDIN: &str = "write `let input = stdin_read();`, the whole standard input as `Bytes`, with \
                     `process.stdin.read` in `permit` and `uses`; `string_from_utf8(\
                     bytes_as_slice(input))` is its text";
const CLOCK: &str = "write `clock_read()`, the milliseconds since 1970 as an `i64`, with \
                     `clock.read` in `permit` and `uses`";
const DECIMALS: &str = "write `string_format(\"{:.2}\", x)` for an `f64`, with zero to nine \
                        decimals, or `string_from_f64(x)` for six";
const PAD: &str = "write `string_format(\"{:>8}\", x)` for the right side, `{:<8}` for the left \
                   side and `{:08}` for zeros before a number";

/// The spellings and the form to write.
const TABLE: &[(&[&str], &str)] = &[
    (
        &[
            "read_file",
            "readFile",
            "readFileSync",
            "read_to_string",
            "read_text",
            "read_text_file",
            "file_get_contents",
            "file_read_utf8",
            "file_read_string",
            "file_read_to_string",
            "fs_read",
            "fs_read_text",
            "fs_read_utf8",
            "fs_read_file",
            "fs_read_to_string",
        ],
        READ_FILE,
    ),
    (
        &[
            "write_file",
            "writeFile",
            "writeFileSync",
            "write_text",
            "file_write",
            "file_write_text",
            "fs_write",
            "fs_write_text",
            "fs_write_utf8",
            "fs_write_file",
        ],
        WRITE_FILE,
    ),
    (
        &[
            "env",
            "env_get",
            "env_var",
            "env_read",
            "env_lookup",
            "env_or",
            "env_value",
            "get_env",
            "getenv",
            "getEnv",
            "os_getenv",
            // A call whose arguments the source does not show to be texts.
            "env_get_or",
        ],
        ENVIRONMENT,
    ),
    (
        &[
            "args", "argv", "get_args", "env_args", "args_get", "arg_get",
        ],
        ARGUMENTS,
    ),
    (
        &[
            "read_line",
            "readline",
            "readLine",
            "input",
            "read_stdin",
            "stdin_read_line",
        ],
        STDIN,
    ),
    (
        &[
            "now",
            "time_now",
            "now_ms",
            "clock_now",
            "current_time",
            "current_time_millis",
        ],
        CLOCK,
    ),
    (
        &[
            "to_fixed",
            "toFixed",
            "f64_to_string",
            "format_f64",
            "string_format_f64",
            "string_from_f64_fixed",
            "f64_round_to",
        ],
        DECIMALS,
    ),
    (
        &[
            "pad_left",
            "pad_start",
            "padStart",
            "pad_right",
            "pad_end",
            "padEnd",
            "string_pad_left",
            "string_pad_right",
            "string_pad_start",
            "string_pad_end",
        ],
        PAD,
    ),
    (
        &[
            "parse_int",
            "parseInt",
            "parse_i64",
            "atoi",
            "string_parse_i64",
            "i64_parse",
            "i64_from_string",
        ],
        "write `string_to_i64(text)`, an `Option<i64>`: `match string_to_i64(text) { \
         Option::Some { value } => value, Option::None {} => 0, }`",
    ),
    (
        &["ord", "char_code", "char_to_i64", "char_code_at"],
        "write `i64_from_char(c)`, the Unicode scalar value of a `char`",
    ),
    (
        &["chr", "from_char_code", "i64_to_char"],
        "write `char_from_i64(code)`, and `string_from_char(c)` for its text",
    ),
    (
        &[
            "is_digit",
            "isdigit",
            "is_numeric",
            "is_ascii_digit",
            "char_is_digit",
            "char_is_numeric",
            "char_is_ascii_digit",
        ],
        "compare the `char`: `c >= '0' && c <= '9'`",
    ),
    (
        &[
            "is_alpha",
            "isalpha",
            "is_alphabetic",
            "is_letter",
            "char_is_alphabetic",
            "char_is_alpha",
            "char_is_letter",
            "char_is_ascii_alphabetic",
        ],
        "compare the `char`, for ASCII letters: `(c >= 'a' && c <= 'z') || (c >= 'A' && c <= \
         'Z')`",
    ),
    (
        &[
            "isalnum",
            "is_alphanumeric",
            "char_is_alphanumeric",
            "char_is_ascii_alphanumeric",
        ],
        "compare the `char`, for ASCII: `(c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c \
         >= '0' && c <= '9')`",
    ),
    (
        &[
            "isupper",
            "is_upper",
            "is_uppercase",
            "char_is_upper",
            "char_is_uppercase",
            "char_is_ascii_uppercase",
        ],
        "compare the `char`, for ASCII letters: `c >= 'A' && c <= 'Z'`",
    ),
    (
        &[
            "islower",
            "is_lower",
            "is_lowercase",
            "char_is_lower",
            "char_is_lowercase",
            "char_is_ascii_lowercase",
        ],
        "compare the `char`, for ASCII letters: `c >= 'a' && c <= 'z'`",
    ),
    (
        &[
            "isspace",
            "is_space",
            "is_whitespace",
            "char_is_space",
            "char_is_whitespace",
            "char_is_ascii_whitespace",
        ],
        "compare the `char`: `c == ' ' || c == '\\t' || c == '\\n' || c == '\\r'`",
    ),
    (
        &["char_to_string", "string_of_char", "str_from_char"],
        "write `string_from_char(c)`",
    ),
    (&["sqrt", "math_sqrt"], "write `f64_sqrt(x)` for an `f64`"),
    (
        &["floor", "math_floor"],
        "write `f64_floor(x)` for an `f64`",
    ),
    (&["ceil", "math_ceil"], "write `f64_ceil(x)` for an `f64`"),
    (
        &["trunc", "math_trunc"],
        "write `f64_trunc(x)` for an `f64`",
    ),
    (&["fabs"], "write `f64_abs(x)` for an `f64`"),
    (
        &["http_get", "https_fetch"],
        "write `https_get(url, max)`, with `network.http` in `permit` and `uses`, in a Project \
         whose profile admits it",
    ),
];

/// The form for a call of the unknown function `name`.
pub(super) fn function(name: &str) -> Option<&'static str> {
    TABLE
        .iter()
        .find(|(names, _)| names.contains(&name))
        .map(|(_, form)| *form)
}

/// The help of a `::` path in call position, such as `std::env::var(name)`:
/// the two last words are looked up as one name, then the last one alone.
pub(crate) fn path_help(owner: &str, last: &str) -> String {
    const PATHS: &str = "a function has one plain name and no `::` path; `Type::Case` names a \
                         variant case";
    match function(&format!("{owner}_{last}")).or_else(|| function(last)) {
        Some(form) => format!("{PATHS}. Here {form}"),
        None => PATHS.to_owned(),
    }
}

/// The fields a `string_format` template admits, for its refusal.
pub(super) const FORMAT_FIELDS: &str =
    "a field is `{}`, or in a function body `{:.2}` for the decimals of an `f64` (0 to 9), \
     `{:>8}` or `{:<8}` for a width of 1 to 64 and `{:08}` for zeros before a number whose type \
     the source spells; `{:>8.2}` and `{:08.2}` join both. Write a brace as `{{` or `}}`, and \
     pass every value as an operand: `string_format(\"{:.2} EUR\", total)`";

#[cfg(test)]
mod tests {
    use super::{function, path_help, TABLE};

    #[test]
    fn every_name_has_one_row_and_names_no_operation() {
        let mut seen = std::collections::BTreeSet::new();
        for (names, _) in TABLE {
            for name in *names {
                assert!(seen.insert(*name), "{name}");
                assert!(crate::string_ops::by_name(name).is_none(), "{name}");
            }
        }
    }

    #[test]
    fn a_path_is_read_as_one_name() {
        assert!(path_help("env", "var").contains(function("env_var").unwrap()));
        assert!(path_help("fs", "read_to_string").contains("file_read_text"));
        assert!(!path_help("shape", "area").contains("Here"));
    }
}
