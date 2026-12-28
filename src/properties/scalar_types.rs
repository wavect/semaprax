//! Scalar type projection shared by the property analyzer.
use super::*;

pub(super) fn scalar_type_text(ty: &Type) -> &'static str {
    match ty {
        Type::Never => unreachable!("compiler-only completion marker is not an admitted property scalar"),
        Type::I64 => "i64",
        Type::I32 => "i32",
        Type::U8 => "u8",
        Type::Char => "char",
        Type::F32 => "f32",
        Type::F64 => "f64",
        Type::Bool => "bool",
        Type::U32 | Type::Usize
        | Type::String
        | Type::Str
        | Type::SliceU8 | Type::StringMap
        | Type::ArrayU8(_)
        | Type::Bytes
        | Type::OnceFunction
        | Type::OnceFunctionI64
        | Type::OnceFunctionI64Pair
        | Type::MutFunctionI64
        | Type::Function { .. }
        | Type::Named { .. } => unreachable!(
            "scalar_type_text called for unsupported type `{:?}`; admitted scalars are the seven primitive Copy types",
            ty
        ),
    }
}

/// The widened direct scalar boundary: exactly the primitive Copy-scalar
/// types the interpreter engine evaluates; strings, records, variants, and
/// generics stay outside the profile.
pub(super) fn is_admitted_scalar(ty: &Type) -> bool {
    matches!(
        ty,
        Type::I64 | Type::I32 | Type::U8 | Type::F32 | Type::F64 | Type::Char | Type::Bool
    )
}

#[test]
fn staged_u32_signatures_never_enter_the_property_sampler() {
    let program = crate::parse(
        r#"module p;
        @id("p.arg") fn arg(word: u32) -> bool { word == 0u32 }
        @id("p.out") fn output() -> u32 { 1u32 }
        @id("main") fn main() -> i64 { 0 }"#,
        "property-width.spx",
    )
    .unwrap();
    let mut analyzer = Analyzer::new(&program);
    assert_eq!(
        analyzer.admit(&program.functions[0]),
        Some(REASON_UNSUPPORTED_PARAMETER_TYPE)
    );
    assert_eq!(
        analyzer.admit(&program.functions[1]),
        Some(REASON_UNSUPPORTED_RESULT_TYPE)
    );
    assert_eq!(analyzer.admit(&program.functions[2]), None);
}
