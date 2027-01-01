//! `Option` and `Result` of a list, a map or another owner (#3068).
//!
//! ```text
//! fn evens(n: i64) -> Result<Vec<i64>, string>   fn evens(n: i64) -> ResultOfVecI64OrString
//! Ok(out)                 ResultOfVecI64OrString { ok: true, value: out, error: "" }
//! match r { Ok(v) => a, Err(e) => b }
//!                         match r.ok { true => { let v: Vec<i64> = r.value; a },
//!                                      _ => { let e: string = r.error; b }, }
//! let v = evens(n)?;      let _if1 = evens(n);
//!                         if !_if1.ok { return ResultOf… { ok: false, …, error: _if1.error }; }
//!                         let v = _if1.value;
//! ```
//!
//! A variant of the file holds no list, and an arm of `match own` yields a
//! number only, so the file gets a record: a flag, the value and the error.
//! The part that is absent holds an empty value. A record of owners is
//! constructed, returned, taken apart field by field and cleaned up by every
//! engine, so nothing below the parser changes. A record of the file in such
//! an outcome has its fields flat in the record (`value_name`), and a variant
//! with texts has the number of its case, the scalars of every case and one
//! text (`error_case`, `error_bad_code`, `error_text`).
//!
//! An arm may not yield an owning record either (`SPX-T258`): where one does,
//! the `match` on the flag is the `if` on it (`record_arms::flag_branches`).
//! An arm that leaves is an `if` before the statement, and so is `?`. A
//! discarded `match` with nothing in its other arm is that `if` alone. The same holds for
//! `Some(v) => v, None => { return Err(…); }` on an `Option` of a scalar in a
//! function that returns such a record.
//!
//! A statement has a name that no text spells (`_if3`), given in the order in
//! which the file is read. An `if` that this rewrite builds comes after that,
//! so `settle_statements` gives every statement the name that it has in the
//! printed text: the graph of the source is the graph of what `fmt` prints.

use std::collections::BTreeMap;

use crate::ast::{
    Expr, ExprKind, FieldDeclaration, LetSyntax, LexicalExitKind, MatchArm, MatchMode,
    MatchPattern, PatternLiteral, Program, Span, Statement, Type, TypeDeclaration,
    TypeDeclarationKind, UnaryOp,
};
use crate::diagnostic::Diagnostic;
use crate::parser::casts::is_scalar;

use super::{
    binding, capital, each_child, field, pattern_field, take, variable, Lowering, MOST_FIELDS,
};
use crate::parser::inferred::discard_order;
use crate::parser::Parser;

#[path = "scalar_texts.rs"]
mod scalar_texts;

/// The name of every `let`, in the order of one walk, and whether a text
/// may leave the name out.
fn bound(program: &mut Program, visit: &mut dyn FnMut(&mut String, bool)) {
    fn walk(value: &mut Expr, visit: &mut dyn FnMut(&mut String, bool)) {
        if let ExprKind::Block { statements, .. } = &mut value.kind {
            for statement in statements.iter_mut() {
                if let Statement::Let { syntax, name, .. } = statement {
                    visit(
                        name,
                        !matches!(
                            syntax,
                            LetSyntax::Authored | LetSyntax::ScopedPair(_) | LetSyntax::Task
                        ),
                    );
                }
            }
        }
        each_child(value, &mut |child| walk(child, &mut *visit));
    }
    for function in &mut program.functions {
        walk(&mut function.body, visit);
    }
    for declaration in &mut program.types {
        if let TypeDeclarationKind::Class { methods, .. } = &mut declaration.kind {
            for method in methods {
                walk(&mut method.body, visit);
            }
        }
    }
}

impl Parser {
    /// Give each statement the name that it has in the printed text, where a
    /// rewrite built a statement after the file was read. A text that does
    /// not parse again, or has other statements, changes nothing.
    pub(in crate::parser) fn settle_statements(&mut self, program: &mut Program) {
        thread_local! {
            static SETTLING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        }
        // The printed text is read once, whatever its own rewrites build.
        if !self.discards.built_later() || SETTLING.get() {
            return;
        }
        let text = crate::format::canonical(program);
        SETTLING.set(true);
        let printed = crate::parse(&text, &program.path);
        SETTLING.set(false);
        let Ok(mut printed) = printed else {
            return;
        };
        // A statement that leaves is the value of its block where the
        // printed text is read so (`guard_shape`), which takes its `let` away.
        for function in &mut program.functions {
            let mut read = printed.functions.iter();
            if let Some(read) = read.find(|read| read.name == function.name) {
                super::guard_shape::follow(&mut function.body, &read.body);
            }
        }
        // The printed text has the same statements. One that it spells has
        // its name already; one that it leaves out is numbered as it is read,
        // which is not the order in which a rewrite built it.
        let mut theirs = Vec::new();
        bound(&mut printed, &mut |name, _| {
            theirs.push(std::mem::take(name))
        });
        let mut ours = Vec::new();
        bound(program, &mut |name, _| ours.push(name.clone()));
        if ours.len() != theirs.len() {
            return;
        }
        let mut names: BTreeMap<String, String> = BTreeMap::new();
        for (old, new) in ours.into_iter().zip(theirs) {
            if old == new {
                continue;
            }
            // Only a name that the parser made changes, to one such name. One
            // inside a list that the text spells `[…]` is left out as well.
            let made = discard_order::made(&old) && discard_order::made(&new);
            if !made || names.get(&old).is_some_and(|earlier| *earlier != new) {
                return;
            }
            names.insert(old, new);
        }
        // Two names stay two names.
        let targets: std::collections::BTreeSet<&String> = names.values().collect();
        if names.is_empty() || targets.len() != names.len() {
            return;
        }
        discard_order::rename(program, &names);
    }
}

