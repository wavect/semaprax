//! Tuples of two to four scalars or strings, normalized to ordinary records.
//!
//! ```text
//! fn pair() -> (i64, i64)      fn pair() -> TupleI64I64
//! (1, 2)                       TupleI64I64 { first: 1, second: 2 }
//! t.0                          t.first
//! let (a, b) = pair();         let _if1 = pair();
//!                              let a = _if1.first; let b = _if1.second;
//! (a, b) = (b, a);             let _if1 = b; let _if2 = a; a = _if1; b = _if2;
//! ```
//!
//! The record name spells the element types, so a module needs one declaration
//! per shape and equal shapes share it. The module declares the record after
//! its own types unless it already declares or imports that name. A literal
//! whose element types the source does not show is refused, never guessed.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{
    BinaryOp, Expr, ExprKind, FieldDeclaration, FieldInitializer, LetSyntax, ModuleUse,
    ModuleUseKind, Span, Statement, Type, TypeDeclaration, TypeDeclarationKind, UnaryOp,
};
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind};

use super::Parser;

mod list_names;

const FIELDS: [&str; 4] = ["first", "second", "third", "fourth"];
const PREFIX: &str = "Tuple";
/// The most names that `let [a, b] = list;` gives.
const MOST_NAMES: usize = 16;
/// Not an identifier, so no source type can have this name.
const UNTYPED: &str = "(tuple)";
/// Each element type and its part of the record name; no part starts another.
const ELEMENTS: [(&str, &str, Type); 9] = [
    ("i64", "I64", Type::I64),
    ("i32", "I32", Type::I32),
    ("u8", "U8", Type::U8),
    ("usize", "Usize", Type::Usize),
    ("char", "Char", Type::Char),
    ("f32", "F32", Type::F32),
    ("f64", "F64", Type::F64),
    ("bool", "Bool", Type::Bool),
    ("string", "String", Type::String),
];
const TYPE_HELP: &str =
    "a tuple has 2 to 4 elements, each a scalar, `string` or a variant of this file; \
                         declare a `record` with named fields for any other shape";
const UNTYPED_HELP: &str = "write the type, as in `let t: (i64, i64) = (…);`; \
                            elements are scalars, `string` or variants of this file";
const PATTERN_HELP: &str = "write `let (a, b) = value;` with 2 to 4 plain names";

/// A variant of the file is the part `Of<Name>_`, which no other part starts.
const VARIANT: &str = "Of";

/// Tuple shapes one file uses.
#[derive(Default)]
pub(super) struct Tuples {
    /// The variants of the file that may be an element.
    variants: BTreeSet<String>,
    named: BTreeSet<String>,
    /// Literals by start offset, so a rewound parse replaces its own entry.
    literals: BTreeMap<usize, (Span, Option<String>)>,
}

/// The record name of `elements`, or `None` for an unsupported shape.
fn name_of<'a>(
    elements: impl IntoIterator<Item = &'a str>,
    variants: &BTreeSet<String>,
) -> Option<String> {
    let mut name = PREFIX.to_owned();
    let mut count = 0;
    for element in elements {
        match ELEMENTS.iter().find(|(word, ..)| *word == element) {
            Some((_, part, _)) => name.push_str(part),
            None if variants.contains(element) => {
                name.push_str(&format!("{VARIANT}{element}_"));
            }
            None => return None,
        }
        count += 1;
    }
    (2..=FIELDS.len()).contains(&count).then_some(name)
}

/// The variants of the file without type parameters. A name with a `_` would
/// not end its part.
fn variants(tokens: &[Token]) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    for window in tokens.windows(3) {
        if let [TokenKind::Ident(word), TokenKind::Ident(name), TokenKind::LBrace] =
            [&window[0].kind, &window[1].kind, &window[2].kind]
        {
            if word == "variant" && !name.contains('_') {
                found.insert(name.clone());
            }
        }
    }
    found
}

