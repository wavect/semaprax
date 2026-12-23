//! Same-cell updates that run on only one path outside every loop.
//!
//! Without a reservation such an update moves its owner to the end of the
//! canonical initialization history on the updating path only. That disagrees
//! with the other path exactly when another live owner was initialized later.
//! Those sites, and no others, select the ordinary Vec renewal. Every other
//! update keeps its earlier plan.
use super::*;
use crate::hir::lexical_exit::ChildCursor;

const DEPTH: usize = 514;
type Frames<'a> = [Option<ChildCursor<'a>>; DEPTH];
/// Fixed traversal storage, which a funded collector pays before each scan.
pub(crate) const SCRATCH_BYTES: usize = std::mem::size_of::<Frames<'_>>();

/// Where a collector stands. `Straight` also covers loop conditions and the
/// frozen consuming traversal body; `renews` refuses everything under a loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Scope {
    Straight,
    Branch,
    Loop,
}
impl Scope {
    pub(crate) fn enter(self, parent: &ResolvedExpr, child: &ResolvedExpr) -> Self {
        if self == Self::Straight && conditional(parent, child) {
            Self::Branch
        } else {
            self
        }
    }
    pub(crate) fn body(ordinary: bool) -> Self {
        if ordinary {
            Self::Loop
        } else {
            Self::Straight
        }
    }
}

/// Whether evaluating `parent` may skip `child`.
fn conditional(parent: &ResolvedExpr, child: &ResolvedExpr) -> bool {
    let first = match &parent.kind {
        ResolvedExprKind::If { condition, .. } => condition,
        ResolvedExprKind::Match { scrutinee, .. } => scrutinee,
        ResolvedExprKind::Binary {
            op: crate::ast::BinaryOp::And | crate::ast::BinaryOp::Or,
            left,
            ..
        } => left,
        _ => return false,
    };
    !std::ptr::eq(first.as_ref(), child)
}

/// Whether the branch update `value` of `binding` needs a reservation: outside
/// every loop, an owner that is live around its innermost branch was
/// initialized after `binding`. The caller has checked the update's shape.
/// An update whose own operands copy text for one read is not selected: that
/// copy lives until the statement ends, which the renewal proof does not admit.
pub(crate) fn renews<E>(
    function: &ResolvedFunction,
    binding: &ResolvedBinding,
    value: &ResolvedExpr,
    charge: &mut dyn FnMut(usize) -> Result<(), E>,
) -> Result<bool, E> {
    let mut frames: Frames<'_> = [None; DEPTH];
    let mut copies = false;
    walk(&mut frames, value, charge, |child| {
        copies |= reads_owned_text(child);
        copies
    })?;
    if copies {
        return Ok(false);
    }
    match walk(&mut frames, &function.body, charge, |child| {
        std::ptr::eq(child, value)
    })? {
        Some(len) => later_owner(&frames[..len], binding, value, charge),
        None => Ok(false),
    }
}

/// Visit every descendant of `root` in authored order until `found` accepts
/// one, and return the length of the path to its parent. A tree deeper than the
/// fixed frames ends the walk unfound, so its update stays unselected.
fn walk<'a, E>(
    frames: &mut Frames<'a>,
    root: &'a ResolvedExpr,
    charge: &mut dyn FnMut(usize) -> Result<(), E>,
    mut found: impl FnMut(&'a ResolvedExpr) -> bool,
) -> Result<Option<usize>, E> {
    frames.fill(None);
    frames[0] = Some(ChildCursor::new(root));
    let mut len = 1;
    while len != 0 {
        charge(1)?;
        let frame = frames[len - 1].as_mut().expect("occupied branch frame");
        let child = if matches!(frame.expression().kind, ResolvedExprKind::Closure { .. }) {
            None
        } else {
            frame.next()
        };
        match child {
            Some(child) if found(child) => return Ok(Some(len)),
            Some(_) if len == DEPTH => return Ok(None),
            Some(child) => {
                frames[len] = Some(ChildCursor::new(child));
                len += 1;
            }
            None => len -= 1,
        }
    }
    Ok(None)
}

/// A read of an owned `string` operand works on a copy.
fn reads_owned_text(expression: &ResolvedExpr) -> bool {
    let owned = |operand: &ResolvedExpr| {
        operand.ownership == OwnershipMode::Own && operand.ty == ResolvedType::String
    };
    match &expression.kind {
        ResolvedExprKind::Binary { left, right, .. } => owned(left) || owned(right),
        ResolvedExprKind::Call {
            callee,
            instance: None,
            args,
            ..
        } => crate::string_ops::by_id(callee.as_str()).is_some_and(|op| {
            args.iter().enumerate().any(|(index, argument)| {
                owned(argument) && op.param_ownership(index) == OwnershipMode::Borrow
            })
        }),
        ResolvedExprKind::LiteralFormat { args, .. } => args.iter().any(owned),
        _ => false,
    }
}

fn later_owner<E>(
    path: &[Option<ChildCursor<'_>>],
    binding: &ResolvedBinding,
    value: &ResolvedExpr,
    charge: &mut dyn FnMut(usize) -> Result<(), E>,
) -> Result<bool, E> {
    let cursors = || path.iter().flatten();
    let children = cursors()
        .skip(1)
        .map(|cursor| cursor.expression())
        .chain(std::iter::once(value));
    let mut innermost = None;
    for (index, (cursor, child)) in cursors().zip(children.clone()).enumerate() {
        charge(1)?;
        if matches!(
            cursor.last_statement_child(),
            Some((
                ResolvedStatement::While { .. } | ResolvedStatement::LexicalWhile { .. },
                _
            ))
        ) {
            return Ok(false);
        }
        if conditional(cursor.expression(), child) {
            innermost = Some(index);
        }
    }
    let Some(innermost) = innermost else {
        return Ok(false);
    };
    let (mut declared, mut later) = (false, false);
    for (cursor, child) in cursors().zip(children).take(innermost) {
        match &cursor.expression().kind {
            ResolvedExprKind::Block { statements, .. }
            | ResolvedExprKind::VecConstructor { statements, .. } => {
                let current = cursor
                    .last_statement_child()
                    .map(|(statement, _)| statement);
                for statement in statements {
                    charge(1)?;
                    if current.is_some_and(|current| std::ptr::eq(current, statement)) {
                        break;
                    }
                    let (ResolvedStatement::Let { binding: owner, .. }
                    | ResolvedStatement::Assign {
                        binding: owner,
                        field: None,
                        ..
                    }) = statement
                    else {
                        continue;
                    };
                    if owner.ownership != OwnershipMode::Own {
                        continue;
                    }
                    if owner.id == binding.id {
                        (declared, later) = (true, false);
                    } else {
                        later |= declared;
                    }
                }
            }
            // A consuming arm may bind owners of its own.
            ResolvedExprKind::Match {
                mode: crate::hir::ResolvedMatchMode::Own,
                scrutinee,
                ..
            } if !std::ptr::eq(scrutinee.as_ref(), child) => later |= declared,
            _ => {}
        }
    }
    Ok(later)
}