/// One case of a variant of the file: its scalars, and its one text.
#[derive(Clone)]
pub(super) struct Case {
    name: String,
    scalars: Vec<(String, Type)>,
    text: Option<String>,
    /// Its fields as the case declares them.
    order: Vec<String>,
}

/// What one side of an outcome holds.
#[derive(Clone)]
enum Part {
    Plain(Type),
    Record(String, Vec<(String, Type)>),
    Cases(String, Vec<Case>),
}

/// The record that stands for one `Option<T>` or `Result<T, E>`.
#[derive(Clone)]
pub(super) struct Carrier {
    pub(super) name: String,
    stable_id: String,
    /// `Option` or `Result`.
    owner: &'static str,
    value: Part,
    error: Option<Part>,
}

/// The records and variants of the file that a carrier holds flat, and the
/// carriers in use.
#[derive(Default)]
pub(super) struct Tables {
    records: BTreeMap<String, Vec<(String, Type)>>,
    cases: BTreeMap<String, Vec<Case>>,
    pub(super) used: BTreeMap<String, Carrier>,
    /// Where this rewrite reads a field of a carrier. Every other read of
    /// one is the program's, and is refused.
    made: Vec<Span>,
    /// The first read of a field of a carrier that the program wrote.
    pub(super) refused: Option<Diagnostic>,
    /// The file, for that refusal.
    path: String,
}

/// A list or a map.
fn collection(ty: &Type) -> bool {
    match ty {
        Type::StringMap => true,
        Type::Named { name, .. } => {
            matches!(name.as_str(), "Vec" | "Map") && empty(ty, Span::default()).is_some()
        }
        _ => false,
    }
}

/// The value of `ty` that the absent part of a carrier holds.
fn empty(ty: &Type, span: Span) -> Option<Expr> {
    let call = |name: &str, type_arguments: Vec<Type>| ExprKind::Call {
        name: name.to_owned(),
        type_arguments,
        args: vec![Expr {
            kind: ExprKind::Usize(match name {
                crate::vec_ops::WITH_CAPACITY_NAME => 0,
                _ => crate::parser::map_syntax::ROOM,
            }),
            span,
        }],
    };
    let kind = match ty {
        Type::I64 => ExprKind::Int(0),
        Type::F64 => ExprKind::Float64(0f64.to_bits()),
        Type::Bool => ExprKind::Bool(false),
        Type::Usize => ExprKind::Usize(0),
        Type::String => ExprKind::String(String::new()),
        Type::StringMap => call(crate::map_ops::MapOp::New.name(), Vec::new()),
        Type::Named { name, arguments } => match (name.as_str(), arguments.as_slice()) {
            ("Vec", [element]) => {
                let plain = is_scalar(element)
                    || *element == Type::String
                    || matches!(element, Type::Named { arguments, .. } if arguments.is_empty());
                if !plain {
                    return None;
                }
                call(crate::vec_ops::WITH_CAPACITY_NAME, vec![element.clone()])
            }
            ("Map", [_, _]) => call(crate::map_ops::MapOp::New.name(), Vec::new()),
            _ => return None,
        },
        _ => return None,
    };
    Some(Expr { kind, span })
}

/// `Vec<i64>` as `VecI64`, for the name of the record.
fn word(ty: &Type) -> String {
    ty.to_string()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .map(capital)
        .collect()
}

fn project(name: &str, part: &str, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Project {
            base: Box::new(variable(name, span)),
            field: part.to_owned(),
            field_span: span,
        },
        span,
    }
}

fn named(name: &str) -> Type {
    Type::Named {
        name: name.to_owned(),
        arguments: Vec::new(),
    }
}

fn block(statements: Vec<Statement>, tail: Expr) -> Expr {
    let span = tail.span;
    if statements.is_empty() {
        return tail;
    }
    let (mut all, tail) = match tail.kind {
        ExprKind::Block { statements, tail } => (statements, tail),
        kind => (Vec::new(), Box::new(Expr { kind, span })),
    };
    all.splice(0..0, statements);
    Expr {
        kind: ExprKind::Block {
            statements: all,
            tail,
        },
        span,
    }
}

fn arm(pattern: MatchPattern, value: Expr) -> MatchArm {
    MatchArm {
        pattern,
        guard: None,
        span: value.span,
        value,
    }
}

fn matched(mode: MatchMode, scrutinee: Expr, arms: Vec<MatchArm>) -> Expr {
    Expr {
        span: scrutinee.span,
        kind: ExprKind::Match {
            mode,
            scrutinee: Box::new(scrutinee),
            arms,
        },
    }
}

/// `owner::case { field: binding }`, or the case alone.
fn case_pattern(owner: &str, case: &str, bound: &[(String, String)], span: Span) -> MatchPattern {
    MatchPattern::Variant {
        type_name: owner.to_owned(),
        type_span: span,
        case_name: case.to_owned(),
        case_span: span,
        fields: bound
            .iter()
            .map(|(name, binding)| pattern_field(name, binding.clone(), span))
            .collect(),
        span,
    }
}

impl Part {
    /// The fields of the record for this part, under `prefix`.
    fn fields(&self, prefix: &str) -> Vec<(String, Type)> {
        match self {
            Self::Plain(ty) => vec![(prefix.to_owned(), ty.clone())],
            Self::Record(_, parts) => parts
                .iter()
                .map(|(part, ty)| (format!("{prefix}_{part}"), ty.clone()))
                .collect(),
            Self::Cases(_, cases) => {
                let mut fields = vec![(format!("{prefix}_case"), Type::I64)];
                for case in cases {
                    let lower = case.name.to_lowercase();
                    for (scalar, ty) in &case.scalars {
                        fields.push((format!("{prefix}_{lower}_{scalar}"), ty.clone()));
                    }
                }
                if cases.iter().any(|case| case.text.is_some()) {
                    fields.push((format!("{prefix}_text"), Type::String));
                }
                fields
            }
        }
    }

