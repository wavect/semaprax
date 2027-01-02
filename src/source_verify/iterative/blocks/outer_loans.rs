//! Loans of outer views that a nested block must not end.
//!
//! A block releases a view after its last use in that block. It cannot see a
//! later use in the enclosing code, so `let n = tasks { … }; n + sum(view)`
//! lost the loan of `view` after the first task that does not read it. Before
//! a block copies its parent's bindings, each view that the enclosing code
//! still reads gets a second loan that only the end of the block removes.
//!
//! The scan stops at the nearest enclosing block. Anything that is read beyond
//! that block already carries such a loan in the bindings being copied, so no
//! block walks the whole function again. A block that leaves through `return`,
//! `break` or `continue` never reaches the code after it and keeps none.

use crate::ast::{has_no_normal_completion, Expr, ExprKind, Statement};
use crate::source_verify::binding::{Binding, BorrowOrigin, SourceLoan};
use crate::source_verify::scope::VerifierFrame;
use crate::source_verify::IterativeVerifier;
use std::collections::{HashMap, HashSet};

/// The borrower of a loan that outlives the block. No source name has a space.
const OUTER_VIEW: &str = "outer view";

/// What [`IterativeVerifier::hold_outer_loans`] changed in the parent scope
/// for the copy that the block takes of it.
pub(in crate::source_verify::iterative) enum Adjusted {
    Added(Vec<(String, SourceLoan)>),
    Removed(Vec<(String, SourceLoan)>),
}

fn outer_loan(origin: &BorrowOrigin) -> SourceLoan {
    let mut id = origin.loan.clone();
    id.borrower = OUTER_VIEW.to_owned();
    SourceLoan {
        id,
        projections: origin.projections.clone(),
    }
}

fn take_outer_loans(bindings: &mut HashMap<String, Binding>) -> Vec<(String, SourceLoan)> {
    let mut removed = Vec::new();
    for (root, binding) in bindings {
        binding.active_loans.retain(|loan| {
            let keep = loan.id.borrower != OUTER_VIEW;
            if !keep {
                removed.push((root.clone(), loan.clone()));
            }
            keep
        });
    }
    removed
}

/// Removes from `unread` each name that `expression` reads.
fn note_reads(expression: &Expr, unread: &mut HashSet<&str>) {
    let mut pending = vec![expression];
    while let Some(expression) = pending.pop() {
        if unread.is_empty() {
            return;
        }
        match &expression.kind {
            ExprKind::Closure { .. } => {}
            ExprKind::Var(name) => {
                unread.remove(name.as_str());
            }
            _ => pending.extend(expression.children()),
        }
    }
}

fn note_rest(statements: &[Statement], from: usize, tail: &Expr, unread: &mut HashSet<&str>) {
    for statement in statements.get(from..).unwrap_or_default() {
        for index in 0..statement.child_count() {
            if let Some(child) = statement.child(index) {
                note_reads(child, unread);
            }
        }
    }
    note_reads(tail, unread);
}

