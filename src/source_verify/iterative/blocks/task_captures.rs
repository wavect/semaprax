//! Task rows that read or move one value from outside their scope.
//!
//! Such a row is `let r = f(x);` for a direct, pure, monomorphic
//! `fn(borrow Slice<u8>) -> i64` or `fn(own Bytes) -> i64`, where `x` names a
//! whole binding from outside the scope and never a sibling result. An owner
//! may also be one `Bytes` leaf `x.left.payload` of an owned nested byte
//! record. Ordinary scalar rows may surround it. One scope either reads views
//! or moves owners. Views may repeat or overlap. Each owner, identified by its
//! root binding and exact field path, moves at most once.
//!
//! This admits a shape and grants nothing. The ordinary call, move and loan
//! checks still run on each row in source order.

use crate::ast::{ExprKind, LetSyntax, ParamMode, Span, Statement, Type};
use crate::diagnostic::RelatedLocation;
use crate::source_verify::diagnostics::error;
use crate::source_verify::place::{source_place, SourcePlace};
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

struct Capture {
    mode: Mode,
    place: SourcePlace,
    span: Span,
}

impl Capture {
    /// Every captured owner is a `Bytes` leaf, so two of them overlap only when
    /// both the root and the whole field path are equal.
    fn same_place(&self, other: &Self) -> bool {
        self.place.root == other.place.root && self.place.projections == other.place.projections
    }

    /// The place as the source writes it.
    fn display(&self) -> String {
        let mut text = self.place.root.clone();
        for field in &self.place.projections {
            text.push('.');
            text.push_str(field);
        }
        text
    }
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
                    || (capture.mode == Mode::Owner && earlier.same_place(&capture))
            });
        if let Some(first) = conflict {
            let owner = capture.display();
            let (message, help) = if first.mode == capture.mode {
                (
                    format!("owner `{owner}` is moved into two tasks of one scope"),
                    "give each task its own `Bytes`, or let the tasks read one `Slice<u8>` view",
                )
            } else {
                (
                    "a task scope cannot both borrow views and move owners".to_owned(),
                    "use only `borrow Slice<u8>` tasks or only `own Bytes` tasks in one scope",
                )
            };
            let label = format!("`{}` is {} here first", first.display(), first.mode.verb());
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

    /// Only the type and mode of the place are read: an owner that an earlier
    /// row moved keeps both, and its availability belongs to the call check.
    fn capture_row(&self, statements: &[Statement], index: usize, scope: usize) -> Option<Capture> {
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
        let [argument] = args.as_slice() else {
            return None;
        };
        let is_task = |word: &str| {
            statements
                .iter()
                .any(|row| matches!(row, Statement::Let { name, .. } if name == word))
        };
        let bindings = &self.scopes[scope].bindings;
        let place = source_place(argument, bindings, self.types)?;
        if !type_arguments.is_empty()
            || is_task(&place.root)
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
        let whole = place.projections.is_empty();
        let binding = bindings.get(&place.root)?;
        let mode = match (parameter.mode, &parameter.ty) {
            (ParamMode::Borrow, Type::SliceU8) if whole && place.ty == Type::SliceU8 => Mode::View,
            (ParamMode::Own, Type::Bytes)
                if place.ty == Type::Bytes
                    && place.mode == ParamMode::Own
                    && binding.mode == ParamMode::Own
                    && (whole || self.types.is_nested_owned_byte_record(&binding.ty)) =>
            {
                Mode::Owner
            }
            _ => return None,
        };
        pure.then_some(Capture {
            mode,
            place,
            span: argument.span,
        })
    }
}