    fn ty(&self) -> Type {
        match self {
            Self::Plain(ty) => ty.clone(),
            Self::Record(name, _) | Self::Cases(name, _) => named(name),
        }
    }

    /// The value of this part, read out of the fields of the record `subject`.
    fn read(&self, subject: &str, prefix: &str, span: Span) -> Expr {
        match self {
            Self::Plain(_) => project(subject, prefix, span),
            Self::Record(name, parts) => Expr {
                kind: ExprKind::ConstructRecord {
                    type_name: name.clone(),
                    type_span: span,
                    type_arguments: Vec::new(),
                    fields: parts
                        .iter()
                        .map(|(part, _)| {
                            field(part, project(subject, &format!("{prefix}_{part}"), span))
                        })
                        .collect(),
                },
                span,
            },
            Self::Cases(name, cases) => {
                let built = |case: &Case| {
                    let lower = case.name.to_lowercase();
                    let fields: Vec<_> = case
                        .order
                        .iter()
                        .map(|name| {
                            let part = if case.text.as_ref() == Some(name) {
                                format!("{prefix}_text")
                            } else {
                                format!("{prefix}_{lower}_{name}")
                            };
                            field(name, project(subject, &part, span))
                        })
                        .collect();
                    Expr {
                        kind: ExprKind::ConstructVariant {
                            type_name: name.clone(),
                            type_span: span,
                            type_arguments: Vec::new(),
                            case_name: case.name.clone(),
                            case_span: span,
                            fields,
                        },
                        span,
                    }
                };
                // `if s.error_case == 0 { A } else if … else { last }`.
                let mut chain = built(cases.last().expect("a variant has a case"));
                for (index, case) in cases.iter().enumerate().rev().skip(1) {
                    let tail = |value: Expr| {
                        Box::new(Expr {
                            kind: ExprKind::Block {
                                statements: Vec::new(),
                                tail: Box::new(value),
                            },
                            span,
                        })
                    };
                    let condition = Expr {
                        kind: ExprKind::Binary {
                            op: crate::ast::BinaryOp::Eq,
                            left: Box::new(project(subject, &format!("{prefix}_case"), span)),
                            right: Box::new(Expr {
                                kind: ExprKind::Int(index as i64),
                                span,
                            }),
                        },
                        span,
                    };
                    chain = Expr {
                        kind: ExprKind::If {
                            condition: Box::new(condition),
                            then_branch: tail(built(case)),
                            else_branch: tail(chain),
                        },
                        span,
                    };
                }
                chain
            }
        }
    }
}

impl Carrier {
    fn flag(&self) -> &'static str {
        match self.owner {
            "Option" => "some",
            _ => "ok",
        }
    }

    /// The case that sets the flag, and the other one.
    fn cases(&self) -> [&'static str; 2] {
        match self.owner {
            "Option" => ["Some", "None"],
            _ => ["Ok", "Err"],
        }
    }

    fn fields(&self) -> Vec<(String, Type)> {
        let mut fields = vec![(self.flag().to_owned(), Type::Bool)];
        fields.extend(self.value.fields("value"));
        if let Some(error) = &self.error {
            fields.extend(error.fields("error"));
        }
        fields
    }

    pub(super) fn declaration(&self, span: Span) -> TypeDeclaration {
        let fields = self
            .fields()
            .into_iter()
            .map(|(name, ty)| FieldDeclaration {
                stable_id: format!("{}.{name}", self.stable_id),
                explicit_id: true,
                name,
                name_span: span,
                ty,
                span,
            })
            .collect();
        TypeDeclaration {
            stable_id: self.stable_id.clone(),
            explicit_id: true,
            name: self.name.clone(),
            name_span: span,
            type_parameters: Vec::new(),
            kind: TypeDeclarationKind::Record { fields },
            extends: None,
            invariants: None,
            span,
        }
    }

    /// The record with the flag `set` and the fields `given`; every other
    /// field holds its empty value.
    fn built(&self, set: bool, mut given: BTreeMap<String, Expr>, span: Span) -> Expr {
        let fields = self
            .fields()
            .into_iter()
            .map(|(name, ty)| {
                let value = match given.remove(&name) {
                    Some(value) => value,
                    None if name == self.flag() => Expr {
                        kind: ExprKind::Bool(set),
                        span,
                    },
                    None => empty(&ty, span).expect("a carrier holds types with an empty value"),
                };
                field(&name, value)
            })
            .collect();
        Expr {
            kind: ExprKind::ConstructRecord {
                type_name: self.name.clone(),
                type_span: span,
                type_arguments: Vec::new(),
                fields,
            },
            span,
        }
    }
}

