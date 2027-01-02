//! `Option` and `Result` of a record (`docs/PRELUDE-SHORTHAND-V1.md`).
//!
//! ```text
//! fn find(…) -> Option<Point>   fn find(…) -> OptionOfPoint
//! Some(p)                       OptionOfPoint::Some { x: p.x, y: p.y }
//! Some(p) => p.x                OptionOfPoint::Some { x: _if1, y: _ } => _if1
//! let p = find(n)?;             a match whose Err arm returns
//! ```
//!
//! The prelude types carry scalars and texts. For a record or a class of this
//! file whose every field is a scalar or a `string`, the file gets the variant
//! that a person would declare, with the fields in its case. Flat cases of
//! scalars are Copy, so they work in loops as `Option<i64>` does. Every such
//! type was `SPX-T223` before, so no accepted program changes, and the printed
//! variant is an ordinary declaration that reads as itself.
//!
//! A variant of the file whose cases hold scalars is stored the same way, as the
//! number of its case and the fields of every case (`variant_payloads`).

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    Expr, ExprKind, FieldDeclaration, FieldInitializer, Function, LetSyntax, LexicalExitKind,
    MatchArm, MatchMode, MatchPattern, MatchPatternField, ParamMode, Program, Span, Statement,
    Type, TypeDeclaration, TypeDeclarationKind, VariantCaseDeclaration,
};

use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;
use crate::parser::{prelude_constructor, Parser};

use super::{binding, each_child, each_statement_child, is_scalar, take, variable};

#[path = "record_outcomes/carriers.rs"]
mod carriers;
#[path = "record_outcomes/guard_shape.rs"]
mod guard_shape;
#[path = "record_outcomes/variant_payloads.rs"]
mod variant_payloads;

use variant_payloads::{flat_variants, Cases};

/// The most fields of a record that a case holds.
const MOST_FIELDS: usize = 16;

/// What one case holds.
#[derive(Clone)]
enum Payload {
    Plain(Type),
    /// The name and the fields of a record.
    Record(String, Vec<(String, Type)>),
    /// The name and the cases of a variant.
    Variant(String, Cases),
}

/// The variant that stands for one `Option<R>` or `Result<R, E>`.
#[derive(Clone)]
struct Shape {
    name: String,
    stable_id: String,
    /// Each case, the name of its one field in the prelude, and its payload.
    cases: Vec<(&'static str, &'static str, Option<Payload>)>,
}

impl Shape {
    fn payload(&self, case: &str) -> Option<&Payload> {
        self.cases
            .iter()
            .find(|(name, ..)| *name == case)
            .and_then(|(.., payload)| payload.as_ref())
    }

    fn fields(payload: Option<&Payload>, prelude: &str) -> Vec<(String, Type)> {
        match payload {
            None => Vec::new(),
            Some(Payload::Plain(ty)) => vec![(prelude.to_owned(), ty.clone())],
            Some(Payload::Record(_, fields)) => fields.clone(),
            Some(Payload::Variant(_, cases)) => variant_payloads::fields(cases),
        }
    }

    /// Whether a case holds a `string`, so a `match` takes the value.
    fn owns(&self) -> bool {
        self.cases.iter().any(|(_, prelude, payload)| {
            Self::fields(payload.as_ref(), prelude)
                .iter()
                .any(|(_, ty)| *ty == Type::String)
        })
    }

    fn declaration(&self, span: Span) -> TypeDeclaration {
        let cases = self
            .cases
            .iter()
            .map(|(name, prelude, payload)| {
                let stable_id = format!("{}.{}", self.stable_id, name.to_lowercase());
                VariantCaseDeclaration {
                    fields: Self::fields(payload.as_ref(), prelude)
                        .into_iter()
                        .map(|(field, ty)| FieldDeclaration {
                            stable_id: format!("{stable_id}.{field}"),
                            explicit_id: true,
                            name: field,
                            name_span: span,
                            ty,
                            span,
                        })
                        .collect(),
                    stable_id,
                    explicit_id: true,
                    name: (*name).to_owned(),
                    name_span: span,
                    span,
                }
            })
            .collect();
        TypeDeclaration {
            stable_id: self.stable_id.clone(),
            explicit_id: true,
            name: self.name.clone(),
            name_span: span,
            type_parameters: Vec::new(),
            kind: TypeDeclarationKind::Variant { cases },
            extends: None,
            invariants: None,
            span,
        }
    }
}

