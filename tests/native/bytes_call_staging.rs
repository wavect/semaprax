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

#[test]
fn copy_variant_owned_match_is_rejected_before_cleanup_lowering() {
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
    let errors = semaprax::check(source, "closed-variant-match.spx").unwrap_err();
    assert_eq!(errors.len(), 2);
    assert!(errors.iter().all(|error| {
        error.code == "SPX-T258"
            && error.message
                == "a `match` or `if let` arm yields a scalar, a `string`, or a Copy record or variant, not a value that owns other data"
    }));
}

#[test]
fn scalar_owned_match_is_rejected_before_cleanup_replay() {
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
        let errors = semaprax::check(&source, "closed-scalar-match.spx").unwrap_err();
        assert_eq!(errors.len(), 2);
        assert!(errors.iter().all(|error| {
            error.code == "SPX-T258"
                && error.message
                    == "a `match` or `if let` arm yields a scalar, a `string`, or a Copy record or variant, not a value that owns other data"
        }));
    }
}
