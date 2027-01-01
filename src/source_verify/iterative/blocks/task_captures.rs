//! Task rows that read or move one value from outside their scope.
//!
//! Such a row is `let r = f(x);` for a direct, pure, monomorphic
//! `fn(borrow Slice<u8>) -> i64` or `fn(own Bytes) -> i64`, where `x` names a
//! whole binding from outside the scope and never a sibling result. Ordinary
//! scalar rows may surround it. One scope either reads views or moves owners.
//! Views may repeat or overlap. Each owner moves at most once.
//!
//! This admits a shape and grants nothing. The ordinary call, move and loan
//! checks still run on each row in source order.

use crate::ast::{Expr, ExprKind, LetSyntax, ParamMode, Span, Statement, Type};
use crate::diagnostic::RelatedLocation;
use crate::source_verify::diagnostics::error;
use crate::source_verify::IterativeVerifier;

#[derive(Clone, Copy, Eq, PartialEq)]
enum Mode {
    View,
    Owner,
}

impl Mode {
    fn verb(self) -> &'static str {
        match self {
            Mode::View => "borrowed",
            Mode::Owner => "moved",
        }
    }
}

#[derive(Clone, Copy)]
struct Capture<'s> {
    mode: Mode,
    name: &'s str,
    span: Span,
}

impl IterativeVerifier<'_, '_, '_> {
    /// Whether the row at `index` is an admitted capture shape. A row that
    /// conflicts with an earlier capture has the shape, so it gets `SPX-T399`
    /// with both sites here instead of a refusal of its signature.
    pub(super) fn task_capture(
        &mut self,
        statements: &[Statement],
        index: usize,
        scope: usize,
    ) -> bool {
        let Some(capture) = self.capture_row(statements, index, scope) else {
            return false;
        };
        let conflict = (0..index)
            .filter_map(|earlier| self.capture_row(statements, earlier, scope))
            .find(|earlier| {
                earlier.mode != capture.mode
                    || (capture.mode == Mode::Owner && earlier.name == capture.name)
            });
        if let Some(first) = conflict {
            let (message, help) =
                if first.mode == capture.mode {
                    (
                    format!("owner `{}` is moved into two tasks of one scope", capture.name),
                    "give each task its own `Bytes`, or let the tasks read one `Slice<u8>` view",
                )
                } else {
                    (
                        "a task scope cannot both borrow views and move owners".to_owned(),
                        "use only `borrow Slice<u8>` tasks or only `own Bytes` tasks in one scope",
                    )
                };
            let label = format!("`{}` is {} here first", first.name, first.mode.verb());
            self.diagnostics.push(
                error(self.program, "SPX-T399", message, capture.span)
                    .with_related(RelatedLocation {
                        path: None,
                        span: first.span,
                        label,
                        owner: None,
                    })
                    .with_help(help),
            );
        }
        true
    }

    /// Only the type and mode of the binding are read: an owner that an earlier
    /// row moved keeps both, and its availability belongs to the call check.
    fn capture_row<'s>(
        &self,
        statements: &'s [Statement],
        index: usize,
        scope: usize,
    ) -> Option<Capture<'s>> {
        let Statement::Let {
            syntax: LetSyntax::Task,
            mutable: false,
            declared: None,
            value,
            ..
        } = &statements[index]
        else {
            return None;
        };
        let ExprKind::Call {
            name: callee,
            type_arguments,
            args,
        } = &value.kind
        else {
            return None;
        };
        let [Expr {
            kind: ExprKind::Var(name),
            span,
            ..
        }] = args.as_slice()
        else {
            return None;
        };
        let is_task = |word: &str| {
            statements
                .iter()
                .any(|row| matches!(row, Statement::Let { name, .. } if name == word))
        };
        let bindings = &self.scopes[scope].bindings;
        if !type_arguments.is_empty()
            || is_task(name)
            || is_task(callee)
            || bindings.contains_key(callee.as_str())
        {
            return None;
        }
        let f = self.functions.get(callee.as_str())?.payload();
        let pure = f.type_parameters.is_empty()
            && f.effects.is_empty()
            && f.yields.is_none()
            && f.session_follows().is_none()
            && f.return_type == Type::I64;
        let [parameter] = f.params.as_slice() else {
            return None;
        };
        let binding = bindings.get(name.as_str())?;
        let mode = match (parameter.mode, &parameter.ty) {
            (ParamMode::Borrow, Type::SliceU8) if binding.ty == Type::SliceU8 => Mode::View,
            (ParamMode::Own, Type::Bytes)
                if binding.ty == Type::Bytes && binding.mode == ParamMode::Own =>
            {
                Mode::Owner
            }
            _ => return None,
        };
        pure.then_some(Capture {
            mode,
            name,
            span: *span,
        })
    }
}
