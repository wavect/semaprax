//! Verifier fix hints for the type-level habits an agent brings from other
//! languages: a misspelled or foreign function name, a generic call whose
//! argument cannot drive bounded inference, a generic variant without explicit
//! type arguments, an unsuffixed integer literal against a narrower operand,
//! and an owned `string` handed to a byte or host operation. Every case keeps
//! its stable code; only the `help` line is new.

use std::path::Path;

use semaprax::diagnostic::Diagnostic;
use semaprax::{parse, verify};

fn diagnostics(source: &str) -> Vec<Diagnostic> {
    let program = parse(source, Path::new("habit.spx")).expect("the grammar accepts this input");
    verify::verify(&program)
}

fn only(source: &str, code: &str) -> Diagnostic {
    let found = diagnostics(source);
    let mut matching = found.iter().filter(|diagnostic| diagnostic.code == code);
    let first = matching
        .next()
        .unwrap_or_else(|| panic!("expected {code}, found {found:?}"))
        .clone();
    first
}

fn help(diagnostic: &Diagnostic) -> &str {
    diagnostic
        .help
        .as_deref()
        .unwrap_or_else(|| panic!("{diagnostic} carries no fix hint"))
}

#[test]
fn one_project_module_checked_alone_names_the_project_command() {
    let imports = only(
        "module habit.app;\nuse function @id(\"habit.core.add\") from habit.core as add;\n@id(\"app.main\")\nfn main() -> i64\n{\n    add(1, 2)\n}\n",
        "SPX-G172",
    );
    assert_eq!(
        imports.message,
        "source module imports require Workspace Semantic Graph resolution"
    );
    assert!(
        help(&imports).contains("semaprax check <project-dir>"),
        "{imports}"
    );

    let library = only(
        "module habit.core;\n@id(\"habit.core.add\")\nfn add(left: i64, right: i64) -> i64\n{\n    left + right\n}\n",
        "SPX-T105",
    );
    assert_eq!(
        library.message,
        "executable module must define `fn main() -> i64`"
    );
    assert!(help(&library).contains("library module"), "{library}");
    assert!(
        help(&library).contains("semaprax check <project-dir>"),
        "{library}"
    );
}

#[test]
fn misspelled_builtin_suggests_the_nearest_reserved_name() {
    let diagnostic = only(
        "module habit.name;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let s = \"abc\";\n    string_length(s)\n}\n",
        "SPX-T203",
    );
    assert_eq!(diagnostic.message, "unknown function `string_length`");
    assert_eq!(
        help(&diagnostic),
        "did you mean `string_len`?\n    built-in string_len(s: string) -> i64"
    );
}

#[test]
fn misspelled_declared_function_suggests_the_declaration() {
    let diagnostic = only(
        "module habit.decl;\n@id(\"habit.compute_total\")\nfn compute_total(v: i64) -> i64\n{\n    v\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    compute_totals(1)\n}\n",
        "SPX-T203",
    );
    assert_eq!(
        help(&diagnostic),
        "did you mean `compute_total`?\n    function compute_total(v: i64) -> i64"
    );
}

#[test]
fn print_family_points_at_stdout_write() {
    for name in ["print", "printf", "puts", "console_log", "echo"] {
        let diagnostic = only(
            &format!(
                "module habit.print;\n@id(\"app.main\")\nfn main() -> i64\n{{\n    let n = {name}(\"hi\");\n    0\n}}\n"
            ),
            "SPX-T203",
        );
        assert!(
            help(&diagnostic).contains("stdout_write(str_as_bytes(view))"),
            "{name}: {diagnostic}"
        );
    }
}

#[test]
fn reserved_type_names_propose_a_free_name() {
    for (declarations, expected) in [
        ("variant List { Nil, Cons { head: i64 } }", "`MyList`"),
        (
            "record MyList { a: i64, }\nvariant List { Nil, Cons { head: i64 } }",
            "`MyList2`",
        ),
        ("variant Option { Some, None }", "`MyOption`"),
        ("record Vec { a: i64, }", "`MyVec`"),
    ] {
        let source = format!("module habit.own;\n{declarations}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    0\n}}\n");
        let found = diagnostics(&source);
        let refusal = found
            .iter()
            .find(|diagnostic| diagnostic.code == "SPX-S113")
            .unwrap_or_else(|| panic!("{declarations}: {found:?}"));
        assert!(help(refusal).contains(expected), "{refusal}");
    }
    // The proposed name works.
    let renamed = "module habit.own;\n@id(\"own.list\")\nvariant MyList { @id(\"own.nil\") Nil, @id(\"own.cons\") Cons { @id(\"own.head\") head: i64, }, }\n@id(\"app.main\")\nfn main() -> i64\n{\n    match MyList::Cons { head: 3 } { MyList::Cons { head } => head, MyList::Nil => 0, }\n}\n";
    assert!(
        diagnostics(renamed).is_empty(),
        "{:?}",
        diagnostics(renamed)
    );
}

#[test]
fn distant_names_get_the_declare_or_import_hint_instead_of_a_guess() {
    let diagnostic = only(
        "module habit.far;\n@id(\"app.main\")\nfn main() -> i64\n{\n    frobnicate(1)\n}\n",
        "SPX-T203",
    );
    assert!(
        help(&diagnostic).contains("from other.module as frobnicate;"),
        "no near name, so the declare-or-import hint applies: {diagnostic}"
    );
}

#[test]
fn bundled_standard_library_function_names_the_dependency_route() {
    let diagnostic = only(
        "module habit.std;\n@id(\"app.main\")\nfn main() -> i64\n{\n    abs(-3)\n}\n",
        "SPX-T203",
    );
    assert_eq!(diagnostic.message, "unknown function `abs`");
    assert!(help(&diagnostic).contains("`std.num`"), "{diagnostic}");
    assert!(
        help(&diagnostic).contains("[dependencies] std.num = \"^0.1.0\""),
        "{diagnostic}"
    );
    assert!(
        help(&diagnostic).contains("`use function @id(\"std.num.abs\") from std.num as abs;`"),
        "{diagnostic}"
    );
    assert!(
        help(&diagnostic).contains("`fn abs(value: i64) -> i64`"),
        "{diagnostic}"
    );

    // An exact standard-library name outranks a near local name (`main`).
    let min = only(
        "module habit.std;\n@id(\"app.main\")\nfn main() -> i64\n{\n    min(1, 2)\n}\n",
        "SPX-T203",
    );
    assert!(help(&min).contains("from std.core as min;"), "{min}");
}

#[test]
fn foreign_conversion_and_assert_names_point_at_the_admitted_route() {
    for (name, expected) in [
        ("to_string", "string_from_i64(value)"),
        ("assert", "a test returns `0` on success"),
    ] {
        let diagnostic = only(
            &format!(
                "module habit.f;\n@id(\"app.main\")\nfn main() -> i64\n{{\n    {name}(1)\n}}\n"
            ),
            "SPX-T203",
        );
        assert!(help(&diagnostic).contains(expected), "{name}: {diagnostic}");
    }
}

#[test]
fn byte_conversion_is_compiler_owned_and_typo_names_intrinsic() {
    let ast = parse(
        "module habit.byte; @id(\"app.main\") fn main()->i64 { i64_from_u8(65u8) }",
        Path::new("byte.spx"),
    )
    .unwrap();
    assert!(verify::verify(&ast).is_empty());
    let diagnostic = only(
        "module habit.byte; @id(\"app.main\") fn main()->i64 { i64_from_u7(65u8) }",
        "SPX-T203",
    );
    assert!(help(&diagnostic).contains("i64_from_u8"));
}

/// An assigned scalar parameter is a spelling of that copy; a record is not.
#[test]
fn immutable_parameter_names_the_mutable_copy_repair() {
    let diagnostic = only(
        "module habit.param_mut;\n@id(\"habit.count\")\nrecord Count { @id(\"habit.count.at\") at: i64, }\n@id(\"habit.bump\")\nfn bump(value: Count) -> i64\n{\n    value = Count { at: value.at + 1 };\n    value.at\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n",
        "SPX-U101",
    );
    assert!(
        help(&diagnostic).contains("parameters are immutable"),
        "{diagnostic}"
    );
    assert!(
        help(&diagnostic).contains("let mut current_value = value;"),
        "{diagnostic}"
    );
}

#[test]
fn generic_call_with_unsupported_inference_expression_shows_the_call_shape() {
    let diagnostic = only(
        "module habit.generic;\n@id(\"habit.id\")\nfn id<T>(v: T) -> T\n{\n    v\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    id({ let n = 2; n + 2 })\n}\n",
        "SPX-T225",
    );
    assert!(help(&diagnostic).contains("id<i64>(…)"), "{diagnostic}");
}

