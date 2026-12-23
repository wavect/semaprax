//! Direct ordinary output producer; legacy returning producer remains intact.
use super::*;
pub(crate) fn reads_into<E>(
    function: &ResolvedFunction,
    output: &mut BTreeSet<ExpressionId>,
    reserve: Reserve<'_, E>,
) -> Result<(), FundedError<E>> {
    funded::charge(reserve, 0)?;
    let mut reads = BTreeSet::new();
    let mut pending = funded::singleton(&function.body, reserve)?;
    while let Some(expression) = pending.pop() {
        for argument in call_reads(expression).iter() {
            funded::insert_cloned_key(&mut reads, &argument.id, reserve)?;
        }
        funded::push_trace_children(expression, &mut pending, reserve)?;
    }
    *output = reads;
    Ok(())
}
