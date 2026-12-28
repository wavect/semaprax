//! SPX-LINT014: a computed value that nothing reads.
//!
//! `let valid = check(order);` followed by code that never reads `valid`
//! usually means that a test was written and then forgotten. The rule reports a
//! binding or a dropped call when the initializer can only matter through its
//! value, and an unread `Result` in any case, because its error goes unnoticed.
//! Everything that may act in another way keeps it silent: effects, moved
//! owners, assignments, `?`, exits and calls through a function value.
use super::{location, scalar_literal, Advice, Location, Program, Rule, Span};
use semaprax::ast::{expression_statement, BinaryOp, Expr, ExprKind, LetSyntax, Statement};
use semaprax::hir::{
    self, FunctionInstanceId, OwnershipMode, ResolvedExpr, ResolvedExprKind as E, ResolvedFunction,
    ResolvedStatement, ResolvedType,
};
use semaprax::project::CheckedModule;
use std::collections::{BTreeMap, BTreeSet};

/// Every function that a checked call can name, dependencies included.
pub(super) struct Functions<'a> {
    by_id: BTreeMap<&'a str, &'a ResolvedFunction>,
    by_instance: BTreeMap<&'a FunctionInstanceId, &'a ResolvedFunction>,
    /// Functions that a module other than their own calls.
    pub(super) imported: BTreeSet<&'a str>,
    /// Some type is a resource, whose end may call the host.
    pub(super) resources: bool,
}

impl<'a> Functions<'a> {
    pub(super) fn new(modules: &[CheckedModule<'a>]) -> Self {
        let functions = modules.iter().flat_map(|module| &module.functions);
        let instances = modules.iter().flat_map(|module| &module.instances);
        let mut imported = BTreeSet::new();
        for module in modules {
            let own: BTreeSet<_> = module.functions.iter().map(|f| f.id.as_str()).collect();
            let instances = module.instances.iter().map(|instance| &instance.function);
            for function in module.functions.iter().copied().chain(instances) {
                hir::function_value::walk(function, |expr| {
                    if let E::Call { callee, .. } = &expr.kind {
                        if !own.contains(callee.as_str()) {
                            imported.insert(callee.as_str());
                        }
                    }
                });
            }
        }
        let mut types = modules.iter().flat_map(|module| &module.types);
        Self {
            imported,
            resources: types
                .any(|ty| matches!(ty.kind, hir::ResolvedTypeDeclarationKind::Resource { .. })),
            by_id: functions.map(|f| (f.id.as_str(), *f)).collect(),
            by_instance: instances.map(|i| (&i.id, &i.function)).collect(),
        }
    }

    /// The function `id` has no parameters.
    pub(super) fn takes_nothing(&self, id: &str) -> bool {
        self.by_id.get(id).is_some_and(|f| f.params.is_empty())
    }

    pub(super) fn called(&self, expr: &ResolvedExpr) -> Option<&'a ResolvedFunction> {
        match &expr.kind {
            E::Call {
                instance: Some(instance),
                ..
            } => self.by_instance.get(instance).copied(),
            E::Call { callee, .. } => self.by_id.get(callee.as_str()).copied(),
            _ => None,
        }
    }

    /// The call declares no effect, or is a compiler-owned operation inside the
    /// program.
    pub(super) fn effectless(&self, expr: &ResolvedExpr) -> bool {
        match (self.called(expr), &expr.kind) {
            (Some(function), _) => function.effects.is_empty() && function.yields.is_none(),
            (None, E::Call { callee, .. }) => {
                let id = callee.as_str();
                id.starts_with("core.") && !id.starts_with("core.host.")
            }
            _ => false,
        }
    }

