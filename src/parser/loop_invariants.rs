//! `invariant <bool>` after a `while` condition or `loop`, beside `decreases`
//! ([`crate::ast::loop_invariants`] has the form it takes).

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::loop_invariants::{identity, Step, PREFIX};
use crate::ast::{
    Expr, ExprKind, Function, LetSyntax, Param, ParamMode, Program, Span, Statement, Type,
    TypeDeclarationKind,
};
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind};

use super::assertions::word;
use super::inferred::each_child;
use super::Parser;

/// The parameter of a check, which a message about the type names.
const CONDITION: &str = "invariant";

/// The clauses between the condition of a loop and its body.
#[derive(Default)]
pub(super) struct Clauses {
    /// The checks in front of the loop.
    entry: Vec<Statement>,
    /// The checks after a pass.
    pass: Vec<Statement>,
    pub(super) measure: Option<Statement>,
}

impl Clauses {
    /// The printed text has the invariants first and the measure last, so the
    /// hidden names of the checks are those of that order, wherever the
    /// source has its `decreases`: both texts are the same program.
    fn name_as_printed(&mut self) {
        let Some(measure) = self.measure.as_mut() else {
            return;
        };
        let checks = (self.entry.iter_mut().zip(self.pass.iter_mut()))
            .flat_map(|(entry, pass)| [entry, pass]);
        let mut places: Vec<&mut String> = checks
            .chain(std::iter::once(measure))
            .filter_map(|statement| match statement {
                Statement::Let { name, .. } => Some(name),
                _ => None,
            })
            .collect();
        let number = |name: &String| name.trim_start_matches("_if").parse::<usize>().ok();
        let mut names: Vec<String> = places.iter().map(|name| (**name).clone()).collect();
        if names.iter().any(|name| number(name).is_none()) {
            return;
        }
        names.sort_by_key(number);
        for (place, name) in places.iter_mut().zip(names) {
            **place = name;
        }
    }
}

fn begins_clause(tokens: &[Token], at: usize) -> bool {
    matches!(word(tokens, at), Some("invariant" | "decreases"))
}

/// `loop invariant …` as `while true invariant …`. `loop` before a word was
/// refused, and stays an ordinary name everywhere else.
pub(super) fn normalize(tokens: Vec<Token>) -> Vec<Token> {
    let loops = |at: usize| word(&tokens, at) == Some("loop") && begins_clause(&tokens, at + 1);
    let found: Vec<usize> = (0..tokens.len()).filter(|at| loops(*at)).collect();
    if found.is_empty() {
        return tokens;
    }
    let mut output = Vec::with_capacity(tokens.len() + found.len());
    let mut found = found.into_iter().peekable();
    for (at, token) in tokens.into_iter().enumerate() {
        if found.next_if_eq(&at).is_none() {
            output.push(token);
            continue;
        }
        for word in ["while", "true"] {
            output.push(Token {
                kind: TokenKind::Ident(word.to_owned()),
                span: token.span,
            });
        }
    }
    output
}

impl Parser {
    pub(super) fn loop_clauses(&mut self) -> Result<Clauses, Diagnostic> {
        let mut clauses = Clauses::default();
        while begins_clause(&self.tokens, self.cursor) {
            if self.at_keyword("decreases") {
                if clauses.measure.is_some() {
                    return Err(self
                        .error_here("SPX-P106", "a loop has one `decreases` clause")
                        .with_help("combine both measures in one `i64` expression"));
                }
                clauses.measure = Some(self.decreases_clause()?);
                continue;
            }
            // Each check has a clause of its own, with its own hidden names.
            let start = self.cursor;
            let entry = self.invariant_clause(Step::Entry)?;
            clauses.entry.push(entry);
            self.cursor = start;
            let pass = self.invariant_clause(Step::Pass)?;
            clauses.pass.push(pass);
        }
        clauses.name_as_printed();
        Ok(clauses)
    }

