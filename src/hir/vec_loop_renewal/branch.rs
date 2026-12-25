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
/// Fixed traversal storage, which a funded collector pays before each scan: the
/// path to the update, and the scan of one value that runs before it.
pub(crate) const SCRATCH_BYTES: usize = 2 * std::mem::size_of::<Frames<'_>>();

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
/// initialized after `binding`. The caller has checked the update's shape. Text
/// that the update's own operands copy is no such owner: it settles with the
/// branch.
pub(crate) fn renews<E>(
    function: &ResolvedFunction,
    binding: &ResolvedBinding,
    value: &ResolvedExpr,
    charge: &mut dyn FnMut(usize) -> Result<(), E>,
) -> Result<bool, E> {
    let mut frames: Frames<'_> = [None; DEPTH];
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

fn later_owner<'a, E>(
    path: &[Option<ChildCursor<'a>>],
    binding: &ResolvedBinding,
    value: &'a ResolvedExpr,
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
    let mut scratch: Frames<'_> = [None; DEPTH];
    let (mut declared, mut later) = (false, false);
    for (index, (cursor, child)) in cursors().zip(children).take(innermost + 1).enumerate() {
        // What this ancestor evaluated before the path to the update.
        if declared && !later {
            later = before(&mut scratch, cursor.expression(), child, charge)?;
        }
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
                    if declared && !later {
                        later = statement_leaves(&mut scratch, statement, charge)?;
                    }
                    if let (
                        true,
                        ResolvedStatement::Let { value, .. }
                        | ResolvedStatement::Assign { value, .. }
                        | ResolvedStatement::CopyDiscard { value, .. },
                    ) = (declared, statement)
                    {
                        later = nested_later(&mut scratch, value, binding, later, charge)?;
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
            } if index != innermost && !std::ptr::eq(scrutinee.as_ref(), child) => {
                later |= declared
            }
            _ => {}
        }
    }
    Ok(later)
}

/// Whether an owner is later than `binding` once `root` ran, which was so
/// before it when `later`. A block in `root` may give a surrounding owner a new
/// value, as the two statements of `v.push(x);` do: that owner is then the last
/// one. Loops and other paths keep the order, and an owner that `root` itself
/// declares settles with its block.
fn nested_later<'a, E>(
    frames: &mut Frames<'a>,
    root: &'a ResolvedExpr,
    binding: &ResolvedBinding,
    mut later: bool,
    charge: &mut dyn FnMut(usize) -> Result<(), E>,
) -> Result<bool, E> {
    frames[0] = Some(ChildCursor::new(root));
    let mut len = 1;
    while len != 0 {
        charge(1)?;
        let frame = frames[len - 1].as_mut().expect("occupied scan frame");
        let parent = frame.expression();
        // Only what every path runs changes the order.
        let last = frame.is_started()
            && matches!(
                parent.kind,
                ResolvedExprKind::If { .. }
                    | ResolvedExprKind::Match { .. }
                    | ResolvedExprKind::Binary {
                        op: crate::ast::BinaryOp::And | crate::ast::BinaryOp::Or,
                        ..
                    }
            );
        let child = if last || matches!(parent.kind, ResolvedExprKind::Closure { .. }) {
            None
        } else {
            frame.next()
        };
        let looped = matches!(
            frame.last_statement_child(),
            Some((
                ResolvedStatement::While { .. } | ResolvedStatement::LexicalWhile { .. },
                _
            ))
        );
        match child {
            Some(_) if looped => {}
            Some(_) if len == DEPTH => return Ok(later),
            Some(child) => {
                frames[len] = Some(ChildCursor::new(child));
                len += 1;
            }
            None => {
                len -= 1;
                // The value of an assignment ran: its owner is the last one.
                let Some((
                    ResolvedStatement::Assign {
                        binding: owner,
                        field: None,
                        ..
                    },
                    _,
                )) = len
                    .checked_sub(1)
                    .and_then(|parent| frames[parent].as_ref())
                    .and_then(ChildCursor::last_statement_child)
                else {
                    continue;
                };
                if owner.id == binding.id {
                    later = false;
                } else if owner.ownership == OwnershipMode::Own
                    && !declares(&frames[..len], owner, charge)?
                {
                    later = true;
                }
            }
        }
    }
    Ok(later)
}

