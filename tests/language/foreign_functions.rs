//! Function names of other languages: `SPX-T203` names the form that does the
//! work here, and those forms verify as written.

use std::path::Path;

use semaprax::{parse, verify};

const FORMS: &str = r#"module habit.forms;

permit { clock.read, fs.read, process.args.read, process.environment.read, process.stdin.read }

@id("habit.classes")
fn classes(c: char) -> bool
{
    let digit = char_is_digit(c);
    let letter = char_is_alpha(c);
    let either = char_is_alnum(c);
    let upper = char_is_upper(c);
    let lower = char_is_lower(c);
    let space = char_is_whitespace(c);
    digit || letter || either || upper || lower || space
}

@id("habit.numbers")
fn numbers(x: f64, text: string, c: char) -> string
{
    let n: i64 = match string_to_i64(text) { Option::Some { value } => value, Option::None {} => 0, };
    let shown = "2.5";
    let read: f64 = match string_to_f64(string_as_str(shown)) { Some(got) => got, None => 0.0, };
    let back = string_from_char(char_from_i64(i64_from_char(c)));
    let mut v: Vec<f64> = [];
    let w: Vec<i64> = [n, 2];
    for each in w { v.push(f64_from_i64(each)); }
    let middle = v.mean() + vec_mean_f64(v) + v.median() + vec_median_f64(v) + v.quantile(0.9) + vec_quantile_f64(v, 0.9);
    let spread = v.stddev() + v.variance() + vec_stddev_f64(v) + vec_variance_f64(v);
    let ends = v.min() + v.max() + vec_max_f64(v) + f64_from_i64(w.min() + w.max() + vec_min_i64(w));
    let r = middle + spread + ends + f64_sqrt(x) + f64_floor(x) + f64_ceil(x) + f64_trunc(x) + f64_abs(x) + read;
    back + string_format("{:.2} {:>8} {:<8} {:08}", r, n, n, n) + string_from_f64(x)
}

@id("habit.everyday")
fn everyday(x: f64, y: f64, a: i64, b: i64) -> i64
{
    let low = 0;
    let high = 9;
    let floats = f64_min(x, y) + f64_max(x, y) + f64_abs(x) + f64_powi(x, b) + f64_floor(x + 0.5);
    let powers = f64_pow(x, y) + f64_exp(x) + f64_ln(x) + f64_log10(x) + f64_log2(x);
    let degrees = x;
    let radians = f64_radians(degrees);
    let again = f64_degrees(radians) + f64_hypot(x, y) + f64_cbrt(x) + f64_pi() + f64_e() + f64_round_to(x, 0) + f64_sin(f64_radians(x));
    let whole = i64_gcd(a, b) + i64_lcm(a, b) + a % b + ((a % b) + b) % b + 9223372036854775807 + -9223372036854775808;
    let angles = again + f64_sin(x) + f64_cos(x) + f64_tan(x) + f64_asin(x) + f64_acos(x) + f64_atan(x) + f64_atan2(y, x);
    let circle = angles + f64_sinh(x) + f64_cosh(x) + f64_tanh(x);
    let numbers = whole + i64_min(a, b) + i64_max(a, b) + i64_abs(a) + i64_pow(a, b) + i64_clamp(a, low, high);
    let mut v: Vec<i64> = [3, 1];
    v.sort();
    v = vec_sort<i64>(v);
    let mut names: Vec<string> = ["b", "a"];
    names.sort();
    names = vec_sort_owned<string>(names);
    let found = if v.contains(a) && names.contains("a") { v.index_of(b) } else { v.sum() + vec_sum_i64(v) };
    let turned = vec_reverse(v);
    let back = vec_reverse_string(names);
    let text = "ff-";
    let needle = "f";
    let set = "-";
    let read: i64 = match string_to_i64_radix(text, 16) { Some(n) => n, None => string_find(text, needle, 0), };
    let cut = string_trim(text) + string_trim_chars(text, set) + string_trim_start(text, set) + string_trim_end(text, set);
    let all = string_chars(text);
    numbers + found + read + i64_from_f64(floats + powers + circle) + string_len(cut) + i64_from_usize(vec_len<char>(all) + vec_len<i64>(turned) + vec_len<string>(back))
}