/// Whether `declaration` is one that this rewrite put in the file, now or
/// before the file was printed.
pub(in crate::parser) fn provided(declaration: &TypeDeclaration) -> bool {
    [("OptionOf", ".option_"), ("ResultOf", ".result_")]
        .iter()
        .any(|(name, id)| {
            // A record is the form for a list, a map or another owner
            // (`carriers`).
            declaration.name.starts_with(name)
                && declaration.stable_id.contains(id)
                && matches!(
                    declaration.kind,
                    TypeDeclarationKind::Variant { .. } | TypeDeclarationKind::Record { .. }
                )
        })
}

/// The records of the file that a case can hold flat.
fn flat_records(program: &Program) -> BTreeMap<String, Vec<(String, Type)>> {
    let mut found = BTreeMap::new();
    for declaration in &program.types {
        let (TypeDeclarationKind::Record { fields } | TypeDeclarationKind::Class { fields, .. }) =
            &declaration.kind
        else {
            continue;
        };
        if !declaration.type_parameters.is_empty()
            || declaration.extends.is_some()
            || declaration.invariants.is_some()
            || !(1..=MOST_FIELDS).contains(&fields.len())
            || !fields
                .iter()
                .all(|field| is_scalar(&field.ty) || field.ty == Type::String)
        {
            continue;
        }
        let fields = fields
            .iter()
            .map(|field| (field.name.clone(), field.ty.clone()))
            .collect();
        found.insert(declaration.name.clone(), fields);
    }
    found
}

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

struct Lowering<'a> {
    parser: &'a mut Parser,
    records: BTreeMap<String, Vec<(String, Type)>>,
    variants: BTreeMap<String, Cases>,
    declared: BTreeSet<String>,
    module: String,
    /// The parameters and the result of each function that has one
    /// declaration and no type parameters.
    functions: BTreeMap<String, Option<(Vec<Type>, Type)>>,
    used: BTreeMap<String, Shape>,
    /// The types of the names in scope. A name cannot be bound twice where the
    /// first is visible, so one map serves a whole function.
    names: BTreeMap<String, Type>,
    borrowed: BTreeSet<String>,
    result: Option<Type>,
    /// The records that stand for an outcome with a list, a map or another
    /// owner.
    carriers: carriers::Tables,
}

