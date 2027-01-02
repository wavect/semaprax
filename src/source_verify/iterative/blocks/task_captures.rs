//! Task rows that read views or move values from outside their scope.
//!
//! Such a row is a direct, pure, monomorphic call with one or more owners or
//! one or more views, alongside scalar arguments including earlier task
//! results. One call never mixes owners and views. For
//! example, `let r = f(x);` calls a
//! `fn(borrow Slice<u8>) -> i64` or `fn(own Bytes) -> i64`, where `x` names a
//! whole binding from outside the scope and never a sibling result. An owner
//! may also be one `Bytes` leaf `x.left.payload` of an owned nested byte
//! record. A pure `fn(own R) -> i64` moves a whole monomorphic byte record
//! `x` or a complete record subtree `x.left` in the same way. In a function
//! without type parameters, `R` may also be a flat concrete instance such as
//! `Pair<Bytes, bool>`, moved only as a whole binding. Ordinary scalar rows
//! may surround it. A reader may accompany a move only when it borrows a
//! disjoint byte owner. Views may repeat or overlap each other. Two moves, in
//! one call or in two, may share a root binding only when neither field path
//! is a prefix of the other.
//!
//! This admits a shape and grants nothing. The ordinary call, move and loan
//! checks still run on each row in source order.

use crate::ast::{ExprKind, LetSyntax, ParamMode, Span, Statement, Type};
use crate::diagnostic::RelatedLocation;
use crate::source_verify::diagnostics::{error, is_scalar_source_type};
use crate::source_verify::iterative::records::records_are_monomorphic;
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

/// Whether one field path names the other's place or an ancestor of it.
fn paths_overlap(left: &[String], right: &[String]) -> bool {
    left.starts_with(right) || right.starts_with(left)
}