/// The element types a tuple record name spells, each with its word.
fn elements(name: &str) -> Option<Vec<(&str, Type)>> {
    let mut rest = name.strip_prefix(PREFIX)?;
    let mut found = Vec::new();
    while !rest.is_empty() {
        if let Some(variant) = rest.strip_prefix(VARIANT) {
            let (word, behind) = variant
                .split_once('_')
                .filter(|(word, _)| !word.is_empty())?;
            let ty = Type::Named {
                name: word.to_owned(),
                arguments: Vec::new(),
            };
            found.push((word, ty));
            rest = behind;
            continue;
        }
        let (word, part, ty) = ELEMENTS
            .iter()
            .find(|(_, part, _)| rest.starts_with(part))?;
        rest = &rest[part.len()..];
        found.push((*word, ty.clone()));
    }
    (2..=FIELDS.len()).contains(&found.len()).then_some(found)
}

pub(super) fn is_name(name: &str) -> bool {
    elements(name).is_some()
}

/// Whether the tuple record `name` means the same in every file: none of its
/// elements is a variant of one.
pub(super) fn shared_name(name: &str) -> bool {
    elements(name).is_some_and(|shape| {
        shape
            .iter()
            .all(|(_, element)| !matches!(element, Type::Named { .. }))
    })
}

/// The identity of the tuple record `name` that `module` declares.
pub(super) fn record_id(module: &str, name: &str) -> String {
    let mut stable_id = format!("{module}.tuple");
    for (word, _) in elements(name).unwrap_or_default() {
        stable_id.push('_');
        stable_id.push_str(word);
    }
    stable_id
}

/// The fields of the tuple record `name` and their types.
pub(super) fn parts(name: &str) -> Option<Vec<(&'static str, Type)>> {
    let shape = elements(name)?;
    let types = shape.into_iter().map(|(_, ty)| ty);
    Some(FIELDS.into_iter().zip(types).collect())
}

/// The fields of the tuple record `name` and the word of each type; that of a
/// variant is no type, as no row of a vector holds one.
pub(super) fn words(name: &str) -> Vec<(&'static str, &'static str)> {
    let shape = elements(name).unwrap_or_default();
    let words = shape.into_iter().map(|(word, _)| {
        let known = ELEMENTS.iter().find(|(known, ..)| *known == word);
        known.map_or("(variant)", |(known, ..)| *known)
    });
    FIELDS.into_iter().zip(words).collect()
}

/// Spell tuple types and positions as the names they mean, so every later
/// token scan and type parser sees ordinary identifiers.
pub(super) fn normalize(mut tokens: Vec<Token>) -> (Vec<Token>, Tuples) {
    let mut tuples = Tuples {
        variants: variants(&tokens),
        ..Tuples::default()
    };
    let mut output: Vec<Token> = Vec::with_capacity(tokens.len());
    let mut index = 0;
    while index < tokens.len() {
        let span = tokens[index].span;
        let previous = output.last().map(|token| &token.kind);
        if let Some((name, end)) = tuple_type(&tokens, index, previous, &tuples.variants) {
            output.push(Token {
                span: span.merge(tokens[end].span),
                kind: TokenKind::Ident(name.clone()),
            });
            tuples.named.insert(name);
            index = end + 1;
            continue;
        }
        // `a.0`, but not the end of a range such as `a..0`.
        let position = match tokens[index].kind {
            TokenKind::Int(value)
                if previous == Some(&TokenKind::Dot)
                    && output.len() > 1
                    && output[output.len() - 2].kind != TokenKind::Dot =>
            {
                usize::try_from(value)
                    .ok()
                    .and_then(|value| FIELDS.get(value))
            }
            _ => None,
        };
        output.push(Token {
            span,
            kind: match position {
                Some(field) => TokenKind::Ident((*field).to_owned()),
                // Nothing reads a token behind `index` again, so its text
                // moves; a copy would double every name and literal.
                None => std::mem::replace(&mut tokens[index].kind, TokenKind::Eof),
            },
        });
        index += 1;
    }
    (output, tuples)
}