impl Parser {
    pub(super) fn record_outcomes(&mut self, program: &mut Program) -> Result<(), Diagnostic> {
        let records = flat_records(program);
        let variants = flat_variants(program);
        // A file without either name is done.
        let mentioned = self.tokens.iter().any(|token| {
            matches!(&token.kind, TokenKind::Ident(word)
                if word == "Option" || word == "Result")
        });
        // The end of `module a.b;`, where a tuple record stands too.
        let header = self
            .tokens
            .iter()
            .find(|token| token.kind == TokenKind::Semicolon)
            .map(|token| token.span);
        // A list or a map in an outcome needs no record of the file.
        let Some(header) = header.filter(|_| mentioned) else {
            return Ok(());
        };
        let mut functions = BTreeMap::new();
        for function in &program.functions {
            let params = function
                .params
                .iter()
                .map(|param| param.ty.clone())
                .collect();
            let signature = function
                .type_parameters
                .is_empty()
                .then(|| (params, function.return_type.clone()));
            functions
                .entry(function.name.clone())
                .and_modify(|known| *known = None)
                .or_insert(signature);
        }
        let mut lowering = Lowering {
            parser: self,
            records,
            variants,
            declared: program.types.iter().map(|ty| ty.name.clone()).collect(),
            module: program.module.clone(),
            functions,
            used: BTreeMap::new(),
            names: BTreeMap::new(),
            borrowed: BTreeSet::new(),
            result: None,
            carriers: carriers::Tables::of(program),
        };
        for function in &mut program.functions {
            lowering.function(function);
        }
        for declaration in &mut program.types {
            match &mut declaration.kind {
                TypeDeclarationKind::Class { fields, methods } => {
                    for field in fields {
                        lowering.lower(&mut field.ty);
                    }
                    for method in methods {
                        lowering.function(method);
                    }
                }
                TypeDeclarationKind::Record { fields } => {
                    for field in fields {
                        lowering.lower(&mut field.ty);
                    }
                }
                _ => {}
            }
        }
        // The variant has no source text, so comments never attach to it.
        let span = Span {
            start: header.end,
            ..header
        };
        let used = lowering.used;
        program
            .types
            .extend(used.values().map(|shape| shape.declaration(span)));
        let refused = lowering.carriers.refused.take();
        let carriers = lowering.carriers.used;
        // A record of an outcome is read where the text has a call, and a
        // list beside it is typed after the statements behind it are named.
        if !carriers.is_empty() {
            self.discards.rewritten();
        }
        // The record of an outcome has no name that a program may write.
        let written = self.tokens.iter().find(
            |token| matches!(&token.kind, TokenKind::Ident(word) if carriers.contains_key(word)),
        );
        if let Some(token) = written {
            return Err(Diagnostic::error(
                "SPX-P106",
                "this name is the record that the compiler keeps for an `Option` or a `Result`",
                token.span,
            )
            .at_path(&program.path)
            .with_help(
                "write the type as it is, as in `Result<Vec<i64>, string>`, or declare a record of this name",
            ));
        }
        program
            .types
            .extend(carriers.values().map(|carrier| carrier.declaration(span)));
        refused.map_or(Ok(()), Err)
    }
}

