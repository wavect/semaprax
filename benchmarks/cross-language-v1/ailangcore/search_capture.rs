//! Capture production search helpers using the compiled library of one checkout.
use semaprax::{check, codegen, wasm};
use std::fs;

fn fixture(file: &str) -> &str {
    file.split_once("const SOURCE: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0
}

fn main() {
    let source = fixture(include_str!(
        "../../../tests/language/string_operand_reads.rs"
    ));
    let program = check(source, "operand-reads.spx").unwrap();
    fs::write("native.c", codegen::emit_c(&program).unwrap()).unwrap();

    let source = fixture(include_str!("../../../tests/owned_data/static_utf8.rs"));
    let program = check(source, "static.spx").unwrap();
    fs::write("packed.wasm", wasm::emit_module(&program).unwrap()).unwrap();

    let program = check(
        r#"module search;
@id("app.main") fn main() -> i64 {
    let value = "éè";
    if string_contains(value, "è") { string_find(value, "è", 0) } else { -1 }
}
"#,
        "search.spx",
    )
    .unwrap();
    let module = wasm::internal_strings::emit_text_toolkit_module(
        &program,
        &["app.main".into()],
        Default::default(),
    )
    .unwrap();
    fs::write("toolkit.wasm", module.wasm_bytes()).unwrap();
    fs::write("toolkit.mjs", module.runtime_source()).unwrap();
}
