//! A `Result` of a number and a text in a function whose own result is a
//! record of this rewrite (#3082).
//!
//! ```text
//! fn numbers(line: string) -> Result<Vec<i64>, string> {
//!     let mut out: Vec<i64> = [];
//!     for part in line.split(" ") { out.push(number(part)?); }
//!     Ok(out)
//! }
//! ```
//!
//! `number(part)` is a variant with a text, which only `match own` takes
//! apart, and an arm of that may neither leave nor yield a record that owns
//! data. So the outcome is read three times before its statement, the flag
//! and the number by `match borrow` and the text by `match own`, and a plain
//! `if` leaves or chooses:
//!
//! ```text
//! let _if1 = number(part);
//! let _if4 = match borrow _if1 { Ok(_if2) => _if2, Err(_if3) => 0, };
//! let _if7 = match borrow _if1 { Ok(_if5) => false, Err(_if6) => true, };
//! let _if8: string = match own _if1 { Ok(_if9) => "", Err(_if10) => _if10, };
//! if _if7 { return Err(_if8); }
//! out.push(_if4);
//! ```
//!
//! A `?` inside a statement moves in front of it only where nothing that the
//! statement evaluates before it can act or stop: names, literals, and the
//! room that the compiler makes for `push`. Any other `?` there is refused
//! with the `let` to write, so evaluation keeps its order.

use crate::ast::{Expr, ExprKind, MatchArm, MatchMode, MatchPattern, Span, Statement, Type};
use crate::diagnostic::Diagnostic;
use crate::parser::casts::is_scalar;
use crate::parser::inferred::discard_order;

use super::super::{binding, variable, Lowering};
use super::{arm, case_pattern, empty, matched};

/// What one read of the outcome gives.
enum Read {
    /// Whether it holds the number.
    Flag,
    /// The number, or this value in its place.
    Number(Expr),
    Text,
}

/// Whether `value` ends in an `Option` or a `Result` that it builds.
fn builds(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Block { tail, .. } => builds(tail),
        ExprKind::If {
            then_branch,
            else_branch,
            ..
        } => builds(then_branch) || builds(else_branch),
        ExprKind::Match { arms, .. } => arms.iter().any(|arm| builds(&arm.value)),
        ExprKind::ConstructVariant { type_name, .. } => {
            matches!(type_name.as_str(), "Option" | "Result")
        }
        _ => false,
    }
}

/// The case of an arm and the name that it binds.
fn case(arm: &MatchArm) -> Option<(&str, Option<String>)> {
    let MatchPattern::Variant {
        case_name, fields, ..
    } = &arm.pattern
    else {
        return None;
    };
    let name = fields.first().map(|field| field.binding.clone());
    Some((case_name.as_str(), name.filter(|name| name != "_")))
}

fn as_block(value: Expr, first: Option<Statement>) -> Expr {
    let span = value.span;
    let (mut statements, tail) = match value.kind {
        ExprKind::Block { statements, tail } => (statements, tail),
        kind => (Vec::new(), Box::new(Expr { kind, span })),
    };
    statements.splice(0..0, first);
    Expr {
        kind: ExprKind::Block { statements, tail },
        span,
    }
}