/// Whether a block on the path `frames` declares `owner`.
fn declares<E>(
    frames: &[Option<ChildCursor<'_>>],
    owner: &ResolvedBinding,
    charge: &mut dyn FnMut(usize) -> Result<(), E>,
) -> Result<bool, E> {
    for cursor in frames.iter().flatten() {
        let (ResolvedExprKind::Block { statements, .. }
        | ResolvedExprKind::VecConstructor { statements, .. }) = &cursor.expression().kind
        else {
            continue;
        };
        for statement in statements {
            charge(1)?;
            if matches!(statement, ResolvedStatement::Let { binding, .. } if binding.id == owner.id)
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Whether an operand, condition or scrutinee of `parent` that ran before
/// `child` left an owner. Blocks are read by statement instead.
fn before<'a, E>(
    scratch: &mut Frames<'a>,
    parent: &'a ResolvedExpr,
    child: &ResolvedExpr,
    charge: &mut dyn FnMut(usize) -> Result<(), E>,
) -> Result<bool, E> {
    if scoped(parent) {
        return Ok(false);
    }
    for earlier in ChildCursor::new(parent).take(unscoped_children(parent)) {
        if std::ptr::eq(earlier, child) {
            break;
        }
        if leaves_owner(scratch, earlier, charge)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn statement_leaves<'a, E>(
    scratch: &mut Frames<'a>,
    statement: &'a ResolvedStatement,
    charge: &mut dyn FnMut(usize) -> Result<(), E>,
) -> Result<bool, E> {
    match statement {
        ResolvedStatement::Let { value, .. }
        | ResolvedStatement::Assign { value, .. }
        | ResolvedStatement::CopyDiscard { value, .. } => leaves_owner(scratch, value, charge),
        // These evaluate in scopes of their own.
        ResolvedStatement::Unsafe { .. }
        | ResolvedStatement::While { .. }
        | ResolvedStatement::LexicalWhile { .. } => Ok(false),
    }
}

/// Whether evaluating `root` leaves an unnamed owner in the surrounding scope:
/// the copy or result that a text operation read, or an owned result of which
/// one field was read. It lives until that scope ends.
fn leaves_owner<'a, E>(
    frames: &mut Frames<'a>,
    root: &'a ResolvedExpr,
    charge: &mut dyn FnMut(usize) -> Result<(), E>,
) -> Result<bool, E> {
    let leaves = |expression: &ResolvedExpr| {
        reads_owned_text(expression)
            || matches!(&expression.kind, ResolvedExprKind::Project { base, .. }
                if base.ownership == OwnershipMode::Own
                    && !matches!(base.kind, ResolvedExprKind::Place(_)))
    };
    charge(1)?;
    if leaves(root) {
        return Ok(true);
    }
    frames[0] = Some(ChildCursor::new(root));
    let mut len = 1;
    while len != 0 {
        charge(1)?;
        let frame = frames[len - 1].as_mut().expect("occupied scan frame");
        let parent = frame.expression();
        // Only the first child of a conditional runs outside its scopes.
        let child = if scoped(parent) || (frame.is_started() && unscoped_children(parent) == 1) {
            None
        } else {
            frame.next()
        };
        match child {
            Some(child) if leaves(child) => return Ok(true),
            Some(_) if len == DEPTH => return Ok(false),
            Some(child) => {
                frames[len] = Some(ChildCursor::new(child));
                len += 1;
            }
            None => len -= 1,
        }
    }
    Ok(false)
}

/// Settles its own temporaries, or is not evaluated in place.
fn scoped(expression: &ResolvedExpr) -> bool {
    matches!(
        expression.kind,
        ResolvedExprKind::Block { .. }
            | ResolvedExprKind::VecConstructor { .. }
            | ResolvedExprKind::Closure { .. }
    )
}

fn unscoped_children(expression: &ResolvedExpr) -> usize {
    match expression.kind {
        ResolvedExprKind::If { .. } | ResolvedExprKind::Match { .. } => 1,
        _ => usize::MAX,
    }
}
