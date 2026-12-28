//! What the control-flow oracle releases after a seal and an open.
use super::*;
use crate::cleanup::{BYTES_DROP_LIFECYCLE_ID, VARIANT_DROP_LIFECYCLE_ID};
use crate::cleanup_plan::sealed_outcome_fixture::{function, moves, option, result};
use crate::hir::{
    ResolvedExprKind, ResolvedMatchPattern, ResolvedRecordMatchFieldPattern, ValueId,
};

/// Runs `id` with the chosen case for the parameter and, if the function opens
/// the field again, for the binding. Counts the releases of one lifecycle.
fn releases(
    program: &ResolvedProgram,
    id: &str,
    case: &str,
    opened: Option<&str>,
) -> Result<[usize; 2], CleanupExecutionError> {
    let function = function(program, id);
    let decide = |scenario: &mut CleanupScenario, value: &ValueId, case: &str| {
        scenario.variant_cases.insert(
            ExpressionId::from_owned(value.as_str().to_owned()),
            DeclarationId::new(case),
        );
    };
    let mut scenario = CleanupScenario::new(case, Some(TraceResult::I64(1)));
    decide(&mut scenario, &function.params[1].id, case);
    if let Some(opened) = opened {
        let ResolvedExprKind::Block { tail, .. } = &function.body.kind else {
            panic!("the body is a block");
        };
        let ResolvedExprKind::Match { arms, .. } = &tail.kind else {
            panic!("the body ends in a match");
        };
        let ResolvedMatchPattern::Record { fields, .. } = &arms[0].pattern else {
            panic!("the arm destructures a record");
        };
        let ResolvedRecordMatchFieldPattern::Binding(note) = &fields[1].pattern else {
            panic!("the arm binds the field");
        };
        decide(&mut scenario, &note.id, opened);
    }
    let trace = Executor::new(program, function, scenario)?.run()?;
    Ok(
        [VARIANT_DROP_LIFECYCLE_ID, BYTES_DROP_LIFECYCLE_ID].map(|lifecycle| {
            trace
                .events
                .iter()
                .filter(|event| {
                    matches!(&event.event, TraceEventKind::FinalizeBegin { lifecycle_id, .. }
                        if lifecycle_id.as_str() == lifecycle)
                })
                .count()
        }),
    )
}

#[test]
fn each_case_is_released_once_as_a_field_or_as_a_payload() {
    let program = moves(&option(ResolvedType::Bytes));
    let (some, none) = (
        crate::prelude::OPTION_SOME_ID,
        crate::prelude::OPTION_NONE_ID,
    );
    // The field is one owner for every case.
    assert_eq!(releases(&program, "held", some, None).unwrap(), [1, 0]);
    assert_eq!(releases(&program, "held", none, None).unwrap(), [1, 0]);
    // The variable owns what the case holds.
    assert_eq!(
        releases(&program, "round", some, Some(some)).unwrap(),
        [0, 1]
    );
    assert_eq!(
        releases(&program, "round", none, Some(none)).unwrap(),
        [0, 0]
    );

    let program = moves(&result(ResolvedType::Bytes, ResolvedType::Bytes));
    for case in [crate::prelude::RESULT_OK_ID, crate::prelude::RESULT_ERR_ID] {
        assert_eq!(releases(&program, "held", case, None).unwrap(), [1, 0]);
        assert_eq!(
            releases(&program, "round", case, Some(case)).unwrap(),
            [0, 1]
        );
    }
}

#[test]
fn an_open_needs_the_decision_of_a_case_of_its_own_variant() {
    let program = moves(&option(ResolvedType::Bytes));
    let some = crate::prelude::OPTION_SOME_ID;
    assert!(releases(&program, "round", some, None).is_err());
    assert!(matches!(
        releases(&program, "round", some, Some(crate::prelude::RESULT_ERR_ID)),
        Err(CleanupExecutionError::InvalidVariantDecision { .. })
    ));
}
