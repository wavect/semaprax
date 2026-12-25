//! `println(text)`: parse-level spelling of one `stdout_write`.

use crate::backend_tools::command_available;
use std::path::Path;

use semaprax::{format, graph, parse, verify};

const PRINT: &str = r#"module test.println;

permit { process.args.read, process.stdout.write }

@id("print.show")
fn show(text: string, view: borrow str) -> i64
    uses { process.stdout.write }
{
    if string_len(text) == 0 {
        println(view);
    } else {
        println(text);
    }
    string_len(text)
}

@id("main")
fn main() -> i64
    uses { process.stdout.write }
{
    let name = "é";
    let view = string_as_str(name);
    show("n=" + string_from_i64(4), view)
}
"#;

fn program(source: &str) -> semaprax::ast::Program {
    parse(source, Path::new("println.spx")).unwrap()
}

fn main_with(permits: &str, statements: &str) -> String {
    format!("module test.p;\npermit {{ {permits} }}\n@id(\"main\")\nfn main() -> i64\n    uses {{ {permits} }}\n{{\n{statements}\n}}\n")
}

fn errors(source: &str) -> Vec<semaprax::diagnostic::Diagnostic> {
    verify::verify(&program(source))
        .into_iter()
        .filter(|item| item.severity.is_error())
        .collect()
}

#[test]
fn println_is_the_explicit_write() {
    let short = program(PRINT);
    assert!(errors(PRINT).is_empty(), "{:?}", errors(PRINT));
    let canonical = format::canonical(&short);
    assert!(!canonical.contains("println("), "{canonical}");
    for explicit in [
        "string_concat(string_from_str(string_as_str(text)), \"\\n\")",
        "string_concat(string_from_str(view), \"\\n\")",
        "stdout_write(str_as_bytes(",
        "uses { process.stdout.write }",
    ] {
        assert!(canonical.contains(explicit), "{explicit}\n{canonical}");
    }
    let explicit = program(&canonical);
    assert_eq!(format::canonical(&explicit), canonical);
    assert_eq!(
        graph::to_json(&short).unwrap(),
        graph::to_json(&explicit).unwrap()
    );
}

