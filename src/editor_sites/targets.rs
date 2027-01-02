//! Targets of callable locals in one checked function, for editor navigation.
//!
//! Resolution follows checked value identities through immutable aliases,
//! blocks and branches. It never matches a spelling or a compatible signature.
//! Any value it cannot follow leaves the set open.
use crate::hir::{
    ResolvedExpr, ResolvedExprKind, ResolvedFunction, ResolvedStatement, ResolvedType,
};
use std::collections::{BTreeMap, BTreeSet};

const MAX_DEPTH: usize = 128;

#[derive(Default)]
pub(super) struct Flow<'a> {
    /// Known declarations, in identity order.
    pub(super) targets: BTreeSet<&'a str>,
    /// Some path can supply a value that is not in `targets`.
    open: bool,
}

impl<'a> Flow<'a> {
    fn unknown() -> Self {
        Self {
            targets: BTreeSet::new(),
            open: true,
        }
    }

    fn join(&mut self, other: Self) {
        self.targets.extend(other.targets);
        self.open |= other.open;
    }

    pub(super) fn resolution(&self) -> &'static str {
        match (self.open, self.targets.len()) {
            (true, _) | (false, 0) => "dynamic",
            (false, 1) => "exact",
            (false, _) => "possible",
        }
    }
}

/// Callable locals by value identity, each with its source name.
pub(super) struct Bindings<'a>(BTreeMap<&'a str, (&'a str, Flow<'a>)>);

impl<'a> Bindings<'a> {
    /// A callback parameter is supplied by the caller, so it starts open.
    pub(super) fn new(function: &'a ResolvedFunction) -> Self {
        let params = function.params.iter();
        Self(
            params
                .filter(|param| matches!(param.ty, ResolvedType::Function { .. }))
                .map(|param| (param.id.as_str(), (param.name.as_str(), Flow::unknown())))
                .collect(),
        )
    }

    pub(super) fn get(&self, root: &str) -> Option<&(&'a str, Flow<'a>)> {
        self.0.get(root)
    }

    /// Record the callable lets of one block. An initializer can read only
    /// bindings that were recorded before it. A recorded let is not evaluated
    /// again when the traversal later reaches a nested block.
    pub(super) fn block(&mut self, statements: &'a [ResolvedStatement], depth: usize) {
        for statement in statements {
            let ResolvedStatement::Let {
                binding,
                mutable,
                value,
                ..
            } = statement
            else {
                continue;
            };
            if !matches!(binding.ty, ResolvedType::Function { .. })
                || self.0.contains_key(binding.id.as_str())
            {
                continue;
            }
            let flow = if *mutable {
                Flow::unknown()
            } else {
                self.value(value, depth + 1)
            };
            self.0
                .insert(binding.id.as_str(), (binding.name.as_str(), flow));
        }
    }

    fn value(&mut self, expr: &'a ResolvedExpr, depth: usize) -> Flow<'a> {
        if depth > MAX_DEPTH {
            return Flow::unknown();
        }
        match &expr.kind {
            ResolvedExprKind::FunctionReference { target } => Flow {
                targets: BTreeSet::from([target.as_str()]),
                open: false,
            },
            ResolvedExprKind::Place(place) if place.projections.is_empty() => {
                match self.get(place.root.as_str()) {
                    Some((_, known)) => Flow {
                        targets: known.targets.clone(),
                        open: known.open,
                    },
                    None => Flow::unknown(),
                }
            }
            ResolvedExprKind::Block { statements, tail } => {
                self.block(statements, depth + 1);
                self.value(tail, depth + 1)
            }
            ResolvedExprKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                let mut flow = self.value(then_branch, depth + 1);
                flow.join(self.value(else_branch, depth + 1));
                flow
            }
            ResolvedExprKind::Match { arms, .. } => {
                let mut flow = Flow::default();
                for arm in arms {
                    flow.join(self.value(&arm.value, depth + 1));
                }
                flow
            }
            // This path leaves before it can supply a value.
            ResolvedExprKind::LexicalExit { .. } => Flow::default(),
            _ => Flow::unknown(),
        }
    }
}