/// Removes from `unread` each name that runs after the expression on top of
/// `frames`, up to the end of the nearest enclosing block.
fn note_continuation(frames: &[VerifierFrame<'_>], unread: &mut HashSet<&str>) {
    for frame in frames.iter().rev() {
        if unread.is_empty() {
            return;
        }
        match frame {
            VerifierFrame::Enter { expression, .. } => note_reads(expression, unread),
            VerifierFrame::ResumeBinaryLeft { right, .. } => note_reads(right, unread),
            VerifierFrame::ResumeIfCondition {
                then_branch,
                else_branch,
                ..
            } => {
                note_reads(then_branch, unread);
                note_reads(else_branch, unread);
            }
            VerifierFrame::ResumeMatchScrutinee { arms, .. } => {
                for arm in *arms {
                    if let Some(guard) = &arm.guard {
                        note_reads(guard, unread);
                    }
                    note_reads(&arm.value, unread);
                }
            }
            VerifierFrame::ResumeCallArgument { args, index, .. }
            | VerifierFrame::ResumeMethodArgument { args, index, .. } => {
                for argument in args.iter().skip(index + 1) {
                    note_reads(argument, unread);
                }
            }
            VerifierFrame::ResumeMethodReceiver { args, .. } => {
                for argument in *args {
                    note_reads(argument, unread);
                }
            }
            VerifierFrame::ResumeRecordField { fields, index, .. }
            | VerifierFrame::ResumeVariantField { fields, index, .. }
            | VerifierFrame::ResumeUpdateField { fields, index, .. } => {
                for field in fields.iter().skip(index + 1) {
                    note_reads(&field.value, unread);
                }
            }
            VerifierFrame::ResumeUpdateBase { fields, .. } => {
                for field in *fields {
                    note_reads(&field.value, unread);
                }
            }
            VerifierFrame::ResumeBlockStatement {
                statements,
                index,
                tail,
                ..
            } => {
                note_rest(statements, index + 1, tail, unread);
                return;
            }
            // The condition and the body of a loop run again after the body.
            VerifierFrame::ResumeWhileBody {
                statements,
                index,
                tail,
                ..
            }
            | VerifierFrame::ResumeForSource {
                statements,
                index,
                tail,
                ..
            }
            | VerifierFrame::ResumeForBody {
                statements,
                index,
                tail,
                ..
            } => {
                note_rest(statements, *index, tail, unread);
                return;
            }
            VerifierFrame::ResumeBlockTail { .. }
            | VerifierFrame::ResumeLexicalReturn { .. }
            | VerifierFrame::ResumeClosure { .. } => return,
            _ => {}
        }
    }
}

impl IterativeVerifier<'_, '_, '_> {
    /// Prepares the bindings of `scope` for the copy that a block takes. Call
    /// it while the frames still end with the continuation of `expression`,
    /// and undo it with [`Self::restore_outer_loans`] once the block has its
    /// own scope.
    pub(in crate::source_verify::iterative) fn hold_outer_loans(
        &mut self,
        expression: &Expr,
        scope: usize,
    ) -> Option<Adjusted> {
        // The saved receivers keep the release rule that they were saved with.
        #[cfg(test)]
        if self.extended_before_799 || self.operators_before_799 || self.recovery_legacy {
            return None;
        }
        match &expression.kind {
            ExprKind::Block { .. } => {}
            ExprKind::LexicalExit { .. } => {
                // An operand shares the scope that the exit ends, such as the
                // one of a match arm, so nothing is put back.
                take_outer_loans(&mut self.scopes[scope].bindings);
                return None;
            }
            _ => return None,
        }
        let bindings = &self.scopes[scope].bindings;
        let borrows = self.scopes[scope].local_borrow_count != 0;
        let holds = bindings.values().any(|binding| {
            binding
                .active_loans
                .iter()
                .any(|loan| loan.id.borrower == OUTER_VIEW)
        });
        if !borrows && !holds {
            return None;
        }
        if has_no_normal_completion(expression) {
            let removed = take_outer_loans(&mut self.scopes[scope].bindings);
            return Some(Adjusted::Removed(removed));
        }
        let candidates = bindings
            .iter()
            .filter_map(|(name, binding)| {
                let origin = binding.borrow_origin.as_ref()?;
                let loan = outer_loan(origin);
                let owner = bindings.get(&origin.root)?;
                (!owner.active_loans.contains(&loan)).then(|| (name, origin.root.clone(), loan))
            })
            .collect::<Vec<_>>();
        if candidates.is_empty() {
            return None;
        }
        let mut unread = candidates
            .iter()
            .map(|(name, _, _)| name.as_str())
            .collect::<HashSet<_>>();
        note_continuation(&self.frames, &mut unread);
        let mut added = candidates
            .into_iter()
            .filter(|(name, _, _)| !unread.contains(name.as_str()))
            .map(|(_, root, loan)| (root, loan))
            .collect::<Vec<_>>();
        drop(unread);
        let bindings = &mut self.scopes[scope].bindings;
        added.retain(|(root, loan)| {
            bindings
                .get_mut(root)
                .is_some_and(|owner| owner.active_loans.insert(loan.clone()))
        });
        (!added.is_empty()).then_some(Adjusted::Added(added))
    }

    pub(in crate::source_verify::iterative) fn restore_outer_loans(
        &mut self,
        scope: usize,
        adjusted: Option<Adjusted>,
    ) {
        let bindings = &mut self.scopes[scope].bindings;
        match adjusted {
            None => {}
            Some(Adjusted::Added(loans)) => {
                for (root, loan) in loans {
                    if let Some(owner) = bindings.get_mut(&root) {
                        owner.active_loans.remove(&loan);
                    }
                }
            }
            Some(Adjusted::Removed(loans)) => {
                for (root, loan) in loans {
                    if let Some(owner) = bindings.get_mut(&root) {
                        owner.active_loans.insert(loan);
                    }
                }
            }
        }
    }
}
