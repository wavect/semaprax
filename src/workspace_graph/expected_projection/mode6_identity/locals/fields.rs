//! An ordinary projection has BASE + 1 and another explicit field slot.
//! FinishProject appends exactly one field to the named Place. Retain the
//! entire base, BASE and one field, including the result/cleanup allowance.
//! This proof establishes no scalar fact and never inspects attached HIR.
use super::{primitive, Context, Declared, Expr, ExprKind, Function};
use crate::ast::{Type, TypeDeclarationKind};
use crate::workspace_graph::AuthoredKind;

// Pay each attempted type or field lookup (including misses) before use.
// 64 eight-byte words cover the borrowed rows, arguments, iterators,
// comparisons, index and results. The existing declaration-order walk owns
// the only stack and Names storage. No new directory or recursive walk.
pub(super) const LOOKUP: usize = 512;

// Same one-byte role as the old in-scope bit. Zero is out of scope, MAX
// is an ordinary visible binding and MAX-1 a view. Only 1..=16 are local
// type indices. Calls and scalar reads still see exactly their original scope.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Scope(u8);

impl Scope {
    pub(super) const VISIBLE: Self = Self(u8::MAX);
    pub(super) const VIEW: Self = Self(u8::MAX - 1);

    pub(super) fn visible(self) -> bool {
        self.0 != 0
    }

    pub(super) fn parameter(function: &Function, declared: &Declared<'_, '_, '_>) -> Option<Self> {
        match function.params.first().map(|p| &p.ty) {
            Some(Type::Named { name, arguments }) if arguments.is_empty() => {
                declared.scratch.reserve(LOOKUP)?;
                Some(Self::record(name, declared))
            }
            _ => Some(Self::VISIBLE),
        }
    }

    pub(super) fn initializer(value: &Expr, declared: &Declared<'_, '_, '_>) -> Option<Self> {
        match &value.kind {
            ExprKind::ConstructRecord {
                type_name,
                type_arguments,
                ..
            } if type_arguments.is_empty() => {
                declared.scratch.reserve(LOOKUP)?;
                Some(Self::record(type_name, declared))
            }
            _ => Some(Self::VISIBLE),
        }
    }

    fn record(name: &str, declared: &Declared<'_, '_, '_>) -> Self {
        let p = declared.program;
        if name.is_empty()
            || name.len() > 64
            || p.types.len() > 16
            || p.module_uses.len() > 16
            || !p.interfaces.is_empty()
            || p.module_uses.iter().any(|u| u.alias == name)
        {
            return Self::VISIBLE;
        }
        let mut rows = p.types.iter().enumerate().filter(|(_, t)| t.name == name);
        let Some((index, row)) = rows.next() else {
            return Self::VISIBLE;
        };
        if rows.next().is_some()
            || !row.type_parameters.is_empty()
            || !row.explicit_id
            || row.stable_id.is_empty()
            || row.stable_id.len() > 64
            || !matches!(&row.kind, TypeDeclarationKind::Record { fields } if fields.len() <= 8)
            || !declared
                .authored
                .get(row.stable_id.as_str())
                .is_some_and(|entry| {
                    entry.kind == AuthoredKind::Type
                        && entry.explicit
                        && entry.module == p.module
                        && std::ptr::eq(entry.path, p.path.as_str())
                        && entry.ty.is_some_and(|ty| std::ptr::eq(ty, row))
                })
        {
            return Self::VISIBLE;
        }
        Self((index + 1) as u8)
    }
}

pub(super) fn direct(expression: &Expr, context: &Context<'_, '_, '_, '_>) -> bool {
    let (Some(first), Some(calls), ExprKind::Project { base, field, .. }) =
        (context.fields, &context.calls, &expression.kind)
    else {
        return false;
    };
    let ExprKind::Var(root) = &base.kind else {
        return false;
    };
    if root.is_empty()
        || root.len() > 64
        || root == "result"
        || field.is_empty()
        || field.len() > 64
    {
        return false;
    }
    let scope = if calls.parameter == Some(root.as_str()) {
        first
    } else if let Some(binding) = context.counts.get(root) {
        binding.scope
    } else {
        return false;
    };
    if !scope.visible() || scope == Scope::VISIBLE || scope == Scope::VIEW {
        return false;
    }
    let p = context.declared.program;
    let Some(row) = p.types.get(usize::from(scope.0 - 1)) else {
        return false;
    };
    let TypeDeclarationKind::Record { fields } = &row.kind else {
        return false;
    };
    let mut matches = fields.iter().filter(|f| f.name == *field);
    let Some(f) = matches.next() else {
        return false;
    };
    matches.next().is_none()
        && f.explicit_id
        && !f.stable_id.is_empty()
        && f.stable_id.len() <= 64
        && (primitive(&f.ty) || f.ty == Type::String)
        && context
            .declared
            .authored
            .get(f.stable_id.as_str())
            .is_some_and(|entry| {
                entry.kind == AuthoredKind::Other
                    && entry.module == p.module
                    && std::ptr::eq(entry.path, p.path.as_str())
            })
}
