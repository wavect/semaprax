//! The pre-mutation graph fixture shared by language and projection tests.
//! Each caller also checks the schema or feature-specific omissions it owns.
pub(crate) const SOURCE: &str = r#"
module test.mutation_plain;

@id("plain.stable")
fn stable() -> i64 {
    let total = 1;
    let frozen = 3;
    total + frozen
}

@id("main")
fn main() -> i64 { 0 }
"#;

#[track_caller]
pub(crate) fn assert_pinned(json: &str) {
    assert_eq!(
        crate::report_support::sha256_hex(json.as_bytes()),
        "sha256:6fe42635e96022507876aabd25acfe06f28521aba50132a5dc16b5070c45cfa7"
    );
}