    /// The identities of the checks are the compiler's own.
    pub(super) fn refuse_check_identity(&self, id: &str) -> Result<(), Diagnostic> {
        if crate::ast::quantifiers::check(id).is_some() {
            return Err(self
                .error_previous(
                    "SPX-P103",
                    "this `@id` is reserved for a quantified expression",
                )
                .with_help("give the declaration a dotted identity, such as `app.sum`"));
        }
        if !id.starts_with(PREFIX) {
            return Ok(());
        }
        Err(self
            .error_previous(
                "SPX-P103",
                format!("an `@id` does not begin with `{PREFIX}`, which names loop invariants"),
            )
            .with_help("give the declaration a dotted identity, such as `app.sum`"))
    }

    /// A `for` that takes no clause names the loop that does.
    pub(super) fn refuse_loop_clause(&self) -> Result<(), Diagnostic> {
        if !begins_clause(&self.tokens, self.cursor) {
            return Ok(());
        }
        Err(self
            .error_here("SPX-P106", "a `for` takes no `invariant` or `decreases`")
            .with_help(
                "write the loop with a counter, `while i < n invariant total >= 0 { … }`; \
                 a `for` always ends, so it needs no `decreases`",
            ))
    }

    fn invariant_clause(&mut self, step: Step) -> Result<Statement, Diagnostic> {
        let start = self.bump().span;
        // What a `requires` takes, an invariant takes.
        let body = std::mem::replace(&mut self.in_function_body, false);
        let clause = self.expression_with_record_literals(0, false);
        self.in_function_body = body;
        let clause = clause?;
        self.refuse_changes(&clause)?;
        let span = clause.span;
        Ok(Statement::Let {
            syntax: match step {
                Step::Entry => LetSyntax::InvariantEntry,
                Step::Pass => LetSyntax::InvariantPass,
            },
            name: self.discard_name(),
            name_span: start,
            mutable: false,
            declared: Some(Type::I64),
            value: Expr {
                // `declare_invariants` gives the check its name.
                kind: ExprKind::Call {
                    name: String::new(),
                    type_arguments: Vec::new(),
                    args: vec![clause],
                },
                span,
            },
            span: start.merge(span),
        })
    }

    /// A clause reads the state of the loop and changes nothing.
    fn refuse_changes(&self, clause: &Expr) -> Result<(), Diagnostic> {
        let mut own = BTreeSet::new();
        let mut assigned = Vec::new();
        let mut refused = None;
        clause.visit_all_nodes(&mut |value| match &value.kind {
            ExprKind::LexicalExit { .. } | ExprKind::Try { .. } | ExprKind::Yield { .. } => {
                refused = refused.or(Some(value.span));
            }
            ExprKind::Block { statements, .. } => {
                for statement in statements {
                    match statement {
                        Statement::Let { name, .. } => {
                            own.insert(name.clone());
                        }
                        Statement::Assign {
                            name, name_span, ..
                        } => assigned.push((name.clone(), *name_span)),
                        _ => {}
                    }
                }
            }
            _ => {}
        });
        let changed = assigned
            .into_iter()
            .find_map(|(name, span)| (!own.contains(&name)).then_some(span));
        match refused.or(changed) {
            Some(span) => Err(Diagnostic::error(
                "SPX-P106",
                "a loop `invariant` changes nothing and does not leave the loop",
                span,
            )
            .at_path(&self.path)
            .with_help(
                "write a `bool` over the names of the function, such as `invariant total >= 0`",
            )),
            None => Ok(()),
        }
    }

    /// Place the checks around the loop of `condition` and `body`.
    pub(super) fn check_invariants(
        clauses: Clauses,
        condition: &mut Expr,
        body: &mut Expr,
        statements: &mut Vec<Statement>,
    ) {
        if !clauses.pass.is_empty() {
            statements.extend(clauses.entry);
            if condition.kind == ExprKind::Bool(true) {
                // A loop without an end keeps its condition.
                if let ExprKind::Block { statements, .. } = &mut body.kind {
                    drop(statements.splice(0..0, clauses.pass));
                }
            } else {
                let span = condition.span;
                let written = std::mem::replace(&mut condition.kind, ExprKind::Bool(true));
                condition.kind = ExprKind::Block {
                    statements: clauses.pass,
                    tail: Box::new(Expr {
                        kind: written,
                        span,
                    }),
                };
            }
        }
        Self::measure_body(body, clauses.measure);
    }