/// `( element , element … )` starting at `open`, unless a preceding word or
/// `>` makes it an argument or function-type parameter list.
fn tuple_type(
    tokens: &[Token],
    open: usize,
    previous: Option<&TokenKind>,
    variants: &BTreeSet<String>,
) -> Option<(String, usize)> {
    let list = match previous {
        Some(TokenKind::Ident(word)) => !matches!(word.as_str(), "own" | "borrow" | "shared"),
        Some(TokenKind::Gt) => true,
        _ => false,
    };
    if list || tokens[open].kind != TokenKind::LParen {
        return None;
    }
    let mut words = Vec::new();
    let mut index = open + 1;
    loop {
        let TokenKind::Ident(word) = &tokens.get(index)?.kind else {
            return None;
        };
        words.push(word.as_str());
        match tokens.get(index + 1)?.kind {
            TokenKind::Comma if words.len() < FIELDS.len() => index += 2,
            TokenKind::RParen => return Some((name_of(words, variants)?, index + 1)),
            _ => return None,
        }
    }
}

/// One name of a destructuring list.
struct Target {
    name: String,
    span: Span,
    mutable: bool,
}

impl Parser {
    /// Any `(` where a type belongs: supported shapes are already names.
    pub(super) fn tuple_type_refusal(&self) -> Option<Diagnostic> {
        self.at(&TokenKind::LParen).then(|| {
            self.error_here("SPX-P105", "expected type")
                .with_help(TYPE_HELP)
        })
    }

    /// The rest of `(first, …)` with the cursor on its first comma.
    #[inline(never)]
    pub(super) fn tuple_literal(&mut self, start: Span, first: Expr) -> Result<Expr, Diagnostic> {
        let mut values = vec![first];
        while self.take(&TokenKind::Comma) && !self.at(&TokenKind::RParen) {
            if values.len() == FIELDS.len() {
                return Err(self
                    .error_here("SPX-P106", "expected `)` after expression")
                    .with_help(TYPE_HELP));
            }
            values.push(self.expression(0)?);
        }
        let end = self
            .expect(&TokenKind::RParen, "`)` after expression")?
            .span;
        let span = start.merge(end);
        if values.len() < 2 {
            return Err(
                Diagnostic::error("SPX-P106", "a tuple needs two elements", span)
                    .at_path(&self.path)
                    .with_help(TYPE_HELP),
            );
        }
        let words: Option<Vec<String>> = values
            .iter()
            .map(|value| self.element_type(value))
            .collect();
        let name = words
            .and_then(|words| name_of(words.iter().map(String::as_str), &self.tuples.variants));
        self.tuples
            .literals
            .insert(start.start, (span, name.clone()));
        Ok(Expr {
            kind: ExprKind::ConstructRecord {
                type_name: name.unwrap_or_else(|| UNTYPED.to_owned()),
                type_span: span,
                type_arguments: Vec::new(),
                fields: FIELDS
                    .iter()
                    .zip(values)
                    .map(|(field, value)| FieldInitializer {
                        name: (*field).to_owned(),
                        name_span: value.span,
                        span: value.span,
                        value,
                    })
                    .collect(),
            },
            span,
        })
    }

    /// The type word of an element: `Light::Red` is a `Light`.
    fn element_type(&self, value: &Expr) -> Option<String> {
        match &value.kind {
            ExprKind::ConstructVariant {
                type_name,
                type_arguments,
                ..
            } if type_arguments.is_empty() && self.tuples.variants.contains(type_name) => {
                Some(type_name.clone())
            }
            _ => self.certain_type(value),
        }
    }

    /// Give a literal without certain element types the declared tuple type.
    pub(super) fn expect_tuple(&mut self, value: &mut Expr, expected: &str) {
        let ExprKind::ConstructRecord {
            type_name, fields, ..
        } = &mut value.kind
        else {
            return;
        };
        if type_name == UNTYPED
            && elements(expected).is_some_and(|elements| elements.len() == fields.len())
        {
            expected.clone_into(type_name);
            self.tuples
                .literals
                .insert(value.span.start, (value.span, Some(expected.to_owned())));
        }
    }