#[test]
fn generic_variant_without_type_arguments_shows_the_constructor_shape() {
    let diagnostic = only(
        "module habit.variant;\n@id(\"habit.f\")\nfn f() -> i64\n{\n    let loose = Option::Some { value: 1 };\n    0\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n",
        "SPX-T221",
    );
    assert!(
        help(&diagnostic).contains("Option<i64>::Some { value: … }"),
        "{diagnostic}"
    );
}

#[test]
fn misspelled_variant_case_suggests_nearest_without_cascades() {
    let constructor = r#"module habit.case_constructor;
@id("habit.shape") variant Shape { @id("habit.shape.dot") Dot, }
@id("app.main") fn main() -> i64 {
    let shape = Shape::Dott {};
    match shape { Shape::Dot {} => 0, }
}
"#;
    let found = diagnostics(constructor);
    let errors = found
        .iter()
        .filter(|diagnostic| diagnostic.severity.is_error())
        .collect::<Vec<_>>();
    assert_eq!(errors.len(), 1, "{found:?}");
    assert_eq!(errors[0].code, "SPX-T215");
    assert!(help(errors[0]).contains("Shape::Dot"));

    let pattern = r#"module habit.case_pattern;
@id("habit.shape") variant Shape { @id("habit.shape.dot") Dot, }
@id("app.main") fn main() -> i64 {
    let shape = Shape::Dot {};
    match shape { Shape::Dott {} => 1, Shape::Dot {} => 0, }
}
"#;
    let found = diagnostics(pattern);
    let errors = found
        .iter()
        .filter(|diagnostic| diagnostic.severity.is_error())
        .collect::<Vec<_>>();
    assert_eq!(errors.len(), 1, "{found:?}");
    assert_eq!(errors[0].code, "SPX-M103");
    assert!(help(errors[0]).contains("Shape::Dot"));
}

/// A literal beside a `usize` takes that type; `inferred_spellings.rs` has it.
#[test]
fn unsuffixed_literal_against_a_narrower_operand_names_the_suffix() {
    let diagnostic = only(
        "module habit.suffix;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let n = 3u8;\n    if n < 5 { 1 } else { 0 }\n}\n",
        "SPX-T208",
    );
    assert_eq!(diagnostic.message, "operator `<` expects u8 operands");
    assert!(help(&diagnostic).contains("5u8"), "{diagnostic}");
}

#[test]
fn unsuffixed_literal_in_narrow_integer_arithmetic_is_rejected_at_check() {
    for (declaration, expression, expected_help) in [
        ("let n = 3u8;", "n + 1", "1u8"),
        ("let n = 3u8;", "n * 1", "1u8"),
        ("let n = 3i32;", "n - 1", "1i32"),
    ] {
        let source = format!(
            "module habit.arithmetic_suffix;\n\
             @id(\"app.main\")\nfn main() -> i64\n{{\n    {declaration}\n    let bad = {expression};\n    0\n}}\n"
        );
        let diagnostic = only(&source, "SPX-T208");
        assert!(help(&diagnostic).contains(expected_help), "{diagnostic}");
    }
}

#[test]
fn mismatched_non_literal_operands_get_no_literal_hint() {
    let diagnostic = only(
        "module habit.nolit;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let n = 3u8;\n    let m = 4;\n    if n < m { 1 } else { 0 }\n}\n",
        "SPX-T208",
    );
    assert!(diagnostic.help.is_none(), "{diagnostic}");
}

#[test]
fn mixed_string_ordering_reports_only_the_type_mismatch_diagnostic() {
    let found = diagnostics(
        "module habit.string_order;\n@id(\"app.main\")\nfn main() -> i64\n{\n    if \"a\" < true { 1 } else { 0 }\n}\n",
    );
    assert_eq!(
        found
            .iter()
            .filter(|diagnostic| diagnostic.severity.is_error())
            .map(|diagnostic| diagnostic.code)
            .collect::<Vec<_>>(),
        vec!["SPX-T208"]
    );
}

#[test]
fn aggregate_equality_in_ensures_is_rejected_with_clause_location() {
    let source = r#"module habit.aggregate_contract;
@id("habit.option")
fn option() -> Option<i64>
    ensures result != Option<i64>::Some { value: -1 }
{
    Option<i64>::None {}
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    let diagnostic = only(source, "SPX-T207");
    assert_eq!(diagnostic.span.map(|span| span.line), Some(4));
    assert!(help(&diagnostic).contains("with `match`"), "{diagnostic}");
}

#[test]
fn owned_string_into_a_borrow_str_field_names_the_conversion() {
    let diagnostic = only(
        "module habit.param;\n@id(\"habit.r\")\nrecord R { @id(\"habit.r.text\") text: string, }\n@id(\"habit.f\")\nfn f(s: borrow str) -> i64\n{\n    if str_is_empty(s) { 0 } else { 1 }\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let r = R { text: \"abc\" };\n    f(r.text)\n}\n",
        "SPX-T205",
    );
    assert_eq!(
        diagnostic.message,
        "argument `s` to `f` expects str, received string"
    );
    assert!(
        help(&diagnostic).contains("f(string_as_str(binding))"),
        "{diagnostic}"
    );
}

#[test]
fn owned_bytes_into_a_slice_parameter_names_the_views() {
    let diagnostic = only(
        "module habit.slice;\n@id(\"habit.f\")\nfn f(v: borrow Slice<u8>) -> usize\n{\n    byte_len(v)\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let sample = [1u8, 2u8];\n    let n = f(sample);\n    0\n}\n",
        "SPX-T205",
    );
    assert!(
        help(&diagnostic).contains("array_as_slice(array)"),
        "{diagnostic}"
    );
}

#[test]
fn owned_string_into_a_slice_parameter_names_both_borrowed_views() {
    let diagnostic = only(
        "module habit.slice_string;\n@id(\"habit.f\")\nfn f(v: borrow Slice<u8>) -> usize\n{\n    byte_len(v)\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let text = \"abc\";\n    f(text)\n}\n",
        "SPX-T205",
    );
    assert_eq!(diagnostic.span.map(|span| span.line), Some(11));
    assert_eq!(
        diagnostic.message,
        "argument `v` to `f` expects Slice<u8>, received string"
    );
    let hint = help(&diagnostic);
    assert!(
        hint.contains("let bytes = str_as_bytes(string_as_str(text)); f(bytes)"),
        "{diagnostic}"
    );
    assert!(hint.len() <= 256, "hint is {} bytes: {hint}", hint.len());
}

#[test]
fn named_string_views_are_admitted_for_a_slice_parameter() {
    let source = "module habit.slice_string;\n@id(\"habit.f\")\nfn f(v: borrow Slice<u8>) -> usize\n{\n    byte_len(v)\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let text = \"abc\";\n    let view = string_as_str(text);\n    let bytes = str_as_bytes(view);\n    let n = f(bytes);\n    0\n}\n";
    assert!(diagnostics(source).is_empty());
}

#[test]
fn fused_owned_string_byte_view_is_admitted_for_a_named_owner() {
    let source = "module habit.slice_string;\n@id(\"habit.f\")\nfn f(v: borrow Slice<u8>) -> usize\n{\n    byte_len(v)\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let text = \"abc\";\n    let bytes = str_as_bytes(string_as_str(text));\n    let count = f(bytes);\n    if count == 3usize { 0 } else { 1 }\n}\n";
    assert!(diagnostics(source).is_empty());
}

#[test]
fn fused_owned_string_byte_view_cannot_escape_as_a_returned_slice() {
    let source = "module habit.slice_string;\n@id(\"habit.escape\")\nfn escape(text: string) -> Slice<u8>\n{\n    str_as_bytes(string_as_str(text))\n}\n@id(\"app.main\")\nfn main() -> i64 { 0 }\n";
    let diagnostics = diagnostics(source);
    assert!(
        diagnostics
            .iter()
            .any(|diagnostic| diagnostic.code == "SPX-T264"),
        "the fused view remains non-escaping: {diagnostics:?}"
    );
}

#[test]
fn scalar_argument_mismatch_gets_no_view_hint() {
    let diagnostic = only(
        "module habit.scalar;\n@id(\"habit.f\")\nfn f(v: i64) -> i64\n{\n    v\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    f(true)\n}\n",
        "SPX-T205",
    );
    assert!(diagnostic.help.is_none(), "{diagnostic}");
}

#[test]
fn owned_string_into_a_byte_view_names_the_conversion() {
    let diagnostic = only(
        "module habit.view;\npermit { process.stdout.write }\n@id(\"app.main\")\nfn main() -> i64\n    uses { process.stdout.write }\n{\n    let text = \"hi\";\n    let n = stdout_write(str_as_bytes(text));\n    0\n}\n",
        "SPX-T263",
    );
    assert!(help(&diagnostic).contains("string_as_str"), "{diagnostic}");
}

#[test]
fn owned_string_into_stdout_write_names_the_conversion() {
    let diagnostic = only(
        "module habit.host;\npermit { process.stdout.write }\n@id(\"app.main\")\nfn main() -> i64\n    uses { process.stdout.write }\n{\n    let n = stdout_write(\"hi\");\n    0\n}\n",
        "SPX-T269",
    );
    assert!(help(&diagnostic).contains("str_as_bytes"), "{diagnostic}");
}

#[test]
fn variant_shorthand_constructors_show_the_typed_spelling() {
    let some = only(
        "module habit.some;\n@id(\"habit.f\")\nfn f() -> i64\n{\n    let loose = Some(1);\n    0\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n",
        "SPX-T203",
    );
    assert_eq!(some.message, "unknown function `Some`");
    assert!(
        help(&some).contains("Option<i64>::Some { value: 1 }"),
        "{some}"
    );

    let none = only(
        "module habit.none;\n@id(\"habit.f\")\nfn f() -> i64\n{\n    let loose = None;\n    0\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n",
        "SPX-T202",
    );
    assert!(help(&none).contains("Option<i64>::None {}"), "{none}");
}

#[test]
fn method_on_a_string_names_the_compiler_owned_function() {
    let diagnostic = only(
        "module habit.method;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let s = \"abc\";\n    s.len()\n}\n",
        "SPX-T203",
    );
    assert_eq!(
        diagnostic.message,
        "method `len` requires a class receiver, found `string`"
    );
    assert!(help(&diagnostic).contains("string_len(s)"), "{diagnostic}");
}

#[test]
fn method_on_a_record_explains_that_records_have_no_methods() {
    let diagnostic = only(
        "module habit.rec;\n@id(\"m.p\")\nrecord P {\n    @id(\"m.p.x\")\n    x: i64,\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let p = P { x: 1 };\n    p.total()\n}\n",
        "SPX-T203",
    );
    assert!(
        help(&diagnostic).contains("records have no methods"),
        "{diagnostic}"
    );
}

#[test]
fn foreign_type_names_point_at_the_admitted_types() {
    let cases = [
        ("String", "owned text is `string`"),
        ("Int", "`i64` (the literal default)"),
        ("double", "`f64` and `f32`"),
        ("boolean", "spelled `bool`"),
        ("Array", "a list is `Vec<T>`"),
    ];
    for (name, expected_help) in cases {
        let diagnostic = only(
            &format!(
                "module habit.ty;\n@id(\"habit.f\")\nfn f(v: {name}) -> i64\n{{\n    1\n}}\n@id(\"app.main\")\nfn main() -> i64\n{{\n    0\n}}\n"
            ),
            "SPX-T001",
        );
        assert!(
            help(&diagnostic).contains(expected_help),
            "{name}: {diagnostic}"
        );
    }
}

#[test]
fn list_type_names_require_the_admitted_type_argument() {
    let source = "module habit.ty;\n@id(\"habit.f\")\nfn f(v: List) -> i64\n{\n    1\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n";
    let diagnostics = diagnostics(source);
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "SPX-T221"
            && diagnostic.message == "type `List` expects 1 type arguments, received 0"
            && diagnostic
                .help
                .as_deref()
                .is_some_and(|help| help.contains("`List<…>`"))
    }));
    assert!(diagnostics.iter().any(|diagnostic| {
        diagnostic.code == "SPX-T291"
            && diagnostic.message
                == "immutable list profile admits only `List<i64>` and `ListStep<i64>`"
    }));
}

