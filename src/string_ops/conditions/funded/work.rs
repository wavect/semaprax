//! Test-only work-metered twins of `expression_reads`, `function_reads` and
//! `needs_cleanup`. Same pop discipline, same interpreter child order. Pops,
//! operand reads, identity-set searches/inserts and every owned collection's
//! Drop are paid on `work` before they happen; bytes still go through
//! `reserve`.
use super::*;
use crate::hir::funded::work::{self as paid, Work};

fn scan<E>(
    reads: &mut BTreeSet<ExpressionId>,
    pending: &mut Vec<&ResolvedExpr>,
    work: Work<'_, E>,
    reserve: Reserve<'_, E>,
) -> Result<(), FundedError<E>> {
    loop {
        paid::tick(work, 1)?;
        let Some(expression) = pending.pop() else {
            return Ok(());
        };
        paid::tick(work, 1)?;
        // REQUIRED source (section 4): work twin of `call_reads`.
        for argument in super::super::call_reads_with_work(expression, work)?.iter() {
            paid::tick(work, 1)?;
            paid::insert_cloned_key_with_work(reads, &argument.id, work, reserve)?;
        }
        paid::push_trace_children_with_work(expression, pending, work, reserve)?;
    }
}

pub(crate) fn expression_reads_funded_with_work<E>(
    root: &ResolvedExpr,
    work: Work<'_, E>,
    reserve: Reserve<'_, E>,
) -> Result<BTreeSet<ExpressionId>, FundedError<E>> {
    funded::charge(reserve, 0)?;
    paid::tick(work, 2)?;
    let mut reads = BTreeSet::new(); // empty: no backing to drop if seeding refuses
    paid::tick(work, 2)?;
    let mut pending = funded::singleton(root, reserve)?;
    match scan(&mut reads, &mut pending, work, reserve) {
        Ok(()) => paid::retire(pending, reads, work),
        Err(error) => Err(paid::abandon((pending, reads), error, work)),
    }
}

pub(crate) fn function_reads_funded_with_work<E>(
    function: &ResolvedFunction,
    work: Work<'_, E>,
    reserve: Reserve<'_, E>,
) -> Result<BTreeSet<ExpressionId>, FundedError<E>> {
    expression_reads_funded_with_work(&function.body, work, reserve)
}

#[allow(
    dead_code,
    reason = "retained original receiver or refusal payload; not every legacy entry is selected by current tests"
)]
pub(crate) fn needs_cleanup_funded_with_work<E>(
    condition: &ResolvedExpr,
    work: Work<'_, E>,
    reserve: Reserve<'_, E>,
) -> Result<bool, FundedError<E>> {
    let reads = expression_reads_funded_with_work(condition, work, reserve)?;
    if let Err(error) = paid::tick(work, 1) {
        return Err(paid::abandon(reads, error, work));
    }
    let mut pending = match funded::singleton(condition, reserve) {
        Ok(pending) => pending,
        Err(error) => return Err(paid::abandon(reads, error, work)),
    };
    let outcome = (|| -> Result<bool, FundedError<E>> {
        loop {
            paid::tick(work, 1)?;
            let Some(expression) = pending.pop() else {
                return Ok(false);
            };
            paid::tick(work, 1)?; // discriminant test against `String`
            if expression.ty == ResolvedType::String
                && !paid::contains_with_work(&reads, &expression.id, work)?
            {
                return Ok(true);
            }
            paid::push_children_with_work(expression, &mut pending, work, reserve)?;
        }
    })();
    match outcome {
        Ok(verdict) => paid::retire((pending, reads), verdict, work),
        Err(error) => Err(paid::abandon((pending, reads), error, work)),
    }
}