impl Capture {
    /// An owner is a `Bytes` leaf or a whole record, so a record also overlaps
    /// every place inside it.
    fn overlaps(&self, other: &Self) -> bool {
        self.place.root == other.place.root
            && paths_overlap(&self.place.projections, &other.place.projections)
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
        let Some(captures) = self.capture_row(statements, index, scope) else {
            return false;
        };
        // Resolve each earlier row once, then compare captures in authored
        // argument order. One diagnostic names the first conflicting pair.
        let earlier: Vec<_> = (0..index)
            .filter_map(|row| self.capture_row(statements, row, scope))
            .flatten()
            .collect();
        let conflict = captures.iter().enumerate().find_map(|(position, capture)| {
            // Arguments of one call stage together, so an owner also conflicts
            // with the arguments before it in its own row.
            earlier
                .iter()
                .map(|first| (first, false))
                .chain(captures[..position].iter().map(|first| (first, true)))
                .find(|&(earlier, _)| {
                    let (view, owner) = match (earlier.mode, capture.mode) {
                        (Mode::Owner, Mode::Owner) => return earlier.overlaps(capture),
                        (Mode::View, Mode::View) => return false,
                        (Mode::View, Mode::Owner) => (earlier, capture),
                        (Mode::Owner, Mode::View) => (capture, earlier),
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
                            if origin.root == owner.place.root
                                && paths_overlap(fields, &owner.place.projections)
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
                })
                .map(|(first, same_call)| (first, capture, same_call))
        });
        if let Some((first, capture, same_call)) = conflict {
            let owner = capture.display();
            let (message, help) = if same_call {
                // Views never conflict with each other and a call cannot mix
                // modes, so both arguments are moves.
                (
                    format!(
                        "owner `{owner}` overlaps `{}`, which the same task call already moves",
                        first.display()
                    ),
                    "give each parameter a separate buffer or a disjoint sibling field",
                )
            } else if first.mode == capture.mode {
                let same = first.place.projections == capture.place.projections;
                (
                    if same {
                        format!("owner `{owner}` is moved into two tasks of one scope")
                    } else {
                        format!(
                            "owner `{owner}` overlaps `{}`, which another task of this scope moves",
                            first.display()
                        )
                    },
                    if same && capture.place.ty == Type::Bytes {
                        "give each task its own `Bytes`, or let the tasks read one `Slice<u8>` view"
                    } else {
                        "move disjoint sibling fields into the tasks, or pass the enclosing record to one task"
                    },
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

    /// A template body is checked as a specialization whose type parameters are
    /// cleared, so only the authored declaration tells it from an ordinary
    /// function. An unknown caller is refused.
    fn caller_is_authored_without_type_parameters(&self) -> bool {
        self.functions
            .get(self.current.name())
            .is_some_and(|function| function.payload().type_parameters.is_empty())
    }

    /// Only the type and mode of the place are read: an owner that an earlier
    /// row moved keeps both, and its availability belongs to the call check.
    fn capture_row(
        &self,
        statements: &[Statement],
        index: usize,
        scope: usize,
    ) -> Option<Vec<Capture>> {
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
        if args.len() > 8 {
            return None;
        }
        let is_task = |word: &str| {
            statements
                .iter()
                .any(|row| matches!(row, Statement::Let { name, .. } if name == word))
        };
        let bindings = &self.scopes[scope].bindings;
        if !type_arguments.is_empty() || is_task(callee) || bindings.contains_key(callee.as_str()) {
            return None;
        }
        let f = self.functions.get(callee.as_str())?.payload();
        let pure = f.type_parameters.is_empty()
            && f.effects.is_empty()
            && f.yields.is_none()
            && f.session_follows().is_none()
            && f.return_type == Type::I64;
        if args.len() != f.params.len() {
            return None;
        }
        if !pure {
            return None;
        }
        let mut captures = Vec::new();
        for (argument, parameter) in args.iter().zip(&f.params) {
            if parameter.mode == ParamMode::Value && is_scalar_source_type(&parameter.ty) {
                // Scalar rows admit names and literals, but never field paths.
                if matches!(argument.kind, ExprKind::Project { .. }) {
                    return None;
                }
                continue;
            }
            let place = source_place(argument, bindings, self.types)?;
            if is_task(&place.root) {
                return None;
            }
            let whole = place.projections.is_empty();
            let binding = bindings.get(&place.root)?;
            let mode = match (parameter.mode, &parameter.ty) {
                (ParamMode::Borrow, Type::SliceU8) if whole && place.ty == Type::SliceU8 => {
                    Mode::View
                }
                (ParamMode::Own, Type::Bytes)
                    if place.ty == Type::Bytes
                        && place.mode == ParamMode::Own
                        && binding.mode == ParamMode::Own
                        && (whole || self.types.is_nested_owned_byte_record(&binding.ty)) =>
                {
                    Mode::Owner
                }
                // An admitted root has an acyclic, bounded tree, so a monomorphic
                // one holds only monomorphic records.
                (ParamMode::Own, ty @ Type::Named { .. })
                    if self.current.payload().type_parameters.is_empty()
                        && place.ty == *ty
                        && place.mode == ParamMode::Own
                        && binding.mode == ParamMode::Own
                        && self.types.is_nested_owned_byte_record(ty)
                        && self.types.is_nested_owned_byte_record(&binding.ty)
                        && records_are_monomorphic(self.types, &binding.ty) =>
                {
                    Mode::Owner
                }
                // A concrete generic instance moves only as a whole flat record.
                // Equal types include equal arguments, and the flat check
                // substitutes them and requires a direct `Bytes` field.
                (ParamMode::Own, ty @ Type::Named { arguments, .. })
                    if !arguments.is_empty()
                        && whole
                        && binding.mode == ParamMode::Own
                        && self.caller_is_authored_without_type_parameters()
                        && place.ty == *ty
                        && place.mode == ParamMode::Own
                        && self.types.is_flat_owned_byte_record(ty) =>
                {
                    Mode::Owner
                }
                _ => return None,
            };
            // A call takes owners or immutable views, never both. Views may
            // repeat. The caller compares the paths of several owners.
            if captures
                .iter()
                .any(|capture: &Capture| capture.mode != mode)
            {
                return None;
            }
            captures.push(Capture {
                mode,
                place,
                span: argument.span,
            });
        }
        (!captures.is_empty()).then_some(captures)
    }
}