/// A file with a permit exits with `main`'s value and does not print it.
#[test]
fn println_prints_the_same_bytes_on_the_interpreter_and_native_c() {
    let run = |source: &str, native| {
        let output = crate::probes::run_cli(source, "println", native);
        (
            output.status.code(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };
    let only_stdout = main_with(
        "process.stdout.write",
        "    println(\"n=\" + \"4\");\n    0",
    );
    for native in [false, true] {
        if !native || command_available("clang") {
            let (code, stdout, stderr) = run(&only_stdout, native);
            assert_eq!((code, stdout.as_str()), (Some(0), "n=4\n"), "{stderr}");
            let (code, stdout, stderr) = run(PRINT, native);
            assert_eq!((code, stdout.as_str()), (Some(3), "n=4\n"), "{stderr}");
        }
    }
    let command = |statements: &str| {
        main_with(
            "process.args.read, process.stdout.write",
            &format!("    let count = args_len();\n{statements}"),
        )
    };
    for (statements, expected) in [
        ("    println(\"literal é\");\n    0", "literal é\n"),
        ("    println(str\"static\");\n    0", "static\n"),
        ("    println(\"\");\n    0", "\n"),
        ("    println(string_from_usize(count) + \"!\");\n    0", "0!\n"),
        ("    println(string_format(\"id={}\", 3));\n    0", "id=3\n"),
        ("    let text = \"kept\";\n    println(text);\n    string_len(text) - 4", "kept\n"),
        ("    let mut out = \"\";\n    for i in 0..3 { out += string_from_i64(i); }\n    println(out);\n    0", "012\n"),
        ("    let names: Vec<string> = vec_of<string>(\"a\", \"b\");\n    println(vec_str_at(names, 1usize));\n    0", "b\n"),
        ("    let text = \"four\";\n    let written = println(text);\n    if written == 5usize { 0 } else { 1 }", "four\n"),
    ] {
        let source = command(statements);
        for native in [false, true] {
            if native && !command_available("clang") {
                continue;
            }
            let (code, stdout, stderr) = run(&source, native);
            assert_eq!(
                (code, stdout.as_str()),
                (Some(0), expected),
                "native={native}\n{statements}\n{stderr}"
            );
        }
    }
}

/// Core Wasm packages refuse the short form exactly as the explicit one.
#[test]
fn println_is_refused_by_core_wasm_like_the_explicit_write() {
    let short = program(PRINT);
    let explicit = program(&format::canonical(&short));
    let code = |program| {
        semaprax::wasm::emit_module(program)
            .map(|_| ())
            .unwrap_err()
            .code
    };
    assert_eq!(code(&short), code(&explicit));
}

/// A file that prints may leave the output effect out (#3029): the parser
/// writes it into `uses` and `permit`, extending a set that already exists,
/// and canonical text shows it. Any other effect stays declared by hand.
#[test]
fn println_without_authority_gains_the_declared_lines() {
    let bare =
        "module test.p;\n@id(\"main\")\nfn main() -> i64\n{\n    println(\"hi\");\n    0\n}\n";
    assert_eq!(errors(bare).len(), 0, "{:?}", errors(bare));
    let written = format::canonical(&program(bare));
    assert!(
        written.contains("permit { process.stdout.write }"),
        "{written}"
    );
    assert!(
        written.contains("    uses { process.stdout.write }\n"),
        "{written}"
    );
    assert_eq!(format::canonical(&program(&written)), written);
    let other = main_with(
        "process.args.read",
        "    let count = args_len();\n    println(\"hi\");\n    0",
    );
    assert_eq!(errors(&other).len(), 0, "{:?}", errors(&other));
    let written = format::canonical(&program(&other));
    assert!(
        written.contains("permit { process.args.read, process.stdout.write }")
            && written.contains("uses { process.args.read, process.stdout.write }"),
        "{written}"
    );
    let unread = "module test.p;\n@id(\"main\")\nfn main() -> i64\n{\n    let count = args_len();\n    println(\"hi\");\n    0\n}\n";
    let found = errors(unread);
    assert!(!found.is_empty(), "{unread}");
    for refusal in &found {
        assert_eq!(refusal.code, "SPX-E102", "{found:?}");
        assert!(refusal.message.contains("`process.args.read`"), "{found:?}");
    }
}

#[test]
fn println_stays_closed_for_other_types_and_repeated_writes() {
    for statements in ["    println();\n    0", "    println(\"a\", \"b\");\n    0"] {
        let found = errors(&main_with("process.stdout.write", statements));
        assert_eq!(found[0].code, "SPX-T203", "{statements}: {found:?}");
        let help = found[0].help.as_deref().unwrap();
        assert!(help.contains("println(\"{} of {}\", a, b);"), "{help}");
    }
    // A program whose `main` prints may repeat (`printing_programs`); a file
    // without such a `main` keeps one write per path.
    let twice = "module test.p;\npermit { process.stdout.write }\n@id(\"p.two\")\nfn two() -> i64\n    uses { process.stdout.write }\n{\n    println(\"a\");\n    println(\"b\");\n    0\n}\n@id(\"main\")\nfn main() -> i64\n{\n    0\n}\n";
    let found = errors(twice);
    assert_eq!(found[0].code, "SPX-T269", "{found:?}");
    let help = found[0].help.as_deref().unwrap();
    assert!(help.contains("println(first + \"\\n\" + second)"), "{help}");
}

/// A value that is no text prints as in a template (#3044).
#[test]
fn a_line_prints_one_value_of_any_printed_type() {
    let source = main_with(
        "process.stdout.write",
        "    let n = 5;\n    let x = 2.5;\n    let c = '7';\n    let v = [3, 1];\n    let s = \"ab\";\n    println(n);\n    println(n > 3);\n    println(n as f64);\n    println(x);\n    println(x * 2.0);\n    println(c);\n    println(c.is_digit());\n    println(v.len());\n    println(v[1]);\n    println(s.starts_with(\"a\"));\n    print(n);\n    print('|');\n    println(-n);\n    println(s);\n    println(7);\n    0",
    );
    super::printing_web::default_prints(
        &source,
        0,
        "5\ntrue\n5.0\n2.5\n5.0\n7\ntrue\n2\n1\ntrue\n5|-5\nab\n7\n",
    );
    // A value that `{}` refuses keeps that one refusal.
    let list = main_with(
        "process.stdout.write",
        "    let v: Vec<u8> = vec_of<u8>(1u8);\n    println(v);\n    0",
    );
    let found = errors(&list);
    assert_eq!(found.len(), 1, "{found:?}");
    assert!(found[0].message.contains("string_format"), "{found:?}");
}

#[test]
fn a_declared_println_keeps_its_meaning() {
    let own = "module test.p;\n@id(\"println\")\nfn println(text: string) -> i64\n{\n    string_len(text)\n}\n@id(\"main\")\nfn main() -> i64\n{\n    println(\"abc\") - 3\n}\n";
    assert!(errors(own).is_empty(), "{:?}", errors(own));
    assert!(format::canonical(&program(own)).contains("println(\"abc\") - 3"));
}

/// A template with values is a line of `string_format` (#3036).
const TEMPLATE: &str = r#"module test.template;

@id("sale")
record Sale {
    @id("sale.item")
    item: string,
    @id("sale.count")
    count: i64,
}

@id("main")
fn main() -> i64
{
    let sale = Sale { item: "tea", count: 3 };
    let name = "ab";
    let x = 1.5;
    let parts = ["u", "v"];
    println("{} {:>4} {:.2} {{}}", name, sale.count, x);
    println("{}|{}", sale.item, parts.len());
    print("{} {} ", parts[0], name);
    println("{}", if sale.count > 2 { "many" } else { "few" });
    println("{} is text");
    for c in "é" {
        println("{}|{:>3}|", c, c);
    }
    eprint("{}: ", name);
    eprintln("{} of {}", sale.count, 7);
    println(name);
    0
}
"#;

#[test]
fn a_line_takes_a_template_and_values() {
    assert!(errors(TEMPLATE).is_empty(), "{:?}", errors(TEMPLATE));
    let copy = "string_from_str(string_as_str(name))";
    let written = TEMPLATE
        .replace(
            "println(\"{} {:>4} {:.2} {{}}\", name, sale.count, x)",
            &format!("println(string_format(\"{{}} {{:>4}} {{:.2}} {{{{}}}}\", {copy}, sale.count, x))"),
        )
        .replace(
            "println(\"{}|{}\", sale.item, parts.len())",
            "println(string_format(\"{}|{}\", { let _v = string_as_str(sale.item); string_from_str(_v) }, parts.len()))",
        )
        .replace(
            "print(\"{} {} \", parts[0], name)",
            &format!("print(string_format(\"{{}} {{}} \", parts[0], {copy}))"),
        )
        .replace(
            "println(\"{}\", if sale.count > 2 { \"many\" } else { \"few\" })",
            "println(string_format(\"{}\", if sale.count > 2 { \"many\" } else { \"few\" }))",
        )
        .replace(
            "println(\"{}|{:>3}|\", c, c)",
            "println(string_format(\"{}|{:>3}|\", string_from_char(c), string_from_char(c)))",
        )
        .replace(
            "eprint(\"{}: \", name)",
            &format!("eprint(string_format(\"{{}}: \", {copy}))"),
        )
        .replace(
            "eprintln(\"{} of {}\", sale.count, 7)",
            "eprintln(string_format(\"{} of {}\", sale.count, 7))",
        );
    assert_eq!(written.matches("string_format(").count(), 7, "{written}");
    let text = format::canonical(&program(TEMPLATE));
    assert_eq!(format::canonical(&program(&text)), text);
    for native in [false, true] {
        if native && !crate::backend_tools::command_available("clang") {
            continue;
        }
        for source in [TEMPLATE, written.as_str(), text.as_str()] {
            let output = crate::probes::run_cli(source, "template", native);
            assert_eq!(output.status.code(), Some(0), "{output:?}");
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                "ab    3 1.50 {}\ntea|2\nu ab many\n{} is text\né|  é|\nab\n"
            );
            assert_eq!(String::from_utf8_lossy(&output.stderr), "ab: 3 of 7\n");
        }
    }
    // The template is a literal with a field, and its values are counted.
    for (statement, code) in [
        ("println(name, 1);", "SPX-T203"),
        ("println(\"total:\", 1);", "SPX-T203"),
        ("println(\"{} {}\", 1);", "SPX-T204"),
    ] {
        let body = format!("    let name = \"ab\";\n    {statement}\n    0");
        let found = errors(&main_with("process.stdout.write", &body));
        assert_eq!(found[0].code, code, "{statement}: {found:?}");
    }
}

/// Each kind of field in a line whose file writes no `string_format`: a value
/// brings in the provided functions that its field means.
#[test]
fn a_template_brings_in_what_its_fields_mean() {
    for (call, value, expected) in [
        ("println", "\"[{:.2}]\", x / 3.0", "[-0.42]\n"),
        ("println", "\"[{:.0}]\", x", "[-1]\n"),
        ("println", "\"[{}]\", x", "[-1.25]\n"),
        ("println", "\"[{:>6}]\", n", "[    42]\n"),
        ("println", "\"[{:<6}]\", word", "[ab    ]\n"),
        ("println", "\"[{:<8.1}]\", y", "[2.5     ]\n"),
        ("println", "\"[{:>8.1}]\", y", "[     2.5]\n"),
        ("println", "\"[{:06}]\", n", "[000042]\n"),
        ("println", "\"[{:07.2}]\", x", "[-001.25]\n"),
        ("print", "\"[{:.2}]\", y", "[2.50]"),
        ("eprintln", "\"[{:.2}]\", y", ""),
        ("eprint", "\"[{:.2}]\", y", ""),
    ] {
        let body = format!(
            "    let x = -1.25;\n    let y = 2.5;\n    let n = 42;\n    let word = \"ab\";\n    \
             {call}({value});\n    0"
        );
        let source = main_with("process.stderr.write, process.stdout.write", &body);
        assert!(!source.contains("string_format"), "{source}");
        assert!(
            errors(&source).is_empty(),
            "{:?}\n{source}",
            errors(&source)
        );
        let text = format::canonical(&program(&source));
        assert_eq!(format::canonical(&program(&text)), text);
        for native in [false, true] {
            if native && !crate::backend_tools::command_available("clang") {
                continue;
            }
            let output = crate::probes::run_cli(&source, "field", native);
            assert_eq!(output.status.code(), Some(0), "{output:?}");
            assert_eq!(
                String::from_utf8_lossy(&output.stdout),
                expected,
                "{source}"
            );
        }
    }
}