    /// Evaluation matters only through its value or a checked failure.
    fn inert(&self, expr: &ResolvedExpr) -> bool {
        let all = |parts: &[ResolvedExpr]| parts.iter().all(|part| self.inert(part));
        match &expr.kind {
            E::Int(_)
            | E::Int32(_)
            | E::Uint8(_)
            | E::Usize(_)
            | E::Char(_)
            | E::Bool(_)
            | E::Float32(_)
            | E::Float64(_)
            | E::ArrayU8(_)
            | E::RepeatArrayU8 { .. }
            | E::String(_)
            | E::BorrowedUtf8Literal(_)
            | E::BorrowPlace { .. } => true,
            // Reading any other place may move its owner.
            E::Place(_) => copied(&expr.ty),
            E::Unary { value, .. } => self.inert(value),
            E::Binary { op, left, right } => {
                let compares = matches!(
                    op,
                    BinaryOp::Eq
                        | BinaryOp::Ne
                        | BinaryOp::Lt
                        | BinaryOp::Le
                        | BinaryOp::Gt
                        | BinaryOp::Ge
                );
                [left, right]
                    .into_iter()
                    .all(|side| (compares && matches!(side.kind, E::Place(_))) || self.inert(side))
            }
            E::If {
                condition,
                then_branch,
                else_branch,
            } => self.inert(condition) && self.inert(then_branch) && self.inert(else_branch),
            E::Block { statements, tail } => {
                statements.iter().all(|statement| match statement {
                    ResolvedStatement::Let { value, .. }
                    | ResolvedStatement::CopyDiscard { value, .. } => self.inert(value),
                    _ => false,
                }) && self.inert(tail)
            }
            E::ConstructRecord { fields, .. } | E::ConstructVariant { fields, .. } => {
                fields.iter().all(|field| self.inert(&field.value))
            }
            E::Match {
                scrutinee, arms, ..
            } => {
                self.inert(scrutinee)
                    && arms.iter().all(|arm| {
                        arm.guard.as_ref().is_none_or(|guard| self.inert(guard))
                            && self.inert(&arm.value)
                    })
            }
            E::Call { args, .. } if self.effectless(expr) => match self.called(expr) {
                Some(function) => args.iter().zip(&function.params).all(|(arg, param)| {
                    (param.ownership == OwnershipMode::Borrow && matches!(arg.kind, E::Place(_)))
                        || self.inert(arg)
                }),
                None => all(args),
            },
            _ => false,
        }
    }
}

/// Reading a place of this type copies it.
pub(super) fn copied(ty: &ResolvedType) -> bool {
    matches!(
        ty,
        ResolvedType::I64
            | ResolvedType::I32
            | ResolvedType::U8
            | ResolvedType::Usize
            | ResolvedType::Char
            | ResolvedType::Bool
            | ResolvedType::F32
            | ResolvedType::F64
            | ResolvedType::ArrayU8(_)
            | ResolvedType::Str
            | ResolvedType::SliceU8
    )
}

fn is_result(ty: &ResolvedType) -> bool {
    matches!(ty, ResolvedType::Nominal { declaration, .. } if declaration.as_str() == "core.result")
}

struct Unread {
    span: Span,
    /// `None` for a dropped call.
    binding: Option<String>,
    call: Option<String>,
    fails: bool,
}

impl Unread {
    fn subject(&self) -> String {
        let name = self.binding.as_ref().or(self.call.as_ref());
        name.cloned().unwrap_or_default()
    }

    fn advice(&self) -> Advice {
        let message = match (&self.binding, &self.call) {
            (Some(name), Some(call)) if self.fails => {
                format!("`{name}` is never read, so an error from `{call}` goes unnoticed")
            }
            (Some(name), _) if self.fails => {
                format!("`{name}` is never read, so its error goes unnoticed")
            }
            (Some(name), Some(call)) => {
                format!("`{name}` is never read, so the result of `{call}` is ignored")
            }
            (Some(name), None) => format!("`{name}` is computed but never read"),
            (None, call) => format!(
                "the result of `{}` is ignored and the call has no effect",
                call.as_deref().unwrap_or_default()
            ),
        };
        let help = match &self.binding {
            Some(name) if self.fails => format!(
                "handle it with `match` or `?`, or name it `_{name}` if the error does not matter"
            ),
            Some(name) => format!(
                "use the value, remove the statement, or name it `_{name}` if only a failure of \
                 the evaluation matters"
            ),
            None => "use the result, remove the call, or bind it to a name such as `_checked` if \
                     only a failure of the call matters"
                .into(),
        };
        Advice {
            rule: Rule::Unread,
            span: self.span,
            subject: self.subject(),
            message,
            help,
        }
    }
}