impl Lowering<'_> {
    /// The variant for `ty`, where it is a prelude type that holds a record.
    fn shape(&self, ty: &Type) -> Option<Shape> {
        let Type::Named { name, arguments } = ty else {
            return None;
        };
        let mut words = Vec::new();
        let mut payloads = Vec::new();
        for argument in arguments {
            payloads.push(match argument {
                Type::Named { name, arguments } if arguments.is_empty() => {
                    words.push(name.clone());
                    match self.records.get(name) {
                        Some(fields) => Payload::Record(name.clone(), fields.clone()),
                        None => Payload::Variant(name.clone(), self.variants.get(name)?.clone()),
                    }
                }
                ty if is_scalar(ty) || *ty == Type::String => {
                    words.push(capital(&ty.to_string()));
                    Payload::Plain(ty.clone())
                }
                _ => return None,
            });
        }
        if !payloads
            .iter()
            .any(|payload| !matches!(payload, Payload::Plain(_)))
        {
            return None;
        }
        let mut payloads = payloads.into_iter();
        let cases = match (name.as_str(), arguments.len()) {
            ("Option", 1) => vec![("Some", "value", payloads.next()), ("None", "", None)],
            ("Result", 2) => vec![
                ("Ok", "value", payloads.next()),
                ("Err", "error", payloads.next()),
            ],
            _ => return None,
        };
        let shape = Shape {
            name: format!("{name}Of{}", words.join("Or")),
            stable_id: format!(
                "{}.{}_{}",
                self.module,
                name.to_lowercase(),
                words.join("_or_")
            ),
            cases,
        };
        (!self.declared.contains(&shape.name)).then_some(shape)
    }

    /// `ty` with the variant in the place of each such prelude type.
    fn lower(&mut self, ty: &mut Type) {
        if let Some(shape) = self.shape(ty) {
            *ty = Type::Named {
                name: shape.name.clone(),
                arguments: Vec::new(),
            };
            self.used.insert(shape.name.clone(), shape);
            return;
        }
        if let Some(carrier) = self.carrier(ty) {
            *ty = Type::Named {
                name: carrier.name.clone(),
                arguments: Vec::new(),
            };
            self.carriers.used.insert(carrier.name.clone(), carrier);
            return;
        }
        if let Type::Named { arguments, .. } = ty {
            for argument in arguments {
                self.lower(argument);
            }
        }
    }

    fn function(&mut self, function: &mut Function) {
        self.names.clear();
        self.borrowed.clear();
        for param in &mut function.params {
            self.names.insert(param.name.clone(), param.ty.clone());
            if !matches!(param.mode, ParamMode::Value | ParamMode::Own) {
                self.borrowed.insert(param.name.clone());
            }
            self.lower(&mut param.ty);
        }
        self.result = Some(function.return_type.clone());
        let outer = self
            .names
            .insert("result".to_owned(), function.return_type.clone());
        for clause in function.requires.iter_mut().chain(&mut function.ensures) {
            self.value(clause);
        }
        match outer {
            Some(ty) => self.names.insert("result".to_owned(), ty),
            None => self.names.remove("result"),
        };
        self.lower(&mut function.return_type);
        self.value(&mut function.body);
    }

    /// The type that `value` certainly has before the rewrite, as far as an
    /// `Option` or a `Result` can come from it.
    fn certain(&self, value: &Expr) -> Option<Type> {
        match &value.kind {
            ExprKind::Var(name) => self.names.get(name).cloned(),
            ExprKind::Call { name, .. } if !self.names.contains_key(name) => {
                let (_, result) = self.functions.get(name)?.as_ref()?;
                Some(result.clone())
            }
            ExprKind::ConstructVariant {
                type_name,
                type_arguments,
                ..
            } if !type_arguments.is_empty() => Some(Type::Named {
                name: type_name.clone(),
                arguments: type_arguments.clone(),
            }),
            ExprKind::Block { tail, .. } => self.certain(tail),
            _ => None,
        }
    }

    /// `Some(p)` where the source declares a place to hold `expected`.
    fn expect(&mut self, value: &mut Expr, expected: Option<Type>) {
        let held = |ty: &Type| self.shape(ty).is_some() || self.carrier(ty).is_some();
        if let Some(ty) = expected.filter(held) {
            let _ = self.parser.expect_constructors(value, &ty);
        }
    }

    fn value(&mut self, value: &mut Expr) {
        self.carrier_read(value);
        self.question(value);
        match &mut value.kind {
            ExprKind::Block { statements, tail } => {
                // A statement may put others before it (`carriers`).
                let mut done = Vec::with_capacity(statements.len());
                for mut statement in std::mem::take(statements) {
                    let mut hoisted = false;
                    if let Statement::Let { value, .. } | Statement::Assign { value, .. } =
                        &mut statement
                    {
                        let mut before = self.questions(value);
                        let left = self.hoisted(value);
                        hoisted = !left.is_empty();
                        before.extend(left);
                        for mut first in before {
                            self.statement(&mut first);
                            done.push(first);
                        }
                    }
                    if hoisted && nothing_left(&mut statement) {
                        continue;
                    }
                    self.statement(&mut statement);
                    done.push(statement);
                }
                let mut before = self.questions(tail);
                before.extend(self.hoisted_at(tail, true));
                for mut first in before {
                    self.statement(&mut first);
                    done.push(first);
                }
                *statements = done;
                self.value(tail);
                return;
            }
            ExprKind::Call {
                name,
                type_arguments,
                args,
            } => {
                let params = match self.functions.get(name.as_str()) {
                    Some(Some((params, _))) => params.clone(),
                    _ => Vec::new(),
                };
                for (argument, ty) in args.iter_mut().zip(params) {
                    self.expect(argument, Some(ty));
                }
                for ty in type_arguments {
                    self.lower(ty);
                }
            }
            ExprKind::Closure {
                params,
                return_type,
                ..
            } => {
                for param in params {
                    self.lower(&mut param.ty);
                }
                self.lower(return_type);
            }
            ExprKind::Match { .. } => {
                if !self.carrier_choice(value) {
                    self.choice(value);
                }
            }
            ExprKind::MethodCall { .. } => self.carrier_or(value),
            _ => {}
        }
        each_child(value, &mut |child| self.value(child));
        if self.carrier_constructor(value) {
            return;
        }
        self.constructor(value);
    }

    fn statement(&mut self, statement: &mut Statement) {
        match statement {
            Statement::Let {
                name,
                declared,
                value,
                ..
            } => {
                let known = declared.clone().or_else(|| self.certain(value));
                self.value(value);
                match known {
                    Some(ty) => self.names.insert(name.clone(), ty),
                    None => self.names.remove(name.as_str()),
                };
                self.borrowed.remove(name.as_str());
                if let Some(ty) = declared {
                    self.lower(ty);
                }
            }
            Statement::Assign {
                name,
                field: Some(_),
                span,
                ..
            } if self.carriers.refused.is_none()
                && self
                    .names
                    .get(name.as_str())
                    .is_some_and(|ty| self.carrier(ty).is_some()) =>
            {
                let ty = self.names[name.as_str()].clone();
                self.carriers.refused = Some(self.absent(name, &ty, *span));
            }
            Statement::Assign {
                name,
                field: None,
                value,
                ..
            } => {
                let held = self.names.get(name.as_str()).cloned();
                self.expect(value, held);
                self.value(value);
            }
            _ => each_statement_child(statement, &mut |child| self.value(child)),
        }
    }

    /// `operand?` where the operand or the function has such a type and no
    /// text moves: the arms that `SPX-H006` asks for.
    fn question(&mut self, value: &mut Expr) {
        let ExprKind::Try { operand } = &mut value.kind else {
            return;
        };
        let (Some(from), Some(into)) = (self.certain(operand), self.result.clone()) else {
            return;
        };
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
        let holds = self.shape(&from);
        if source != "Result"
            || target != "Result"
            || holds.is_none() && self.shape(&into).is_none()
            || read.get(1) != given.get(1)
            || read.contains(&Type::String)
            || holds.is_some_and(|shape| shape.owns())
        {
            return;
        }
        let span = value.span;
        let scrutinee = take(operand);
        let (good, bad) = (self.parser.discard_name(), self.parser.discard_name());
        let error = Expr {
            kind: ExprKind::ConstructVariant {
                type_name: "Result".to_owned(),
                type_span: span,
                type_arguments: given.clone(),
                case_name: "Err".to_owned(),
                case_span: span,
                fields: vec![field("error", variable(&bad, span))],
            },
            span,
        };
        let leaves = Expr {
            kind: ExprKind::Block {
                statements: Vec::new(),
                tail: Box::new(Expr {
                    kind: ExprKind::LexicalExit {
                        kind: LexicalExitKind::Return,
                        value: Some(Box::new(error)),
                    },
                    span,
                }),
            },
            span,
        };
        value.kind = ExprKind::Match {
            mode: MatchMode::Value,
            scrutinee: Box::new(scrutinee),
            arms: vec![
                arm("Ok", "value", good.clone(), variable(&good, span)),
                arm("Err", "error", bad, leaves),
            ],
        };
    }

    /// The flat patterns of a `match` on such a value.
    fn choice(&mut self, value: &mut Expr) {
        let ExprKind::Match {
            mode,
            scrutinee,
            arms,
        } = &mut value.kind
        else {
            return;
        };
        let known = self.certain(scrutinee);
        let Some(shape) = known.and_then(|ty| self.shape(&ty)) else {
            return;
        };
        let lent = matches!(&scrutinee.kind, ExprKind::Var(name) if self.borrowed.contains(name));
        if *mode == MatchMode::Value
            && shape.owns()
            && !lent
            && arms.iter().all(|arm| arm.guard.is_none())
        {
            self.last_case(&shape, arms);
            *mode = MatchMode::Own;
        }
        for arm in arms {
            self.arm(&shape, arm);
        }
    }

    /// `match own` has one arm for each case, so a final `_` names the one
    /// case that is left.
    fn last_case(&mut self, shape: &Shape, arms: &mut [MatchArm]) {
        let Some((last, others)) = arms.split_last_mut() else {
            return;
        };
        let MatchPattern::Wildcard { span } = last.pattern else {
            return;
        };
        let named = |case: &str| {
            others.iter().any(|arm| {
                matches!(&arm.pattern, MatchPattern::Variant { case_name, .. } if case_name == case)
            })
        };
        let mut left = shape.cases.iter().filter(|(case, ..)| !named(case));
        let (Some((case, prelude, payload)), None) = (left.next(), left.next()) else {
            return;
        };
        last.pattern = MatchPattern::Variant {
            type_name: String::new(),
            type_span: span,
            case_name: (*case).to_owned(),
            case_span: span,
            fields: payload
                .iter()
                .map(|_| pattern_field(prelude, self.parser.discard_name(), span))
                .collect(),
            span,
        };
    }

    fn arm(&mut self, shape: &Shape, arm: &mut MatchArm) {
        let MatchPattern::Variant {
            type_name,
            case_name,
            fields,
            ..
        } = &mut arm.pattern
        else {
            return;
        };
        shape.name.clone_into(type_name);
        if let Some(Payload::Variant(name, cases)) = shape.payload(case_name) {
            let (name, cases) = (name.clone(), cases.clone());
            return self.variant_arm(&name, &cases, arm);
        }
        let Some(Payload::Record(record, parts)) = shape.payload(case_name) else {
            return;
        };
        let [whole] = fields.as_slice() else {
            return;
        };
        let (name, span) = (whole.binding.clone(), whole.span);
        let names: Vec<String> = parts.iter().map(|_| self.parser.discard_name()).collect();
        *fields = parts
            .iter()
            .zip(&names)
            .map(|((part, _), name)| pattern_field(part, name.clone(), span))
            .collect();
        let part_of = |wanted: &str| {
            let at = parts.iter().position(|(part, _)| part == wanted)?;
            Some(names[at].clone())
        };
        let guard = arm.guard.as_deref_mut();
        for value in guard.into_iter().chain([&mut arm.value]) {
            projections(value, &name, &part_of);
            let whole = uses(value, &name);
            if whole == 0 {
                continue;
            }
            let built = Expr {
                kind: ExprKind::ConstructRecord {
                    type_name: record.clone(),
                    type_span: span,
                    type_arguments: Vec::new(),
                    fields: parts
                        .iter()
                        .zip(&names)
                        .map(|((part, _), name)| field(part, variable(name, span)))
                        .collect(),
                },
                span,
            };
            if matches!(&value.kind, ExprKind::Var(read) if *read == name) {
                *value = built;
                continue;
            }
            // The fields that were read on their own read the record again.
            for ((part, _), bound) in parts.iter().zip(&names) {
                restore(value, bound, &name, part);
            }
            *value = before(binding(name.clone(), false, None, built), take(value));
        }
    }

    /// `Option<Point>::Some { value: p }` with the fields of `p` in its case.
    fn constructor(&mut self, value: &mut Expr) {
        let known = match &value.kind {
            ExprKind::ConstructVariant { .. } => self.certain(value),
            _ => None,
        };
        let Some(shape) = known.and_then(|ty| self.shape(&ty)) else {
            return;
        };
        self.used.insert(shape.name.clone(), shape.clone());
        let span = value.span;
        let ExprKind::ConstructVariant {
            type_name,
            type_arguments,
            case_name,
            fields,
            ..
        } = &mut value.kind
        else {
            return;
        };
        shape.name.clone_into(type_name);
        type_arguments.clear();
        if let Some(Payload::Variant(name, cases)) = shape.payload(case_name) {
            let (name, cases) = (name.clone(), cases.clone());
            return self.variant_constructor(&name, &cases, value);
        }
        let Some(Payload::Record(record, parts)) = shape.payload(case_name) else {
            return;
        };
        let [whole] = fields.as_mut_slice() else {
            return;
        };
        let payload = take(&mut whole.value);
        let at = payload.span;
        let read = |name: &str| {
            parts
                .iter()
                .map(|(part, _)| {
                    let place = Expr {
                        kind: ExprKind::Project {
                            base: Box::new(variable(name, at)),
                            field: part.clone(),
                            field_span: at,
                        },
                        span: at,
                    };
                    field(part, place)
                })
                .collect::<Vec<_>>()
        };
        match payload.kind {
            ExprKind::ConstructRecord {
                type_name: built,
                fields: given,
                ..
            } if built == *record && given.len() == parts.len() => *fields = given,
            ExprKind::Var(ref name) => *fields = read(name),
            _ => {
                let name = self.parser.discard_name();
                *fields = read(&name);
                let ty = Type::Named {
                    name: record.clone(),
                    arguments: Vec::new(),
                };
                let first = binding(name, false, Some(ty), payload);
                *value = Expr {
                    kind: ExprKind::Block {
                        statements: vec![first],
                        tail: Box::new(take(value)),
                    },
                    span,
                };
            }
        }
    }
}

