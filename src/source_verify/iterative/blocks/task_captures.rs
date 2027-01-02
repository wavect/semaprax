//! Task rows that read or move one value from outside their scope.
//!
//! Such a row is `let r = f(x);` for a direct, pure, monomorphic
//! `fn(borrow Slice<u8>) -> i64` or `fn(own Bytes) -> i64`, where `x` names a
//! whole binding from outside the scope and never a sibling result. An owner
//! may also be one `Bytes` leaf `x.left.payload` of an owned nested byte
//! record. Ordinary scalar rows may surround it. A reader may accompany
//! a move only when it borrows a disjoint byte owner. Views may repeat
//! or overlap each other. Each owner, identified by its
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
        parent_scope: usize,
    ) -> bool {
        let Some(capture) = self.capture_row(statements, index, scope) else {
            return false;
        };
        let conflict = (0..index)
            .filter_map(|earlier| self.capture_row(statements, earlier, scope))
            .find(|earlier| {
                let (view, owner) = match (earlier.mode, capture.mode) {
                    (Mode::Owner, Mode::Owner) => return earlier.same_place(&capture),
                    (Mode::View, Mode::View) => return false,
                    (Mode::View, Mode::Owner) => (earlier, &capture),
                    (Mode::Owner, Mode::View) => (&capture, earlier),
                };
                // The current scope may have released a reader at its last
                // use. Always consult the bindings at scope entry, so the
                // answer is independent of which task came first.
                let outer = &self.scopes[parent_scope].bindings;
                let origin = outer
                    .get(&view.place.root)
                    .and_then(|binding| binding.borrow_origin.as_ref());
                !self.current.payload().type_parameters.is_empty()
                    || !origin.is_some_and(|origin| {
                        let fields = &origin.projections;
                        let moved = &owner.place.projections;
                        if origin.root == owner.place.root
                            && (fields.starts_with(moved) || moved.starts_with(fields))
                        {
                            return false;
                        }
                        let Some(root) = outer.get(&origin.root) else {
                            return false;
                        };
                        if root.mode != ParamMode::Own {
                            return false;
                        }
                        if fields.is_empty() {
                            return root.ty == Type::Bytes;
                        }
                        // Follow the stored loan to the original leaf, even
                        // when the task itself sees only a range of an alias.
                        self.types.is_nested_owned_byte_record(&root.ty)
                            && fields.iter().try_fold(root.ty.clone(), |ty, field| {
                                let declared = self
                                    .types
                                    .record_fields(&ty)?
                                    .iter()
                                    .find(|f| f.name == *field)?;
                                self.types.record_field_type(&ty, declared)
                            }) == Some(Type::Bytes)
                    })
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
                    "a task view must borrow a separate byte owner from every move".to_owned(),
                    "borrow a disjoint `Bytes` field or buffer, or use separate task scopes",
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