#[test]
fn a_genuinely_unknown_type_keeps_the_resource_message_without_a_hint() {
    let diagnostic = only(
        "module habit.unk;\n@id(\"habit.f\")\nfn f(v: Widget) -> i64\n{\n    1\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n",
        "SPX-T001",
    );
    assert_eq!(
        diagnostic.message,
        "unknown type `Widget`; declare it with `resource Widget;`"
    );
    assert!(diagnostic.help.is_none(), "{diagnostic}");
}

#[test]
fn borrowed_view_of_a_literal_names_the_binding_step() {
    let diagnostic = only(
        "module habit.view;\npermit { process.stdout.write }\n@id(\"app.main\")\nfn main() -> i64\n    uses { process.stdout.write }\n{\n    let n = stdout_write(str_as_bytes(\"hi\"));\n    0\n}\n",
        "SPX-T266",
    );
    assert_eq!(
        diagnostic.message,
        "borrowed view `str_as_bytes` requires a named String owner or an authenticated named-record path to a String field"
    );
    assert!(
        help(&diagnostic).contains("let text = \"…\"; str_as_bytes(string_as_str(text))"),
        "{diagnostic}"
    );
    // Follow the actual repair, retaining the ordinary owned String literal
    // and the independently authenticated view root rather than admitting
    // a temporary literal borrow or a new static root.
    let repaired = "module habit.view; permit {process.stdout.write} @id(\"app.main\") fn main()->i64 uses {process.stdout.write} {let text=\"hi\";let view=string_as_str(text);let n=stdout_write(str_as_bytes(view));0}";
    let checked = semaprax::check(repaired, "habit-view-repaired.spx").unwrap();
    semaprax::hir::validate(&semaprax::hir::resolve(&checked).unwrap()).unwrap();
}

#[test]
fn borrowed_view_of_an_array_literal_names_the_binding_step() {
    let diagnostic = only(
        "module habit.arr;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let n = byte_len(array_as_slice([1u8, 2u8]));\n    0\n}\n",
        "SPX-T266",
    );
    assert!(
        help(&diagnostic).contains("array_as_slice(bytes)"),
        "{diagnostic}"
    );
}

#[test]
fn rust_and_python_habits_in_bodies_name_the_admitted_form() {
    let main = |body: &str| {
        format!("module habit.v;\n@id(\"app.main\")\nfn main() -> i64\n{{\n{body}\n}}\n")
    };
    let cases = [
        (main("    let s = \"a\" + 1;\n    0"), "SPX-T250", "string_concat(a, b)"),
        (main("    let x = 1;\n    let x = x + 1;\n    x"), "SPX-T209", "no shadowing"),
        (main("    let a: i32 = 5;\n    0"), "SPX-T232", "`5i32`"),
        (main("    let s: String = \"abc\";\n    0"), "SPX-T232", "owned text is `string`"),
        (
            "module habit.v;\n@id(\"app.main\")\nfn main() -> bool\n{\n    true\n}\n".to_owned(),
            "SPX-T104",
            "`main` returns `i64`",
        ),
        (
            "module habit.v;\n@id(\"habit.f\")\nfn f() -> Result<i64, i64>\n{\n    Result<i64, i64>::Ok { value: 1 }\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let x = f()?;\n    x\n}\n".to_owned(),
            "SPX-T218",
            "Result::Ok { value: v } => v",
        ),
        (
            main("    let mut v = vec_with_capacity<i64>(1usize);\n    v = vec_push<i64>(v, 1);\n    for x in v { v = vec_clear<i64>(v); }\n    0"),
            "SPX-T284",
            "collect the changes in a second vector and use that one after the loop",
        ),
    ];
    for (source, code, expected_help) in cases {
        let diagnostic = only(&source, code);
        assert!(
            help(&diagnostic).contains(expected_help),
            "{source}: {diagnostic}"
        );
    }
}

#[test]
fn nested_views_and_missing_effects_name_the_complete_fix() {
    let invalid_temporary = diagnostics(
        "module habit.view;\n@id(\"view.make\")\nfn make() -> string { \"hi\" }\n@id(\"app.main\")\nfn main() -> i64\n{\n    let b = str_as_bytes(string_as_str(make()));\n    0\n}\n",
    );
    assert!(
        invalid_temporary
            .iter()
            .any(|diagnostic| diagnostic.code == "SPX-T266"),
        "temporary String results remain outside the fused view profile: {invalid_temporary:?}"
    );

    let unpermitted = only(
        "module habit.fx;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let text = \"hi\";\n    let view = string_as_str(text);\n    let n = stdout_write(str_as_bytes(view));\n    0\n}\n",
        "SPX-E102",
    );
    assert!(
        help(&unpermitted).contains("`uses { process.stdout.write }`")
            && help(&unpermitted).contains("`permit { process.stdout.write }`"),
        "{unpermitted}"
    );

    let permitted = only(
        "module habit.fx;\npermit { process.stdout.write }\n@id(\"app.main\")\nfn main() -> i64\n{\n    let text = \"hi\";\n    let view = string_as_str(text);\n    let n = stdout_write(str_as_bytes(view));\n    0\n}\n",
        "SPX-E102",
    );
    assert!(
        help(&permitted).contains("`uses { process.stdout.write }`")
            && !help(&permitted).contains("permit"),
        "{permitted}"
    );
}