/// The name of the called function or method.
fn call(value: &Expr) -> Option<String> {
    match &value.kind {
        ExprKind::Call { name, .. } | ExprKind::MethodCall { method: name, .. } => {
            Some(name.clone())
        }
        _ => None,
    }
}

pub(super) fn collect(
    program: &Program,
    checked: &CheckedModule<'_>,
    functions: &Functions<'_>,
    found: &mut Vec<Advice>,
) {
    let mut authored = BTreeMap::new();
    for function in &program.functions {
        // A name is never shadowed, so any mention may be a read. Bindings of
        // the same name in separate blocks count as read together.
        let mut mentioned = BTreeSet::new();
        let mut bindings = Vec::new();
        function.body.visit_all_nodes(&mut |expr| match &expr.kind {
            ExprKind::Var(name) | ExprKind::Call { name, .. } => {
                mentioned.insert(name.clone());
            }
            ExprKind::Block { statements, .. } => {
                for statement in statements {
                    if let Statement::Assign { name, .. } = statement {
                        mentioned.insert(name.clone());
                    } else if let Statement::Let {
                        syntax: LetSyntax::Authored,
                        name,
                        name_span,
                        value,
                        ..
                    } = statement
                    {
                        // An unread literal is SPX-LINT003.
                        if !name.starts_with('_') && !scalar_literal(&value.kind) {
                            bindings.push((name.clone(), *name_span, call(value)));
                        }
                    } else if let Some(value) = expression_statement::value(statement) {
                        let audited = matches!(
                            statement,
                            Statement::Let {
                                syntax: LetSyntax::Audited(_),
                                ..
                            }
                        );
                        if let (Some(call), false) = (call(value), audited) {
                            let span = value.span;
                            authored.insert(location(span), (None, Some(call), span));
                        }
                    }
                }
            }
            _ => {}
        });
        for (name, span, call) in bindings {
            if !mentioned.contains(&name) {
                authored.insert(location(span), (Some(name), call, span));
            }
        }
    }

    // Concrete instances of one generic function share their source.
    let mut unread = BTreeMap::<Location, Unread>::new();
    if authored.is_empty() {
        return;
    }
    let instances = checked.instances.iter().map(|instance| &instance.function);
    for function in checked.functions.iter().copied().chain(instances) {
        hir::function_value::walk(function, |expr| {
            let E::Block { statements, .. } = &expr.kind else {
                return;
            };
            for statement in statements {
                let (key, value) = match statement {
                    ResolvedStatement::Let { binding, value, .. } => {
                        (location(binding.span), value)
                    }
                    ResolvedStatement::CopyDiscard { value, .. } => (location(value.span), value),
                    _ => continue,
                };
                let Some((binding, call, span)) = authored.get(&key) else {
                    continue;
                };
                // `fn log(n: i64) { … }` ends in a literal its author did not
                // write, and its call is a statement by design.
                let valueless =
                    binding.is_none() && functions.called(value).is_none_or(|f| constant(&f.body));
                let fails = is_result(&value.ty)
                    && !matches!(value.kind, E::Place(_) | E::ConstructVariant { .. });
                if !valueless && (fails || functions.inert(value)) {
                    let value = Unread {
                        span: *span,
                        binding: binding.clone(),
                        call: call.clone(),
                        fails,
                    };
                    unread.insert(key, value);
                }
            }
        });
    }
    found.extend(unread.values().map(Unread::advice));
}

/// Whether the body ends in a literal.
fn constant(body: &ResolvedExpr) -> bool {
    match &body.kind {
        E::Block { tail, .. } => constant(tail),
        E::Int(_) => true,
        _ => false,
    }
}