/// Whether the discarded `match` in `statement` is done once the arm that
/// leaves stands before it: `if let Some(v) = r { return Ok(v); }` has no
/// other arm than the `0` that the parser gave it. An arm that does something
/// takes the place of the `match`, which a discarded value has to name
/// (`ast::expression_statement`).
fn nothing_left(statement: &mut Statement) -> bool {
    fn zero(value: &Expr) -> bool {
        match &value.kind {
            ExprKind::Block { statements, tail } => statements.is_empty() && zero(tail),
            ExprKind::Int(0) => true,
            _ => false,
        }
    }
    let Statement::Let {
        syntax: LetSyntax::ExpressionStatement,
        name_span,
        value,
        ..
    } = statement
    else {
        return false;
    };
    value.span = *name_span;
    zero(value)
}

/// `value` with `first` as the first statement of its block.
fn before(first: Statement, value: Expr) -> Expr {
    let span = value.span;
    let (mut statements, tail) = match value.kind {
        ExprKind::Block { statements, tail } => (statements, tail),
        kind => (Vec::new(), Box::new(Expr { kind, span })),
    };
    statements.insert(0, first);
    Expr {
        kind: ExprKind::Block { statements, tail },
        span,
    }
}

fn field(name: &str, value: Expr) -> FieldInitializer {
    prelude_constructor::positional(name, value)
}