#[test]
fn integer_and_mixed_type_mistakes_name_the_types_and_the_conversion() {
    let main = |body: &str| {
        format!("module habit.n;\n@id(\"app.main\")\nfn main() -> i64\n{{\n{body}\n}}\n")
    };
    let concat = only(
        &main("    let s = string_concat(\"n=\", 5);\n    0"),
        "SPX-T205",
    );
    assert!(help(&concat).contains("string_from_i64(value)"), "{concat}");

    let mixed = only(
        &main("    let s = \"abc\";\n    if string_len(s) == 3usize { 0 } else { 1 }"),
        "SPX-T207",
    );
    assert!(
        help(&mixed).contains("comparing `i64` with `usize`"),
        "{mixed}"
    );

    let literal = only(
        &main("    let n = 3usize;\n    if n == 3 { 0 } else { 1 }"),
        "SPX-T207",
    );
    assert!(help(&literal).contains("`3usize`"), "{literal}");
}

#[test]
fn reusing_a_moved_string_names_the_borrow_route() {
    let source = "module habit.mv;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let a = \"x\";\n    let b = string_concat(a, \"y\");\n    let c = string_concat(a, \"z\");\n    0\n}\n";
    let diagnostic = only(source, "SPX-O101");
    assert_eq!(
        diagnostic.message,
        "use of resource `a` after ownership was moved"
    );
    assert!(diagnostic.span.is_some(), "{diagnostic}");
    assert!(
        help(&diagnostic).contains(
            "if an application helper only reads the text, change its parameter to `borrow str` and pass `string_as_str(a)` before the first move"
        ),
        "{diagnostic}"
    );
    assert!(help(&diagnostic).contains("distinct owned string at each consuming call"));
}

#[test]
fn conditionally_moved_string_names_the_same_borrow_route() {
    let source = "module habit.mv;\n@id(\"app.main\") fn main(flag: bool) -> i64 { let text = \"x\"; let result = if flag { let joined = string_concat(text, \"y\"); 1 } else { 0 }; string_len(text) + result }\n";
    let diagnostic = only(source, "SPX-O107");
    assert_eq!(
        diagnostic.message,
        "resource `text` may have been moved on another control-flow path"
    );
    let span = diagnostic
        .span
        .expect("diagnostic keeps the later-use span");
    let start = source.rfind("text").unwrap();
    assert_eq!((span.start, span.end), (start, start + "text".len()));
    assert!(
        help(&diagnostic).contains(
            "if an application helper only reads the text, change its parameter to `borrow str` and pass `string_as_str(text)` before the first move"
        ),
        "{diagnostic}"
    );
    assert!(help(&diagnostic).contains("distinct owned string at each consuming call"));
}

#[test]
fn borrowed_returns_and_scalar_methods_name_the_admitted_form() {
    let returned = only(
        "module habit.r;\n@id(\"habit.f\")\nfn f() -> str\n{\n    \"a\"\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n",
        "SPX-O116",
    );
    assert!(
        help(&returned).contains("return an owned `string`"),
        "{returned}"
    );

    let method = only(
        "module habit.m;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let x = 3;\n    x.signum()\n}\n",
        "SPX-T203",
    );
    assert!(
        help(&method).contains("scalars have no methods"),
        "{method}"
    );
    assert!(help(&method).contains("`signum(x)`"), "{method}");
}

#[test]
fn a_narrow_integer_generic_argument_names_the_i64_round_trip() {
    let wide = only(
        "module habit.p;\n@id(\"habit.pair\")\nrecord Pair<T> {\n    @id(\"habit.pair.left\")\n    left: T,\n}\n@id(\"habit.f\")\nfn f(a: Pair<usize>) -> i64\n{\n    0\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n",
        "SPX-T223",
    );
    for part in [
        "instantiate `Pair` with `i64`",
        "`i64_from_usize(value)`",
        "`usize_from_i64(value)`",
        "at most 9223372036854775807 (i64::MAX)",
        "otherwise the conversion fails",
    ] {
        assert!(help(&wide).contains(part), "{part}: {wide}");
    }

    let record = only(
        "module habit.p;\n@id(\"habit.pair\")\nrecord Pair<T> {\n    @id(\"habit.pair.left\")\n    left: T,\n}\n@id(\"habit.f\")\nfn f(a: Pair<u8>) -> i64\n{\n    0\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n",
        "SPX-T223",
    );
    assert!(help(&record).contains("`i64_from_u8(value)`"), "{record}");
    assert!(help(&record).contains("`u8_from_i64(value)`"), "{record}");
    assert!(
        !help(&record).contains("otherwise the conversion fails"),
        "{record}"
    );

    // The form the hint names verifies; `Option` and `Result` need no round
    // trip, and no hint is invented for an argument without one.
    assert!(diagnostics(
        "module habit.o;\n@id(\"habit.find\")\nfn find(index: usize) -> Option<i64>\n{\n    Option<i64>::Some { value: i64_from_usize(index) }\n}\n@id(\"habit.same\")\nfn same(index: usize) -> Result<usize, f64>\n{\n    Result<usize, f64>::Ok { value: index }\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    match find(3usize) { Option::Some { value: v } => i64_from_usize(usize_from_i64(v)), Option::None {} => 0, }\n}\n",
    )
    .is_empty());
    let float = only(
        "module habit.p;\n@id(\"habit.pair\")\nrecord Pair<T> {\n    @id(\"habit.pair.left\")\n    left: T,\n}\n@id(\"habit.f\")\nfn f(a: Pair<f64>) -> i64\n{\n    0\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n",
        "SPX-T223",
    );
    assert!(float.help.is_none(), "{float}");
}

#[test]
fn collection_typos_use_canonical_operation_names_without_admitting_calls() {
    for (typo, expected) in [
        ("vec_pus", "vec_push"),
        ("list_con", "list_cons"),
        ("map_ad", "map_add"),
        ("box_ne", "box_new"),
        ("iter_nex", "iter_next"),
    ] {
        let source = format!(
            "module habit.collection;\n@id(\"app.main\")\nfn main() -> i64\n{{\n    {typo}()\n}}\n"
        );
        let diagnostic = only(&source, "SPX-T203");
        assert_eq!(diagnostic.message, format!("unknown function `{typo}`"));
        assert_eq!(help(&diagnostic), format!("did you mean `{expected}`?"));
    }
}

#[test]
fn collection_typo_ties_do_not_guess_or_override_a_declared_function() {
    // `vec_pusa` and the compiler-owned `vec_push` both extend `vec_pus` by one byte.
    let prefix = "module habit.collection;\n@id(\"habit.put\")\nfn vec_pusa() -> i64 { 0 }\n";
    let ambiguous = format!("{prefix}@id(\"app.main\")\nfn main() -> i64 {{ vec_pus() }}\n");
    let diagnostic = only(&ambiguous, "SPX-T203");
    assert!(help(&diagnostic).starts_with("declare `vec_pus`"));
    assert!(!help(&diagnostic).contains("did you mean"));
    // A prefix match ranks above a name one edit away (issue 3008).
    let ranked = "module habit.collection;\n@id(\"habit.put\")\nfn vec_put() -> i64 { 0 }\n@id(\"app.main\")\nfn main() -> i64 { vec_pus() }\n";
    assert_eq!(help(&only(ranked, "SPX-T203")), "did you mean `vec_push`?");
    let declared = "module habit.collection;\n@id(\"habit.pus\")\nfn vec_pus() -> i64 { 7 }\n@id(\"app.main\")\nfn main() -> i64 { vec_pus() }\n";
    assert!(diagnostics(declared).is_empty());
}

