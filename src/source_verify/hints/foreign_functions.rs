//! Function names that other languages and their libraries use, each with the
//! form that does the work here. `hints::unknown_function` consults the table
//! after the exact names of the standard library and the text entries of
//! `method_table`, which own `parse_int` or `pad_start`, and before a nearest-name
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
const FILE_EXISTS: &str = "write `file_status(path) == 0` with a `str` path: 0 is a file that \
                           `file_read_text(path)` can read, 2 no such file; \
                           `file_read_text_or(path, fallback)` is the check and the read. All \
                           need `fs.read` in `permit` and `uses`";
const WRITE_FILE: &str = "print the text and let the shell keep it, `semaprax run <file> > \
                          out.txt`, or write below a directory the run names: `semaprax run \
                          <file> --allow-write out` with `fs.write` in `permit` and `uses` \
                          writes two byte views with \
                          `file_write_atomic(path, byte_len(path), data, byte_len(data))`, the \
                          path beginning with `out/`, each view from a named text: `let view = string_as_str(name); let path = \
                          str_as_bytes(view);`; `file_write_new` refuses an existing file";
const ENVIRONMENT: &str = "`env_get_or(\"NAME\", \"fallback\")` is a `string` under \
                           `process.environment.read`; `semaprax run <file> --allow-env NAME` \
                           names each variable the run may read, and no other is seen. An \
                           argument works without a flag: `semaprax run <file> -- \"$NAME\"`, \
                           read with `arg_utf8(0usize)` under `process.args.read`. `semaprax \
                           test` answers from `@given_env(\"NAME\", \"value\")`, and a \
                           Project of the \
                           `environment-io.v1` profile reads `env_value_utf8(index)` after \
                           `index_of` of `std.env`";
const ARGUMENTS: &str = "write `arg_utf8(0usize)`, a `str`, for an index below `args_len()`, \
                         or `arg_i64(0usize)`, an `Option<i64>` that is `None` for a missing \
                         argument or one that is no number; all need `process.args.read` in \
                         `permit` and `uses`";
const STDIN: &str = "write `let text: string = stdin_text();`, the whole standard input as \
                     text, with `process.stdin.read` in `permit` and `uses`; \
                     `string_lines(text)` are its lines, and `stdin_read()` gives the bytes";
const CLOCK: &str = "write `clock_read()`, the milliseconds since 1970 as an `i64`, with \
                     `clock.read` in `permit` and `uses`";
const MEAN: &str = "write `v.mean()` on a named `Vec<f64>`, which is `vec_mean_f64(v)`; fill one \
                    from an `i64` vector with `for x in w { v.push(f64_from_i64(x)); }`";
const MEDIAN: &str = "write `v.median()` on a named `Vec<f64>`, which is `vec_median_f64(v)`; the \
                      vector need not be sorted";
const QUANTILE: &str = "write `v.quantile(0.9)` on a named `Vec<f64>`, which is \
                        `vec_quantile_f64(v, 0.9)`; the share is from `0.0` to `1.0`, so the 90th \
                        percentile is `0.9`";
const SPREAD: &str = "write `v.stddev()` or `v.variance()` on a named `Vec<f64>`, which is \
                      `vec_stddev_f64(v)` or `vec_variance_f64(v)`: of a sample, divided by one \
                      less than the count";
const EXTREMES: &str =
    "write `v.min()` or `v.max()` on a named `Vec<i64>` or `Vec<f64>`, which is \
                        `vec_min_i64(v)` or `vec_max_f64(v)` and their kin";
