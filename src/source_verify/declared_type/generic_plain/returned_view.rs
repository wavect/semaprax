//! Where a refused returned view comes from. `SPX-O116` and `SPX-T264` stand on
//! the signature; the related locations added here name the returned expression
//! and the owner it borrows, and say whether that owner outlives the call.
//!
//! This explains a refusal and admits nothing. A source that the walk does not
//! know adds no location, so a label never guesses an owner.

use crate::ast::{Expr, ExprKind, Function, LexicalExitKind, ParamMode, Span, Statement, Type};
use crate::byte_ops::ByteOp;
use crate::diagnostic::related::{RelatedLocation, MAX_RELATED};
use crate::diagnostic::Diagnostic;
use std::collections::{HashMap, HashSet};

/// Attach the origins of the returned view to the refusals of `function`.
pub(super) fn explain(function: &Function, diagnostics: &mut [Diagnostic]) {
    if !is_view(&function.return_type) {
        return;
    }
    let refused = |row: &Diagnostic| {
        matches!(row.code, "SPX-O116" | "SPX-T264")
            && row.span == Some(function.span)
            && row.message.contains("cannot return borrowed")
    };
    if !diagnostics.iter().any(refused) {
        return;
    }
    let Some(names) = Names::of(function) else {
        return;
    };
    let origins = names.origins();
    for row in diagnostics.iter_mut().filter(|row| refused(row)) {
        for origin in origins.iter().take(MAX_RELATED) {
            *row = row.clone().with_related(origin.result());
        }
        // One owner leaves room for its declaration.
        if let [origin] = origins.as_slice() {
            *row = row
                .clone()
                .with_related(RelatedLocation::declared(origin.owner, origin.declared));
        }
    }
}

fn is_view(ty: &Type) -> bool {
    matches!(ty, Type::Str | Type::SliceU8)
}

struct Origin<'a> {
    owner: &'a str,
    declared: Span,
    /// The function owns the value, so it is gone when the caller resumes.
    ends: bool,
    /// The returned expression that carries the view out.
    result: Span,
}

impl Origin<'_> {
    fn result(&self) -> RelatedLocation {
        let owner = self.owner;
        RelatedLocation {
            path: None,
            span: self.result,
            label: if self.ends {
                format!("this result borrows `{owner}`, which ends when the function returns")
            } else {
                format!("this result borrows parameter `{owner}`, which outlives the call")
            },
            owner: None,
        }
    }
}

#[derive(Clone, Copy)]
struct Local<'a> {
    name_span: Span,
    mutable: bool,
    value: &'a Expr,
    scope: usize,
}

/// The `let` names of a body by lexical scope, and its returned expressions.
struct Names<'a> {
    function: &'a Function,
    /// The enclosing scope and the names of each scope. Scope 0 is the function.
    scopes: Vec<(usize, HashMap<&'a str, Local<'a>>)>,
    blocks: HashMap<*const Expr, usize>,
    results: Vec<(&'a Expr, usize)>,
    locals: usize,
}

impl<'a> Names<'a> {
    fn of(function: &'a Function) -> Option<Self> {
        let mut names = Self {
            function,
            scopes: vec![(0, HashMap::new())],
            blocks: HashMap::new(),
            results: vec![(&function.body, 0)],
            locals: 0,
        };
        let mut nodes = vec![(&function.body, 0)];
        let mut budget = 4096usize;
        while let Some((node, mut scope)) = nodes.pop() {
            if budget == 0 || nodes.len() > 4096 || names.scopes.len() > 256 {
                return None;
            }
            budget -= 1;
            match &node.kind {
                // Match and loop bindings need their own lexical identities.
                ExprKind::Match { .. } => return None,
                // A closure has results and names of its own.
                ExprKind::Closure { .. } => continue,
                ExprKind::LexicalExit {
                    kind: LexicalExitKind::Return,
                    value: Some(value),
                } => names.results.push((value, scope)),
                ExprKind::Block { statements, .. } => {
                    names.scopes.push((scope, HashMap::new()));
                    scope = names.scopes.len() - 1;
                    names.blocks.insert(node, scope);
                    for statement in statements {
                        if matches!(
                            statement,
                            Statement::For { .. }
                                | Statement::ForBorrow { .. }
                                | Statement::ForOwn { .. }
                        ) {
                            return None;
                        }
                        if let Statement::Let {
                            name,
                            name_span,
                            mutable,
                            value,
                            ..
                        } = statement
                        {
                            names.locals += 1;
                            if names.locals > 1024
                                || names.scopes[scope].1.contains_key(name.as_str())
                            {
                                return None;
                            }
                            names.scopes[scope].1.insert(
                                name,
                                Local {
                                    name_span: *name_span,
                                    mutable: *mutable,
                                    value,
                                    scope,
                                },
                            );
                        }
                    }
                }
                _ => {}
            }
            node.for_each_child(|child| nodes.push((child, scope)));
        }
        Some(names)
    }

