//! Frozen pending-frame traversal before #3415. Same paid predicates and sinks.
use super::*;

fn children<'a>(
    expression: &'a E,
    pending: &mut Scratch<(&'a E, Scope)>,
    scope: Scope,
    admission: &mut Admission<'_>,
) -> Result<(), Refusal> {
    let start = pending.as_slice().len();
    if let K::Closure { captures, .. } = &expression.kind {
        for capture in captures {
            admission.units(1)?;
            let child = &capture.value;
            pending.push((child, scope.enter(expression, child)), admission)?;
        }
    } else {
        let mut cursor = crate::hir::lexical_exit::ChildCursor::new(expression);
        loop {
            admission.units(1)?;
            let Some(child) = cursor.next() else {
                break;
            };
            pending.push((child, scope.enter(expression, child)), admission)?;
        }
    }
    pending.reverse_suffix(start, admission)
}
pub(super) fn collect<'a>(
    program: &P,
    function: &'a F,
    output: &mut Scratch<Entry<'a>>,
    admission: &mut Admission<'_>,
) -> Result<(), Refusal> {
    let mut mutable = Scratch::new(admission)?;
    let mut pending = Scratch::new(admission)?;
    pending.push((&function.body, Scope::Straight), admission)?;
    // The original declaration census includes closures; the candidate pass
    // below prunes them. Do not unify these distinct traversal universes.
    while let Some((expression, _)) = pending.pop(admission)? {
        if let K::Block { statements, .. } | K::VecConstructor { statements, .. } = &expression.kind
        {
            for statement in statements {
                admission.units(1)?;
                if let S::Let {
                    binding,
                    mutable: true,
                    ..
                } = statement
                {
                    mutable.push(&binding.id, admission)?;
                }
            }
        }
        children(expression, &mut pending, Scope::Straight, admission)?;
    }
    let mut mutable = mutable.into_vec();
    super::super::sort::heap(&mut mutable, admission, |left, right, admission| {
        leaf::compare(left, right, admission)
    })?;
    pending.push((&function.body, Scope::Straight), admission)?;
    while let Some((expression, scope)) = pending.pop(admission)? {
        if matches!(expression.kind, K::Closure { .. }) {
            continue;
        }
        if let K::Block { statements, tail } = &expression.kind {
            pending.push((tail, scope), admission)?;
            for statement in statements {
                admission.units(1)?;
                match statement {
                    S::Assign {
                        binding,
                        field: None,
                        value,
                        ..
                    } if scope != Scope::Straight => {
                        if leaf::mutable(&mutable, &binding.id, admission)?
                            && same_cell(program, binding, value, admission)?
                            && (scope == Scope::Loop || {
                                admission.reserve(branch::SCRATCH_BYTES)?;
                                branch::renews(function, binding, value, &mut |units| {
                                    admission.units(units)
                                })?
                            })
                        {
                            Directory::emit(output, Family::Vec, &value.id, binding, admission)?;
                        }
                        pending.push((value, scope), admission)?;
                    }
                    S::While {
                        condition, body, ..
                    }
                    | S::LexicalWhile {
                        condition, body, ..
                    } => {
                        let ordinary =
                            iterator_shape::recognize(condition, body, admission)?.is_none();
                        pending.push((body, Scope::body(ordinary)), admission)?;
                        pending.push((condition, Scope::Straight), admission)?;
                    }
                    // A discarded `match` with a leaving arm holds the code
                    // that followed a `let` with that arm.
                    S::Let { value, .. }
                    | S::Assign { value, .. }
                    | S::CopyDiscard { value, .. } => pending.push((value, scope), admission)?,
                    _ => {}
                }
            }
        } else {
            children(expression, &mut pending, scope, admission)?;
        }
    }
    Ok(())
}