const DECIMALS: &str = "write `string_format(\"{:.2}\", x)` for an `f64`, with zero to 17 \
                        decimals, or `string_from_f64(x)` for the shortest text, `2.5`";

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
            "file_exists",
            "path_exists",
            "exists",
            "is_file",
            "isfile",
            "fs_exists",
            "os_path_exists",
            "file_read_text_checked",
            "try_file_read_text",
        ],
        FILE_EXISTS,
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
            "args", "argv", "get_args", "env_args", "args_get", "arg_get", "arg_int", "arg",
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
            // `io::stdin()`, `sys.stdin.read()` and their relatives.
            "stdin",
            "io_stdin",
            "stdin_read_text",
            "stdin_read_to_string",
            "stdin_read_all",
            "stdin_lines",
            "read_all",
            "read_input",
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
        ],
        DECIMALS,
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
            "char_is_numeric",
            "char_is_ascii_digit",
        ],
        "write `char_is_digit(c)`, true for `'0'` to `'9'`",
    ),
    (
        &[
            "is_alpha",
            "isalpha",
            "is_alphabetic",
            "is_letter",
            "char_is_alphabetic",
            "char_is_letter",
            "char_is_ascii_alphabetic",
        ],
        "write `char_is_alpha(c)`, true for an ASCII letter",
    ),
    (
        &[
            "isalnum",
            "is_alphanumeric",
            "char_is_alphanumeric",
            "char_is_ascii_alphanumeric",
        ],
        "write `char_is_alnum(c)`, true for an ASCII letter or digit",
    ),
    (
        &[
            "isupper",
            "is_upper",
            "is_uppercase",
            "char_is_uppercase",
            "char_is_ascii_uppercase",
        ],
        "write `char_is_upper(c)`, true for `'A'` to `'Z'`",
    ),
    (
        &[
            "islower",
            "is_lower",
            "is_lowercase",
            "char_is_lowercase",
            "char_is_ascii_lowercase",
        ],
        "write `char_is_lower(c)`, true for `'a'` to `'z'`",
    ),
    (
        &[
            "isspace",
            "is_space",
            "is_whitespace",
            "char_is_space",
            "char_is_ascii_whitespace",
        ],
        "write `char_is_whitespace(c)`, true for a space or tab to carriage return",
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
    (
        &["abs", "fabs", "math_abs"],
        "write `i64_abs(x)` or `f64_abs(x)`",
    ),
    (
        &["min", "fmin", "math_min"],
        "write `i64_min(a, b)` or `f64_min(a, b)`; `v.min()` is the smallest element of a named \
         vector",
    ),
    (
        &["max", "fmax", "math_max"],
        "write `i64_max(a, b)` or `f64_max(a, b)`; `v.max()` is the largest element of a named \
         vector",
    ),
    (
        &["clamp"],
        "write `i64_clamp(x, low, high)` or `f64_clamp(x, low, high)`",
    ),
    (
        &["pow", "powi", "powf", "ipow", "math_pow", "f64_powf"],
        "write `i64_pow(base, exponent)`, or for an `f64` `f64_powi(x, exponent)` with an `i64` \
         exponent and `f64_pow(x, y)` with an `f64` one",
    ),
    (&["exp", "math_exp"], "write `f64_exp(x)` for an `f64`"),
    (
        &["log", "ln", "math_log", "f64_log"],
        "write `f64_ln(x)`, the natural logarithm of an `f64`; `f64_log10(x)` and `f64_log2(x)` \
         have the bases 10 and 2",
    ),
    (
        &["log10", "math_log10"],
        "write `f64_log10(x)` for an `f64`",
    ),
    (&["log2", "math_log2"], "write `f64_log2(x)` for an `f64`"),
    (
        &["sin", "cos", "tan", "math_sin", "math_cos", "math_tan"],
        "write `f64_sin(x)`, `f64_cos(x)` or `f64_tan(x)` for an `f64` in radians; an angle in \
         degrees is `f64_sin(f64_radians(x))`",
    ),
    (
        &["asin", "acos", "arcsin", "arccos", "math_asin", "math_acos"],
        "write `f64_asin(x)` or `f64_acos(x)` for an `f64` from `-1.0` to `1.0`; the angle is in \
         radians",
    ),
    (
        &[
            "atan",
            "atan2",
            "arctan",
            "arctan2",
            "math_atan",
            "math_atan2",
        ],
        "write `f64_atan2(y, x)`, the angle of the point `(x, y)` in radians, or `f64_atan(x)`",
    ),
    (
        &[
            "sinh",
            "cosh",
            "tanh",
            "math_sinh",
            "math_cosh",
            "math_tanh",
        ],
        "write `f64_sinh(x)`, `f64_cosh(x)` or `f64_tanh(x)` for an `f64`",
    ),
    (
        &[
            "radians",
            "to_radians",
            "deg2rad",
            "degrees",
            "to_degrees",
            "rad2deg",
        ],
        "write `f64_radians(x)` for the radians of an angle in degrees and `f64_degrees(x)` for the \
         way back",
    ),
    (
        &["hypot", "math_hypot"],
        "write `f64_hypot(x, y)` for `f64` values",
    ),
    (
        &["cbrt", "math_cbrt"],
        "write `f64_cbrt(x)` for an `f64`",
    ),
    (
        &["pi", "PI", "math_pi", "consts_PI"],
        "write `f64_pi()`, the nearest `f64` to pi",
    ),
    (
        &["gcd", "math_gcd", "i64_hcf", "hcf"],
        "write `i64_gcd(a, b)` for `i64` values",
    ),
    (
        &["lcm", "math_lcm"],
        "write `i64_lcm(a, b)` for `i64` values; a result outside `i64` fails as `*` does",
    ),
    (
        &["sign", "signum", "math_sign", "i64_sign", "i64_signum"],
        "write `if n < 0 { -1 } else if n > 0 { 1 } else { 0 }`",
    ),
    (
        &["mod", "modulo", "divmod", "fmod", "rem", "i64_mod", "i64_rem"],
        "write `a % b`, which has the sign of `a`, and `a / b`, which drops the fraction; `((a % \
         b) + b) % b` has the sign of `b`",
    ),
    (
        &["is_even", "is_odd", "even", "odd"],
        "write `n % 2 == 0` for an even `n` and `n % 2 != 0` for an odd one",
    ),
    (
        &["isnan", "is_nan", "math_isnan", "f64_is_nan"],
        "write `x != x`, which is true only for NaN",
    ),
    (
        &["round", "math_round", "f64_round"],
        "write `f64_round_to(x, 0)` for a whole `f64` and `f64_round_to(x, 2)` for two decimals, a \
         half to the even digit as in Python; `string_format(\"{:.2}\", x)` prints an `f64` with two decimals",
    ),
    (
        &[
            "sort",
            "sorted",
            "sort_vec",
            "vec_sorted",
            "vec_sort_string",
        ],
        "write `v.sort();` on a `let mut` vector of scalars or texts, which is `v = \
         vec_sort<i64>(v);`, for texts `v = vec_sort_owned<string>(v);`",
    ),
    (
        &["reverse", "reversed", "vec_reversed"],
        "write `let turned = vec_reverse(v);` for a vector of scalars and \
         `vec_reverse_string(v)` for texts; both take `v`",
    ),
    (
        &["sum", "vec_sum", "array_sum"],
        "write `v.sum()` on a named `Vec<i64>` or `Vec<f64>`, which is `vec_sum_i64(v)` or \
         `vec_sum_f64(v)`",
    ),
    (
        &[
            "mean",
            "avg",
            "average",
            "fmean",
            "vec_mean",
            "vec_avg",
            "vec_average",
            "f64_mean",
        ],
        MEAN,
    ),
    (&["median", "vec_median", "f64_median"], MEDIAN),
    (
        &[
            "quantile",
            "quantiles",
            "percentile",
            "vec_quantile",
            "vec_percentile",
        ],
        QUANTILE,
    ),
    (
        &[
            "std",
            "stdev",
            "stddev",
            "pstdev",
            "std_dev",
            "variance",
            "pvariance",
            "var",
            "vec_std",
            "vec_stddev",
            "vec_variance",
            "vec_var",
        ],
        SPREAD,
    ),
    (
        &[
            "vec_min",
            "vec_max",
            "array_min",
            "array_max",
            "min_element",
            "max_element",
            "amin",
            "amax",
        ],
        EXTREMES,
    ),
    (
        &["vec_contains", "vec_includes", "vec_has"],
        "write `v.contains(x)` on a named vector of `i64`, `f64`, `char` or `string`, or compare \
         in a loop",
    ),
    (
        &["vec_index_of", "vec_find", "vec_position"],
        "write `v.index_of(x)` on a named vector of `i64`, `f64`, `char` or `string`: the first \
         index as an `i64`, or `-1`",
    ),
    (
        &[
            "index_of",
            "indexOf",
            "string_index_of",
            "str_index_of",
            "str_find",
            "strpos",
        ],
        "write `string_find(text, needle, 0)`, the first byte offset or `-1`; \
         `v.index_of(x)` searches a named vector",
    ),
    (
        &[
            "from_str_radix",
            "i64_from_str_radix",
            "string_to_i64_base",
            "string_to_int_radix",
            "parse_radix",
            "parse_hex",
            "strtol",
        ],
        "write `string_to_i64_radix(text, 16)`, an `Option<i64>`, for a radix from 2 to 36 and \
         no `0x` in front",
    ),
    (
        &["map_get", "map_lookup", "map_at", "map_find", "dict_get"],
        "write `map_get_or(m, key, 0)` with the value for a missing key, or `m[key]`, which fails \
         when the key is missing; `map_has(m, key)` asks first",
    ),
    (
        &[
            "map_keys",
            "map_values",
            "map_items",
            "map_entries",
            "map_iter",
            "map_to_vec",
        ],
        "write `for (k, x) in m { … }`, in the order of the keys, or `for k in m { … }`; \
         `keys.push(k);` and `values.push(x);` in it fill a `let mut keys: Vec<string> = [];` and \
         a `let mut values: Vec<i64> = [];`",
    ),
    (
        &["map_delete", "map_del", "map_erase", "map_pop", "map_unset"],
        "write `m = map_remove(m, key);` on a `let mut` name",
    ),
    (
        &["map_size", "map_length", "map_count"],
        "write `map_len(m)`, a `usize`",
    ),
    (
        &[
            "map",
            "dict",
            "hashmap",
            "HashMap",
            "map_create",
            "map_empty",
            "map_with_capacity",
        ],
        "write `let mut m: Map<string, i64> = map_new(8usize);` with the largest number of keys, \
         then `m[key] = value;`",
    ),
    (
        &["vec", "vec_new", "vec_empty", "vec_create", "list_new"],
        "write `let mut v: Vec<i64> = [];`, then `v.push(x);`, which makes room by itself",
    ),
    (
        &["vec_reserve", "vec_ensure_capacity"],
        "`v.push(x);` makes room by itself; `v = vec_reserve_exact<i64>(v, 4usize);` makes room \
         for four more Copy elements at once",
    ),
    (
        &[
            "append",
            "vec_append",
            "vec_add",
            "vec_push_back",
            "vec_extend",
            "vec_concat",
            "list_append",
        ],
        "write `v.push(x);` on a `let mut` name; `for x in w { v.push(x); }` adds a whole vector \
         `w`",
    ),
    (
        &["vec_size", "vec_length", "vec_count"],
        "write `v.len()`, a `usize`, on a named vector",
    ),
    (
        &["vec_last", "vec_first"],
        "write `v[0]` or `v[v.len() - 1usize]` on a named vector; both fail when it is empty",
    ),
    (
        &["len", "length"],
        "write `v.len()` on a named vector or map, a `usize`, and for a text \
         `string_len(text)` in UTF-8 bytes or `string_len_chars(text)`, an `i64`",
    ),
    (
        &["int", "Int", "i64"],
        "write `match string_to_i64(text) { Some(got) => got, None => 0, }` for a text, \
         `i64_from_f64(x)` for an `f64` without its fraction and `i64_from_usize(count)` for a \
         `usize`",
    ),
    (
        &["float", "Float", "f64"],
        "write `match string_to_f64(text) { Some(got) => got, None => 0.0, }` for a text and \
         `f64_from_i64(n)` for an `i64`",
    ),
    (
        &["string_from_bool", "bool_to_string"],
        "write `string_format(\"{}\", flag)`",
    ),
    (
        &["http_get", "https_fetch"],
        "write `https_get(url, max)`, with `network.http` in `permit` and `uses`, in a Project \
         whose profile admits it",
    ),
];

