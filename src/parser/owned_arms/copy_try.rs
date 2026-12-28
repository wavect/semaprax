//! `f(n)?` that takes a scalar out of a `Result` or an `Option` in a function
//! whose own result owns data:
//!
//! ```text
//! let v = f(n)?; Ok(string_from_i64(v))
//!
//! match f(n) { Ok(v) => Ok(string_from_i64(v)), Err(e) => Err(e), }
//! ```
//!
//! which `choose_path` then makes the `if` it stands for. The cleanup plan has
//! one kind of early exit for a scalar and one for an owned result, and none
//! from the first to the second, so every `?` that this rewrites was refused
//! (`SPX-H006`, or `SPX-T218` for an `Option` or beside a live text).
//!
//! The operand moves in front of the statement or the final value that holds
//! it, and only where nothing but names, literals and comparisons of them was
//! evaluated before it, so evaluation keeps its order. A `?` in a branch goes on
//! in that branch, where the branch ends the function: `Ok(if c { f(n)?; "a" }
//! else { "b" })` has the constructor in both. A `?` in a loop or in a statement
//! `if` leaves by `return` (`pattern_sugar::copy_try`). Every other `?` keeps
//! its refusal, whose help names the arms.
//!
//! There is no shadowing, so a binding that moves outwards captures no name.

use super::paths::{leaves, owns};
use super::{block, variable};
use crate::ast::{
    BinaryOp, Expr, ExprKind, LetSyntax, MatchArm, MatchMode, MatchPattern, MatchPatternField,
    Span, Statement, Type, UnaryOp,
};
use crate::parser::prelude_constructor::positional;
use crate::parser::Parser;

/// Each `?` nests the rest of its block by a block and a branch.
const MAX_CHAIN: usize = crate::parser::depth::MAX_SOURCE_NESTING / 2 - 4;

/// The `?` that is evaluated first, taken out of its place.
struct Taken {
    /// The statements that run before it.
    before: Vec<Statement>,
    operand: Expr,
    /// The name that holds the scalar where the `?` stood.
    name: String,
    name_span: Span,
}

/// What evaluating an expression does before anything after it is evaluated.
enum Front {
    /// Reads names and literals only.
    Reads,
    Taken(Box<Taken>),
    /// Anything else, which no `?` after it may pass.
    Acts,
}

/// The type of the function and of its error, or no error for an `Option`.
struct Built<'a> {
    type_name: &'a str,
    arguments: &'a [Type],
    error: Option<&'a Type>,
}

impl Built<'_> {
    fn case(&self, case_name: &str, field: &str, payload: Option<Expr>, span: Span) -> Expr {
        Expr {
            kind: ExprKind::ConstructVariant {
                type_name: self.type_name.to_owned(),
                type_span: span,
                type_arguments: self.arguments.to_vec(),
                case_name: case_name.to_owned(),
                case_span: span,
                fields: payload
                    .map(|payload| positional(field, payload))
                    .into_iter()
                    .collect(),
            },
            span,
        }
    }

    fn pattern(
        &self,
        case_name: &str,
        field: &str,
        binding: Option<(String, Span)>,
        span: Span,
    ) -> MatchPattern {
        MatchPattern::Variant {
            type_name: self.type_name.to_owned(),
            type_span: span,
            case_name: case_name.to_owned(),
            case_span: span,
            fields: binding
                .map(|(binding, binding_span)| MatchPatternField {
                    name: field.to_owned(),
                    name_span: binding_span,
                    binding,
                    binding_span,
                    span: binding_span,
                })
                .into_iter()
                .collect(),
            span,
        }
    }
}

fn take(value: &mut Expr) -> Expr {
    let span = value.span;
    let kind = std::mem::replace(&mut value.kind, ExprKind::Bool(false));
    Expr { kind, span }
}

/// Whether evaluating the operand cannot change a name that was read before it.
fn only_reads(operand: &Expr) -> bool {
    let ExprKind::Call { args, .. } = &operand.kind else {
        return matches!(operand.kind, ExprKind::Var(_));
    };
    let mut pending: Vec<&Expr> = args.iter().collect();
    while let Some(value) = pending.pop() {
        match &value.kind {
            ExprKind::Var(_)
            | ExprKind::Int(_)
            | ExprKind::Int32(_)
            | ExprKind::Uint32(_)
            | ExprKind::Char(_)
            | ExprKind::Uint8(_)
            | ExprKind::Usize(_)
            | ExprKind::Float32(_)
            | ExprKind::Float64(_)
            | ExprKind::Bool(_)
            | ExprKind::String(_)
            | ExprKind::BorrowedUtf8Literal(_)
            | ExprKind::Unary { .. }
            | ExprKind::Binary { .. }
            | ExprKind::Project { .. } => pending.extend(value.children()),
            _ => return false,
        }
    }
    true
}