    /// `let (a, b) = …`, `let [a, b] = …` or `(a, b) = …` at the cursor.
    pub(super) fn at_tuple_statement(&self) -> bool {
        let kind = |index: usize| self.tokens.get(index).map(|token| &token.kind);
        if self.at_keyword("let") {
            return matches!(
                kind(self.cursor + 1),
                Some(TokenKind::LParen | TokenKind::LBracket)
            );
        }
        if !self.at(&TokenKind::LParen) {
            return false;
        }
        let mut index = self.cursor + 1;
        while matches!(kind(index), Some(TokenKind::Ident(_)))
            && kind(index + 1) == Some(&TokenKind::Comma)
        {
            index += 2;
        }
        if matches!(kind(index), Some(TokenKind::Ident(_))) {
            index += 1;
        }
        index > self.cursor + 2
            && kind(index) == Some(&TokenKind::RParen)
            && kind(index + 1) == Some(&TokenKind::Eq)
    }

    /// Append the statements one destructuring means. The value is evaluated
    /// once, elements left to right, before any name is bound or assigned.
    pub(super) fn tuple_statement(
        &mut self,
        statements: &mut Vec<Statement>,
    ) -> Result<(), Diagnostic> {
        let start = self.current().span;
        let binds = self.at_keyword("let");
        if binds {
            self.bump();
        }
        let listed = binds && self.at(&TokenKind::LBracket);
        let targets = self.tuple_targets(binds, listed)?;
        let declared = if binds && self.take(&TokenKind::Colon) {
            Some(self.ty()?)
        } else {
            None
        };
        self.expect(&TokenKind::Eq, "`=` after tuple names")?;
        let from = self.cursor;
        let mut value = self.expression(0)?;
        if let Some(declared) = &declared {
            self.expect_constructors(&mut value, declared)?;
        }
        let names_free = !self.tokens[from..self.cursor].iter().any(|token| {
            matches!(&token.kind, TokenKind::Ident(word)
                if targets.iter().any(|target| target.name == *word))
        });
        let end = self
            .expect(&TokenKind::Semicolon, "`;` after tuple value")?
            .span;
        let span = start.merge(end);
        let declared_name = match &declared {
            Some(ty) => Some(ty.to_string()),
            None => self.certain_type(&value).or_else(|| arm_tuple(&value)),
        };
        let shape = declared_name.as_deref().and_then(elements);
        if binds && shape.is_none() {
            let shown = declared.as_ref().and_then(super::list_syntax::vec_element);
            let element = match shown {
                Some(element) => Some(element.clone()),
                None => self.list_element(&value),
            };
            if let Some(element) = element {
                return self.name_elements(statements, span, value, &element, targets);
            }
        }
        if listed {
            return Err(self.names_without_list(&value));
        }
        let written = match &value.kind {
            ExprKind::ConstructRecord { fields, .. }
                if self.tuples.literals.contains_key(&value.span.start)
                    && fields.iter().zip(FIELDS).all(|(a, b)| a.name == b) =>
            {
                Some(fields.len())
            }
            _ => None,
        };
        let Some(count) = shape.as_ref().map(Vec::len).or(written) else {
            let imported = matches!(&value.kind, ExprKind::Call { name, .. }
                if self.imports_function(name));
            return Err(Diagnostic::error(
                "SPX-P106",
                "the source does not show the tuple type of this value",
                value.span,
            )
            .at_path(&self.path)
            .with_help(if imported {
                "write the type: `let (a, b): (i64, i64) = value;`, or run `semaprax fmt` on the \
                 Project, which knows the result of a function that another file declares"
            } else {
                "write the type: `let (a, b): (i64, i64) = value;`"
            }));
        };
        if count != targets.len() || written.is_some_and(|written| written != count) {
            return Err(Diagnostic::error(
                "SPX-P106",
                format!("{} names for a tuple of {count} elements", targets.len()),
                span,
            )
            .at_path(&self.path)
            .with_help("name every element; `_` skips one"));
        }
        let typed = |index: usize| -> Option<Type> {
            declared.as_ref()?;
            shape.as_ref().map(|shape| shape[index].1.clone())
        };
        let mut values: Vec<Expr> = Vec::with_capacity(count);
        if written.is_some() {
            // An element list needs no record.
            self.tuples.literals.remove(&value.span.start);
            let ExprKind::ConstructRecord { fields, .. } = value.kind else {
                unreachable!("matched above");
            };
            for (index, mut field) in fields.into_iter().enumerate() {
                if !binds {
                    self.keep_assigned_strings(&mut field.value, &targets);
                }
                let known = self.certain_type(&field.value);
                if binds && names_free && targets[index].name != "_" {
                    values.push(field.value);
                    continue;
                }
                let span = field.value.span;
                let name = self.tuple_temporary(statements, span, typed(index), field.value);
                self.declare_known(&name, known.as_deref());
                values.push(variable(name, span));
            }
        } else {
            let value_span = value.span;
            let declared = declared.clone();
            let name = self.tuple_temporary(statements, span, declared, value);
            values.extend(FIELDS.iter().take(count).map(|field| Expr {
                kind: ExprKind::Project {
                    base: Box::new(variable(name.clone(), value_span)),
                    field: (*field).to_owned(),
                    field_span: value_span,
                },
                span: value_span,
            }));
        }
        for (index, (target, value)) in targets.into_iter().zip(values).enumerate() {
            if target.name == "_" {
                continue;
            }
            let known = shape
                .as_ref()
                .map(|shape| shape[index].0.to_owned())
                .or_else(|| self.certain_type(&value));
            statements.push(if binds {
                self.declare_known(&target.name, known.as_deref());
                Statement::Let {
                    syntax: LetSyntax::Authored,
                    name: target.name,
                    name_span: target.span,
                    mutable: target.mutable,
                    declared: written.and_then(|_| typed(index)),
                    value,
                    span: target.span,
                }
            } else {
                Statement::Assign {
                    name: target.name,
                    name_span: target.span,
                    field: None,
                    value,
                    span: target.span,
                }
            });
        }
        Ok(())
    }

