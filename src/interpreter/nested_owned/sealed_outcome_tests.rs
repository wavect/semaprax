//! A record with an owning outcome is an owned carrier of the evaluator.
use super::*;
use crate::cleanup_plan::sealed_outcome_fixture::{function, moves, nominal, option, result};
use crate::hir::{ResolvedExprKind, ResolvedMatchMode};

#[test]
fn an_outcome_field_owns_and_is_bound_by_a_move_only() {
    for note in [
        option(ResolvedType::String),
        result(ResolvedType::String, ResolvedType::I64),
        result(ResolvedType::Bytes, ResolvedType::Bytes),
    ] {
        let program = moves(&note);
        let row = nominal("row", Vec::new());
        assert!(is_admitted_owned_byte_record(&program.declarations, &row));
        let ResolvedExprKind::Block { tail, .. } = &function(&program, "open").body.kind else {
            panic!("the body is a block");
        };
        let ResolvedExprKind::Match { arms, .. } = &tail.kind else {
            panic!("the body ends in a match");
        };
        for (mode, admitted) in [
            (ResolvedMatchMode::Own, true),
            (ResolvedMatchMode::Borrow, false),
            (ResolvedMatchMode::Value, false),
        ] {
            assert_eq!(
                record_pattern_is_admitted(&program.declarations, mode, &row, &arms[0].pattern),
                admitted
            );
        }
    }
}