/// The form for a method of a vector that the statistics of a named `Vec<f64>`
/// do not answer.
pub(super) fn statistic(method: &str) -> Option<&'static str> {
    let form = function(method)?;
    if [MEAN, MEDIAN, QUANTILE, SPREAD].contains(&form) {
        return Some(form);
    }
    matches!(method, "min" | "max").then_some(EXTREMES)
}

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
    if (owner, last) == ("Box", "new") {
        return format!(
            "{PATHS}. A recursive variant needs no box: its case fields name the variant, and \
             `left: Tree::Leaf` is the whole value. `box_new<i64>(x)` puts a scalar in a `Box<i64>`"
        );
    }
    match function(&format!("{owner}_{last}")).or_else(|| function(last)) {
        Some(form) => format!("{PATHS}. Here {form}"),
        None => PATHS.to_owned(),
    }
}

/// The fields a `string_format` template admits, for its refusal.
pub(super) const FORMAT_FIELDS: &str =
    "a field is `{}`, or in a function body `{:.2}` for the decimals of an `f64` (0 to 17), \
     `{:>8}`, `{:<8}` or `{:^8}` for a width of 1 to 64, `{:-^8}` to fill it with `-`, and \
     `{:08}` for zeros before a number whose type the source spells; `{:>8.2}` and `{:08.2}` \
     join both. Write a brace as `{{` or `}}`, and \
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
        assert!(path_help("io", "stdin").contains("`let text: string = stdin_text();`"));
    }
}
