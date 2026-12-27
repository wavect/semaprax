//! Cached scalar words carry no authority to alter type, operator or failure routing.
use crate::ast::BinaryOp;
use crate::cleanup_plan::{CheckedOperation, StatusCase, StatusProducer};
use crate::hir::{self, OwnershipMode, ResolvedExprKind as E, ResolvedProgram, ResolvedType as T};

const SOURCE: &str = r#"module test.unsigned_word;
@id("words.bump") fn bump(n: u32) -> u32
    requires n < 4294967295u32
    ensures result > n
{ n + 1u32 }
@id("app.main") fn main() -> i64 {
    let high: u32 = bump(4294967294u32);
    if high == 4294967295u32 && high >= 2147483648u32 && high != 0u32 { 42 } else { 0 }
}
"#;

fn program() -> ResolvedProgram {
    let ast = crate::check(SOURCE, "words.spx").unwrap();
    let canonical = crate::format::canonical(&ast);
    let parsed = crate::check(&canonical, "words.spx").unwrap();
    let bytes = crate::cache_codec::encode(&parsed).unwrap();
    let parsed: crate::ast::Program = crate::cache_codec::decode(&bytes).unwrap();
    assert_eq!(crate::format::canonical(&parsed), canonical);
    hir::resolve(&parsed).unwrap()
}

fn cached(program: &ResolvedProgram) -> ResolvedProgram {
    let bytes = crate::cache_codec::encode(program).unwrap();
    crate::cache_codec::decode(&bytes).unwrap()
}

fn bump(program: &mut ResolvedProgram) -> &mut hir::ResolvedFunction {
    program
        .functions
        .iter_mut()
        .find(|f| f.name == "bump")
        .unwrap()
}

#[test]
fn cached_unsigned_word_keeps_copy_and_checked_add_status() {
    let mut restored = cached(&program());
    hir::validate(&restored).unwrap();
    crate::cleanup_plan::validate_program(&restored).unwrap();
    assert_eq!(T::U32.identity_key(), "u32");
    let flags = restored.declarations.type_flags(&T::U32).unwrap();
    assert!(flags.copy && flags.sized && !flags.needs_drop && !flags.contains_resource);
    let f = bump(&mut restored);
    assert_eq!(f.params[0].ownership, OwnershipMode::Value);
    assert_eq!(f.return_type, T::U32);
    let E::Block { tail, .. } = &f.body.kind else {
        panic!()
    };
    let E::Binary {
        op: BinaryOp::Add,
        left,
        right,
    } = &tail.kind
    else {
        panic!()
    };
    for word in [tail, left, right] {
        assert_eq!(word.ty, T::U32);
        assert_eq!(word.ownership, OwnershipMode::Value);
    }
    assert!(matches!(right.kind, E::Uint32(1)));
    assert!(f.cleanup_plan.status_sources.iter().any(|source| {
        source.id.expression == tail.id
            && matches!(
                &source.producer,
                StatusProducer::CheckedArithmetic {
                    operation: CheckedOperation::Add, normalized_cases
                } if normalized_cases.as_slice() == [StatusCase::AddOverflow]
            )
    }));
    f.cleanup_plan
        .status_sources
        .retain(|source| source.id.expression != tail.id);
    assert!(crate::cleanup_plan::validate_program(&cached(&restored)).is_err());
}

#[test]
fn cached_unsigned_word_rejects_forged_operations_types_and_ownership() {
    let original = program();
    for change in 0..10 {
        let mut forged = cached(&original);
        let f = bump(&mut forged);
        let E::Block { tail, .. } = &mut f.body.kind else {
            panic!()
        };
        let E::Binary { op, right, .. } = &mut tail.kind else {
            panic!()
        };
        match change {
            0 => *op = BinaryOp::Sub,
            1 => *op = BinaryOp::Mul,
            2 => *op = BinaryOp::Div,
            3 => *op = BinaryOp::Rem,
            4 => *op = BinaryOp::And,
            5 => right.kind = E::Int32(1),
            6 => {
                right.kind = E::Usize(1);
                right.ty = T::Usize;
            }
            7 => right.ownership = OwnershipMode::Own,
            8 => tail.ty = T::I32,
            _ => f.params[0].ownership = OwnershipMode::Borrow,
        }
        let error = hir::validate(&cached(&forged)).unwrap_err();
        assert_eq!(error.code, "SPX-H006", "mutation {change}: {error:?}");
    }
}