    /// Whether the file has a `use function` with the name `name`.
    fn imports_function(&self, name: &str) -> bool {
        self.tokens.windows(3).any(|window| {
            matches!([&window[0].kind, &window[1].kind, &window[2].kind],
                [TokenKind::Ident(word), TokenKind::Ident(alias), TokenKind::Semicolon]
                    if word == "as" && alias == name)
        })
    }

    /// Read a `string` that this assignment replaces through a view, so the
    /// name still owns its text when the assignment releases it.
    fn keep_assigned_strings(&self, value: &mut Expr, targets: &[Target]) {
        let mut pending = vec![value];
        while let Some(value) = pending.pop() {
            let kept = matches!(&value.kind, ExprKind::Var(name)
                if targets.iter().any(|target| target.name == *name)
                    && self.strings.declared(name, self.cursor) == Some(&Type::String));
            if kept {
                for name in ["string_as_str", "string_from_str"] {
                    let argument = std::mem::replace(&mut value.kind, ExprKind::Bool(true));
                    value.kind = ExprKind::Call {
                        name: name.to_owned(),
                        type_arguments: Vec::new(),
                        args: vec![Expr {
                            kind: argument,
                            span: value.span,
                        }],
                    };
                }
            } else if let ExprKind::Call { name, args, .. } = &mut value.kind {
                if name == super::string_plus::CONCAT {
                    pending.extend(args);
                }
            }
        }
    }

    fn tuple_temporary(
        &mut self,
        statements: &mut Vec<Statement>,
        span: Span,
        declared: Option<Type>,
        value: Expr,
    ) -> String {
        let name = self.discard_name();
        statements.push(Statement::Let {
            syntax: LetSyntax::Authored,
            name: name.clone(),
            name_span: value.span,
            mutable: false,
            declared,
            value,
            span,
        });
        name
    }