#[test]
fn standard_library_repair_includes_the_catalog_profile_prerequisite() {
    let catalog: serde_json::Value =
        serde_json::from_str(include_str!("../../std/catalog.json")).unwrap();
    let module = catalog["modules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|module| module["module"] == "std.num")
        .unwrap();
    let profile = module["required_profile"].as_str().unwrap();
    let diagnostic = only(
        "module habit.std;\n@id(\"app.main\")\nfn main() -> i64 { abs(-3) }\n",
        "SPX-T203",
    );
    assert!(help(&diagnostic).contains(&format!("[package] profile = \"{profile}\"")));
    assert!(help(&diagnostic).contains("from std.num as abs;"));
    assert_eq!(diagnostic.message, "unknown function `abs`");
}

#[test]
fn pattern_collision_explains_alias_without_replacing_the_outer_binding() {
    let source = "module habit.alias; @id(\"app.main\") fn main() -> i64 { let value = 7; match (Option<i64>::Some { value: 1 }) { Option::Some { value } => value, Option::None {} => 0, } }";
    let found = diagnostics(source);
    let collision = found.iter().find(|d| d.code == "SPX-M104").unwrap();
    assert_eq!(
        collision.message,
        "invalid or duplicate pattern binding `value`"
    );
    assert_eq!(collision.path.as_deref(), Some("habit.spx"));
    assert_eq!(
        &source[collision.span.unwrap().start..collision.span.unwrap().end],
        "value"
    );
    assert!(help(collision).contains("field: fresh_alias"));
    assert!(help(collision).contains("`result` is reserved"));
    let corrected = source.replace(
        "Option::Some { value } => value",
        "Option::Some { value: parsed_number } => parsed_number",
    );
    assert!(diagnostics(&corrected).is_empty());
}

#[test]
fn transcript_repeated_writes_explain_bounded_publication() {
    let source = "module habit.publish; permit { process.stdout.write } @id(\"app.main\") fn main() -> i64 { 0 } @id(\"habit.publish\") fn publish() -> i64 uses { process.stdout.write } { let text = \"hi\"; let bytes = str_as_bytes(string_as_str(text)); let first = stdout_write(bytes); let second = stdout_write(bytes); 0 }";
    let diagnostic = only(source, "SPX-T269");
    assert_eq!(
        diagnostic.message,
        "stdout_write path reaches 2 sites; limit is 1"
    );
    assert!(help(&diagnostic).contains("publish once per stream"));
    assert!(help(&diagnostic).contains("selected profile's byte limits"));
    let corrected = source.replace("let second = stdout_write(bytes);", "");
    assert!(diagnostics(&corrected).is_empty());
}

#[test]
fn pattern_duplicate_alias_and_reserved_result_keep_complete_primary_diagnostics() {
    use semaprax::ast::Span;

    for (payload, body, primary, marker, offset, count) in [
        ("value: n, value: n", "n", "n", "value: n }", 7, 2),
        ("value: result", "0", "result", "value: result }", 7, 1),
    ] {
        let source = format!(
            "module habit.alias; @id(\"app.main\") fn main() -> i64 {{ match (Option<i64>::Some {{ value: 1 }}) {{ Option::Some {{ {payload} }} => {body}, Option::None {{}} => 0, }} }}"
        );
        let found = diagnostics(&source);
        assert_eq!(found.len(), count, "{source}: {found:?}");
        let selected = found.last().unwrap();
        assert!(help(selected).contains("field: fresh_alias"));
        assert!(help(selected).contains("`result` is reserved"));
        let start = source.find(marker).unwrap() + offset;
        assert_eq!(&source[start..start + primary.len()], primary);
        let expected = Diagnostic::error(
            "SPX-M104",
            format!("invalid or duplicate pattern binding `{primary}`"),
            Span {
                start,
                end: start + primary.len(),
                line: 1,
                column: start + 1,
            },
        )
        .at_path("habit.spx");
        let mut actual_primary = selected.clone();
        actual_primary.help = None;
        assert_eq!(actual_primary.json(), expected.json());
        if count == 2 {
            let start = source.find(marker).unwrap();
            let expected_field = Diagnostic::error(
                "SPX-M104",
                "unknown or duplicate pattern field `value` in `Option::Some`",
                Span {
                    start,
                    end: start + "value: n".len(),
                    line: 1,
                    column: start + 1,
                },
            )
            .at_path("habit.spx");
            assert_eq!(found[0].json(), expected_field.json());
        }
        let corrected = source.replace(payload, "value: parsed_number").replace(
            &format!("=> {body}, Option::None"),
            "=> parsed_number, Option::None",
        );
        assert!(diagnostics(&corrected).is_empty(), "{corrected}");
    }
}

fn unresolved_call(name: &str, declarations: &str) -> Diagnostic {
    let source = format!(
        "module habit.lookup;\n{declarations}@id(\"app.main\") fn main() -> i64 {{ {name}(1) }}\n"
    );
    let error = only(&source, "SPX-T203");
    assert_eq!(error.message, format!("unknown function `{name}`"));
    assert_eq!(error.path.as_deref(), Some("habit.spx"));
    let span = error.span.unwrap();
    assert_eq!(&source[span.start..span.end], format!("{name}(1)"));
    error
}

#[test]
fn ambiguous_catalog_call_shows_qualified_ids_before_a_near_local_name() {
    let error = unresolved_call(
        "index_of",
        "@id(\"habit.index\") fn index_ox(v: i64) -> i64 { v }\n",
    );
    let hint = help(&error);
    assert!(hint.contains("2 library matches"), "{hint}");
    let first = hint.find("`std.bytes.index_of` in `std.bytes`").unwrap();
    let second = hint.find("`std.env.index-of` in `std.env`").unwrap();
    assert!(first < second);
    assert!(hint.contains("semaprax help library index_of"));
    assert!(!hint.contains("index_ox"));
    assert!(!hint.contains("use function"));
    let four = unresolved_call("at_is", "");
    assert!(help(&four).contains("4 library matches"));
    assert_eq!(help(&four).matches("` in `").count(), 4);
}

#[test]
fn catalog_import_keeps_dependency_distinct_from_provider() {
    let diagnostic = unresolved_call("csv_record_field_into", "");
    let hint = help(&diagnostic);
    assert!(hint.contains("[dependencies] std.data.csv = \"^0.1.0\""));
    assert!(hint.contains("[package] profile = \"useful-data.v2\""));
    assert!(hint.contains("@id(\"std.data.csv.record-field-into\") from std.data.csv.decode as csv_record_field_into;"));
}

#[test]
fn catalog_typo_requires_one_spelling_and_owner_after_local_resolution() {
    for name in ["canonicaliz", "canonicalizze", "canonicalizx"] {
        let diagnostic = unresolved_call(name, "");
        let hint = help(&diagnostic);
        assert!(
            hint.contains("did you mean `canonicalize` in `std.int.decimal`?"),
            "{name}: {hint}"
        );
        assert!(hint.contains("semaprax help library std.int.decimal.canonicalize"));
        assert!(!hint.contains("use function"));
    }
    let one = "@id(\"habit.local\") fn canonicalizz(v: i64) -> i64 { v }\n";
    assert_eq!(
        help(&unresolved_call("canonicaliz", one)),
        "did you mean `canonicalizz`?\n    function canonicalizz(v: i64) -> i64"
    );
    let two = format!("{one}@id(\"habit.other\") fn canonicalizy(v: i64) -> i64 {{ v }}\n");
    assert!(help(&unresolved_call("canonicaliz", &two)).starts_with("declare `canonicaliz`"));
    // Two spellings (be/le), one spelling with two owners, and a distant name.
    for name in ["read_u16_xe", "decoded_token_e", "canonicalizxx"] {
        let diagnostic = unresolved_call(name, "");
        assert!(
            help(&diagnostic).starts_with("declare `"),
            "{name}: {diagnostic}"
        );
    }
}

#[test]
fn unknown_type_help_avoids_conflicting_declarations() {
    fn module(declarations: &str, ty: &str) -> String {
        format!("module habit.types;\n{declarations}\n@id(\"shape.read\") fn read(input: {ty}) -> i64 {{ 1 }}\n@id(\"app.main\") fn main() -> i64 {{ 0 }}\n")
    }
    for (ty, name, hint) in [
        ("String", "String", "owned text is `string`"),
        ("Int", "Int", "`i64` (the literal default)"),
        ("Json", "Json", "std.data.json.scan"),
        ("JSON", "JSON", "semaprax json-codec"),
        ("json.Json", "json.Json", "use type @id"),
        ("data.Widget<i64>", "data.Widget", "use type @id"),
        (
            "Widget<i64>",
            "Widget",
            "generic type with matching parameters",
        ),
    ] {
        let diagnostic = only(&module("", ty), "SPX-T001");
        assert_eq!(diagnostic.message, format!("unknown type `{name}`"));
        assert!(help(&diagnostic).contains(hint), "{diagnostic}");
        assert!(!help(&diagnostic).contains("resource"));
    }

    // Local spellings remain available. No hint overrides successful lookup.
    for (declarations, ty) in [
        ("", "i64"),
        (
            r#"@id("shape.json") record Json { @id("shape.json.x") x: i64, }"#,
            "Json",
        ),
        (
            r#"@id("shape.widget") record Widget<T> { @id("shape.widget.x") x: T, }"#,
            "Widget<i64>",
        ),
    ] {
        let source = module(declarations, ty);
        let program = semaprax::check(&source, "habit.spx").unwrap();
        let canonical = semaprax::format::canonical(&program);
        let again = semaprax::check(&canonical, "habit.spx").unwrap();
        assert_eq!(
            semaprax::graph::to_json(&program).unwrap(),
            semaprax::graph::to_json(&again).unwrap()
        );
    }
}

#[test]
fn unknown_type_in_generic_scope_retains_parameter_diagnostic() {
    let source = r#"module habit.parameters;
@id("shape.pair") record Pair<T> {
    @id("shape.pair.key") key: T,
    @id("shape.pair.value") value: Json,
}
@id("app.main") fn main() -> i64 { 0 }
"#;
    let found = diagnostics(source);
    assert!(!found.iter().any(|d| d.code == "SPX-T001"));
    assert!(
        found.iter().any(|d| d.code == "SPX-T220"
            && d.message == "`Json` is not an in-scope type parameter"
            && d.help.is_none()),
        "{found:?}"
    );
}

// The same spelling can exist on an unrelated owner or in a sibling case.
// A correction must survive verification, canonical printing, and graph export.
fn member_source(declarations: &str, body: &str) -> String {
    format!(
        "module habit.members;\n{declarations}\n@id(\"app.main\") fn main() -> i64 {{ {body} }}\n"
    )
}

fn checked_member(source: &str) {
    let path = Path::new("habit.spx");
    let program = parse(source, path).unwrap();
    let errors = verify::verify(&program);
    assert!(errors.is_empty(), "{source}\n{errors:?}");
    let printed = semaprax::format::canonical(&program);
    let parsed = parse(&printed, path).unwrap();
    assert_eq!(printed, semaprax::format::canonical(&parsed));
    let graph = semaprax::graph::to_json(&parsed).unwrap();
    assert!(graph.contains("app.main"));
}

fn member_repair(source: &str, code: &str, typo: &str, kind: &str, name: &str) {
    let diagnostic = only(source, code);
    let span = diagnostic.span.unwrap();
    assert!(source[span.start..span.end].contains(typo), "{diagnostic}");
    assert_eq!(diagnostic.path.as_deref(), Some("habit.spx"));
    let text = help(&diagnostic);
    let (first, line) = text.split_once('\n').unwrap_or((text, ""));
    assert_eq!(first, format!("did you mean the {kind} `{name}`?"));
    assert!(line.starts_with(&format!("    {kind} {name}")), "{text}");
    checked_member(&source.replacen(typo, name, 1));
}

const MEMBER_CLASS: &str = r#"
@id("base") class Base {
   @id("base.width") width: i64,
   @id("base.distance") fn distance(self: Base) -> i64 { self.width }
   @id("base.height") fn height(self: Base) -> i64 { self.width }
   @id("base.weight") fn weight(self: Base) -> i64 { self.width }
}
@id("child") class Child : Base {
   @id("child.size") size: i64,
   @id("child.height") fn height(self: Child) -> i64 { self.size }
}
@id("other") class Other {
   @id("other.length") length: i64,
   @id("other.balance") fn balance(self: Other) -> i64 { self.length }
}"#;

#[test]
fn member_methods_are_receiver_scoped_and_override_aware() {
    let source = |expr: &str| {
        member_source(
            MEMBER_CLASS,
            &format!("let child = Child {{ width: 3, size: 2 }}; child.{expr}"),
        )
    };
    member_repair(
        &source("distanec()"),
        "SPX-T203",
        "distanec",
        "method",
        "distance",
    );
    member_repair(&source("heght()"), "SPX-T203", "heght", "method", "height");
    member_repair(&source("widht"), "SPX-T214", "widht", "field", "width");
    for method in ["deight()", "balanc()", &format!("{}()", "h".repeat(65))] {
        let diagnostic = only(&source(method), "SPX-T203");
        assert!(diagnostic.help.is_none(), "{diagnostic}");
    }
}

const MEMBER_RECORD: &str = r#"
@id("dims") record Dimensions {
    @id("dims.width") width: i64,
    @id("dims.height") height: i64,
    @id("dims.weight") weight: i64,
}
@id("other") record Other { @id("other.length") length: i64, }
"#;
const MEMBER_LOCAL: &str = "let mut p = Dimensions { width: 1, height: 2, weight: 3 };";

#[test]
fn member_reads_and_assignments_keep_the_failed_field_span() {
    for (body, code) in [
        ("p.widht", "SPX-T214"),
        ("p.widht = 4; p.width", "SPX-U108"),
    ] {
        let source = member_source(MEMBER_RECORD, &format!("{MEMBER_LOCAL} {body}"));
        member_repair(&source, code, "widht", "field", "width");
        for wrong in ["deight", "lenght", "wd"] {
            let diagnostic = only(&source.replace("widht", wrong), code);
            assert!(diagnostic.help.is_none(), "{diagnostic}");
        }
    }
}

const MEMBER_VARIANT: &str = r#"
@id("shape") variant Shape {
    @id("shape.box") Box {
        @id("box.width") width: i64,
        @id("box.height") height: i64,
        @id("box.weight") weight: i64,
    },
    @id("shape.line") Line { @id("line.length") length: i64, },
}
"#;

#[test]
fn member_constructors_and_updates_consider_the_whole_written_list() {
    for (decl, body) in [
        (
            MEMBER_RECORD,
            "let d = Dimensions { widht: 1, height: 2, weight: 3 }; d.width",
        ),
        (
            MEMBER_VARIANT,
            "let d = Shape::Box { widht: 1, height: 2, weight: 3 }; 0",
        ),
    ] {
        let source = member_source(decl, body);
        member_repair(&source, "SPX-T212", "widht", "field", "width");
        for wrong in ["lenght", "height", "widht: 1, width"] {
            let diagnostic = only(&source.replace("widht", wrong), "SPX-T212");
            assert!(diagnostic.help.is_none(), "{diagnostic}");
        }
        let tied = body.replace("widht: 1, height: 2, weight: 3", "deight: 1, width: 3");
        assert!(only(&member_source(decl, &tied), "SPX-T212").help.is_none());
    }
    // A transposition and a one-character substitution tie. Neither wins.
    let collision = member_source(
        r#"@id("pick") record Pick { @id("pick.width") width: i64, @id("pick.wight") wight: i64, }"#,
        "let d = Pick { widht: 1 }; 0",
    );
    assert!(only(&collision, "SPX-T212").help.is_none());
    let update = member_source(
        MEMBER_RECORD,
        &format!("{MEMBER_LOCAL} let q = p with {{ widht: 4 }}; q.width"),
    );
    member_repair(&update, "SPX-T212", "widht", "field", "width");
}

#[test]
fn member_patterns_select_only_the_matched_payload_and_preserve_binders() {
    let source = member_source(MEMBER_VARIANT,
        "let d = Shape::Box { width: 1, height: 2, weight: 3 }; match d { Shape::Box { widht: w, height: h, weight: k } => w + h + k, Shape::Line { length: l } => l, }");
    member_repair(&source, "SPX-M104", "widht", "field", "width");
    for wrong in ["lenght", "height", "widht: missing, width"] {
        let rejected = only(&source.replace("widht", wrong), "SPX-M104");
        assert!(rejected.help.is_none(), "{rejected}");
    }
    let tied = source.replace("widht: w, height: h, weight: k", "deight: w, width: h");
    assert!(only(&tied, "SPX-M104").help.is_none());
    let record = member_source(MEMBER_RECORD, &format!("{MEMBER_LOCAL} match p {{ Dimensions {{ widht: w, height: h, weight: k }} => w + h + k, }}"));
    member_repair(&record, "SPX-M104", "widht", "field", "width");
}

fn main_with(body: &str) -> String {
    format!("module habit.form;\n@id(\"app.main\")\nfn main() -> i64\n{{\n{body}\n}}\n")
}

#[test]
fn vec_get_on_a_string_vector_names_vec_str_at() {
    let found = only(
        &main_with(
            "let parts = vec_of<string>(\"a\"); let part = vec_get<string>(parts, 0usize); 0",
        ),
        "SPX-T281",
    );
    assert_eq!(
        found.message,
        "vector operation `vec_get` reads Copy elements only, not `string`"
    );
    assert!(help(&found).contains("`vec_str_at(parts, i)`"), "{found}");

    let suggested = main_with(
        "let parts = vec_of<string>(\"a\"); \
         let owned = string_from_utf8(str_as_bytes(vec_str_at(parts, 0usize))); \
         string_len(owned) - 1",
    );
    assert!(diagnostics(&suggested).is_empty());
}

#[test]
fn map_put_names_map_set_and_reports_nothing_else_about_the_call() {
    let insert = "m = map_put<string, i64>(m, \"a\", 1);";
    let looped = format!("for i in 0..2 {{ {insert} }}");
    for body in [insert, looped.as_str()] {
        let source = main_with(&format!(
            "let mut m = map_new(4usize); {body} map_get_or(m, \"a\", 0) - 1"
        ));
        let found = diagnostics(&source);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].code, "SPX-T203");
        assert!(
            help(&found[0]).contains("`map_set(map, key, value)`"),
            "{found:?}"
        );
        let suggested = source.replace("map_put", "map_set");
        assert!(diagnostics(&suggested).is_empty());
    }
}

