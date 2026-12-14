//! Private Selected replay probe attached only to frozen historical builds.
use super::*;
use crate::bounded_output as ledger;
use crate::scope_meter::measure;

const FORM: ReportForm = ReportForm::new("SPX-T946", "selected replay probe");

fn replay(
    context: &dyn ReplayContext,
    functions: &[ResolvedFunction],
    local: usize,
    work: usize,
) -> Result<(usize, usize), PaidRefusal> {
    let anchor = &functions[0];
    let mut preparation =
        Acquired::try_acquire(PhysicalReservation::new(local), FORM)?.prepare(anchor)?;
    assert_eq!(preparation.budget.remaining, MAX_REPLAY_WORK_UNITS);
    preparation.budget.remaining = work;
    let mut session = preparation.into_paid_session(context, anchor)?;
    let owner = session.budget.physical.as_deref().unwrap() as *const _;
    for function in functions {
        if let Err(error) = session.validate_scalar_paid(function) {
            let remaining = session.budget.remaining;
            assert!(matches!(
                session.validate_scalar_paid(function),
                Err(expression_facts::errors::EngineError::Failed)
            ));
            assert_eq!(session.budget.remaining, remaining);
            assert_eq!(
                session.budget.physical.as_deref().unwrap() as *const _,
                owner
            );
            return Err(session.into_failed_preparation().refuse_engine(error));
        }
    }
    let used = work - session.budget.remaining;
    let physical = session.finish_paid()?;
    assert_eq!(physical.as_ref() as *const _, owner);
    Ok((used, physical.charged()))
}

pub(in crate::cleanup_plan::replay) fn run(program: &ResolvedProgram) {
    let context = primitive_fixture::Context::new(program);
    let all = program.functions.as_slice();
    for functions in all.chunks(1).chain(std::iter::once(all)) {
        let label = if functions.len() == 1 {
            functions[0].id.as_str()
        } else {
            "combined"
        };
        let attempt = |case: &str, cap, floor, local, work| {
            let ((answer, metrics), failed, charged, first) =
                ledger::with_limit_usage_refusal(cap, || {
                    assert!(ledger::set_active_floor(floor));
                    measure(|| match replay(&context, functions, local, work) {
                        Ok((used, physical)) => ("ok", used, physical),
                        Err(refusal) => {
                            let outcome = match refusal.published_for(FORM) {
                                Some(report) => {
                                    assert_eq!(report.len(), 1);
                                    assert_eq!(report[0].code, FORM.code());
                                    "paid"
                                }
                                None => "unpaid",
                            };
                            (outcome, 0, 0)
                        }
                    })
                });
            assert!(!metrics.invalid);
            assert_eq!(metrics.live, 0);
            assert_eq!(metrics.allocated, metrics.freed);
            assert_eq!(failed, first.is_some());
            let (outcome, used, physical) = answer;
            println!("session {label} {case} {outcome} work={used} local={physical} debit={charged} failed={failed} {metrics:?}");
            (answer, failed, charged)
        };
        let max = usize::MAX;
        let ((outcome, work, local), failed, exact) =
            attempt("ample", max, 0, max, MAX_REPLAY_WORK_UNITS);
        assert_eq!(outcome, "ok");
        assert!(!failed && work > 0 && local > 0 && exact > 0);
        for (case, cap, floor, bytes, units, expected, overflow) in [
            ("exact", exact, 0, local, work, "ok", false),
            ("floor", exact + 1, 1, local, work, "ok", false),
            (
                "short",
                exact - 1,
                0,
                max,
                MAX_REPLAY_WORK_UNITS,
                "paid",
                true,
            ),
            (
                "reserved",
                exact,
                1,
                max,
                MAX_REPLAY_WORK_UNITS,
                "paid",
                true,
            ),
            ("zero", 0, 0, max, MAX_REPLAY_WORK_UNITS, "unpaid", true),
            (
                "local-short",
                max,
                0,
                local - 1,
                MAX_REPLAY_WORK_UNITS,
                "paid",
                false,
            ),
            (
                "local-zero",
                max,
                0,
                0,
                MAX_REPLAY_WORK_UNITS,
                "unpaid",
                false,
            ),
            ("work-short", max, 0, max, work - 1, "paid", false),
            ("work-zero", max, 0, max, 0, "paid", false),
        ] {
            let ((result, used, physical), failed, charged) =
                attempt(case, cap, floor, bytes, units);
            assert_eq!((result, failed), (expected, overflow), "{label} {case}");
            if result == "ok" {
                assert_eq!((used, physical, charged), (work, local, exact));
            }
        }
    }
}