    fn tuple_targets(&mut self, binds: bool, listed: bool) -> Result<Vec<Target>, Diagnostic> {
        let close = if listed {
            self.bump();
            TokenKind::RBracket
        } else {
            self.expect(&TokenKind::LParen, "`(` before tuple names")?;
            TokenKind::RParen
        };
        let mut targets = Vec::new();
        loop {
            let mutable = binds && self.at_keyword("mut");
            if mutable {
                self.bump();
            }
            let (name, span) = self
                .ident("tuple element name")
                .map_err(|diagnostic| diagnostic.with_help(PATTERN_HELP))?;
            targets.push(Target {
                name,
                span,
                mutable,
            });
            if !self.take(&TokenKind::Comma) || self.at(&close) {
                break;
            }
        }
        if listed {
            self.expect(&close, "`]` after element names")?;
            if targets.len() > MOST_NAMES {
                return Err(self
                    .error_previous("SPX-P106", "a list gives at most 16 names")
                    .with_help("visit the list: `for item in items { … }`"));
            }
            return Ok(targets);
        }
        self.expect(&close, "`)` after tuple names")?;
        if !(2..=FIELDS.len()).contains(&targets.len()) {
            return Err(self
                .error_previous("SPX-P106", "a tuple has 2 to 4 elements")
                .with_help(PATTERN_HELP));
        }
        Ok(targets)
    }

    /// The type word of `value` when literals, declared names or signatures of
    /// this file show it. Candidates are tried in order without recursion.
    pub(super) fn certain_type(&self, value: &Expr) -> Option<String> {
        let mut pending = vec![value];
        while let Some(value) = pending.pop() {
            let word = match &value.kind {
                ExprKind::Int(_) => "i64",
                ExprKind::Int32(_) => "i32",
                ExprKind::Uint8(_) => "u8",
                ExprKind::Usize(_) => "usize",
                ExprKind::Char(_) => "char",
                ExprKind::Float32(_) => "f32",
                ExprKind::Float64(_) => "f64",
                ExprKind::Bool(_)
                | ExprKind::Unary {
                    op: UnaryOp::Not, ..
                } => "bool",
                ExprKind::String(_) => "string",
                ExprKind::Unary { value, .. } => {
                    pending.push(value);
                    continue;
                }
                ExprKind::Binary { op, left, right } => match op {
                    BinaryOp::Add
                    | BinaryOp::Sub
                    | BinaryOp::Mul
                    | BinaryOp::Div
                    | BinaryOp::Rem => {
                        pending.push(right);
                        pending.push(left);
                        continue;
                    }
                    _ => "bool",
                },
                ExprKind::ConstructRecord { type_name, .. } if is_name(type_name) => type_name,
                ExprKind::Project { base, field, .. } => {
                    if let Some(ty) = self.field_type(value) {
                        // A tuple holds no view and no bytes.
                        if matches!(ty, Type::Str | Type::Bytes) {
                            continue;
                        }
                        return Some(ty.to_string());
                    }
                    let ExprKind::Var(name) = &base.kind else {
                        continue;
                    };
                    let known = self.known_name(name);
                    let Some(shape) = known.as_deref().and_then(elements) else {
                        continue;
                    };
                    let index = FIELDS.iter().position(|known| known == field);
                    match index.and_then(|index| shape.get(index)) {
                        Some(element) => return Some(element.0.to_owned()),
                        None => continue,
                    }
                }
                ExprKind::Var(name) => match self.known_name(name) {
                    Some(word) => return Some(word),
                    None => continue,
                },
                ExprKind::Call {
                    name,
                    type_arguments,
                    ..
                } if type_arguments.is_empty() => match self.known_call(name) {
                    Some(word) => return Some(word),
                    None => continue,
                },
                // `pairs[i]` of a `Vec<(i64, i64)>`.
                ExprKind::Call {
                    name,
                    type_arguments,
                    ..
                } if name == crate::vec_ops::GET_NAME => match type_arguments.as_slice() {
                    [Type::Named { name, .. }] if is_name(name) => name.as_str(),
                    _ => continue,
                },
                ExprKind::Block { tail, .. } => {
                    pending.push(tail);
                    continue;
                }
                ExprKind::If {
                    then_branch,
                    else_branch,
                    ..
                } => {
                    pending.push(else_branch);
                    pending.push(then_branch);
                    continue;
                }
                _ => continue,
            };
            return Some(word.to_owned());
        }
        None
    }

