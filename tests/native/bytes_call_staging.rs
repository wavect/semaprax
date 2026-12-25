//! Real v8 standalone provider argument-staging allocation evidence.
//! Process waits/captures follow the existing physical String fixture: they
//! are NOT intrinsically bounded. Run under the reviewed restricted container
//! with an external process-group deadline and memory quota. Retain all files;
//! direct-child completion grants no recursive descendant cleanup authority.
use crate::physical;
use std::fs;

#[path = "../native_bytes_call_staging_v1/subject.rs"]
mod subject;

fn run(sanitized: bool) {
    let provider = subject::provider();
    let root = physical::reserve("bytes-call-staging");
    let root = root.canonicalize().unwrap();
    eprintln!("retained Bytes staging evidence: {}", root.display());
    let source = root.join("probe.c");
    fs::write(
        &source,
        format!(
            "{}\n{}\n{}\n{}",
            include_str!("../support/native_fixture_stdio.c"),
            include_str!("../native_owned_utf8_settlement_v1/allocations.c"),
            provider,
            include_str!("../native_bytes_call_staging_v1/probe.c"),
        ),
    )
    .unwrap();
    physical::run(
        &root,
        "probe",
        sanitized,
        &[],
        b"native-bytes-call-staging-settled\n",
    );
}

#[test]
fn bytes_call_arguments_settle_once_at_o0_and_o2() {
    run(false);
}

#[test]
#[ignore = "requires explicitly provisioned Clang ASan/UBSan runtime and external process bounds"]
fn provisioned_bytes_call_arguments_asan_ubsan() {
    run(true);
}

/// These two shapes were `SPX-T258` until a by-value arm could yield one owner
/// handle; they are the positive cases now.
#[test]
fn copy_variant_match_yields_bytes_from_its_arms() {
    let source = r#"module native.closed_variant_match;
@id("closed.main") fn main() -> i64 { 0 }
@id("closed.value") fn value(input: borrow Slice<u8>, branch: bool) -> Bytes {
    let choice = if branch { Option<i64>::Some { value: 7 } } else { Option<i64>::None {} };
    match choice {
        Option::Some { value: number } => bytes_copy(input),
        Option::None {} => bytes_copy(input),
    }
}
"#;
    let program = semaprax::check(source, "closed-variant-match.spx").unwrap();
    semaprax::hir::resolve(&program).unwrap();
    semaprax::codegen::emit_c(&program).unwrap();
}

#[test]
fn scalar_match_yields_bytes_from_its_arms() {
    for arms in [
        "0 => bytes_copy(input), _ => bytes_copy(input),",
        "0 => bytes, _ => bytes,",
    ] {
        let binding = if arms.contains("=> bytes,") {
            "let bytes = bytes_copy(input);"
        } else {
            ""
        };
        let source = format!(
            "module native.closed_scalar_match;\n\
             @id(\"closed.main\") fn main() -> i64 {{ 0 }}\n\
             @id(\"closed.value\") fn value(input: borrow Slice<u8>, branch: i64) -> Bytes {{\n\
             {binding} match branch {{ {arms} }}\n}}\n"
        );
        let program = semaprax::check(&source, "closed-scalar-match.spx").unwrap();
        semaprax::hir::resolve(&program).unwrap();
        semaprax::codegen::emit_c(&program).unwrap();
    }
}