fn pattern_field(name: &str, binding: String, span: Span) -> MatchPatternField {
    MatchPatternField {
        name: name.to_owned(),
        name_span: span,
        binding,
        binding_span: span,
        span,
    }
}

fn arm(case: &str, prelude: &str, name: String, value: Expr) -> MatchArm {
    let span = value.span;
    MatchArm {
        pattern: MatchPattern::Variant {
            type_name: "Result".to_owned(),
            type_span: span,
            case_name: case.to_owned(),
            case_span: span,
            fields: vec![pattern_field(prelude, name, span)],
            span,
        },
        guard: None,
        value,
        span,
    }
}

/// Every `name.part` becomes the name that the pattern binds to that part.
fn projections(value: &mut Expr, name: &str, part_of: &dyn Fn(&str) -> Option<String>) {
    if let ExprKind::Project { base, field, .. } = &value.kind {
        if matches!(&base.kind, ExprKind::Var(read) if read == name) {
            if let Some(part) = part_of(field) {
                value.kind = ExprKind::Var(part);
            }
            return;
        }
    }
    each_child(value, &mut |child| projections(child, name, part_of));
}

/// The inverse of [`projections`] for one part.
fn restore(value: &mut Expr, bound: &str, name: &str, part: &str) {
    if matches!(&value.kind, ExprKind::Var(read) if read == bound) {
        let span = value.span;
        value.kind = ExprKind::Project {
            base: Box::new(variable(name, span)),
            field: part.to_owned(),
            field_span: span,
        };
        return;
    }
    each_child(value, &mut |child| restore(child, bound, name, part));
}

/// How often `value` reads `name` other than through a field.
fn uses(value: &Expr, name: &str) -> usize {
    let mut found = 0;
    value.visit_all_nodes(&mut |node| {
        found += usize::from(matches!(&node.kind, ExprKind::Var(read) if read == name));
    });
    found
}