#[test]
fn for_over_a_string_vector_names_the_indexed_form() {
    for head in ["for name in names", "for borrow name in names"] {
        let found = only(
            &main_with(&format!(
                "let names = if true {{ vec_of<string>(\"a\") }} else {{ vec_of<string>(\"b\") }}; {head} {{ 0 }} 0"
            )),
            "SPX-T284",
        );
        assert!(
            help(&found).contains(
                "for i in 0usize..vec_len<string>(names) { let item = vec_str_at(names, i);"
            ),
            "{found}"
        );
        assert!(help(&found).contains("let names: Vec<string> = ...;"));
    }
    let suggested = main_with(
        "let names = vec_of<string>(\"a\", \"bb\"); let mut total = 0usize; \
         for i in 0usize..vec_len<string>(names) { let item = vec_str_at(names, i); \
         let bytes = str_as_bytes(item); total = total + byte_len(bytes); } \
         if total == 3usize { 0 } else { 1 }",
    );
    assert!(diagnostics(&suggested).is_empty());
}

#[test]
fn a_callee_without_an_identity_is_named_by_the_contract_trace() {
    use semaprax::interpreter::{contract_trace, InterpreterOptions};

    let source = "module habit.id;\nfn helper(v: i64) -> i64\n{\n    v\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    helper(1)\n}\n";
    let path = std::env::temp_dir().join(format!("spx-hint-id-{}.spx", std::process::id()));
    std::fs::write(&path, source).unwrap();
    let run = |selection: &str| {
        contract_trace::run(&path, selection, &InterpreterOptions::default()).map(|_| ())
    };
    let called = run("app.main").expect_err("the callee has no identity");
    assert_eq!(called[0].code, "SPX-F102");
    assert!(
        called[0].message.contains("function `helper` has no `@id`"),
        "{called:?}"
    );
    assert!(
        help(&called[0]).contains("@id(\"habit.id.helper\")"),
        "{called:?}"
    );

    let fixed = source.replace("fn helper", "@id(\"habit.id.helper\")\nfn helper");
    std::fs::write(&path, fixed).unwrap();
    run("app.main").expect("the suggested identity is admitted");
    std::fs::remove_file(&path).unwrap();
}