@id("habit.inputs")
fn inputs() -> i64
    uses { clock.read, fs.read, process.args.read, process.environment.read, process.stdin.read }
{
    let name = "notes.txt";
    let first = file_read_text(str"notes.txt");
    let second = file_read_text(string_as_str(name));
    let home = env_get_or("NAME", "fallback");
    let argument = arg_utf8(0usize);
    let input = stdin_read();
    let typed = string_from_utf8(bytes_as_slice(input));
    let now = clock_read();
    now + string_len(first + second + home + typed) + str_len_bytes(argument)
}

@id("habit.collections")
fn collections() -> i64
{
    let mut m: Map<string, i64> = map_new(8usize);
    let key = "a";
    let value = 2;
    m[key] = value;
    let mut keys: Vec<string> = [];
    let mut values: Vec<i64> = [];
    for (k, x) in m { keys.push(k); values.push(x); }
    let mut seen = 0;
    for k in m { seen += string_len(k); }
    let got = if map_has(m, key) { m[key] } else { map_get_or(m, key, 0) };
    let size = map_len(m) + m.len();
    m = map_remove(m, key);
    got + seen + i64_from_usize(size) + string_len(keys.join(",")) + values.sum()
}

@id("habit.growing")
fn growing(w: borrow Vec<i64>) -> i64
{
    let mut v: Vec<i64> = [];
    for x in w { v.push(x); }
    v = vec_reserve_exact<i64>(v, 4usize);
    v[0] + v[v.len() - 1usize]
}

@id("habit.conversions")
fn conversions(text: string, flag: bool, count: usize) -> i64
{
    let whole = match string_to_i64(text) { Some(got) => got, None => 0, };
    let n = i64_from_f64(f64_from_i64(whole)) + i64_from_usize(count);
    let shown = string_format("{}", flag);
    n + string_len(shown) + string_len(text) + string_len_chars(text)
}

@id("habit.fraction")
fn fraction(text: string) -> i64
{
    let real = match string_to_f64(text) { Some(got) => got, None => 0.0, };
    i64_from_f64(real)
}

@id("app.main")
fn main() -> i64
{
    let w: Vec<i64> = [7, 8];
    collections() + growing(w) + conversions("5", true, 1usize) + fraction("5.5")
}
"#;

#[test]
fn the_suggested_forms_verify_as_written() {
    let program = parse(FORMS, Path::new("forms.spx")).unwrap_or_else(|error| panic!("{error}"));
    let errors: Vec<_> = verify::verify(&program)
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect();
    assert!(errors.is_empty(), "{errors:?}");
}

fn body(line: &str) -> String {
    format!(
        "module habit.name;\n@id(\"app.main\")\nfn main() -> i64\n{{\n    let x = {line};\n    0\n}}\n"
    )
}

