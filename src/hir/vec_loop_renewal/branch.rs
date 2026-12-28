//! Same-cell updates that run on only one path outside every loop.
//!
//! Without a reservation such an update moves its owner to the end of the
//! canonical initialization history on the updating path only. That disagrees
//! with the other path exactly when another live owner was initialized later.
//! Those sites, and no others, select the ordinary Vec renewal. Every other
//! update keeps its earlier plan. The key that a map or a set reads is such an
//! owner. A renewed update and a whole replacement, `v = w;`, keep the place of
//! the binding, so an owner behind it stays behind it.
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
    match walk(&mut frames, &function.body, charge, |_, child| {
        std::ptr::eq(child, value)
    })? {
        Some(len) => {
            let site = Site {
                function,
                path: &frames[..len],
                binding,
                value,
            };
            later_owner(&site, charge)
        }
        None => Ok(false),
    }
}

/// One update of `binding` to `value`, with the path that leads to it.
struct Site<'p, 'a> {
    function: &'a ResolvedFunction,
    path: &'p [Option<ChildCursor<'a>>],
    binding: &'p ResolvedBinding,
    value: &'a ResolvedExpr,
}

/// An owner known to be live and initialized after the binding.
#[derive(Clone, Copy)]
struct After<'a> {
    /// The ancestor on the path that ran it.
    index: usize,
    /// None for a text that an operation read: it stays until its scope ends.
    named: Option<&'a ResolvedBinding>,
}