    /// Declare the records this file's tuples mean, after its own types.
    pub(super) fn declare_tuples(
        &mut self,
        module: &str,
        module_uses: &[ModuleUse],
        types: &mut Vec<TypeDeclaration>,
        header: Span,
    ) -> Result<(), Diagnostic> {
        let tuples = std::mem::take(&mut self.tuples);
        let mut names = tuples.named;
        for (span, name) in tuples.literals.into_values() {
            let Some(name) = name else {
                return Err(Diagnostic::error(
                    "SPX-P106",
                    "the source does not show the element types of this tuple",
                    span,
                )
                .at_path(&self.path)
                .with_help(UNTYPED_HELP));
            };
            names.insert(name);
        }
        for name in names {
            if module_uses
                .iter()
                .any(|import| import.kind == ModuleUseKind::Type && import.alias == name)
            {
                continue;
            }
            let shape = elements(&name).expect("only supported shapes are recorded");
            if let Some(own) = types.iter().find(|declaration| declaration.name == name) {
                if is_tuple_record(own, &shape) {
                    continue;
                }
                return Err(Diagnostic::error(
                    "SPX-P106",
                    format!("`{name}` is the name of a tuple record in this file"),
                    own.name_span,
                )
                .at_path(&self.path)
                .with_help("rename this type, or replace the tuple with it"));
            }
            types.push(declaration(module, name.clone(), &shape, header));
        }
        Ok(())
    }
}

/// The tuple record that every arm of a `match` builds.
fn arm_tuple(value: &Expr) -> Option<String> {
    let ExprKind::Match { arms, .. } = &value.kind else {
        return None;
    };
    let mut names = arms.iter().map(|arm| {
        let mut value = &arm.value;
        while let ExprKind::Block { tail, .. } = &value.kind {
            value = tail;
        }
        match &value.kind {
            ExprKind::ConstructRecord { type_name, .. } if is_name(type_name) => Some(type_name),
            _ => None,
        }
    });
    let first = names.next()??;
    names.all(|name| name == Some(first)).then(|| first.clone())
}

fn variable(name: String, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Var(name),
        span,
    }
}

fn is_tuple_record(own: &TypeDeclaration, shape: &[(&str, Type)]) -> bool {
    let TypeDeclarationKind::Record { fields } = &own.kind else {
        return false;
    };
    own.type_parameters.is_empty()
        && own.invariants.is_none()
        && fields.len() == shape.len()
        && fields
            .iter()
            .zip(shape)
            .zip(FIELDS)
            .all(|((field, element), name)| field.name == name && field.ty == element.1)
}

/// The record a person would write, with identities below the module name. Its
/// span is empty: it has no source text, so comments never attach to it.
fn declaration(
    module: &str,
    name: String,
    shape: &[(&str, Type)],
    header: Span,
) -> TypeDeclaration {
    let span = Span {
        start: header.end,
        ..header
    };
    let stable_id = record_id(module, &name);
    TypeDeclaration {
        explicit_id: true,
        name,
        name_span: span,
        type_parameters: Vec::new(),
        kind: TypeDeclarationKind::Record {
            fields: shape
                .iter()
                .zip(FIELDS)
                .map(|((_, ty), field)| FieldDeclaration {
                    stable_id: format!("{stable_id}.{field}"),
                    explicit_id: true,
                    name: field.to_owned(),
                    name_span: span,
                    ty: ty.clone(),
                    span,
                })
                .collect(),
        },
        extends: None,
        invariants: None,
        stable_id,
        span,
    }
}