/// The constructor around the value of `inner`, inside its blocks.
fn wrapped(wrap: &dyn Fn(Expr) -> Expr, inner: Expr) -> Expr {
    let span = inner.span;
    match inner.kind {
        ExprKind::Block { statements, tail } => block(statements, wrapped(wrap, *tail), span),
        _ if leaves(&inner) => inner,
        _ => wrap(inner),
    }
}

impl Parser {
    /// Rewrite each `?` of `body` described above. Nothing changes in a body
    /// without one.
    pub(in crate::parser) fn copy_try_paths(&mut self, body: &mut Expr, result: &Type) {
        let Type::Named { name, arguments } = result else {
            return;
        };
        let error = match (name.as_str(), arguments.as_slice()) {
            ("Option", [_]) => None,
            ("Result", [_, error]) => Some(error),
            _ => return,
        };
        let built = Built {
            type_name: name,
            arguments,
            error,
        };
        if owns(name, arguments) && self.holds_copy_try(body, &built) {
            self.leave_early(body, &built, 0);
        }
    }

    /// Whether `?` on `operand` yields a scalar and leaves with the error of
    /// the function.
    fn copy_operand(&mut self, operand: &Expr, built: &Built) -> bool {
        self.scalar_payloads(operand)
            .is_some_and(|(_, error)| match (&error, built.error) {
                (None, None) => built.type_name == "Option",
                (Some(error), Some(expected)) => error == expected,
                _ => false,
            })
    }

    fn holds_copy_try(&mut self, root: &Expr, built: &Built) -> bool {
        let mut pending = vec![root];
        while let Some(value) = pending.pop() {
            match &value.kind {
                // A closure has a result of its own.
                ExprKind::Closure { .. } => continue,
                ExprKind::Try { operand } if self.copy_operand(operand, built) => return true,
                _ => {}
            }
            pending.extend(value.children());
        }
        false
    }