/// Visit every descendant of `root` in authored order until `found` accepts
/// one, given the path to it, and return the length of the path to its parent. A tree deeper than the
/// fixed frames ends the walk unfound, so its update stays unselected.
fn walk<'a, E>(
    frames: &mut Frames<'a>,
    root: &'a ResolvedExpr,
    charge: &mut dyn FnMut(usize) -> Result<(), E>,
    mut found: impl FnMut(&[Option<ChildCursor<'a>>], &'a ResolvedExpr) -> bool,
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
            Some(child) if found(&frames[..len], child) => return Ok(Some(len)),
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

/// Whether `expression` copies text that stays live until its scope ends.
/// Unlike `reads_owned_text` this leaves out every text that is read in place,
/// and it knows the keys and values that a map or a set only reads. A record of
/// which one field was read may own nothing, so it is left out too.
fn keeps_text(expression: &ResolvedExpr) -> bool {
    let owned = |operand: &ResolvedExpr| {
        operand.ownership == OwnershipMode::Own && operand.ty == ResolvedType::String
    };
    match &expression.kind {
        ResolvedExprKind::Binary { left, right, .. } => owned(left) || owned(right),
        ResolvedExprKind::Call { callee, args, .. } => {
            if crate::map_ops::by_id(callee.as_str()).is_some() {
                return args.iter().any(owned);
            }
            crate::string_ops::by_id(callee.as_str()).is_some_and(|op| {
                let reads = crate::string_ops::conditions::call_reads(expression);
                args.iter().enumerate().any(|(index, argument)| {
                    owned(argument)
                        && op.param_ownership(index) == OwnershipMode::Borrow
                        && !reads.contains(index)
                })
            })
        }
        _ => false,
    }
}

/// Whether `operand` is an owner of its own that waits for the operands behind
/// it: a new value, or the copy that reading a `string` makes.
fn staged(operand: &ResolvedExpr) -> bool {
    operand.ownership == OwnershipMode::Own
        && always_owns(&operand.ty)
        && (operand.ty == ResolvedType::String
            || !matches!(operand.kind, ResolvedExprKind::Place(_)))
}

/// What the earlier plans count: `reads_owned_text`, or an owned result of
/// which one field was read.
fn leaves_text(expression: &ResolvedExpr) -> bool {
    reads_owned_text(expression) || projects_owned(expression)
}

fn projects_owned(expression: &ResolvedExpr) -> bool {
    matches!(&expression.kind, ResolvedExprKind::Project { base, .. }
        if base.ownership == OwnershipMode::Own
            && !matches!(base.kind, ResolvedExprKind::Place(_)))
}

fn later_owner<'a, E>(
    site: &Site<'_, 'a>,
    charge: &mut dyn FnMut(usize) -> Result<(), E>,
) -> Result<bool, E> {
    let (path, binding, value) = (site.path, site.binding, site.value);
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
    // `later` is the choice of the earlier plans and stays as it is. The rest
    // finds the joins that had no plan: `after` is a live owner behind the
    // binding, `branched` tells that a branch was entered, and `kept` that an
    // update in that branch is renewed, so that the binding kept its place.
    let (mut declared, mut later) = (false, false);
    let mut consumed_later = false;
    let mut after: Option<After<'a>> = None;
    let (mut branched, mut kept) = (false, false);
    for (index, (cursor, child)) in cursors().zip(children).take(innermost + 1).enumerate() {
        // What this ancestor evaluated before the path to the update.
        let parent = cursor.expression();
        if declared && !later {
            later = before(&mut scratch, parent, child, charge)?;
        }
        if declared && !scoped(parent) {
            for earlier in ChildCursor::new(parent).take(unscoped_children(parent)) {
                if std::ptr::eq(earlier, child) {
                    break;
                }
                let text =
                    staged(earlier) || leaves_owner(&mut scratch, earlier, charge, keeps_text)?;
                let last = (text || after.is_some())
                    && !passes(&mut scratch, earlier, charge, |frames, _| {
                        puts_last(frames, binding)
                    })?;
                if last && !kept {
                    after = None;
                } else if text && !last {
                    after = Some(After { index, named: None });
                }
            }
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
                        later = statement_leaves(&mut scratch, statement, charge, leaves_text)?;
                    }
                    let mut nested = None;
                    if let (
                        true,
                        ResolvedStatement::Let { value, .. }
                        | ResolvedStatement::Assign { value, .. }
                        | ResolvedStatement::CopyDiscard { value, .. },
                    ) = (declared, statement)
                    {
                        later =
                            nested_later(&mut scratch, value, binding, later, &mut nested, charge)?;
                    }
                    if declared {
                        let own = matches!(statement,
                            ResolvedStatement::Assign { binding: owner, field: None, .. }
                                if owner.id == binding.id);
                        let text =
                            !own && statement_leaves(&mut scratch, statement, charge, keeps_text)?;
                        // Whether every path gives the binding a new value that
                        // puts it last, unless that update is renewed too.
                        let last = (text || after.is_some())
                            && match statement {
                                ResolvedStatement::Assign { value, .. } if own => {
                                    !crate::string_ops::replacement::admitted(binding, value)
                                }
                                ResolvedStatement::While { .. }
                                | ResolvedStatement::LexicalWhile { .. } => false,
                                _ => !passes(
                                    &mut scratch,
                                    statement.value(),
                                    charge,
                                    |frames, _| puts_last(frames, binding),
                                )?,
                            };
                        if last && !kept {
                            after = None;
                        }
                        if text && !last {
                            after = Some(After { index, named: None });
                        }
                        // On one path the place of an updated owner is not known.
                        let owner = match statement {
                            _ if own => None,
                            ResolvedStatement::Let { binding: owner, .. }
                                if owner.ownership == OwnershipMode::Own =>
                            {
                                Some(owner)
                            }
                            ResolvedStatement::Assign {
                                binding: owner,
                                field: None,
                                value,
                                ..
                            } if !branched && reopens(value) => Some(owner),
                            _ => nested.filter(|_| !branched),
                        };
                        let owner = owner.filter(|owner| always_owns(&owner.ty));
                        if let (None, Some(owner)) = (after, owner) {
                            let mut reached_child = false;
                            let gone = walk(
                                &mut scratch,
                                &site.function.body,
                                charge,
                                |frames, operand| {
                                    reached_child |= std::ptr::eq(operand, child);
                                    moves(frames, operand, owner)
                                        && !(current.is_some() && in_tail(frames, parent))
                                        && !waits(site.path, frames)
                                },
                            )?;
                            if gone.is_none() {
                                after = Some(After {
                                    index,
                                    named: Some(owner),
                                });
                            } else if !later
                                && !branched
                                && !reached_child
                                && matches!(statement, ResolvedStatement::Let { .. })
                                && gone.is_some_and(|depth| unconditional_call(&scratch[..depth]))
                            {
                                // Only an earlier unconditional call can settle this
                                // declaration before entering the outer branch.
                                // A move inside or after it still needs the reservation.
                                consumed_later = true;
                            }
                        }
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
                        declared = true;
                        // A renewed update keeps the binding before later owners.
                        // Even if every arm of a nested branch updates it again,
                        // those arms must still agree with the outer sibling.
                        later = later
                            && (!consumed_later || after.is_some())
                            && kept
                            && matches!(statement, ResolvedStatement::Assign { value, .. }
                                if reopens(value));
                        consumed_later = false;
                        if matches!(statement, ResolvedStatement::Let { .. }) {
                            after = None;
                        }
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
        if conditional(parent, child) {
            branched = true;
            kept = later
                || match after {
                    Some(after) => disagrees(site, after, index, &mut scratch, charge)?,
                    None => false,
                };
        }
    }
    Ok(kept)
}

/// Whether the update, without a reservation, reaches a join behind `after`
/// while another path reaches it with the binding still before. The branches
/// from that owner to `end` count. A path that leaves or that moves the binding
/// away does not reach the join with it, and where every path puts the binding
/// last the paths agree: those plans were always complete and stay as they are.
fn disagrees<'a, E>(
    site: &Site<'_, 'a>,
    after: After<'a>,
    end: usize,
    scratch: &mut Frames<'a>,
    charge: &mut dyn FnMut(usize) -> Result<(), E>,
) -> Result<bool, E> {
    let expression = |index: usize| {
        site.path
            .get(index)
            .and_then(Option::as_ref)
            .map_or(site.value, ChildCursor::expression)
    };
    let binding = site.binding;
    for index in (after.index..=end).rev() {
        let (parent, child) = (expression(index), expression(index + 1));
        if !conditional(parent, child) {
            continue;
        }
        // Another new value of that owner may put it last again.
        if let Some(owner) = after.named {
            if walk(scratch, child, charge, |frames, _| {
                assignment(frames, owner).is_some()
            })?
            .is_some()
            {
                return Ok(false);
            }
        }
        if guard(parent, child)
            || !passes(scratch, child, charge, |frames, at| {
                ends(frames, at, binding)
            })?
        {
            return Ok(false);
        }
        let mut keeps = |arm: &'a ResolvedExpr| {
            passes(scratch, arm, charge, |frames, at| {
                ends(frames, at, binding) || puts_last(frames, binding)
            })
        };
        match &parent.kind {
            // The right side is skipped.
            ResolvedExprKind::Binary { .. } => return Ok(true),
            ResolvedExprKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                let other = if std::ptr::eq(then_branch.as_ref(), child) {
                    else_branch
                } else {
                    then_branch
                };
                if keeps(other)? {
                    return Ok(true);
                }
            }
            ResolvedExprKind::Match { arms, .. } => {
                for arm in arms {
                    if !std::ptr::eq(&arm.value, child) && keeps(&arm.value)? {
                        return Ok(true);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(false)
}

/// The new value that the last statement on the path `frames` gives `owner`.
fn assignment<'a>(
    frames: &[Option<ChildCursor<'a>>],
    owner: &ResolvedBinding,
) -> Option<&'a ResolvedExpr> {
    match frames.last()?.as_ref()?.last_statement_child()? {
        (
            ResolvedStatement::Assign {
                binding,
                field: None,
                value,
                ..
            },
            _,
        ) if binding.id == owner.id => Some(value),
        _ => None,
    }
}

/// Whether that value puts `owner` last. A whole replacement keeps its place.
fn puts_last(frames: &[Option<ChildCursor<'_>>], owner: &ResolvedBinding) -> bool {
    assignment(frames, owner)
        .is_some_and(|value| !crate::string_ops::replacement::admitted(owner, value))
}

/// Whether a value of `ty` whose ownership is `own` has storage to release. A
/// record or a variant that owns nothing is a copy, so its ownership says so,
/// and a move of any part of it is a move of its root. Where a variant holds
/// no storage in one of its cases the update is renewed without need, which
/// changes no result.
fn always_owns(ty: &ResolvedType) -> bool {
    matches!(
        ty,
        ResolvedType::String | ResolvedType::Bytes | ResolvedType::Nominal { .. }
    ) || crate::map_ops::is_collection(ty)
}

/// An update that gives a vector back. Outside every branch it puts it last.
fn reopens(value: &ResolvedExpr) -> bool {
    matches!(&value.kind, ResolvedExprKind::Call { callee, .. }
        if crate::vec_ops::by_id(callee.as_str()).is_some_and(|op| op.reopens_same_owner()))
}

fn unconditional_call(frames: &[Option<ChildCursor<'_>>]) -> bool {
    let mut path = frames.iter().flatten().map(ChildCursor::expression);
    let Some(mut ancestor) = path.next() else {
        return false;
    };
    for next in path {
        if conditional(ancestor, next) {
            return false;
        }
        ancestor = next;
    }
    matches!(ancestor.kind, ResolvedExprKind::Call { .. })
}

/// Whether `expression`, at the end of the path `frames`, moves `owner` away.
/// An update of the owner itself gives it back. An owned read of a `string`
/// copies it, except in a `string_take` or in formatted text.
fn moves(
    frames: &[Option<ChildCursor<'_>>],
    expression: &ResolvedExpr,
    owner: &ResolvedBinding,
) -> bool {
    let place = |value: &ResolvedExpr| {
        value.ownership == OwnershipMode::Own
            && matches!(&value.kind, ResolvedExprKind::Place(place) if place.root == owner.id)
    };
    let moved = match &expression.kind {
        ResolvedExprKind::Closure { captures, .. } => {
            captures.iter().any(|capture| place(&capture.value))
        }
        _ if !place(expression) => false,
        _ if expression.ty != ResolvedType::String => {
            !above(frames).is_some_and(|parent| borrows(parent, expression))
        }
        _ => match frames.last() {
            Some(Some(parent)) => match &parent.expression().kind {
                ResolvedExprKind::Call { callee, .. } => {
                    crate::string_ops::by_id(callee.as_str())
                        == Some(crate::string_ops::StringOp::Take)
                }
                ResolvedExprKind::LiteralFormat { .. } => true,
                _ => false,
            },
            _ => false,
        },
    };
    moved && !(1..=frames.len()).any(|len| assignment(&frames[..len], owner).is_some())
}

/// Whether the path `frames` leads through the value of `block`, which runs
/// behind every branch that its statements join.
fn in_tail(frames: &[Option<ChildCursor<'_>>], block: &ResolvedExpr) -> bool {
    frames.iter().flatten().any(|cursor| {
        std::ptr::eq(cursor.expression(), block) && cursor.last_statement_child().is_none()
    })
}

/// Whether the operand at the end of `frames` belongs to a call on `path`, the
/// way to the update: a call takes its operands after the last one ran, so
/// behind every branch in them.
fn waits(path: &[Option<ChildCursor<'_>>], frames: &[Option<ChildCursor<'_>>]) -> bool {
    above(frames).is_some_and(|call| {
        matches!(call.kind, ResolvedExprKind::Call { .. })
            && path
                .iter()
                .flatten()
                .any(|cursor| std::ptr::eq(cursor.expression(), call))
    })
}

/// Whether `parent` is a vector, map or set operation that only reads
/// `operand`. Every owned operand is marked `own`, also where its parameter
/// borrows. The parameters of a declared function are not known here, so such a
/// call counts as a move and its plan stays as it was.
fn borrows(parent: &ResolvedExpr, operand: &ResolvedExpr) -> bool {
    let ResolvedExprKind::Call { callee, args, .. } = &parent.kind else {
        // `rows[i].name`, and a row that a call is lent.
        return matches!(
            parent.kind,
            ResolvedExprKind::VecFieldRead { .. } | ResolvedExprKind::RowLoan { .. }
        );
    };
    let Some(index) = args.iter().position(|item| std::ptr::eq(item, operand)) else {
        return false;
    };
    if let Some(op) = crate::vec_ops::by_id(callee.as_str()) {
        return op.param_ownership(index) == OwnershipMode::Borrow;
    }
    crate::map_ops::by_id(callee.as_str()).is_some_and(|op| index == 0 && !op.reopens())
}

/// Whether the path that evaluates `expression` never joins with `owner` live.
fn ends(
    frames: &[Option<ChildCursor<'_>>],
    expression: &ResolvedExpr,
    owner: &ResolvedBinding,
) -> bool {
    matches!(expression.kind, ResolvedExprKind::LexicalExit { .. })
        || moves(frames, expression, owner)
}

fn guard(parent: &ResolvedExpr, child: &ResolvedExpr) -> bool {
    match &parent.kind {
        ResolvedExprKind::Match { arms, .. } => arms
            .iter()
            .filter_map(|arm| arm.guard.as_deref())
            .any(|guard| std::ptr::eq(guard, child)),
        _ => false,
    }
}

/// Whether some path through `root` meets no expression that `event` accepts.
/// A loop may run no iteration, and guards and closures are passed over.
fn passes<'a, E>(
    frames: &mut Frames<'a>,
    root: &'a ResolvedExpr,
    charge: &mut dyn FnMut(usize) -> Result<(), E>,
    mut event: impl FnMut(&[Option<ChildCursor<'a>>], &'a ResolvedExpr) -> bool,
) -> Result<bool, E> {
    charge(1)?;
    if event(&[], root) {
        return Ok(false);
    }
    frames[0] = Some(ChildCursor::new(root));
    let mut len = 1;
    while len != 0 {
        charge(1)?;
        let frame = frames[len - 1].as_mut().expect("occupied path frame");
        let parent = frame.expression();
        let child = if matches!(parent.kind, ResolvedExprKind::Closure { .. }) {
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
        let mut stopped = match child {
            Some(child) if looped || guard(parent, child) => continue,
            Some(child) if event(&frames[..len], child) => child,
            Some(_) if len == DEPTH => return Ok(false),
            Some(child) => {
                frames[len] = Some(ChildCursor::new(child));
                len += 1;
                continue;
            }
            None => {
                len -= 1;
                // An arm that passes ends its parent below, so here none did.
                if matches!(
                    parent.kind,
                    ResolvedExprKind::If { .. } | ResolvedExprKind::Match { .. }
                ) {
                    parent
                } else {
                    let mut passed = parent;
                    while let Some(above) = above(&frames[..len]) {
                        if !conditional(above, passed) {
                            break;
                        }
                        passed = above;
                        len -= 1;
                    }
                    continue;
                }
            }
        };
        // The path stops here: go back to the last branch with another arm.
        loop {
            let Some(above) = above(&frames[..len]) else {
                return Ok(false);
            };
            if conditional(above, stopped) {
                break;
            }
            stopped = above;
            len -= 1;
        }
    }
    Ok(true)
}

fn above<'a>(frames: &[Option<ChildCursor<'a>>]) -> Option<&'a ResolvedExpr> {
    Some(frames.last()?.as_ref()?.expression())
}

/// Whether an owner is later than `binding` once `root` ran, which was so
/// before it when `later`. A block in `root` may give a surrounding owner a new
/// value, as the two statements of `v.push(x);` do: that owner is then the last
/// one. Loops and other paths keep the order, and an owner that `root` itself
/// declares settles with its block. `newest` becomes the owner whose update
/// came last and put it there.
fn nested_later<'a, E>(
    frames: &mut Frames<'a>,
    root: &'a ResolvedExpr,
    binding: &ResolvedBinding,
    mut later: bool,
    newest: &mut Option<&'a ResolvedBinding>,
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
                    (later, *newest) = (false, None);
                } else if owner.ownership == OwnershipMode::Own
                    && !declares(&frames[..len], owner, charge)?
                {
                    later = true;
                    *newest = reopens(parent).then_some(owner);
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
        if leaves_owner(scratch, earlier, charge, leaves_text)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn statement_leaves<'a, E>(
    scratch: &mut Frames<'a>,
    statement: &'a ResolvedStatement,
    charge: &mut dyn FnMut(usize) -> Result<(), E>,
    leaves: fn(&ResolvedExpr) -> bool,
) -> Result<bool, E> {
    match statement {
        ResolvedStatement::Let { value, .. }
        | ResolvedStatement::Assign { value, .. }
        | ResolvedStatement::CopyDiscard { value, .. } => {
            leaves_owner(scratch, value, charge, leaves)
        }
        // These evaluate in scopes of their own.
        ResolvedStatement::Unsafe { .. }
        | ResolvedStatement::While { .. }
        | ResolvedStatement::LexicalWhile { .. } => Ok(false),
    }
}

/// Whether evaluating `root` leaves an unnamed owner in the surrounding scope,
/// which `leaves` tells of one expression. It lives until that scope ends.
fn leaves_owner<'a, E>(
    frames: &mut Frames<'a>,
    root: &'a ResolvedExpr,
    charge: &mut dyn FnMut(usize) -> Result<(), E>,
    leaves: fn(&ResolvedExpr) -> bool,
) -> Result<bool, E> {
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