    /// Name the checks of the file, and add the function of each.
    pub(super) fn declare_invariants(&self, program: &mut Program) {
        let mut base = "loop_invariant".to_owned();
        let taken = |base: &str| {
            self.tokens.iter().any(
                |token| matches!(&token.kind, TokenKind::Ident(word) if word.starts_with(base)),
            )
        };
        let mut checks = Checks::default();
        let methods = program
            .types
            .iter_mut()
            .filter_map(|declaration| match &mut declaration.kind {
                TypeDeclarationKind::Class { methods, .. } => Some(methods),
                _ => None,
            })
            .flatten();
        for function in program.functions.iter_mut().chain(methods) {
            checks.host.clone_from(&function.stable_id);
            checks.walk(&mut function.body, &mut |name| {
                // Only a file with an invariant looks for a free name.
                while taken(&base) {
                    base.push('s');
                }
                name.insert_str(0, &base);
            });
        }
        program.functions.append(&mut checks.functions);
    }
}

#[derive(Default)]
struct Checks {
    host: String,
    /// The number of the clause of a function that starts at an offset.
    numbers: BTreeMap<(String, usize), usize>,
    functions: Vec<Function>,
}

impl Checks {
    fn walk(&mut self, value: &mut Expr, free: &mut dyn FnMut(&mut String)) {
        if let ExprKind::Block { statements, .. } = &mut value.kind {
            for statement in statements.iter_mut() {
                let Statement::Let { syntax, value, .. } = statement else {
                    continue;
                };
                let step = match syntax {
                    LetSyntax::InvariantEntry => Step::Entry,
                    LetSyntax::InvariantPass => Step::Pass,
                    _ => continue,
                };
                let span = value.span;
                if let ExprKind::Call { name, .. } = &mut value.kind {
                    *name = self.check(span, step, free);
                }
            }
        }
        each_child(value, &mut |child| self.walk(child, &mut *free));
    }

    /// The name of the check of the clause at `span`.
    fn check(&mut self, span: Span, step: Step, free: &mut dyn FnMut(&mut String)) -> String {
        let next = self.numbers.len() + 1;
        let place = (self.host.clone(), span.start);
        let number = *self.numbers.entry(place).or_insert(next);
        let stable_id = identity(&self.host, number, step);
        let mut name = format!("_{number}_{}", step.suffix());
        free(&mut name);
        if !self
            .functions
            .iter()
            .any(|made| made.stable_id == stable_id)
        {
            self.functions.push(function(stable_id, name.clone(), span));
        }
        name
    }
}

/// `fn name(invariant: bool) -> i64 requires invariant { 0 }`
fn function(stable_id: String, name: String, span: Span) -> Function {
    Function {
        stable_id,
        // Its identity is as stable as that of the function with the loop, so
        // the routes that need one for every callee take it.
        explicit_id: true,
        name,
        name_span: span,
        type_parameters: Vec::new(),
        params: vec![Param {
            name: CONDITION.to_owned(),
            mode: ParamMode::Value,
            ty: Type::Bool,
            span,
        }],
        return_type: Type::I64,
        effects: Vec::new(),
        yields: None,
        follows: None,
        requires: vec![Expr {
            kind: ExprKind::Var(CONDITION.to_owned()),
            span,
        }],
        ensures: Vec::new(),
        body: Expr {
            kind: ExprKind::Block {
                statements: Vec::new(),
                tail: Box::new(Expr {
                    kind: ExprKind::Int(0),
                    span,
                }),
            },
            span,
        },
        span,
    }
}