/// Issue 3019: the method spellings of other languages on text, vectors and
/// maps name the form to write, from one table.
#[test]
fn foreign_methods_on_text_vectors_and_maps_name_the_form_to_write() {
    const ITEM: &str =
        "@id(\"habit.item\")\nrecord Item {\n    @id(\"habit.item.price\")\n    price: i64,\n}\n";
    for (declarations, body, expected) in [
        (
            "",
            "    let text = \"a b\";\n    let parts = text.split_whitespace();\n    0",
            "let fields = string_split(text, \" \");",
        ),
        (
            "",
            "    let text = \"a\\nb\";\n    let rows = text.splitlines();\n    0",
            "write `string_lines(text)`",
        ),
        (
            ITEM,
            "    let mut items: Vec<Item> = [Item { price: 2 }, Item { price: 1 }];\n    items.sort_by(fn(a: Item, b: Item) -> bool { a.price < b.price });\n    0",
            "vec_sort_by<Item>(v, \"field:asc\")",
        ),
        (
            "",
            "    let values: Vec<u8> = [1u8, 2u8];\n    if values.contains(2u8) { 1 } else { 0 }",
            "compare any other in a loop",
        ),
        (
            "",
            "    let counts: Map<string, i64> = map_new(4usize);\n    let keys = counts.keys();\n    0",
            "for (k, v) in m { … }",
        ),
        (
            "",
            "    let counts: Map<string, i64> = map_new(4usize);\n    if counts.includes(\"a\") { 1 } else { 0 }",
            "map_has(m, key)",
        ),
        (
            "",
            "    let mut counts: Map<string, i64> = map_new(4usize);\n    let old = counts.insert(\"a\", 1);\n    0",
            "m[key] = value;",
        ),
    ] {
        let source = format!(
            "module habit.methods;\n{declarations}@id(\"app.main\")\nfn main() -> i64\n{{\n{body}\n}}\n"
        );
        let refusal = only(&source, "SPX-T203");
        assert!(help(&refusal).contains(expected), "{body}: {refusal}");
        assert!(
            !help(&refusal).ends_with("with the value as its argument"),
            "{refusal}"
        );
    }
}

/// `text_lines` is near `string_len`; the table entry wins. `string_lines`
/// itself is a provided function (`printing_web/split.rs`).
#[test]
fn a_text_function_of_the_table_is_not_answered_with_a_near_name() {
    let refusal = only(
        "module habit.lines;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let text = \"a\\nb\";\n    let rows = text_lines(text);\n    0\n}\n",
        "SPX-T203",
    );
    assert!(
        help(&refusal).contains("write `string_lines(text)`"),
        "{refusal}"
    );
    assert!(!help(&refusal).contains("did you mean"), "{refusal}");
}

/// An owner that the parser knows as text is borrowed in place; the result of
/// a call is not.
#[test]
fn comparing_a_string_with_a_view_names_the_conversion() {
    let refusal = only(
        "module habit.equal;\n@id(\"habit.made\")\nfn made() -> string\n{\n    \"ab\"\n}\n@id(\"habit.same\")\nfn same(view: borrow str) -> bool\n{\n    made() == view\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n",
        "SPX-T207",
    );
    assert!(
        help(&refusal).contains("`string_from_str(view)`"),
        "{refusal}"
    );
    assert!(
        help(&refusal).contains("`string_as_str(name)`"),
        "{refusal}"
    );
}

/// `m.len()` on a map whose type the source spells is `map_len`.
#[test]
fn len_on_a_spelled_map_is_map_len() {
    let source = "module habit.maplen;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let mut counts: Map<string, i64> = map_new(4usize);\n    counts[\"a\"] = 1;\n    i64_from_usize(counts.len())\n}\n";
    let found = diagnostics(source);
    assert!(found.is_empty(), "{found:?}");
    let program = parse(source, Path::new("habit.spx")).unwrap();
    assert!(semaprax::format::canonical(&program).contains("map_len"));
}

/// The example of `SPX-T262` has the element type the list was written with.
#[test]
fn an_undeclared_list_of_text_shows_a_text_declaration() {
    let refusal = parse(
        "module habit.list;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let words = [\"level\", \"noon\"];\n    0\n}\n",
        Path::new("habit.spx"),
    )
    .unwrap_err();
    assert_eq!(refusal.code, "SPX-T262");
    assert!(
        help(&refusal).contains("`let items: Vec<string> = [\"a\", \"b\"];`"),
        "{refusal}"
    );
}

