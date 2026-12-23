//! A binding may name the `Option<u8>` that `byte_get` and `str_byte_at`
//! return, and construct or pass one itself.

use std::path::Path;

use semaprax::{format, parse, verify};

use crate::backend_tools::command_available;

const ANNOTATED: &str = r#"module app.byteopt;

@id("app.main")
fn main() -> i64
{
    let data = [7u8];
    let view = array_as_slice(data);
    let first: Option<u8> = byte_get(view, 0usize);
    let text = str"a";
    let letter: Option<u8> = str_byte_at(text, 0usize);
    let a = match first { Option::Some { value: v } => i64_from_u8(v), Option::None {} => 0, };
    let b = match letter { Option::Some { value: v } => i64_from_u8(v), Option::None {} => 0, };
    a * 1000 + b
}
"#;

#[test]
fn an_annotated_byte_option_runs_like_an_inferred_one() {
    let program = parse(ANNOTATED, Path::new("byteopt.spx")).unwrap();
    let diagnostics = verify::verify(&program);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let canonical = format::canonical(&program);
    assert_eq!(canonical, ANNOTATED);
    for native in [false, true] {
        if native && !command_available("clang") {
            continue;
        }
        let output = crate::probes::run_cli(ANNOTATED, "byteopt", native);
        assert!(output.status.success(), "native={native}: {output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "7097");
    }
}

#[test]
fn other_carriers_of_a_byte_option_stay_refused() {
    let main = |statements: &str| {
        format!("module app.byteopt;\n@id(\"app.main\")\nfn main() -> i64\n{{\n    {statements}\n    0\n}}\n")
    };
    for (source, code) in [
        (main("let a: Option<u8> = Some(1);"), "SPX-T215"),
        (main("let a: Option<Option<u8>> = None;"), "SPX-T223"),
        (
            main("let text = str\"a\";\n    let a: Option<usize> = str_byte_at(text, 0usize);"),
            "SPX-T232",
        ),
        (
            "module app.byteopt;\n@id(\"app.f\")\nfn f(o: Option<Option<u8>>) -> i64\n{\n    0\n}\n@id(\"app.main\")\nfn main() -> i64\n{\n    0\n}\n"
                .to_owned(),
            "SPX-T223",
        ),
    ] {
        let program = parse(&source, Path::new("byteopt.spx")).unwrap();
        let diagnostics = verify::verify(&program);
        assert!(
            diagnostics.iter().any(|item| item.code == code),
            "{code}: {diagnostics:?}\n{source}"
        );
    }
}

#[test]
fn an_authored_byte_option_runs_like_a_received_one() {
    let source = r#"module app.byteopt;

@id("app.read")
fn read(byte: Option<u8>) -> i64
{
    match byte { Option::Some { value: v } => i64_from_u8(v), Option::None {} => 1000, }
}

@id("app.main")
fn main() -> i64
{
    let text = str"a";
    let some: Option<u8> = Some(5u8);
    let none: Option<u8> = None;
    read(some) + read(none) + read(str_byte_at(text, 0usize))
}
"#;
    for native in [false, true] {
        if native && !command_available("clang") {
            continue;
        }
        let output = crate::probes::run_cli(source, "byteopt-authored", native);
        assert!(output.status.success(), "native={native}: {output:?}");
        assert_eq!(String::from_utf8_lossy(&output.stdout).trim(), "1102");
    }
}
