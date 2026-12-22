//! The help on a refused shorthand names a form that compiles (#2915), and a
//! negated bound gives a range its step type.

use super::copy_try_engines::engines_return;

fn program(items: &str, body: &str) -> String {
    format!("module test.help;\n{items}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    {body}\n}}\n")
}

/// The refused body carries `help`; the replacement returns `value` everywhere.
fn repaired(items: &str, refused: &str, help: &str, replacement: &str, value: i64) {
    let errors = semaprax::check(&program(items, refused), "help.spx").unwrap_err();
    assert!(
        errors.iter().any(|error| error
            .help
            .as_deref()
            .is_some_and(|text| text.contains(help))),
        "{refused}: {errors:?}"
    );
    engines_return(&program(items, replacement), replacement, value);
}

/// Text programs run on the CLI's interpreter and native routes; the scalar
/// Core Wasm runner of `engines_return` has no host for them.
fn runs(source: &str, value: &str) {
    for native in [false, true] {
        if native && !crate::backend_tools::command_available("clang") {
            continue;
        }
        let output = crate::probes::run_cli(source, "help", native);
        assert!(
            output.status.success(),
            "native={native}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), value);
    }
}

#[test]
fn a_usize_range_bound_names_the_suffix() {
    repaired(
        "",
        "let n = 3usize; let mut t = 0; for i in 0..n { t += 1; } t",
        "`0usize..n`",
        "let n = 3usize; let mut t = 0; for i in 0usize..n { t += 1; } t",
        3,
    );
}

#[test]
fn a_range_alternative_takes_its_own_arm() {
    for refused in [
        "match 3 { 1 | 3..=4 => 1, _ => 0, }",
        "match 3 { 3..=4 | 7 => 1, _ => 0, }",
    ] {
        repaired(
            "",
            refused,
            "give each its own arm",
            "match 3 { 1 => 1, 3..=4 => 1, _ => 0, }",
            1,
        );
    }
}

#[test]
fn constants_are_declared_outside_functions_and_never_assigned() {
    repaired(
        "",
        "const A: i64 = 3; A",
        "`let NAME: i64 = value;`",
        "let A: i64 = 3; A",
        3,
    );
    let items = "@id(\"test.a\")\nconst A: i64 = 3;";
    for refused in ["A = 4; A", "A += 1; A"] {
        repaired(
            items,
            refused,
            "`let mut current = A;`",
            "let mut current = A; current += 1; current",
            4,
        );
    }
}

#[test]
fn a_variant_case_named_like_a_constant_names_the_clash() {
    let items = |constant: &str| {
        format!("@id(\"test.c\")\nconst {constant}: i64 = 1;\n@id(\"test.color\")\nvariant Color {{ @id(\"test.red\") Red {{}}, }}")
    };
    let body = |constant: &str| {
        format!("let c = Color::Red {{}}; match c {{ Color::Red {{}} => {constant}, }}")
    };
    let errors = semaprax::check(&program(&items("Red"), &body("Red")), "help.spx").unwrap_err();
    assert!(
        errors[0]
            .help
            .as_deref()
            .unwrap()
            .contains("rename the constant"),
        "{errors:?}"
    );
    engines_return(&program(&items("RED"), &body("RED")), "renamed", 1);
}

#[test]
fn malformed_digits_name_the_separator_and_the_radix_digits() {
    for (refused, help, replacement, value) in [
        ("1__0", "as in `1_000`", "1_0", 10),
        ("1_", "as in `1_000`", "1_000", 1000),
        ("0b2", "as in `0b10`", "0b10", 2),
    ] {
        repaired("", refused, help, replacement, value);
    }
}

#[test]
fn a_text_match_on_a_str_view_names_both_forms() {
    let refused = "@id(\"test.f\")\nfn f(s: borrow str) -> i64 { match s { \"a\" => 1, _ => 3, } }";
    let body = "let t = \"a\"; f(string_as_str(t))";
    let errors = semaprax::check(&program(refused, body), "help.spx").unwrap_err();
    let help = errors[0].help.as_deref().unwrap();
    assert!(
        help.contains("s == str\"text\"") && help.contains("`s: string`"),
        "{help}"
    );
    let view = "@id(\"test.f\")\nfn f(s: borrow str) -> i64 { if s == str\"a\" { 1 } else { 3 } }";
    runs(&program(view, body), "1");
    let owned = "@id(\"test.f\")\nfn f(s: string) -> i64 { match s { \"a\" => 1, _ => 3, } }";
    runs(&program(owned, "let t = \"a\"; f(t)"), "1");
}

#[test]
fn a_refused_short_closure_names_the_typed_form() {
    let class = "@id(\"test.c\")\nclass C { @id(\"test.n\") n: i64, @id(\"test.ap\") fn ap(self, f: fn(i64) -> i64) -> i64 { f(self.n) } }";
    repaired(
        class,
        "let c = C { n: 3 }; c.ap(|x| x + 1)",
        "such as for a method",
        "let c = C { n: 3 }; c.ap(fn(x: i64) -> i64 { x + 1 })",
        4,
    );
    repaired(
        "@id(\"test.ap\")\nfn ap(n: bool, f: fn(i64) -> i64) -> i64 { f(3) }",
        "ap(1 < 2, |x| x + 1)",
        "in an earlier argument",
        "ap(1 < 2, fn(x: i64) -> i64 { x + 1 })",
        4,
    );
}

#[test]
fn a_negated_bound_gives_the_range_its_type() {
    let body = "let lim = 3i32; let mut t = 0; for i in -3i32..lim { t += 1; } \
                for j in lim..=-1i32 { t += 100; } for k in -2i32..=-1i32 { t += 10; } t";
    engines_return(&program("", body), "negated i32 bounds", 26);
}