impl Tables {
    pub(super) fn of(program: &Program) -> Self {
        let mut tables = Self {
            path: program.path.clone(),
            ..Self::default()
        };
        let held = |ty: &Type| {
            (is_scalar(ty) || *ty == Type::String || collection(ty))
                && empty(ty, Span::default()).is_some()
        };
        for declaration in &program.types {
            if !declaration.type_parameters.is_empty()
                || declaration.extends.is_some()
                || declaration.invariants.is_some()
            {
                continue;
            }
            match &declaration.kind {
                TypeDeclarationKind::Record { fields }
                    if (1..=MOST_FIELDS).contains(&fields.len())
                        && fields.iter().all(|field| held(&field.ty)) =>
                {
                    let fields = fields
                        .iter()
                        .map(|field| (field.name.clone(), field.ty.clone()))
                        .collect();
                    tables.records.insert(declaration.name.clone(), fields);
                }
                TypeDeclarationKind::Variant { cases } => {
                    let read = |case: &crate::ast::VariantCaseDeclaration| {
                        let mut texts = case.fields.iter().filter(|field| field.ty == Type::String);
                        let text = texts.next().map(|field| field.name.clone());
                        let scalars: Vec<_> = case
                            .fields
                            .iter()
                            .filter(|field| field.ty != Type::String)
                            .map(|field| (field.name.clone(), field.ty.clone()))
                            .collect();
                        let plain = scalars
                            .iter()
                            .all(|(_, ty)| is_scalar(ty) && empty(ty, Span::default()).is_some());
                        (texts.next().is_none() && plain).then(|| Case {
                            name: case.name.clone(),
                            scalars,
                            text,
                            order: case.fields.iter().map(|field| field.name.clone()).collect(),
                        })
                    };
                    let read: Option<Vec<Case>> = cases.iter().map(read).collect();
                    let parts = |cases: &[Case]| -> usize {
                        cases.iter().map(|case| case.scalars.len()).sum()
                    };
                    if let Some(cases) =
                        read.filter(|cases| !cases.is_empty() && parts(cases) <= MOST_FIELDS)
                    {
                        tables.cases.insert(declaration.name.clone(), cases);
                    }
                }
                _ => {}
            }
        }
        tables
    }
}