/// Every form the method table prints, written as the help prints it, in three
/// files that verify and run on the interpreter and natively (checked on the
/// merged binary, 2026-12-23). A form that stops verifying fails here before
/// a help line can recommend it.
#[test]
fn every_form_of_the_method_table_verifies_as_printed() {
    const VECTORS: &str = "module audit.vec;\n@id(\"audit.item\")\nrecord Item {\n    @id(\"audit.item.price\")\n    price: i64,\n    @id(\"audit.item.qty\")\n    qty: i64,\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let mut items: Vec<Item> = [Item { price: 2, qty: 1 }, Item { price: 9, qty: 2 }];\n    items = vec_sort_by<Item>(items, \"price:desc,qty:asc\");\n    let mut first = 0;\n    for item in items {\n        if first == 0 { first = item.price; }\n    }\n    let mut v: Vec<i64> = vec_with_capacity<i64>(8usize);\n    v = vec_push<i64>(v, 3);\n    v = vec_push<i64>(v, 1);\n    v = vec_sort<i64>(v);\n    let wanted = 3;\n    let mut found = false;\n    for x in v { if x == wanted { found = true; } }\n    let mut total = 0;\n    for i in 0usize..vec_len<i64>(v) { total += v[i]; }\n    if found { first + total } else { 0 }\n}\n";
    const MAPS: &str = "module audit.map;\n@id(\"audit.total\")\nfn total(m: borrow Map<string, i64>) -> i64\n{\n    let mut sum = 0;\n    for (k, v) in m { sum += v; }\n    sum\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let mut m: Map<string, i64> = map_new(8usize);\n    let mut sum = 0;\n    for (k, v) in m { sum += v; }\n    let key = \"a\";\n    let value = 4;\n    let fallback = 0;\n    let n = 2;\n    m[key] = value;\n    m = map_set(m, key, value);\n    m = map_add(m, key, n);\n    let has = map_has(m, key);\n    let got = m[key];\n    let other = map_get_or(m, \"zz\", fallback);\n    let mut i = 0usize;\n    let mut again = 0;\n    while i < map_len(m) {\n        let name = map_key_at(m, i);\n        again += map_value_at(m, i);\n        i += 1usize;\n    }\n    if has { got + other + again + sum + total(m) + i64_from_usize(map_len(m)) } else { 0 }\n}\n";
    const TEXT: &str = "module audit.text;\n@id(\"audit.same\")\nfn same(name: string, view: borrow str) -> bool\n{\n    string_as_str(name) == view\n}\n@id(\"audit.same_owned\")\nfn same_owned(name: string, view: borrow str) -> bool\n{\n    name == string_from_str(view)\n}\n@id(\"audit.early\")\nfn early(n: i64) -> i64\n{\n    if n > 0 {\n        return 42;\n    }\n    1\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let flags: Vec<bool> = [true, false];\n    let letters: Vec<char> = ['a', 'b'];\n    let items: Vec<string> = [\"a\", \"b\"];\n    let text = \"x,yy\\nzzz\";\n    let sep = \",\";\n    let mut parts = 0;\n    let split = string_split(text, sep);\n    for part in split { parts += string_len(part); }\n    let fields = string_split(text, \" \");\n    for field in fields { if string_len(field) > 0 { parts += string_len(field); } }\n    let rows = string_lines(text);\n    for row in rows { parts += string_len(row); }\n    let count = 2;\n    let width = 6;\n    let fill = \" \";\n    let fallback = 0;\n    parts += string_len(string_repeat(text, count));\n    parts += string_len(string_pad_left(text, width, fill)) + string_len(string_pad_right(text, width, fill));\n    parts += match string_to_i64(text) { Some(n) => n, None => fallback, };\n    parts += string_len(string_join(items, sep));\n    if same(\"k\", \"k\") && !same_owned(\"k\", \"q\") && flags[0] && letters[1] == 'b' {\n        parts + early(1) + i64_from_usize(vec_len<string>(items))\n    } else {\n        0\n    }\n}\n";
    // The forms this file adds need a program of their own.
    const LOOPS: &str = "module audit.loops;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let v: Vec<i64> = [3, 1];\n    let mut m: Map<string, i64> = map_new(8usize);\n    let key = \"a\";\n    m[key] = 2;\n    let mut n = 0;\n    for (i, x) in v.enumerate() { n += x * i64_from_usize(i); }\n    for x in v.rev() { n = n * 10 + x; }\n    for k in m.keys() { n += string_len(k); }\n    for x in m.values() { n += x; }\n    if m.contains_key(key) { n += 1; }\n    let got: Option<i64> = m.get(key);\n    if let Some(x) = got { n += x; }\n    m.remove(key);\n    let mut fresh: Map<string, i64> = map_new(8usize);\n    fresh[key] = n;\n    fresh[key]\n}\n";
    for source in [VECTORS, MAPS, TEXT, LOOPS] {
        let found = diagnostics(source);
        assert!(found.is_empty(), "{found:?}\n{source}");
    }
}

/// `return;` where a value is due reads as a value named `return`.
#[test]
fn a_return_without_its_value_names_the_form() {
    let refusal = only(
        "module habit.bare;\n@id(\"habit.f\")\nfn f(n: i64) -> i64\n{\n    if n > 0 {\n        return;\n    }\n    1\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    f(1)\n}\n",
        "SPX-T202",
    );
    assert!(help(&refusal).contains("`return 42;`"), "{refusal}");
}

/// A refused argument of `println` is the one row; the call is not also
/// reported as an unknown function.
#[test]
fn a_refused_println_argument_is_reported_once() {
    let found = diagnostics(
        "module habit.once;\npermit { process.stdout.write }\n@id(\"app.main\")\nfn main() -> i64\n    uses { process.stdout.write }\n{\n    println(\"n=\" + 5);\n    0\n}\n",
    );
    let codes: Vec<&str> = found.iter().map(|row| row.code).collect();
    assert_eq!(codes, ["SPX-T250"], "{found:?}");
}

/// An arity refusal shows the signature it was measured against.
#[test]
fn an_arity_refusal_shows_the_signature() {
    let builtin = only(
        "module habit.arity;\n@id(\"app.main\")\nfn main() -> i64\n{\n    let x = f64_from_i64(1, 2);\n    0\n}\n",
        "SPX-T204",
    );
    assert!(
        help(&builtin).contains("built-in f64_from_i64(value: i64) -> f64"),
        "{builtin}"
    );
    let declared = only(
        "module habit.arity;\n@id(\"habit.twice\")\nfn twice(n: i64) -> i64\n{\n    n * 2\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    twice(1, 2)\n}\n",
        "SPX-T204",
    );
    assert!(
        help(&declared).contains("function twice(n: i64) -> i64"),
        "{declared}"
    );
}

/// The record form the `struct` help prints carries its own `@id`, so the
/// form verifies without a warning.
#[test]
fn the_struct_help_form_is_clean() {
    let found = diagnostics(
        "module habit.clean;\n@id(\"a.point\") record Point { @id(\"a.point.x\") x: i64, }\n@id(\"app.main\")\nfn main() -> i64\n{\n    let p = Point { x: 3 };\n    p.x\n}\n",
    );
    assert!(found.is_empty(), "{found:?}");
}

/// The example of the `SPX-T258` help, as printed.
#[test]
fn the_aggregate_arm_help_example_verifies_as_printed() {
    let found = diagnostics(
        "module habit.arms;\n@id(\"a.make\")\nfn make(o: Option<i64>) -> Result<i64, string>\n{\n    let ok = match o { Some(_) => true, None => false, };\n    let n = match o { Some(n) => n, None => 0, };\n    if ok { Ok(n) } else { Err(\"bad\") }\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let o: Option<i64> = Some(4);\n    match make(o) { Ok(v) => v, Err(e) => 1, }\n}\n",
    );
    assert!(found.is_empty(), "{found:?}");
}

/// A vector or record parameter written without a mode names both modes; a
/// declared `resource` keeps the one form.
#[test]
fn a_data_parameter_without_a_mode_names_both_modes() {
    let vector = only(
        "module habit.modes;\n@id(\"a.total\")\nfn total(xs: Vec<i64>) -> i64\n{\n    let mut t = 0;\n    for x in xs { t += x; }\n    t\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let xs: Vec<i64> = [1, 2, 3];\n    total(xs) + total(xs)\n}\n",
        "SPX-O001",
    );
    assert_eq!(
        vector.help.as_deref(),
        Some(
            "write `xs: borrow Vec<i64>` when `total` only reads it, so the caller keeps it and may pass it again, or `xs: own Vec<i64>` when `total` takes it or moves a part out of it; the call stays the same"
        )
    );
    let written = diagnostics(
        "module habit.modes;\n@id(\"a.total\")\nfn total(xs: borrow Vec<i64>) -> i64\n{\n    let mut t = 0;\n    for x in xs { t += x; }\n    t\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    let xs: Vec<i64> = [1, 2, 3];\n    total(xs) + total(xs)\n}\n",
    );
    assert!(written.is_empty(), "{written:?}");
}