    /// Rewrite the `?` in `value`, which ends the function.
    fn leave_early(&mut self, value: &mut Expr, built: &Built, depth: usize) {
        if depth >= MAX_CHAIN {
            return;
        }
        if let Front::Taken(taken) = self.front(value, &mut false, built) {
            self.divide(value, *taken, built, depth);
            return;
        }
        if !self.holds_copy_try(value, built) {
            return;
        }
        self.move_constructor(value, built);
        let divided = self.two_paths(value).is_some();
        match &mut value.kind {
            ExprKind::Block { tail, .. } => self.leave_early(tail, built, depth),
            ExprKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                self.leave_early(then_branch, built, depth + 1);
                self.leave_early(else_branch, built, depth + 1);
            }
            // Only the arms that `choose_path` makes branches may be more than
            // a constructor.
            ExprKind::Match { arms, .. } if divided => {
                for arm in arms {
                    self.leave_early(&mut arm.value, built, depth + 1);
                }
            }
            _ => {}
        }
    }

    /// `value` as the choice between going on with the scalar and leaving.
    fn divide(&mut self, value: &mut Expr, taken: Taken, built: &Built, depth: usize) {
        let span = value.span;
        let Taken {
            mut before,
            operand,
            name,
            name_span,
        } = taken;
        let early = operand.span;
        let failure = built.error.map(|_| (self.discard_name(), early));
        let (value_case, error_case) = match failure {
            Some(_) => ("Ok", "Err"),
            None => ("Some", "None"),
        };
        let leaving = built.case(
            error_case,
            "error",
            failure.as_ref().map(|(name, span)| variable(name, *span)),
            early,
        );
        let mut rest = take(value);
        self.leave_early(&mut rest, built, depth + 1);
        let arm = |pattern: MatchPattern, value: Expr| MatchArm {
            pattern,
            guard: None,
            span: value.span,
            value,
        };
        let going_on = built.pattern(value_case, "value", Some((name, name_span)), early);
        let failed = built.pattern(error_case, "error", failure, early);
        let mut choice = Expr {
            kind: ExprKind::Match {
                mode: MatchMode::Value,
                scrutinee: Box::new(operand),
                arms: vec![arm(going_on, rest), arm(failed, leaving)],
            },
            span,
        };
        before.extend(self.choose_path(&mut choice, true).unwrap_or_default());
        *value = block(before, choice, span);
    }

    /// `Ok(if c { a } else { b })` as `if c { Ok(a) } else { Ok(b) }`, and the
    /// same for the arms of a `match` that `choose_path` takes apart. A `let`
    /// whose only use is that constructor, `let v = if … ; Ok(v)`, goes with it.
    fn move_constructor(&mut self, value: &mut Expr, built: &Built) {
        if let ExprKind::Block { statements, tail } = &mut value.kind {
            let Some(Statement::Let {
                name,
                mutable: false,
                declared: None,
                value: held,
                ..
            }) = statements.last()
            else {
                return;
            };
            let Some((_, _, payload)) = self.constructed(tail, built) else {
                return;
            };
            if !matches!(&payload.kind, ExprKind::Var(used) if used == name)
                || !self.divides(held, built)
            {
                return;
            }
            let Some(Statement::Let { value: held, .. }) = statements.pop() else {
                unreachable!("matched above");
            };
            match &mut tail.kind {
                ExprKind::Call { args, .. } => args[0] = held,
                ExprKind::ConstructVariant { fields, .. } => fields[0].value = held,
                _ => unreachable!("a constructor"),
            }
            return;
        }
        let Some((case_name, field, payload)) = self.constructed(value, built) else {
            return;
        };
        if !self.divides(payload, built) {
            return;
        }
        let span = value.span;
        let payload = match take(value).kind {
            ExprKind::Call { mut args, .. } => args.remove(0),
            ExprKind::ConstructVariant { mut fields, .. } => fields.remove(0).value,
            _ => unreachable!("a constructor"),
        };
        let wrap = |payload: Expr| {
            let span = payload.span;
            built.case(case_name, field, Some(payload), span)
        };
        let kind = match payload.kind {
            ExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => ExprKind::If {
                condition,
                then_branch: Box::new(wrapped(&wrap, *then_branch)),
                else_branch: Box::new(wrapped(&wrap, *else_branch)),
            },
            ExprKind::Match {
                mode,
                scrutinee,
                arms,
            } => ExprKind::Match {
                mode,
                scrutinee,
                arms: arms
                    .into_iter()
                    .map(|arm| MatchArm {
                        value: wrapped(&wrap, arm.value),
                        ..arm
                    })
                    .collect(),
            },
            kind => wrapped(&wrap, Expr { kind, span }).kind,
        };
        *value = Expr { kind, span };
    }

    /// Whether `payload` is a choice, or a block, with a `?` to rewrite whose
    /// constructor may move into it.
    fn divides(&mut self, payload: &Expr, built: &Built) -> bool {
        let choice = match &payload.kind {
            ExprKind::If { .. } | ExprKind::Block { .. } => true,
            ExprKind::Match { .. } => self.two_paths(payload).is_some(),
            _ => false,
        };
        choice && self.holds_copy_try(payload, built)
    }

    /// The case, the field and the payload of a constructor of the result.
    fn constructed<'a>(
        &self,
        value: &'a Expr,
        built: &Built,
    ) -> Option<(&'static str, &'static str, &'a Expr)> {
        let (case_name, payload) = match &value.kind {
            ExprKind::Call { name, args, .. } if !self.declares(name) => {
                let [payload] = args.as_slice() else {
                    return None;
                };
                (name, payload)
            }
            ExprKind::ConstructVariant {
                type_name,
                case_name,
                fields,
                ..
            } if type_name == built.type_name => {
                let [field] = fields.as_slice() else {
                    return None;
                };
                (case_name, &field.value)
            }
            _ => return None,
        };
        match (built.type_name, case_name.as_str()) {
            ("Option", "Some") => Some(("Some", "value", payload)),
            ("Result", "Ok") => Some(("Ok", "value", payload)),
            ("Result", "Err") => Some(("Err", "error", payload)),
            _ => None,
        }
    }

    /// Take out the first `?` that `value` evaluates, if only reads precede it.
    /// `read`: a name was read already, so nothing that writes may pass it.
    fn front(&mut self, value: &mut Expr, read: &mut bool, built: &Built) -> Front {
        let span = value.span;
        match &mut value.kind {
            ExprKind::Var(_) => {
                *read = true;
                Front::Reads
            }
            ExprKind::Int(_)
            | ExprKind::Int32(_)
            | ExprKind::Uint32(_)
            | ExprKind::Char(_)
            | ExprKind::Uint8(_)
            | ExprKind::Usize(_)
            | ExprKind::Float32(_)
            | ExprKind::Float64(_)
            | ExprKind::Bool(_)
            | ExprKind::String(_)
            | ExprKind::BorrowedUtf8Literal(_) => Front::Reads,
            ExprKind::Try { operand } => {
                let earlier = *read;
                if let Front::Taken(taken) = self.front(operand, read, built) {
                    return Front::Taken(taken);
                }
                if !self.copy_operand(operand, built)
                    || self.holds_copy_try(operand, built)
                    || (earlier && !only_reads(operand))
                {
                    return Front::Acts;
                }
                let operand = take(operand);
                let name = self.discard_name();
                value.kind = ExprKind::Var(name.clone());
                Front::Taken(Box::new(Taken {
                    before: Vec::new(),
                    operand,
                    name,
                    name_span: span,
                }))
            }
            ExprKind::Call { args, .. } | ExprKind::SuperMethod { args, .. } => {
                match self.first_front(args.iter_mut(), read, built) {
                    Front::Reads => Front::Acts,
                    front => front,
                }
            }
            ExprKind::MethodCall { receiver, args, .. } => {
                let values = std::iter::once(receiver.as_mut()).chain(args.iter_mut());
                match self.first_front(values, read, built) {
                    Front::Reads => Front::Acts,
                    front => front,
                }
            }
            ExprKind::ConstructRecord { fields, .. }
            | ExprKind::ConstructVariant { fields, .. } => {
                let values = fields.iter_mut().map(|field| &mut field.value);
                self.first_front(values, read, built)
            }
            ExprKind::Project { base, .. } => self.front(base, read, built),
            ExprKind::Unary { op, value } => {
                let not = matches!(op, UnaryOp::Not);
                match self.front(value, read, built) {
                    Front::Reads if !not => Front::Acts,
                    front => front,
                }
            }
            ExprKind::Binary { op, left, right } => {
                let lazy = matches!(op, BinaryOp::And | BinaryOp::Or);
                let compares = matches!(
                    op,
                    BinaryOp::Eq
                        | BinaryOp::Ne
                        | BinaryOp::Lt
                        | BinaryOp::Le
                        | BinaryOp::Gt
                        | BinaryOp::Ge
                );
                match self.front(left, read, built) {
                    // The right side of `&&` may not run.
                    Front::Reads if lazy => Front::Acts,
                    Front::Reads => match self.front(right, read, built) {
                        Front::Reads if !compares => Front::Acts,
                        front => front,
                    },
                    front => front,
                }
            }
            ExprKind::If {
                condition: first, ..
            }
            | ExprKind::Match {
                scrutinee: first, ..
            }
            | ExprKind::LexicalExit {
                value: Some(first), ..
            } => match self.front(first, read, built) {
                Front::Reads => Front::Acts,
                front => front,
            },
            ExprKind::Block { statements, tail } => {
                if *read {
                    return Front::Acts;
                }
                let front = self.block_front(statements, tail, built);
                if statements.is_empty() && matches!(front, Front::Taken(_)) {
                    *value = take(tail);
                }
                front
            }
            _ => Front::Acts,
        }
    }

    fn first_front<'a>(
        &mut self,
        values: impl Iterator<Item = &'a mut Expr>,
        read: &mut bool,
        built: &Built,
    ) -> Front {
        for value in values {
            match self.front(value, read, built) {
                Front::Reads => {}
                front => return front,
            }
        }
        Front::Reads
    }

    /// The first `?` of a block that a statement or the tail evaluates before
    /// anything else of its own; the statements in front of it move with it.
    fn block_front(
        &mut self,
        statements: &mut Vec<Statement>,
        tail: &mut Expr,
        built: &Built,
    ) -> Front {
        for index in 0..statements.len() {
            let held: &mut Expr = match &mut statements[index] {
                // The three statements of a range `for` stay together, and a
                // reason stays with its call.
                Statement::Let {
                    syntax:
                        LetSyntax::RangeFor
                        | LetSyntax::Decreases
                        | LetSyntax::InvariantEntry
                        | LetSyntax::InvariantPass
                        | LetSyntax::Audited(_),
                    ..
                } => continue,
                Statement::Let { value, .. } | Statement::Assign { value, .. } => value,
                Statement::For { values, .. } => values,
                _ => continue,
            };
            let Front::Taken(mut taken) = self.front(held, &mut false, built) else {
                continue;
            };
            let mut before: Vec<Statement> = statements.drain(..index).collect();
            before.append(&mut taken.before);
            taken.before = before;
            // `let v = f(n)?;` needs no name beside `v`.
            if let Statement::Let {
                name,
                name_span,
                mutable: false,
                declared: None,
                value,
                ..
            } = &statements[0]
            {
                if name != "_"
                    && matches!(&value.kind, ExprKind::Var(held) if *held == taken.name)
                    && self.discards.release(&taken.name)
                {
                    taken.name.clone_from(name);
                    taken.name_span = *name_span;
                    statements.remove(0);
                }
            }
            return Front::Taken(taken);
        }
        match self.front(tail, &mut false, built) {
            Front::Taken(mut taken) => {
                let mut before = std::mem::take(statements);
                before.append(&mut taken.before);
                taken.before = before;
                Front::Taken(taken)
            }
            // A block that only names a value is no plain read.
            _ => Front::Acts,
        }
    }
}