#[test]
fn a_foreign_function_name_gets_the_form_to_write() {
    for (call, form) in [
        ("fs_read_utf8(\"a\")", "file_read_text(path)"),
        ("read_to_string(\"a\")", "file_read_text(path)"),
        ("write_file(\"a\", \"b\")", "file_write_atomic("),
        ("file_write_text(\"a\", \"b\")", "--allow-write out"),
        ("env_get(\"A\")", "env_get_or(\"NAME\", \"fallback\")"),
        ("getenv(\"A\")", "env_get_or(\"NAME\", \"fallback\")"),
        ("env_get_or(\"A\")", "env_get_or(\"NAME\", \"fallback\")"),
        ("args()", "arg_utf8(0usize)"),
        ("read_line()", "stdin_text()"),
        ("stdin_read_text()", "stdin_text()"),
        ("file_exists(\"a\")", "file_status(path) == 0"),
        ("arg_int(0)", "arg_i64(0usize)"),
        ("time_now()", "clock_read()"),
        ("to_fixed(1.5, 2)", "{:.2}"),
        ("parse_int(\"4\")", "string_to_i64(text)"),
        ("parse_float(\"4.5\")", "string_to_f64(text)"),
        ("ord('a')", "i64_from_char(c)"),
        ("chr(97)", "char_from_i64(code)"),
        ("char_is_numeric('a')", "char_is_digit(c)"),
        ("char_is_letter('a')", "char_is_alpha(c)"),
        ("sqrt(4.0)", "f64_sqrt(x)"),
        ("powf(2.0, 3.0)", "f64_pow(x, y)"),
        ("math_exp(1.0)", "f64_exp(x)"),
        ("log10(2.0)", "f64_log10(x)"),
        ("math_log(2.0)", "f64_ln(x)"),
        ("sin(2.0)", "f64_sin(x)"),
        ("math_atan2(2.0, 1.0)", "f64_atan2(y, x)"),
        ("radians(90.0)", "f64_radians(x)"),
        ("math_round(1.5)", "f64_round_to(x, 0)"),
        ("math_hypot(3.0, 4.0)", "f64_hypot(x, y)"),
        ("math_gcd(4, 6)", "i64_gcd(a, b)"),
        ("lcm(4, 6)", "i64_lcm(a, b)"),
        ("divmod(7, 2)", "`a % b`"),
        ("is_even(7)", "n % 2 == 0"),
        ("isnan(1.0)", "x != x"),
        ("pi()", "`f64_pi()`"),
        ("clamp(1, 2, 3)", "i64_clamp(x, low, high)"),
        ("avg(1)", "`v.mean()`"),
        ("median(1)", "`v.median()`"),
        ("percentile(1, 90)", "`v.quantile(0.9)`"),
        ("std(1)", "`v.stddev()`"),
        ("vec_max(1)", "`v.max()`"),
        ("max(1)", "`v.max()`"),
        ("sorted(1)", "`v.sort();`"),
        ("reversed(1)", "vec_reverse(v)"),
        ("vec_index_of(1, 2)", "`v.index_of(x)`"),
        ("parse_hex(\"ff\")", "string_to_i64_radix(text, 16)"),
        ("lstrip(\"a\")", "string_trim_start(text, set)"),
        ("map_get(1, 2)", "map_get_or(m, key, 0)"),
        ("map_keys(1)", "for (k, x) in m"),
        ("map_values(1)", "values.push(x);"),
        ("map_delete(1, 2)", "m = map_remove(m, key);"),
        ("dict()", "map_new(8usize)"),
        ("vec_new()", "let mut v: Vec<i64> = [];"),
        ("vec_reserve(1, 2)", "vec_reserve_exact<i64>(v, 4usize)"),
        ("vec_append(1, 2)", "`v.push(x);`"),
        ("vec_contains(1, 2)", "`v.contains(x)`"),
        ("len(1)", "`v.len()`"),
        ("str(1.5, 1)", "string_from_f64(value)"),
        ("int(\"5\", 10)", "string_to_i64(text)"),
        ("float(\"5\", 1)", "string_to_f64(text)"),
    ] {
        let program = parse(&body(call), Path::new("name.spx")).unwrap();
        let found = verify::verify(&program);
        let unknown = found
            .iter()
            .find(|item| item.code == "SPX-T203")
            .unwrap_or_else(|| panic!("{call}: {found:?}"));
        let help = unknown.help.as_deref().unwrap_or_default();
        assert!(help.contains(form), "{call}: {help}");
    }
}

#[test]
fn a_path_call_names_the_plain_function() {
    for (call, code, form) in [
        ("std::env::var(\"A\")", "SPX-P204", "env_get_or("),
        (
            "std::fs::read_to_string(\"a\")",
            "SPX-P204",
            "file_read_text(path)",
        ),
        ("env::var(\"A\")", "SPX-P202", "env_get_or("),
        ("shape::area(1)", "SPX-P202", "one plain name"),
    ] {
        let refused = parse(&body(call), Path::new("path.spx")).unwrap_err();
        assert_eq!(refused.code, code, "{call}");
        let help = refused.help.as_deref().unwrap_or_default();
        assert!(help.contains(form), "{call}: {help}");
    }
}

#[test]
fn a_constant_of_another_language_names_the_form() {
    for (value, form) in [
        ("PI", "`f64_pi()`"),
        ("Math.PI", "`f64_pi()`"),
        ("math.pi", "`f64_pi()`"),
        ("Math.floor(1.5)", "`f64_floor(x)`"),
        ("E", "`f64_e()`"),
        ("I64_MAX", "`9223372036854775807`"),
        ("INFINITY", "`1.0 / 0.0`"),
        ("NaN", "`0.0 / 0.0`"),
    ] {
        let program = parse(&body(value), Path::new("name.spx")).unwrap();
        let found = verify::verify(&program);
        let unknown = found
            .iter()
            .find(|item| item.code == "SPX-T202")
            .unwrap_or_else(|| panic!("{value}: {found:?}"));
        let help = unknown.help.as_deref().unwrap_or_default();
        assert!(help.contains(form), "{value}: {help}");
    }
}
