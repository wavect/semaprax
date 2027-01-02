//! Source syntax provenance; semantic visitors use the normalized Let value.
use super::{Expr, ExprKind};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum LetSyntax {
    #[default]
    Authored,
    StatementIf(StatementIfSyntax),
    /// Parser-generated discard of a nonliteral statement branch tail.
    BranchTail,
    /// Parser-minted scalar expression statement, normalized to an immutable let.
    ExpressionStatement,
    /// Parser-minted counter, limit, or item binding of a range, text, or vector `for`.
    RangeFor,
    /// `@audit("reason")` in front of a `let` or expression statement that is
    /// one call. Optional analyses list the reason; checking ignores it.
    Audited(Box<AuditedCall>),
    /// The `decreases` clause of a function or `while`: the first statement of
    /// the body binds the measure as `i64` to a name no source can read.
    Decreases,
    /// The check of a loop `invariant` in front of the loop.
    InvariantEntry,
    /// The same check after a pass: in front of the condition of a `while`, or
    /// of the body where the condition is `true`.
    InvariantPass,
    /// The parser's temporary for a two-name scoped pair.
    ScopedPair(ScopedPairSyntax),
    /// One named call of a `tasks { ... join name }` scope. Every statement of
    /// such a block has this marker and its tail names one of them.
    Task,
}

/// The two source offsets are provenance, never authority to hide a binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopedPairSyntax {
    pub(crate) left: usize,
    pub(crate) right: usize,
}

impl ScopedPairSyntax {
    pub fn matches(&self, left: usize, right: usize) -> bool {
        (self.left, self.right) == (left, right)
    }
}

/// A recorded reason. It grants no authority and never reaches checked HIR.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AuditedCall {
    pub(crate) reason: String,
    /// Written as an expression statement `f(x);`, not as a `let`.
    pub(crate) discarded: bool,
}

impl AuditedCall {
    pub fn reason(&self) -> &str {
        &self.reason
    }

    /// The one call a statement value is, also behind `?` or as the last step
    /// of the block that `println` stands for.
    pub fn call(mut value: &Expr) -> Option<&Expr> {
        loop {
            value = match &value.kind {
                ExprKind::Block { tail, .. } => tail,
                ExprKind::Try { operand } => operand,
                ExprKind::Call { .. } | ExprKind::MethodCall { .. } => return Some(value),
                _ => return None,
            };
        }
    }
}

/// Only the parser mints this marker. It carries no alternate expression tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StatementIfSyntax {
    pub(crate) branches: Vec<BranchTail>,
    pub(crate) alternative: Option<BranchTail>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BranchTail {
    Absent,
    Retained,
    Discarded,
}

impl StatementIfSyntax {
    pub fn branches(&self) -> &[BranchTail] {
        &self.branches
    }
    pub fn alternative(&self) -> Option<BranchTail> {
        self.alternative
    }
}
