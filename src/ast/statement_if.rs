//! Source syntax provenance; semantic visitors use the normalized Let value.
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
