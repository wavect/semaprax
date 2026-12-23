//! Function names of other languages: `SPX-T203` names the form that does the
//! work here, and those forms verify as written.

use std::path::Path;

use semaprax::{parse, verify};

const FORMS: &str = r#"module habit.forms;

permit { clock.read, fs.read, process.args.read, process.environment.read, process.stdin.read }

@id("habit.classes")
fn classes(c: char) -> bool
{
    let digit = c >= '0' && c <= '9';
    let letter = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z');
    let either = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9');
    let upper = c >= 'A' && c <= 'Z';
    let lower = c >= 'a' && c <= 'z';
    let space = c == ' ' || c == '\t' || c == '\n' || c == '\r';
    digit || letter || either || upper || lower || space
}

@id("habit.numbers")
fn numbers(x: f64, text: string, c: char) -> string
{
    let n: i64 = match string_to_i64(text) { Option::Some { value } => value, Option::None {} => 0, };
    let shown = "2.5";
    let read: f64 = match string_to_f64(string_as_str(shown)) { Some(got) => got, None => 0.0, };
    let back = string_from_char(char_from_i64(i64_from_char(c)));
    let r = f64_sqrt(x) + f64_floor(x) + f64_ceil(x) + f64_trunc(x) + f64_abs(x) + read;
    back + string_format("{:.2} {:>8} {:<8} {:08}", r, n, n, n) + string_from_f64(x)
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

@id("app.main")
fn main() -> i64
{
    0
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
        ("env_get(\"A\")", "env_get_or(\"NAME\", \"fallback\")"),
        ("getenv(\"A\")", "env_get_or(\"NAME\", \"fallback\")"),
        ("env_get_or(\"A\")", "env_get_or(\"NAME\", \"fallback\")"),
        ("args()", "arg_utf8(0usize)"),
        ("read_line()", "stdin_read()"),
        ("time_now()", "clock_read()"),
        ("to_fixed(1.5, 2)", "{:.2}"),
        ("parse_int(\"4\")", "string_to_i64(text)"),
        ("parse_float(\"4.5\")", "string_to_f64(text)"),
        ("ord('a')", "i64_from_char(c)"),
        ("chr(97)", "char_from_i64(code)"),
        ("char_is_digit('a')", "c >= '0' && c <= '9'"),
        ("char_is_alphabetic('a')", "(c >= 'a' && c <= 'z')"),
        ("sqrt(4.0)", "f64_sqrt(x)"),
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
