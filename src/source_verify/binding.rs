//! Per-variable ownership state carried by source verification: bindings,
//! invocation-local loans, borrow origins, the availability lattice, and the
//! checked value produced by every expression.

use crate::ast::{ParamMode, Type};
use std::collections::{BTreeSet, HashMap, HashSet};

#[derive(Clone, Debug)]
pub(super) struct Binding {
    /// Reconstructed only for a fresh local in the active contract clause.
    pub(super) contract_local: bool,
    pub(super) traversal_row: Option<Box<super::record_traversal::Row>>,
    pub(super) ty: Type,
    pub(super) mode: ParamMode,
    pub(super) availability: Availability,
    pub(super) moved_places: HashMap<Vec<String>, Availability>,
    pub(super) definitely_partial: HashSet<Vec<String>>,
    pub(super) native_unit_discard: bool,
    /// Explicit Mutation v1: only local `let mut` bindings are mutable.
    pub(super) mutable: bool,
    /// Exact invocation-local shared loans currently protecting this place.
    /// A set, rather than a Boolean or counter, makes nested settlement
    /// remove only the loan it created.
    pub(super) active_loans: BTreeSet<SourceLoan>,
    /// Ultimate local owner protected by this borrowed slice binding. Slice
    /// aliases and ranges retain this origin instead of treating the parent
    /// descriptor as independently owned storage.
    pub(super) borrow_origin: Option<BorrowOrigin>,
}

impl Binding {
    /// The mode of a read of the whole binding. A `str` is a view under every
    /// name; only the name that an arm of a `match` gives to a text of a node
    /// is itself bound by value, since no owner in the function lends it.
    pub(super) fn read_mode(&self) -> ParamMode {
        if self.ty == Type::Str {
            ParamMode::Borrow
        } else {
            self.mode
        }
    }

    /// Whether this is such a name: another node may share the text.
    pub(super) fn is_node_text(&self) -> bool {
        self.ty == Type::Str && self.mode == ParamMode::Value
    }
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct SourceLoan {
    pub(super) id: SourceLoanId,
    pub(super) projections: Vec<String>,
}

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) struct SourceLoanId {
    pub(super) borrower: String,
    pub(super) start: usize,
    pub(super) end: usize,
    line: usize,
    column: usize,
}

impl SourceLoanId {
    pub(super) fn at(borrower: String, span: crate::ast::Span) -> Self {
        Self {
            borrower,
            start: span.start,
            end: span.end,
            line: span.line,
            column: span.column,
        }
    }

    pub(super) fn location(&self) -> crate::diagnostic::RelatedLocation {
        crate::diagnostic::RelatedLocation {
            path: None,
            span: crate::ast::Span {
                start: self.start,
                end: self.end,
                line: self.line,
                column: self.column,
            },
            label: "this borrow is still in use".to_owned(),
            owner: None,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct BorrowOrigin {
    pub(super) root: String,
    pub(super) projections: Vec<String>,
    pub(super) loan: SourceLoanId,
    pub(super) parent: Option<SourceLoanId>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Availability {
    Available,
    Moved,
    MaybeMoved,
}

impl Availability {
    pub(super) fn join(self, other: Self) -> Self {
        if self == other {
            self
        } else {
            Availability::MaybeMoved
        }
    }
}

#[derive(Clone, Debug)]
pub(super) struct CheckedValue {
    pub(super) ty: Type,
    pub(super) mode: ParamMode,
    pub(super) native_unit: bool,
}

impl CheckedValue {
    pub(super) fn value(ty: Type) -> Self {
        // A literal of a uniquely-owned type is one fresh owner, not a Copy
        // value. Keep source verification aligned with resolved HIR so the
        // value can cross exactly one ownership-taking call boundary.
        let mode = if ty.is_uniquely_owned() {
            ParamMode::Own
        } else {
            ParamMode::Value
        };
        Self {
            ty,
            mode,
            native_unit: false,
        }
    }

    pub(super) fn returned(ty: Type, contains_resource: bool) -> Self {
        let mode = if contains_resource || ty.is_uniquely_owned() {
            ParamMode::Own
        } else {
            ParamMode::Value
        };
        Self {
            ty,
            mode,
            native_unit: false,
        }
    }
}
