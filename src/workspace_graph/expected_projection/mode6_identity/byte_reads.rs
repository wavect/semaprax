//! One static callee, separately from any scalar result or borrowed Place.
//! The caller already proved exact monomorphic owner, no method re-entry,
//! complete binding inventory, empty type arguments and no native target.
//! FinishByteOp stores a compiler ID. Ordinary validation, cleanup and replay
//! use its tag. Selected replay pays its own slots, ID strings, Arcs and names.
//! No other term (including byte_get's Option and every ID write) changes.
use crate::ast::{Expr, ExprKind, Function, ParamMode, Program, Type};
use crate::byte_ops::{GET_NAME, LEN_NAME};

// One prepaid packet per attempted site, including rejected witnesses.
// Six input references/views, name and argument slices, function iterator,
// current declaration and first parameter, span comparisons, checked slot
// addition and refusal receivers. No allocation or retained directory.
// The bounded scan checks <=32 names against fixed operation names and IDs.
pub(super) const STEP: usize = std::mem::size_of::<([usize; 18], [bool; 16], [Option<usize>; 3])>();

pub(super) fn proved(
    program: &Program,
    owner: &Function,
    root: &Expr,
    call: &Expr,
    view: Option<&str>,
    scalars: &super::Names<'_, ()>,
) -> bool {
    let ExprKind::Call { name, args, .. } = &call.kind else {
        return false;
    };
    let input = match (name.as_str(), args.as_slice()) {
        (LEN_NAME, [input]) => input,
        (GET_NAME, [input, index]) => {
            if input.span.end >= index.span.start
                || index.span.start >= index.span.end
                || index.span.end >= call.span.end
            {
                return false;
            }
            // Only a literal or a unique scalar parameter of known type.
            // Reuse the completed binding proof. Locals remain conservative.
            match &index.kind {
                ExprKind::Usize(_) => {}
                ExprKind::Var(key)
                    if !key.is_empty()
                        && key != "result"
                        && key.len() <= 64
                        && owner.params.len() <= 8
                        && scalars.contains(key)
                        && owner
                            .params
                            .iter()
                            .any(|p| p.name == *key && p.ty == Type::Usize) => {}
                _ => return false,
            }
            input
        }
        _ => return false,
    };
    let Some(parameter) = owner.params.first() else {
        return false;
    };
    // first_view proves this binding unique and unshadowed throughout.
    // The strict leading gap also excludes a rewritten receiver.method().
    program.module_uses.is_empty()
        && program.types.is_empty()
        && program.functions.len() <= 32
        && parameter.name.len() <= 64
        && parameter.mode == ParamMode::Borrow
        && parameter.ty == Type::SliceU8
        && view == Some(parameter.name.as_str())
        && matches!(&input.kind, ExprKind::Var(root) if *root == parameter.name)
        && matches!(owner.body.kind, ExprKind::Block { .. })
        && owner.name_span.end < root.span.start
        && root.span.start <= call.span.start
        && input.span.start.saturating_sub(call.span.start) > name.len()
        && input.span.start < input.span.end
        && input.span.end < call.span.end
        && call.span.end <= root.span.end
        && root.span.end <= owner.span.end
        && program.functions.iter().all(|f| {
            f.name != *name
                && !matches!(
                    f.stable_id.as_str(),
                    crate::byte_ops::LEN_ID | crate::byte_ops::GET_ID
                )
        })
}

pub(super) fn enabled() -> bool {
    #[cfg(test)]
    if PRIOR.get() {
        return false;
    }
    true
}

#[cfg(test)]
thread_local! {
    static PRIOR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
#[cfg(test)]
pub(super) struct Restore(bool);
#[cfg(test)]
impl Drop for Restore {
    fn drop(&mut self) {
        PRIOR.set(self.0);
    }
}
#[cfg(test)]
pub(super) fn previous() -> Restore {
    Restore(PRIOR.replace(true))
}

#[cfg(test)]
#[expect(
    clippy::cloned_ref_to_slice_refs,
    reason = "The sealed byte-read test needs an equal program with a distinct owner address"
)]
pub(super) mod tests;
