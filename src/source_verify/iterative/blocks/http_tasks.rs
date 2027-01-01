//! The task scope whose rows have an effect.
//!
//! Every row is `let r = f();` for a direct, monomorphic `fn() -> bool` whose
//! `uses` row is `network.http`, alone or beside its recorded provider mode.
//! A row reads no sibling, so the rows are independent and `join` may name
//! any of them. A scope that mixes such a row with a pure one is refused.
//!
//! This admits a shape and grants nothing. The ordinary call check still
//! requires the enclosing function to declare each effect, and the reference
//! schedule still runs the rows in source order.

use crate::ast::{Expr, ExprKind, LetSyntax, Statement, Type};
use crate::source_verify::provider_mode::HTTP_RECORDED;
use crate::source_verify::IterativeVerifier;

impl IterativeVerifier<'_, '_, '_> {
    /// The answer depends on the whole scope, so every statement of it agrees.
    pub(super) fn http_task_scope(
        &self,
        statements: &[Statement],
        tail: &Expr,
        scope: usize,
    ) -> bool {
        let http = crate::network_io_ops::NETWORK_HTTP_EFFECT;
        let bindings = &self.scopes[scope].bindings;
        let mut rows = Vec::with_capacity(statements.len());
        for statement in statements {
            let Statement::Let {
                syntax: LetSyntax::Task,
                name,
                mutable: false,
                declared: None,
                value,
                ..
            } = statement
            else {
                return false;
            };
            let ExprKind::Call {
                name: callee,
                type_arguments,
                args,
            } = &value.kind
            else {
                return false;
            };
            if !type_arguments.is_empty() || !args.is_empty() {
                return false;
            }
            rows.push((name, callee));
        }
        let is_task = |word: &String| rows.iter().any(|(task, _)| *task == word);
        matches!(&tail.kind, ExprKind::Var(joined) if is_task(joined))
            && rows.iter().all(|(_, callee)| {
                !is_task(callee)
                    && !bindings.contains_key(callee.as_str())
                    && self.functions.get(callee.as_str()).is_some_and(|target| {
                        let f = target.payload();
                        f.type_parameters.is_empty()
                            && f.params.is_empty()
                            && f.yields.is_none()
                            && f.session_follows().is_none()
                            && f.return_type == Type::Bool
                            && f.effects.iter().any(|effect| effect == http)
                            && f.effects
                                .iter()
                                .all(|effect| effect == http || effect == HTTP_RECORDED)
                    })
            })
    }
}