    fn local(&self, name: &str, mut scope: usize, at: usize) -> Option<Local<'a>> {
        loop {
            let (parent, names) = &self.scopes[scope];
            if let Some(local) = names.get(name).filter(|local| local.name_span.start < at) {
                return Some(*local);
            }
            if scope == 0 {
                return None;
            }
            scope = *parent;
        }
    }

    /// One origin per owner. An owner that ends comes first, then source order.
    fn origins(&self) -> Vec<Origin<'a>> {
        let mut found = Vec::<Origin<'a>>::new();
        let mut seen = HashSet::<*const Expr>::new();
        // The span is that of the returned expression, once the walk is past
        // the blocks and branches that only select it.
        let mut pending = self
            .results
            .iter()
            .map(|(result, scope)| (*result, *scope, None::<Span>))
            .collect::<Vec<_>>();
        let mut budget = 4096usize;
        while let Some((view, scope, result)) = pending.pop() {
            if budget == 0 || pending.len() > 4096 {
                return Vec::new();
            }
            budget -= 1;
            if !seen.insert(view) {
                continue;
            }
            let site = result.unwrap_or(view.span);
            match &view.kind {
                ExprKind::Block { tail, .. } => {
                    let inner = self.blocks.get(&std::ptr::from_ref(view));
                    pending.push((tail, inner.copied().unwrap_or(scope), result));
                }
                ExprKind::If {
                    then_branch,
                    else_branch,
                    ..
                } => pending.extend([
                    (&**then_branch, scope, result),
                    (&**else_branch, scope, result),
                ]),
                ExprKind::Match { arms, .. } => {
                    pending.extend(arms.iter().map(|arm| (&arm.value, scope, result)));
                }
                ExprKind::Var(name) => match self.local(name, scope, view.span.start) {
                    // A name of a view is a reborrow of what it was bound to.
                    Some(local) if !local.mutable => {
                        pending.push((local.value, local.scope, Some(site)));
                    }
                    Some(_) => {}
                    None => found.extend(
                        self.parameter(name, site)
                            .filter(|(ty, _)| is_view(ty))
                            .map(|(_, origin)| origin),
                    ),
                },
                ExprKind::Call { name, args, .. } => {
                    let Some(source) = args.first() else {
                        continue;
                    };
                    match crate::byte_ops::by_name(name) {
                        Some(ByteOp::StrAsBytes | ByteOp::Range) => {
                            pending.push((source, scope, Some(site)));
                        }
                        Some(ByteOp::ArrayAsSlice) => {
                            found.extend(self.owner(source, scope, site, true));
                        }
                        Some(ByteOp::BytesAsSlice | ByteOp::StringAsStr) => {
                            found.extend(self.owner(source, scope, site, false));
                        }
                        _ if name == crate::vec_ops::string_slot::NAME
                            || name == crate::vec_field::NAME =>
                        {
                            found.extend(self.owner(source, scope, site, false));
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        found.sort_by_key(|origin| (!origin.ends, origin.result.start, origin.declared.start));
        let mut owners = HashSet::new();
        found.retain(|origin| owners.insert((origin.owner, origin.declared.start)));
        found
    }

    /// The owner that the place `place` belongs to. A name bound to another
    /// place can be a second name of a borrowed parameter, so it is followed;
    /// a name of a `copied` value, an array, is an owner of its own.
    fn owner(
        &self,
        mut place: &'a Expr,
        mut scope: usize,
        result: Span,
        copied: bool,
    ) -> Option<Origin<'a>> {
        let mut first = None;
        // An invalid program can bind a name to itself.
        let mut follow = self.locals;
        loop {
            match &place.kind {
                ExprKind::Project { base, .. } => place = base,
                ExprKind::Var(name) => {
                    let Some(local) = self.local(name, scope, place.span.start) else {
                        let (_, parameter) = self.parameter(name, result)?;
                        return if parameter.ends {
                            first.or(Some(parameter))
                        } else {
                            Some(parameter)
                        };
                    };
                    if local.mutable {
                        return None;
                    }
                    follow = follow.checked_sub(1)?;
                    first = first.or(Some(Origin {
                        owner: name,
                        declared: local.name_span,
                        ends: true,
                        result,
                    }));
                    if copied {
                        return first;
                    }
                    (place, scope) = (local.value, local.scope);
                }
                // The selected place can be owned or borrowed.
                ExprKind::Block { .. } | ExprKind::If { .. } | ExprKind::Match { .. } => {
                    return None
                }
                _ => return first,
            }
        }
    }

    fn parameter(&self, name: &str, result: Span) -> Option<(&'a Type, Origin<'a>)> {
        let param = self.function.params.iter().find(|p| p.name == name)?;
        let ends = match param.mode {
            ParamMode::Borrow => false,
            ParamMode::Value | ParamMode::Own => true,
            ParamMode::Shared => return None,
        };
        Some((
            &param.ty,
            Origin {
                owner: &param.name,
                declared: param.span,
                ends: ends && !is_view(&param.ty),
                result,
            },
        ))
    }
}