impl Lowering<'_> {
    /// The record for `ty`, where it is an `Option` or a `Result` that holds a
    /// list, a map, or a record or variant of the file that today's variant
    /// form does not take.
    pub(super) fn carrier(&self, ty: &Type) -> Option<Carrier> {
        let Type::Named { name, arguments } = ty else {
            return None;
        };
        let owner = match (name.as_str(), arguments.len()) {
            ("Option", 1) => "Option",
            ("Result", 2) => "Result",
            _ => return None,
        };
        if self.declared.contains(owner) || self.shape(ty).is_some() {
            return None;
        }
        let mut words = Vec::new();
        let mut parts = Vec::new();
        let mut owns = false;
        for argument in arguments {
            words.push(word(argument));
            parts.push(match argument {
                ty if is_scalar(ty) || *ty == Type::String => {
                    empty(ty, Span::default())?;
                    Part::Plain(ty.clone())
                }
                ty if collection(ty) => {
                    owns = true;
                    Part::Plain(ty.clone())
                }
                Type::Named { name, arguments } if arguments.is_empty() => {
                    owns = true;
                    match self.carriers.records.get(name) {
                        Some(fields) => Part::Record(name.clone(), fields.clone()),
                        None => Part::Cases(name.clone(), self.carriers.cases.get(name)?.clone()),
                    }
                }
                _ => return None,
            });
        }
        if !owns {
            return None;
        }
        let mut parts = parts.into_iter();
        let carrier = Carrier {
            name: format!("{owner}Of{}", words.join("Or")),
            stable_id: format!(
                "{}.{}_{}",
                self.module,
                owner.to_lowercase(),
                words.join("_or_").to_lowercase()
            ),
            owner,
            value: parts.next()?,
            error: parts.next(),
        };
        (!self.declared.contains(&carrier.name)).then_some(carrier)
    }

    /// A field of a carrier that the program reads or writes, before the
    /// rewrite of `value`: `r.value`, `r with { ok: true }`. The side that is
    /// absent holds an empty value, and only a `match` may tell which side
    /// is there, so this is refused.
    pub(super) fn carrier_read(&mut self, value: &Expr) {
        let base = match &value.kind {
            ExprKind::Project { base, .. } | ExprKind::UpdateRecord { base, .. } => base,
            _ => return,
        };
        if self.carriers.refused.is_some() || self.carriers.made.contains(&value.span) {
            return;
        }
        let ExprKind::Var(name) = &base.kind else {
            return;
        };
        let Some(ty) = self.names.get(name).filter(|ty| self.carrier(ty).is_some()) else {
            return;
        };
        self.carriers.refused = Some(self.absent(name, ty, value.span));
    }

    /// The refusal of a field of `name`, an outcome of the type `ty`.
    pub(super) fn absent(&self, name: &str, ty: &Type, span: Span) -> Diagnostic {
        let arms = match ty {
            Type::Named { name, .. } if name == "Option" => "Some(v) => …, None => …",
            _ => "Ok(v) => …, Err(e) => …",
        };
        Diagnostic::error(
            "SPX-P106",
            format!("`{name}` is a `{ty}`, which has no field to read or write"),
            span,
        )
        .at_path(&self.carriers.path)
        .with_help(format!(
            "write `match {name} {{ {arms} }}`, `if let` or `{name}.unwrap_or(…)`; only one side of `{name}` holds a value"
        ))
    }

    fn carrier_of(&self, value: &Expr) -> Option<(Type, Carrier)> {
        let ty = self.certain(value)?;
        let carrier = self.carrier(&ty)?;
        Some((ty, carrier))
    }

    /// The statements that bind `binding` to one side of `subject`.
    fn bound(part: &Part, prefix: &str, subject: &str, binding: &str, span: Span) -> Statement {
        super::binding(
            binding.to_owned(),
            false,
            Some(part.ty()),
            part.read(subject, prefix, span),
        )
    }

    /// The two arms of a `match` on a carrier, as what each binds and gives:
    /// the arm of the case that sets the flag first.
    ///
    /// A name that its arm does not read binds nothing, so `r.is_some()`
    /// takes nothing out of `r`. `match borrow` is taken where no arm reads a
    /// payload.
    fn sides(
        carrier: &Carrier,
        mode: MatchMode,
        arms: &mut Vec<MatchArm>,
    ) -> Option<[(Option<String>, Expr); 2]> {
        if arms.len() != 2 || arms.iter().any(|arm| arm.guard.is_some()) {
            return None;
        }
        let place = |arm: &MatchArm| match &arm.pattern {
            MatchPattern::Variant {
                case_name, fields, ..
            } => {
                let at = carrier
                    .cases()
                    .iter()
                    .position(|case| *case == case_name.as_str())?;
                let binding = match fields.as_slice() {
                    [] => None,
                    [one] => Some(one.binding.clone()).filter(|name| name != "_"),
                    _ => return None,
                };
                Some((Some(at), binding))
            }
            MatchPattern::Wildcard { .. } => Some((None, None)),
            _ => None,
        };
        let read = |arm: &MatchArm| {
            let (at, binding) = place(arm)?;
            Some((at, binding.filter(|name| super::uses(&arm.value, name) > 0)))
        };
        let (first, second) = (read(&arms[0])?, read(&arms[1])?);
        // The first arm names a case; the last names the other or is `_`.
        let at = first.0?;
        if second.0 == Some(at) {
            return None;
        }
        if mode == MatchMode::Borrow && (first.1.is_some() || second.1.is_some()) {
            return None;
        }
        let mut taken = arms.drain(..);
        let one = (first.1, taken.next()?.value);
        let two = (second.1, taken.next()?.value);
        drop(taken);
        Some(if at == 0 { [one, two] } else { [two, one] })
    }

    /// One side of a `match` on the record `subject`: the binding, then the
    /// arm.
    fn side(
        carrier: &Carrier,
        at: usize,
        subject: &str,
        side: (Option<String>, Expr),
        span: Span,
    ) -> Expr {
        let (binding, value) = side;
        let part = match at {
            0 => Some((&carrier.value, "value")),
            _ => carrier.error.as_ref().map(|error| (error, "error")),
        };
        let first = match (binding, part) {
            // `Ok(v) => v` is the field itself.
            (Some(binding), Some((part, prefix))) if matches!(&value.kind, ExprKind::Var(read) if *read == binding) =>
            {
                return part.read(subject, prefix, span);
            }
            (Some(binding), Some((part, prefix))) => {
                vec![Self::bound(part, prefix, subject, &binding, span)]
            }
            _ => Vec::new(),
        };
        block(first, value)
    }

    /// `match subject.ok { true => first, _ => second, }`.
    fn flagged(carrier: &Carrier, subject: &str, first: Expr, second: Expr, span: Span) -> Expr {
        let yes = MatchPattern::Literal {
            value: PatternLiteral::Bool(true),
            span,
        };
        matched(
            MatchMode::Value,
            project(subject, carrier.flag(), span),
            vec![
                arm(yes, first),
                arm(MatchPattern::Wildcard { span }, second),
            ],
        )
    }

    /// A `match` on a carrier that is no direct value of a statement: the
    /// record gets a name in a block around the `match` on its flag.
    pub(super) fn carrier_choice(&mut self, value: &mut Expr) -> bool {
        let ExprKind::Match {
            mode,
            scrutinee,
            arms,
        } = &mut value.kind
        else {
            return false;
        };
        let Some((_, carrier)) = self.carrier_of(scrutinee) else {
            return false;
        };
        let Some([first, second]) = Self::sides(&carrier, *mode, arms) else {
            return false;
        };
        let span = value.span;
        self.carriers.made.push(span);
        let scrutinee = take(scrutinee);
        let (subject, named) = match &scrutinee.kind {
            ExprKind::Var(name) => (name.clone(), Vec::new()),
            _ => {
                let name = self.parser.discard_name();
                let first = binding(name.clone(), false, None, scrutinee);
                (name, vec![first])
            }
        };
        let first = Self::side(&carrier, 0, &subject, first, span);
        let second = Self::side(&carrier, 1, &subject, second, span);
        *value = block(
            named,
            Self::flagged(&carrier, &subject, first, second, span),
        );
        true
    }

    /// `receiver.unwrap_or(fallback)` on a carrier of a list or a map.
    pub(super) fn carrier_or(&mut self, value: &mut Expr) {
        let ExprKind::MethodCall {
            receiver,
            method,
            args,
            ..
        } = &mut value.kind
        else {
            return;
        };
        if method != "unwrap_or" || args.len() != 1 {
            return;
        }
        let Some((_, carrier)) = self.carrier_of(receiver) else {
            return;
        };
        if !matches!(carrier.value, Part::Plain(_)) {
            return;
        }
        let span = value.span;
        self.carriers.made.push(span);
        let fallback = take(&mut args[0]);
        let receiver = take(receiver);
        let (subject, named) = match &receiver.kind {
            ExprKind::Var(name) => (name.clone(), Vec::new()),
            _ => {
                let name = self.parser.discard_name();
                let first = binding(name.clone(), false, None, receiver);
                (name, vec![first])
            }
        };
        let held = project(&subject, "value", span);
        *value = block(
            named,
            Self::flagged(&carrier, &subject, held, fallback, span),
        );
    }

    /// The statements that go before the statement whose value is `value`:
    /// `x?` and a `match` with an arm that leaves, on a carrier or in a
    /// function that returns one.
    pub(super) fn hoisted(&mut self, value: &mut Expr) -> Vec<Statement> {
        self.hoisted_at(value, false)
    }

    /// `tail`: `value` is the value of its block.
    pub(super) fn hoisted_at(&mut self, value: &mut Expr, tail: bool) -> Vec<Statement> {
        self.asked(value);
        let ExprKind::Match {
            mode,
            scrutinee,
            arms,
        } = &mut value.kind
        else {
            return Vec::new();
        };
        if let Some((_, carrier)) = self.carrier_of(scrutinee) {
            let Some([first, second]) = Self::sides(&carrier, *mode, arms) else {
                return Vec::new();
            };
            let span = value.span;
            self.carriers.made.push(span);
            let scrutinee = take(scrutinee);
            let mut before = Vec::new();
            let subject = match &scrutinee.kind {
                ExprKind::Var(name) => name.clone(),
                _ => {
                    let name = self.parser.discard_name();
                    before.push(binding(name.clone(), false, None, scrutinee));
                    name
                }
            };
            let leaves = [&first.1, &second.1].map(crate::ast::has_no_normal_completion);
            let first = Self::side(&carrier, 0, &subject, first, span);
            let second = Self::side(&carrier, 1, &subject, second, span);
            let flag = project(&subject, carrier.flag(), span);
            *value = match leaves {
                // The arm that leaves is an `if` of its own.
                [false, true] => {
                    let not = Expr {
                        kind: ExprKind::Unary {
                            op: UnaryOp::Not,
                            value: Box::new(flag),
                        },
                        span,
                    };
                    before.push(self.left(not, second));
                    first
                }
                [true, false] => {
                    before.push(self.left(flag, first));
                    second
                }
                _ => Self::flagged(&carrier, &subject, first, second, span),
            };
            return before;
        }
        let before = self.prelude_left(value);
        if !before.is_empty() || !tail {
            return before;
        }
        self.text_paths(value)
    }

    /// `if condition { …; return … }` from an arm that leaves.
    fn left(&mut self, condition: Expr, arm: Expr) -> Statement {
        let span = arm.span;
        let (statements, exit) = match arm.kind {
            ExprKind::Block { statements, tail } => (statements, *tail),
            kind => (Vec::new(), Expr { kind, span }),
        };
        self.parser.leaving(condition, statements, exit, span)
    }

    /// `operand?` as the `match` whose second arm returns, where the operand
    /// or the result of the function is a carrier.
    fn asked(&mut self, value: &mut Expr) {
        let ExprKind::Try { operand } = &mut value.kind else {
            return;
        };
        let (Some(from), Some(into)) = (self.certain(operand), self.result.clone()) else {
            return;
        };
        if self.carrier(&from).is_none() && self.carrier(&into).is_none() {
            return;
        }
        let (
            Type::Named {
                name: source,
                arguments: read,
            },
            Type::Named {
                name: target,
                arguments: given,
            },
        ) = (&from, &into)
        else {
            return;
        };
        // A plain outcome that holds a text is matched by `match own`, whose
        // arm cannot leave: its `?` keeps the refusal it has anywhere, but
        // for a number and a text whose text this function passes on
        // (`scalar_texts`), which `prelude_left` reads before the statement.
        let passes = self.scalar_text(&from).is_some() && self.passes_text();
        if self.carrier(&from).is_none() && !read.iter().all(is_scalar) && !passes {
            return;
        }
        let owner = match (source.as_str(), target.as_str()) {
            ("Result", "Result") if read.get(1) == given.get(1) => "Result",
            ("Option", "Option") => "Option",
            _ => return,
        };
        let span = value.span;
        let (good, bad) = (self.parser.discard_name(), self.parser.discard_name());
        let (kept, gone, failure) = match owner {
            "Result" => (
                ("Ok", "value"),
                vec![("error".to_owned(), bad.clone())],
                ("Err", vec![field("error", variable(&bad, span))]),
            ),
            _ => (("Some", "value"), Vec::new(), ("None", Vec::new())),
        };
        let returned = Expr {
            kind: ExprKind::ConstructVariant {
                type_name: owner.to_owned(),
                type_span: span,
                type_arguments: given.clone(),
                case_name: failure.0.to_owned(),
                case_span: span,
                fields: failure.1,
            },
            span,
        };
        let leaves = Expr {
            kind: ExprKind::LexicalExit {
                kind: LexicalExitKind::Return,
                value: Some(Box::new(returned)),
            },
            span,
        };
        let scrutinee = take(operand);
        *value = matched(
            MatchMode::Value,
            scrutinee,
            vec![
                arm(
                    case_pattern(owner, kept.0, &[(kept.1.to_owned(), good.clone())], span),
                    variable(&good, span),
                ),
                arm(case_pattern(owner, failure.0, &gone, span), leaves),
            ],
        );
    }

    /// `match option { Some(v) => v, None => { return …; } }` on a prelude
    /// `Option` of a scalar or a `Result` of a scalar and a text, in a
    /// function that returns a carrier: the flag, the `if` that leaves, and
    /// the value.
    fn prelude_left(&mut self, value: &mut Expr) -> Vec<Statement> {
        let returns = self.result.as_ref().and_then(|ty| self.carrier(ty));
        let ExprKind::Match {
            mode: MatchMode::Value | MatchMode::Own,
            scrutinee,
            arms,
        } = &mut value.kind
        else {
            return Vec::new();
        };
        if returns.is_none() || arms.len() != 2 || arms.iter().any(|arm| arm.guard.is_some()) {
            return Vec::new();
        }
        // `string_to_i64(text)` is the `Option` that most programs leave on.
        let known = self.certain(scrutinee).or_else(|| match &scrutinee.kind {
            ExprKind::Call { name, .. } if !self.functions.contains_key(name) => {
                let payload = match name.as_str() {
                    "string_to_i64" => Type::I64,
                    "string_to_f64" => Type::F64,
                    _ => return None,
                };
                Some(Type::Named {
                    name: "Option".to_owned(),
                    arguments: vec![payload],
                })
            }
            _ => None,
        });
        let Some(Type::Named { name, arguments }) = known else {
            return Vec::new();
        };
        let (owner, cases, texts) = match (name.as_str(), arguments.as_slice()) {
            ("Option", [value]) if is_scalar(value) => ("Option", ["Some", "None"], false),
            ("Result", [value, Type::String]) if is_scalar(value) => {
                ("Result", ["Ok", "Err"], true)
            }
            _ => return Vec::new(),
        };
        let Some(zero) = empty(&arguments[0], value.span) else {
            return Vec::new();
        };
        // The first arm gives the value it binds; the second leaves.
        let keeps = matches!(
            (&arms[0].pattern, &arms[0].value.kind),
            (MatchPattern::Variant { case_name, fields, .. }, ExprKind::Var(read))
                if case_name.as_str() == cases[0]
                    && matches!(fields.as_slice(), [one] if one.binding == *read)
        );
        let gone = match &arms[1].pattern {
            MatchPattern::Variant {
                case_name, fields, ..
            } if case_name.as_str() == cases[1] => fields.first().map(|one| one.binding.clone()),
            MatchPattern::Wildcard { .. } => None,
            _ => return Vec::new(),
        };
        if !keeps || !crate::ast::has_no_normal_completion(&arms[1].value) {
            return Vec::new();
        }
        let span = value.span;
        let left = arms.pop().expect("two arms").value;
        let scrutinee = take(scrutinee);
        let mut before = Vec::new();
        let subject = match &scrutinee.kind {
            ExprKind::Var(name) => name.clone(),
            _ => {
                let name = self.parser.discard_name();
                before.push(binding(name.clone(), false, None, scrutinee));
                name
            }
        };
        // Each `match` names both cases, each with a name of its own.
        let mode = if texts {
            MatchMode::Borrow
        } else {
            MatchMode::Value
        };
        let both = |parser: &mut crate::parser::Parser, mode, kept: Expr, other: Expr| {
            let mut names = Vec::new();
            let mut pattern = |case: &str, part: &str, holds: bool| {
                let bound: Vec<_> = holds
                    .then(|| (part.to_owned(), parser.discard_name()))
                    .into_iter()
                    .collect();
                names.push(bound.first().map(|(_, name)| name.clone()));
                case_pattern(owner, case, &bound, span)
            };
            let first = pattern(cases[0], "value", true);
            let second = pattern(cases[1], "error", texts);
            let arms = vec![arm(first, kept), arm(second, other)];
            (matched(mode, variable(&subject, span), arms), names)
        };
        let truth = |value: bool| Expr {
            kind: ExprKind::Bool(value),
            span,
        };
        // The value, read before anything takes the outcome.
        let (mut read, names) = both(&mut *self.parser, mode, truth(false), zero);
        if let (ExprKind::Match { arms, .. }, Some(Some(name))) = (&mut read.kind, names.first()) {
            arms[0].value = variable(name, span);
        }
        let kept = self.parser.discard_name();
        before.push(binding(kept.clone(), false, None, read));
        let (flag, _) = both(&mut *self.parser, mode, truth(false), truth(true));
        let gone_flag = self.parser.discard_name();
        before.push(binding(gone_flag.clone(), false, None, flag));
        if texts {
            // The text is taken on every path, so the outcome is gone on both.
            let empty_text = Expr {
                kind: ExprKind::String(String::new()),
                span,
            };
            let (mut text, names) = both(
                &mut *self.parser,
                MatchMode::Own,
                empty_text.clone(),
                empty_text,
            );
            if let (ExprKind::Match { arms, .. }, Some(Some(name))) = (&mut text.kind, names.get(1))
            {
                arms[1].value = variable(name, span);
            }
            let name = gone.filter(|name| name != "_");
            let name = name.unwrap_or_else(|| self.parser.discard_name());
            before.push(binding(name, false, Some(Type::String), text));
        }
        before.push(self.left(variable(&gone_flag, span), left));
        *value = variable(&kept, span);
        before
    }

    /// `Ok(v)`, `Err(e)`, `Some(v)` and `None` of a carrier, as its record.
    pub(super) fn carrier_constructor(&mut self, value: &mut Expr) -> bool {
        let known = match &value.kind {
            ExprKind::ConstructVariant { .. } => self.carrier_of(value),
            _ => None,
        };
        let Some((_, carrier)) = known else {
            return false;
        };
        let span = value.span;
        let ExprKind::ConstructVariant {
            case_name, fields, ..
        } = &mut value.kind
        else {
            return false;
        };
        let Some(at) = carrier
            .cases()
            .iter()
            .position(|case| *case == case_name.as_str())
        else {
            return false;
        };
        let part = match at {
            0 => Some((&carrier.value, "value")),
            _ => carrier.error.as_ref().map(|error| (error, "error")),
        };
        self.carriers
            .used
            .insert(carrier.name.clone(), carrier.clone());
        let mut before = Vec::new();
        let mut given = BTreeMap::new();
        if let (Some((part, prefix)), Some(payload)) = (part, fields.first_mut()) {
            let payload = take(&mut payload.value);
            self.carriers.made.push(payload.span);
            self.given(part, prefix, payload, &mut before, &mut given);
        }
        *value = block(before, carrier.built(at == 0, given, span));
        true
    }

    /// The fields of the record that `payload` fills for `part`.
    fn given(
        &mut self,
        part: &Part,
        prefix: &str,
        payload: Expr,
        before: &mut Vec<Statement>,
        given: &mut BTreeMap<String, Expr>,
    ) {
        let span = payload.span;
        match part {
            Part::Plain(ty) => {
                // `Ok([])`: the list of the result, with nothing in it.
                let nothing = matches!(&payload.kind, ExprKind::ArrayU8(bytes) if bytes.is_empty());
                let payload = match empty(ty, span) {
                    Some(none) if nothing && collection(ty) => none,
                    _ => payload,
                };
                given.insert(prefix.to_owned(), payload);
            }
            Part::Record(record, parts) => {
                let place = |part: &str| format!("{prefix}_{part}");
                match payload.kind {
                    ExprKind::ConstructRecord {
                        type_name, fields, ..
                    } if type_name == *record
                        && fields.len() == parts.len()
                        && parts.iter().all(|(part, _)| {
                            fields.iter().filter(|field| field.name == *part).count() == 1
                        }) =>
                    {
                        for field in fields {
                            given.insert(place(&field.name), field.value);
                        }
                    }
                    kind => {
                        let name = match kind {
                            ExprKind::Var(name) => name,
                            kind => {
                                let name = self.parser.discard_name();
                                let value = Expr { kind, span };
                                before.push(binding(
                                    name.clone(),
                                    false,
                                    Some(named(record)),
                                    value,
                                ));
                                name
                            }
                        };
                        for (part, _) in parts {
                            given.insert(place(part), project(&name, part, span));
                        }
                    }
                }
            }
            Part::Cases(variant, cases) => {
                let place = |case: &Case, scalar: &str| {
                    format!("{prefix}_{}_{scalar}", case.name.to_lowercase())
                };
                let number = |index: usize| Expr {
                    kind: ExprKind::Int(index as i64),
                    span,
                };
                match payload.kind {
                    ExprKind::ConstructVariant {
                        type_name,
                        case_name,
                        fields,
                        ..
                    } if type_name == *variant
                        && cases.iter().any(|case| {
                            // Each field of the case once, and no other.
                            let parts = case.scalars.iter().map(|(scalar, _)| scalar);
                            let mut parts = parts.chain(&case.text);
                            case.name == case_name
                                && fields.len() == case.scalars.len() + case.text.iter().count()
                                && parts.all(|part| {
                                    fields.iter().filter(|field| field.name == *part).count() == 1
                                })
                        }) =>
                    {
                        let index = cases
                            .iter()
                            .position(|case| case.name == case_name)
                            .unwrap_or_default();
                        given.insert(format!("{prefix}_case"), number(index));
                        for field in fields {
                            let text = cases[index].text.as_deref() == Some(field.name.as_str());
                            let name = if text {
                                format!("{prefix}_text")
                            } else {
                                place(&cases[index], &field.name)
                            };
                            given.insert(name, field.value);
                        }
                    }
                    kind => {
                        let name = match kind {
                            ExprKind::Var(name) => name,
                            kind => {
                                let name = self.parser.discard_name();
                                let value = Expr { kind, span };
                                before.push(binding(
                                    name.clone(),
                                    false,
                                    Some(named(variant)),
                                    value,
                                ));
                                name
                            }
                        };
                        let owns = cases.iter().any(|case| case.text.is_some());
                        let reads = if owns {
                            MatchMode::Borrow
                        } else {
                            MatchMode::Value
                        };
                        // One `match` for each field of the record: every
                        // case with names of its own, and what `picked` reads.
                        type Pick<'a> = dyn Fn(usize, &[(String, String)]) -> Expr + 'a;
                        let mut read = |parser: &mut crate::parser::Parser,
                                        mode: MatchMode,
                                        picked: &Pick<'_>| {
                            let arms = cases
                                .iter()
                                .enumerate()
                                .map(|(index, case)| {
                                    let bound: Vec<(String, String)> = case
                                        .scalars
                                        .iter()
                                        .map(|(scalar, _)| scalar.clone())
                                        .chain(case.text.clone())
                                        .map(|part| (part, parser.discard_name()))
                                        .collect();
                                    let value = picked(index, &bound);
                                    arm(case_pattern(variant, &case.name, &bound, span), value)
                                })
                                .collect();
                            let found = parser.discard_name();
                            let value = matched(mode, variable(&name, span), arms);
                            before.push(binding(found.clone(), false, None, value));
                            variable(&found, span)
                        };
                        let case = read(&mut *self.parser, reads, &|index, _| number(index));
                        given.insert(format!("{prefix}_case"), case);
                        for (at, case) in cases.iter().enumerate() {
                            for (scalar, ty) in &case.scalars {
                                let zero = empty(ty, span).expect("a scalar of a case");
                                let value = read(&mut *self.parser, reads, &|index, bound| {
                                    let held = bound.iter().find(|(part, _)| part == scalar);
                                    match held {
                                        Some((_, binding)) if index == at => {
                                            variable(binding, span)
                                        }
                                        _ => zero.clone(),
                                    }
                                });
                                given.insert(place(case, scalar), value);
                            }
                        }
                        if owns {
                            // The last `match` takes the variant and its text.
                            let text =
                                read(&mut *self.parser, MatchMode::Value, &|index, bound| {
                                    let held = cases[index].text.as_ref().and_then(|text| {
                                        bound.iter().find(|(part, _)| part == text)
                                    });
                                    match held {
                                        Some((_, binding)) => variable(binding, span),
                                        None => Expr {
                                            kind: ExprKind::String(String::new()),
                                            span,
                                        },
                                    }
                                });
                            given.insert(format!("{prefix}_text"), text);
                        }
                    }
                }
            }
        }
    }
}