impl Lowering<'_> {
    /// The number of a `Result<number, string>` of the prelude.
    pub(super) fn scalar_text(&self, ty: &Type) -> Option<Type> {
        let Type::Named { name, arguments } = ty else {
            return None;
        };
        match arguments.as_slice() {
            [value, Type::String]
                if name == "Result"
                    && !self.declared.contains("Result")
                    && is_scalar(value)
                    && empty(value, Span::default()).is_some() =>
            {
                Some(value.clone())
            }
            _ => None,
        }
    }

    /// Whether the function returns a record of this rewrite whose error is
    /// a text, so that the text of such a result can pass on.
    pub(super) fn passes_text(&self) -> bool {
        self.result.as_ref().is_some_and(|ty| {
            matches!(ty, Type::Named { name, arguments }
                if name == "Result" && arguments.get(1) == Some(&Type::String))
                && self.carrier(ty).is_some()
        })
    }

    /// `match mode subject { Ok(a) => …, Err(b) => …, }` with names of its own.
    fn read_text(&mut self, subject: &str, read: Read, span: Span) -> Expr {
        let (number, text) = (self.parser.discard_name(), self.parser.discard_name());
        let literal = |kind| Expr { kind, span };
        let (mode, first, second) = match read {
            Read::Flag => (
                MatchMode::Borrow,
                literal(ExprKind::Bool(true)),
                literal(ExprKind::Bool(false)),
            ),
            Read::Number(other) => (MatchMode::Borrow, variable(&number, span), other),
            Read::Text => (
                MatchMode::Own,
                literal(ExprKind::String(String::new())),
                variable(&text, span),
            ),
        };
        let ok = case_pattern("Result", "Ok", &[("value".to_owned(), number)], span);
        let err = case_pattern("Result", "Err", &[("error".to_owned(), text)], span);
        matched(
            mode,
            variable(subject, span),
            vec![arm(ok, first), arm(err, second)],
        )
    }

    /// `match number(x) { Ok(n) => a, Err(e) => b }`, the value of a block,
    /// where an arm builds the result of the function: the three reads, and
    /// `if flag { let n: i64 = …; a } else { let e: string = …; b }`.
    pub(super) fn text_paths(&mut self, value: &mut Expr) -> Vec<Statement> {
        let returns = self.result.as_ref().and_then(|ty| self.carrier(ty));
        let ExprKind::Match {
            mode: MatchMode::Value | MatchMode::Own,
            scrutinee,
            arms,
        } = &value.kind
        else {
            return Vec::new();
        };
        let scalar = self.certain(scrutinee).and_then(|ty| self.scalar_text(&ty));
        let (Some(scalar), Some(_), [first, second]) = (scalar, returns, arms.as_slice()) else {
            return Vec::new();
        };
        let (Some(one), Some(other)) = (case(first), case(second)) else {
            return Vec::new();
        };
        let ok_first = match (one.0, other.0) {
            ("Ok", "Err") => true,
            ("Err", "Ok") => false,
            _ => return Vec::new(),
        };
        let lent = matches!(&scrutinee.kind, ExprKind::Var(name) if self.borrowed.contains(name));
        if lent
            || first.guard.is_some()
            || second.guard.is_some()
            || !(builds(&first.value) || builds(&second.value))
        {
            return Vec::new();
        }
        let (kept, gone) = if ok_first {
            (one.1, other.1)
        } else {
            (other.1, one.1)
        };
        let Some(zero) = empty(&scalar, value.span) else {
            return Vec::new();
        };
        let span = value.span;
        let ExprKind::Match {
            scrutinee, arms, ..
        } = std::mem::replace(&mut value.kind, ExprKind::Bool(false))
        else {
            unreachable!("matched above");
        };
        let mut arms = arms.into_iter();
        let (Some(first), Some(second)) = (arms.next(), arms.next()) else {
            unreachable!("two arms");
        };
        let (good, bad) = if ok_first {
            (first, second)
        } else {
            (second, first)
        };
        let mut before = Vec::new();
        let subject = match &scrutinee.kind {
            ExprKind::Var(name) => name.clone(),
            _ => {
                let name = self.parser.discard_name();
                before.push(binding(name.clone(), false, None, *scrutinee));
                name
            }
        };
        // The text is taken last and on both paths: the outcome is gone.
        let mut bound = |lowering: &mut Self, read: Read, declared: Option<Type>| {
            let read = lowering.read_text(&subject, read, span);
            let name = lowering.parser.discard_name();
            before.push(binding(name.clone(), false, declared, read));
            name
        };
        let flag = bound(self, Read::Flag, None);
        let number = bound(self, Read::Number(zero), None);
        let text = bound(self, Read::Text, Some(Type::String));
        let kept = kept.map(|name| binding(name, false, Some(scalar), variable(&number, span)));
        let gone = gone.map(|name| binding(name, false, Some(Type::String), variable(&text, span)));
        value.kind = ExprKind::If {
            condition: Box::new(variable(&flag, span)),
            then_branch: Box::new(as_block(good.value, kept)),
            else_branch: Box::new(as_block(bad.value, gone)),
        };
        before
    }

    /// Each `?` on such a result inside `value`, taken out in front of the
    /// statement that holds `value`, in the order in which they run.
    pub(crate) fn questions(&mut self, value: &mut Expr) -> Vec<Statement> {
        let mut before = Vec::new();
        if self.passes_text() {
            self.front(value, &mut true, &mut before);
        }
        before
    }

    /// `clean`: nothing that was evaluated so far can act or stop.
    fn front(&mut self, value: &mut Expr, clean: &mut bool, before: &mut Vec<Statement>) {
        if let ExprKind::Try { operand } = &mut value.kind {
            let ours = self
                .certain(operand)
                .is_some_and(|ty| self.scalar_text(&ty).is_some());
            if !ours {
                // It may leave, so nothing behind it runs before it.
                *clean = false;
                return;
            }
            if !*clean {
                self.out_of_order(value.span);
                return;
            }
            let inner = self.questions(operand);
            before.extend(inner);
            let taken = self.hoisted(value);
            before.extend(taken);
            return;
        }
        match &mut value.kind {
            ExprKind::Var(_)
            | ExprKind::Int(_)
            | ExprKind::Usize(_)
            | ExprKind::Float64(_)
            | ExprKind::Bool(_)
            | ExprKind::String(_) => {}
            ExprKind::Call { args, .. } => {
                for argument in args {
                    self.front(argument, clean, before);
                }
                *clean = false;
            }
            ExprKind::MethodCall { receiver, args, .. } => {
                self.front(receiver, clean, before);
                for argument in args {
                    self.front(argument, clean, before);
                }
                *clean = false;
            }
            // An operator may stop the program.
            ExprKind::Binary { left, right, .. } => {
                self.front(left, clean, before);
                self.front(right, clean, before);
                *clean = false;
            }
            ExprKind::Unary { value: child, .. } => {
                self.front(child, clean, before);
                *clean = false;
            }
            ExprKind::Project { base, .. } => self.front(base, clean, before),
            ExprKind::ConstructRecord { fields, .. }
            | ExprKind::ConstructVariant { fields, .. } => {
                for field in fields {
                    self.front(&mut field.value, clean, before);
                }
            }
            // What the compiler put around a call, as the room for `push`.
            ExprKind::Block { statements, tail } => {
                for statement in statements.iter_mut() {
                    match statement {
                        Statement::Let { name, value, .. } if discard_order::made(name) => {
                            self.passed(value, clean, before);
                        }
                        Statement::Assign { value, .. } => self.passed(value, clean, before),
                        _ => *clean = false,
                    }
                }
                self.front(tail, clean, before);
            }
            _ => *clean = false,
        }
    }

    fn passed(&mut self, value: &mut Expr, clean: &mut bool, before: &mut Vec<Statement>) {
        if !self.quiet(value) {
            self.front(value, clean, before);
        }
    }

    /// Whether `value` only reads names and makes room in a list.
    fn quiet(&self, value: &Expr) -> bool {
        let own = match &value.kind {
            ExprKind::Var(_)
            | ExprKind::Int(_)
            | ExprKind::Usize(_)
            | ExprKind::Bool(_)
            | ExprKind::Binary { .. }
            | ExprKind::If { .. } => true,
            ExprKind::Block { statements, .. } => {
                statements.iter().all(|statement| match statement {
                    Statement::Let { name, .. } => discard_order::made(name),
                    Statement::Assign { .. } => true,
                    _ => false,
                })
            }
            ExprKind::Call { name, .. } => {
                name.starts_with("vec_") && !self.functions.contains_key(name)
            }
            ExprKind::MethodCall {
                receiver,
                method,
                args,
                ..
            } => method == "len" && args.is_empty() && matches!(receiver.kind, ExprKind::Var(_)),
            _ => false,
        };
        own && value.children().all(|child| self.quiet(child))
    }

    /// The refusal of a `?` that something in its statement runs before.
    fn out_of_order(&mut self, span: Span) {
        if self.carriers.refused.is_some() {
            return;
        }
        let refusal = Diagnostic::error(
            "SPX-P106",
            "this `?` comes after a call or an operator of its statement, which would run after it",
            span,
        )
        .at_path(&self.carriers.path)
        .with_help(
            "take the value out first, `let n = number(text)?;`, and use `n` in the statement; \
             the parts of a statement run from left to right",
        );
        self.carriers.refused = Some(refusal);
    }
}
