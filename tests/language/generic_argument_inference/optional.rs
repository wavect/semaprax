//! Expected result types for bounded generic Option constructors.
use super::checked;

const SOURCE: &str = r#"module infer.optional;
@id("infer.none") fn none<T>() -> Option<T> { Option<T>::None {} }
@id("infer.some") fn some<T>(v: T) -> Option<T> { Option<T>::Some { value: v } }
@id("infer.empty_bool") fn empty_bool() -> Option<bool> { none() }
@id("infer.empty_int") fn empty_int() -> Option<i64> { none() }
@id("infer.present_bool") fn present_bool() -> Option<bool> { some(true) }
@id("infer.present_int") fn present_int() -> Option<i64> { some(7) }
@id("app.main") fn main() -> i64 {
    let a: Option<bool> = none();
    let b: Option<i64> = none();
    let c: Option<bool> = some(true);
    let d: Option<i64> = some(7);
    let x = match a { Some(v) => v, None => true, };
    let y = match b { Some(v) => v, None => 35, };
    let z = match c { Some(v) => v, None => false, };
    let n = match d { Some(v) => v, None => 0, };
    if x && z { y + n } else { 0 }
}
"#;

#[test]
fn expected_option_result_matches_explicit_instances() {
    let explicit = SOURCE
        .replace(
            "-> Option<bool> { none() }",
            "-> Option<bool> { none<bool>() }",
        )
        .replace(
            "-> Option<i64> { none() }",
            "-> Option<i64> { none<i64>() }",
        )
        .replace(
            "-> Option<bool> { some(true) }",
            "-> Option<bool> { some<bool>(true) }",
        )
        .replace(
            "-> Option<i64> { some(7) }",
            "-> Option<i64> { some<i64>(7) }",
        )
        .replace("Option<bool> = none()", "Option<bool> = none<bool>()")
        .replace("Option<i64> = none()", "Option<i64> = none<i64>()")
        .replace(
            "Option<bool> = some(true)",
            "Option<bool> = some<bool>(true)",
        )
        .replace("Option<i64> = some(7)", "Option<i64> = some<i64>(7)");
    assert_ne!(SOURCE, explicit);
    let inferred = checked(SOURCE);
    let explicit = checked(&explicit);
    assert_eq!(inferred.function_instances, explicit.function_instances);
    assert_eq!(inferred.functions.len(), explicit.functions.len());
}

#[test]
fn expected_option_does_not_infer_unsupported_owned_payload() {
    let source = r#"module infer.optional_owned;
@id("infer.none") fn none<T>() -> Option<T> { Option<T>::None {} }
@id("app.main") fn main() -> i64 { let value: Option<string> = none(); 0 }
"#;
    assert!(semaprax::check(source, "optional-owned.spx").is_err());
}

#[test]
fn option_factories_reject_forged_constructor_evidence() {
    use semaprax::hir::{self, OwnershipMode, ResolvedExprKind, ResolvedType};
    let verified = checked(SOURCE);
    assert_eq!(verified.function_instances.len(), 4);
    for change in 0..5 {
        let mut forged = verified.clone();
        let template = forged
            .function_templates
            .iter_mut()
            .find(|f| f.id.as_str() == "infer.some")
            .unwrap();
        let ResolvedExprKind::Block { tail, .. } = &mut template.body.kind else {
            panic!("factory body")
        };
        let ResolvedExprKind::ConstructVariant {
            case,
            fields,
            variant,
        } = &mut tail.kind
        else {
            panic!("Some")
        };
        match change {
            0 => *case = variant.clone(),
            1 => fields[0].field = case.clone(),
            2 => fields.clear(),
            3 => tail.ownership = OwnershipMode::Own,
            _ => {
                fields[0].value.ty = ResolvedType::TypeParameter {
                    owner: variant.clone(),
                    index: 0,
                }
            }
        }
        assert!(hir::validate(&forged).is_err(), "forgery {change}");
    }
}
