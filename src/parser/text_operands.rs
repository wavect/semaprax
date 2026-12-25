//! A `str` view where a text operation takes a `string`: parse-level spelling
//! of the copy or of the `str` function (`docs/STRING-PLUS-V1.md`).
//!
//! ```text
//! name + "!"                 string_concat(string_from_str(name), "!")
//! string_slice(name, 0, 1)   string_slice(string_from_str(name), 0, 1)
//! string_len(name)           str_len_bytes(name)
//! name == "ann"              name == str"ann"
//! name < other               name < string_as_str(other)
//! ```
//!
//! The view is copied only where the operation needs an owned value and no
//! `str` function gives the same result. `check --lint` reports a copy of one
//! text that a loop repeats in every pass.

use crate::ast::{BinaryOp, Expr, ExprKind, Span, Statement, Type};
use crate::lexer::TokenKind;

use super::{string_plus::CONCAT, Parser};

/// Operations over owned texts without an equal `str` function.
const COPYING: [&str; 7] = [
    CONCAT,
    "string_compare",
    "string_find",
    "string_len_chars",
    "string_slice",
    "string_to_i64",
    "string_trim",
];

/// Operations whose `str` function returns the same value.
const SAME: [(&str, &str); 2] = [
    ("string_len", "str_len_bytes"),
    ("string_is_empty", "str_is_empty"),
];

/// Host operations that return a `str` which no name of the program owns. A
/// borrowed argument must be read through a name.
const HOST_VIEWS: [&str; 3] = ["arg_utf8", "env_name_utf8", "env_value_utf8"];

/// The bytes of a `str`, as a view of the same storage.
const BYTES: &str = "str_as_bytes";

fn call(name: &str, argument: Expr) -> Expr {
    Expr {
        span: argument.span,
        kind: ExprKind::Call {
            name: name.to_owned(),
            type_arguments: Vec::new(),
            args: vec![argument],
        },
    }
}

/// Whether `value` is a view that a copy can read directly.
fn named_view(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Var(_) | ExprKind::Project { .. } => true,
        ExprKind::Call { name, args, .. } => match name.as_str() {
            "vec_str_at" | "vec_field" => true,
            "string_as_str" => matches!(
                args.as_slice(),
                [Expr {
                    kind: ExprKind::Var(_),
                    ..
                }]
            ),
            _ => false,
        },
        _ => false,
    }
}

fn is_host_view(value: &Expr) -> bool {
    matches!(&value.kind, ExprKind::Call { name, .. } if HOST_VIEWS.contains(&name.as_str()))
}

/// Whether evaluating `value` later cannot be observed.
fn cannot_fail(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Var(_)
        | ExprKind::Int(_)
        | ExprKind::Usize(_)
        | ExprKind::Bool(_)
        | ExprKind::Char(_)
        | ExprKind::String(_)
        | ExprKind::BorrowedUtf8Literal(_) => true,
        ExprKind::Call { name, args, .. } => {
            name == "string_as_str" && args.iter().all(cannot_fail)
        }
        _ => false,
    }
}

impl Parser {
    /// `f(arg_utf8(i))` as `{ let view = arg_utf8(i); f(view) }`. Naming a view
    /// moves it before the operands in front of it, so every one of those must
    /// be free of effects and failure. Otherwise the call keeps its refusal,
    /// which names the `let`.
    pub(super) fn name_views(&mut self, mut value: Expr) -> Expr {
        let mut statements = Vec::new();
        if self.in_function_body {
            let operands = match &mut value.kind {
                // Its result borrows the view, so the call around it needs the
                // name to outlive this one.
                ExprKind::Call { name, .. } if name == BYTES => return value,
                ExprKind::Call { args, .. } => (None, args),
                ExprKind::MethodCall { receiver, args, .. } => (Some(receiver.as_mut()), args),
                _ => return value,
            };
            for operand in operands.0.into_iter().chain(operands.1) {
                let operand = match &mut operand.kind {
                    ExprKind::Call { name, args, .. } if name == BYTES && args.len() == 1 => {
                        &mut args[0]
                    }
                    _ => operand,
                };
                if is_host_view(operand) {
                    *operand = self.bind(operand.clone(), &mut statements);
                } else if !cannot_fail(operand) {
                    break;
                }
            }
        }
        if statements.is_empty() {
            return value;
        }
        let span = value.span;
        Expr {
            kind: ExprKind::Block {
                statements,
                tail: Box::new(value),
            },
            span,
        }
    }

    /// `value` as an owned `string`: a view is copied, any other value stays.
    pub(super) fn owned_text(&mut self, value: Expr) -> Expr {
        if !self.is_str_text(&value) {
            return value;
        }
        let span = value.span;
        if let ExprKind::BorrowedUtf8Literal(text) = value.kind {
            return Expr {
                kind: ExprKind::String(text),
                span,
            };
        }
        if named_view(&value) {
            return call("string_from_str", value);
        }
        // Any other computed view needs a name to be read through.
        let mut statements = Vec::new();
        let view = self.bind(value, &mut statements);
        Expr {
            kind: ExprKind::Block {
                statements,
                tail: Box::new(call("string_from_str", view)),
            },
            span,
        }
    }

    /// Whether `left + right` joins texts.
    pub(super) fn joins(&self, left: &Expr, right: &Expr) -> bool {
        self.in_function_body
            && [left, right]
                .iter()
                .any(|side| self.certainly_string(side) || self.is_str_text(side))
    }

    /// `view == text` or `view < text` over two views: a literal or a named
    /// `string` beside a view is read as a view. Nothing is copied.
    pub(super) fn compared(&self, left: Expr, op: BinaryOp, right: Expr) -> (Expr, Expr) {
        if !compares(op) {
            return (left, right);
        }
        match (self.is_str_text(&left), self.is_str_text(&right)) {
            (true, false) => (left, self.lent_text(right)),
            (false, true) => (self.lent_text(left), right),
            _ => (left, right),
        }
    }

    fn lent_text(&self, value: Expr) -> Expr {
        let span = value.span;
        match value.kind {
            ExprKind::String(text) => Expr {
                kind: ExprKind::BorrowedUtf8Literal(text),
                span,
            },
            ExprKind::Var(_) if self.certainly_string(&value) => call("string_as_str", value),
            _ => value,
        }
    }

    /// A `string_*` call that received a `str` view. `None` keeps the call,
    /// whose name and operands may have changed.
    pub(super) fn text_operands(
        &mut self,
        name: &mut String,
        args: &mut [Expr],
        span: Span,
    ) -> Option<Expr> {
        if !name.starts_with("string_") || !args.iter().any(|value| self.is_str_text(value)) {
            return None;
        }
        if let Some((_, same)) = SAME.iter().find(|(owned, _)| owned == name) {
            (*same).clone_into(name);
            return None;
        }
        let test = match name.as_str() {
            "string_contains" => Some("contains"),
            "string_starts_with" => Some("starts_with"),
            _ => None,
        };
        if let (Some(test), [text, other]) = (test, &*args) {
            let owned = !self.is_str_text(text);
            if let Some(tested) = self.text_test(test, text, owned, other, span) {
                return Some(tested);
            }
        }
        if !self.in_function_body || test.is_none() && !COPYING.contains(&name.as_str()) {
            return None;
        }
        for value in args.iter_mut() {
            self.own_text(value);
        }
        None
    }

    /// `text += text.to_string();`: joining consumes `text`, so operands up to
    /// the last one that reads it are bound first, still left to right.
    pub(super) fn bind_own_reads(
        &mut self,
        statement: &mut Statement,
        statements: &mut Vec<Statement>,
    ) {
        self.bind_lent(statement, statements);
        let Statement::Assign {
            name,
            field: None,
            value,
            ..
        } = statement
        else {
            return;
        };
        // The operands after `text`, the last one first.
        let mut operands = Vec::new();
        let mut joined = value;
        while matches!(&joined.kind, ExprKind::Call { name: call, args, .. }
            if call == CONCAT && args.len() == 2)
        {
            let ExprKind::Call { args, .. } = &mut joined.kind else {
                return;
            };
            let (left, right) = args.split_at_mut(1);
            operands.push(&mut right[0]);
            joined = &mut left[0];
        }
        if !matches!(&joined.kind, ExprKind::Var(first) if first == name) {
            return;
        }
        // An operand that assigns `text` already runs after the join took it.
        if operands.iter().any(|operand| assigns(operand, name)) {
            return;
        }
        let Some(last) = operands.iter().position(|operand| reads(operand, name)) else {
            return;
        };
        for operand in operands.into_iter().skip(last).rev() {
            if !matches!(operand.kind, ExprKind::String(_)) {
                let value = std::mem::replace(&mut operand.kind, ExprKind::Bool(false));
                *operand = self.bind(
                    Expr {
                        kind: value,
                        span: operand.span,
                    },
                    statements,
                );
            }
        }
    }

    /// `text = string_replace(text, a, b);`: a function of this file that
    /// takes `text` as `borrow str` holds the loan until its result exists,
    /// and replacing `text` in the same statement would release the lent
    /// text. The value is bound first: `let fresh = …; text = fresh;`. A call
    /// that takes the `string` itself is left alone: there the one statement
    /// is the form that verifies. A vector that its function takes as `borrow
    /// Vec<T>` is replaced the same way: `grid = step(grid);`.
    fn bind_lent(&mut self, statement: &mut Statement, statements: &mut Vec<Statement>) {
        let Statement::Assign {
            name,
            field: None,
            value,
            ..
        } = statement
        else {
            return;
        };
        let lent_type = match self.strings.declared(name, self.cursor) {
            Some(Type::String) => "str",
            // An update takes the vector itself, as `v = vec_push(v, x);` does.
            Some(ty) if super::list_syntax::vec_element(ty).is_some() => match &value.kind {
                ExprKind::Call {
                    name: callee, args, ..
                } if crate::vec_ops::by_name(callee).is_some()
                    && matches!(args.first(), Some(Expr { kind: ExprKind::Var(word), .. })
                        if word == name) =>
                {
                    return
                }
                _ => "Vec",
            },
            _ => return,
        };
        let mut lent = false;
        value.visit_all_nodes(&mut |node| {
            if let ExprKind::Call {
                name: callee, args, ..
            } = &node.kind
            {
                for (position, arg) in args.iter().enumerate() {
                    lent |= matches!(&arg.kind, ExprKind::Var(word) if word == name)
                        && self.lends(callee, position, lent_type);
                }
            }
        });
        if !lent {
            return;
        }
        let kind = std::mem::replace(&mut value.kind, ExprKind::Bool(false));
        *value = self.bind(
            Expr {
                kind,
                span: value.span,
            },
            statements,
        );
    }

    /// Whether the one function `callee` of this file, or an imported one,
    /// declares its parameter at `position` as `borrow` of a type that starts
    /// with `lent`.
    fn lends(&self, callee: &str, position: usize, lent: &str) -> bool {
        let Some(open) = self.strings.declaration(callee) else {
            let views = self.strings.imported.views(callee);
            return lent == "str" && views.get(position) == Some(&true);
        };
        let word = |index: usize, text: &str| {
            matches!(self.tokens.get(index).map(|token| &token.kind),
                Some(TokenKind::Ident(found)) if found == text)
        };
        let (mut depth, mut angles, mut at) = (0usize, 0usize, 0usize);
        for (index, token) in self.tokens.iter().enumerate().skip(open) {
            match token.kind {
                TokenKind::LParen => depth += 1,
                TokenKind::RParen if depth <= 1 => return false,
                TokenKind::RParen => depth -= 1,
                TokenKind::Lt => angles += 1,
                TokenKind::Gt => angles = angles.saturating_sub(1),
                TokenKind::Comma if depth == 1 && angles == 0 => at += 1,
                TokenKind::Colon if depth == 1 && angles == 0 && at == position => {
                    return word(index + 1, "borrow") && word(index + 2, lent);
                }
                TokenKind::LBrace | TokenKind::Eof => return false,
                _ => {}
            }
            if depth == 0 {
                return false;
            }
        }
        false
    }

    /// Replace a view by its copy; any other value stays.
    pub(super) fn own_text(&mut self, value: &mut Expr) {
        let kind = std::mem::replace(&mut value.kind, ExprKind::Bool(false));
        *value = self.owned_text(Expr {
            kind,
            span: value.span,
        });
    }
}

/// Whether `op` compares two values of one type.
pub(super) fn compares(op: BinaryOp) -> bool {
    matches!(
        op,
        BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge
    )
}

/// Whether `value` reads `name` without being it, which would move the text.
fn reads(value: &Expr, name: &str) -> bool {
    let is_name = |node: &Expr| matches!(&node.kind, ExprKind::Var(word) if word == name);
    let mut found = false;
    value.visit_all_nodes(&mut |node| found |= is_name(node));
    found && !is_name(value)
}

fn assigns(value: &Expr, name: &str) -> bool {
    let mut found = false;
    value.visit_all_nodes(&mut |node| {
        if let ExprKind::Block { statements, .. } = &node.kind {
            found |= statements.iter().any(
                |statement| matches!(statement, Statement::Assign { name: word, .. } if word == name),
            );
        }
    });
    found
}

/// A text that is given away and read again: the earlier use passes a copy.
///
/// ```text
/// println(greet(name));      greet(string_from_str(string_as_str(name)))
/// println(greet(name));      greet(name)
/// ```
///
/// A name counts when the body binds it once and the source spells it as
/// `string`: a `string` parameter, a `let` with that type, with a string
/// literal, or with a call of a function of the file that returns `string`.
/// A use gives the text away where it is the whole argument for a `string`
/// parameter of a function of the file, an operand of `string_concat`, the
/// value of `vec_push`, a record field, a variant payload, or the value of a
/// `let` or of an assignment, and a value of `string_format`, which is where
/// a name in a template stands by now (`string_format("{name}")`). A name
/// bound to a sum of texts, to `string_from_str(…)` or to `string_format(…)`
/// counts as spelled `string` too. `println("{name}")` copies its values
/// itself and is only a read. Such a use is copied when the name is read later on some path,
/// or replaced by a later statement, which the verifier refuses for a text that
/// was given away. In a loop, `while` and every `for` form alike, a use of a
/// name bound outside the loop is followed by itself. `return`, `break` and `continue` end what follows, and a
/// closure is left as written, so the rule only ever copies less than it could.
///
/// Every program that gains a copy was refused before, with `SPX-O101` or
/// `SPX-T252`; the last use still gives the text itself. Canonical text prints
/// the copy, and `check --lint` reports each one.
pub(super) fn copy_reused_texts(program: &mut crate::ast::Program) {
    use std::collections::{BTreeMap, BTreeSet};
    let mut declared: BTreeMap<&str, usize> = BTreeMap::new();
    for function in &program.functions {
        *declared.entry(function.name.as_str()).or_default() += 1;
    }
    if [FROM_STR, AS_STR, CONCAT, PUSH]
        .iter()
        .any(|name| declared.contains_key(name))
    {
        return;
    }
    let mut takes = BTreeMap::new();
    let mut returns = BTreeSet::new();
    for function in &program.functions {
        if declared[function.name.as_str()] != 1 || !function.type_parameters.is_empty() {
            continue;
        }
        takes.insert(
            function.name.clone(),
            function.params.iter().map(spelled_text).collect::<Vec<_>>(),
        );
        if function.return_type == Type::String {
            returns.insert(function.name.clone());
        }
    }
    // Built-ins whose result is a `string` whatever they are given: a sum of
    // texts, a copy, and a template.
    returns.extend(
        [CONCAT, FROM_STR, FORMAT]
            .into_iter()
            .filter(|name| !declared.contains_key(name))
            .map(str::to_owned),
    );
    // The `string` fields of the records of this file, by record.
    let mut records: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for declaration in &program.types {
        let crate::ast::TypeDeclarationKind::Record { fields } = &declaration.kind else {
            continue;
        };
        let texts: BTreeSet<String> = fields
            .iter()
            .filter(|field| field.ty == Type::String)
            .map(|field| field.name.clone())
            .collect();
        if declaration.type_parameters.is_empty() && !texts.is_empty() {
            records.insert(declaration.name.clone(), texts);
        }
    }
    let own: BTreeSet<String> = declared.keys().map(|name| (*name).to_owned()).collect();
    for function in &mut program.functions {
        // A text of any other built-in, such as `string_from_i64(n)`.
        let built =
            |callee: &str| !own.contains(callee) && super::string_plus::returns_string(callee);
        let (texts, fields, renewed) = reused_text_names(function, &returns, &records, &built);
        if texts.is_empty() && fields.is_empty() && renewed.is_empty() {
            continue;
        }
        let mut copies = Copies {
            takes: &takes,
            texts,
            fields,
            renewed,
            live: BTreeSet::new(),
            replaced: BTreeSet::new(),
            frozen: false,
        };
        copies.value(&mut function.body, false);
    }
}

const FROM_STR: &str = "string_from_str";
const AS_STR: &str = "string_as_str";
const PUSH: &str = "vec_push";
const FORMAT: &str = "string_format";

fn spelled_text(param: &crate::ast::Param) -> bool {
    param.ty == Type::String && param.mode == crate::ast::ParamMode::Value
}

/// The `string` fields of each record of the file that has one.
type TextFields = std::collections::BTreeMap<String, std::collections::BTreeSet<String>>;

/// The record of `records` that `ty` names.
fn text_record<'a>(ty: &Type, records: &'a TextFields) -> Option<&'a str> {
    match ty {
        Type::Named { name, arguments } if arguments.is_empty() => {
            records.get_key_value(name).map(|(name, _)| name.as_str())
        }
        _ => None,
    }
}

/// The names of one body that are spelled as `string` and bound once, and
/// the names bound once that the source spells as a record with a `string`
/// field (an `own` parameter, a `let` with that type or with a record
/// literal), with those fields.
fn reused_text_names(
    function: &crate::ast::Function,
    returns: &std::collections::BTreeSet<String>,
    records: &TextFields,
    built: &dyn Fn(&str) -> bool,
) -> (
    std::collections::BTreeSet<String>,
    TextFields,
    std::collections::BTreeSet<String>,
) {
    use std::collections::{BTreeMap, BTreeSet};
    let mut bound: BTreeMap<String, usize> = BTreeMap::new();
    let mut texts = BTreeSet::new();
    // Bound to the text of another built-in: copied only before a later
    // assignment of the name (`Copies::renewed`).
    let mut renewed = BTreeSet::new();
    let mut owners: BTreeMap<String, String> = BTreeMap::new();
    for param in &function.params {
        *bound.entry(param.name.clone()).or_default() += 1;
        if spelled_text(param) {
            texts.insert(param.name.clone());
        }
        if param.mode == crate::ast::ParamMode::Own {
            if let Some(record) = text_record(&param.ty, records) {
                owners.insert(param.name.clone(), record.to_owned());
            }
        }
    }
    function.body.visit_all_nodes(&mut |node| match &node.kind {
        ExprKind::Block { statements, .. } => {
            for statement in statements {
                match statement {
                    Statement::Let {
                        name,
                        declared,
                        value,
                        ..
                    } => {
                        *bound.entry(name.clone()).or_default() += 1;
                        let spelled = *declared == Some(Type::String)
                            || match &value.kind {
                                ExprKind::String(_) => declared.is_none(),
                                ExprKind::Call {
                                    name: callee,
                                    type_arguments,
                                    ..
                                } => {
                                    declared.is_none()
                                        && type_arguments.is_empty()
                                        && returns.contains(callee)
                                }
                                _ => false,
                            };
                        if spelled {
                            texts.insert(name.clone());
                        } else if matches!(&value.kind, ExprKind::Call { name: callee, type_arguments, .. }
                            if declared.is_none() && type_arguments.is_empty() && built(callee.as_str()))
                        {
                            renewed.insert(name.clone());
                        }
                        let record = match (declared, &value.kind) {
                            (Some(declared), _) => text_record(declared, records),
                            (
                                None,
                                ExprKind::ConstructRecord {
                                    type_name,
                                    type_arguments,
                                    ..
                                },
                            ) if type_arguments.is_empty() => records
                                .get_key_value(type_name)
                                .map(|(name, _)| name.as_str()),
                            _ => None,
                        };
                        if let Some(record) = record {
                            owners.insert(name.clone(), record.to_owned());
                        }
                    }
                    Statement::For { item, .. } | Statement::ForOwn { item, .. } => {
                        *bound.entry(item.clone()).or_default() += 1;
                    }
                    Statement::ForBorrow { item, index, .. } => {
                        *bound.entry(item.clone()).or_default() += 1;
                        if let Some(index) = index {
                            *bound.entry(index.name.clone()).or_default() += 1;
                        }
                    }
                    Statement::Assign { .. }
                    | Statement::Unsafe { .. }
                    | Statement::While { .. } => {}
                }
            }
        }
        ExprKind::Match { arms, .. } => {
            for arm in arms {
                let mut names = Vec::new();
                pattern_names(&arm.pattern, &mut names);
                for name in names {
                    *bound.entry(name).or_default() += 1;
                }
            }
        }
        ExprKind::Closure { params, .. } => {
            for param in params {
                *bound.entry(param.name.clone()).or_default() += 1;
            }
        }
        _ => {}
    });
    texts.retain(|name| bound.get(name) == Some(&1));
    let fields = owners
        .into_iter()
        .filter(|(name, _)| bound.get(name) == Some(&1))
        .map(|(name, record)| (name, records[&record].clone()))
        .collect();
    renewed.retain(|name| bound.get(name) == Some(&1));
    (texts, fields, renewed)
}

pub(super) fn pattern_names(pattern: &crate::ast::MatchPattern, names: &mut Vec<String>) {
    use crate::ast::MatchPattern;
    match pattern {
        MatchPattern::Binding { name, .. } => names.push(name.clone()),
        MatchPattern::Variant { fields, .. } => {
            names.extend(fields.iter().map(|field| field.binding.clone()));
        }
        MatchPattern::Record { fields, .. } => record_pattern_names(fields, names),
        MatchPattern::Or { alternatives, .. } => {
            for alternative in alternatives {
                pattern_names(alternative, names);
            }
        }
        MatchPattern::Wildcard { .. } | MatchPattern::Literal { .. } => {}
    }
}

fn record_pattern_names(fields: &[crate::ast::RecordMatchPatternField], names: &mut Vec<String>) {
    use crate::ast::RecordMatchFieldPattern;
    for field in fields {
        match &field.pattern {
            RecordMatchFieldPattern::Binding { name, .. } => names.push(name.clone()),
            RecordMatchFieldPattern::Record { fields, .. } => record_pattern_names(fields, names),
            RecordMatchFieldPattern::Wildcard { .. } => {}
        }
    }
}

/// One body, walked from its end to its start: `live` holds the texts that are
/// read later on some path, `replaced` those that a later statement replaces
/// before any read.
struct Copies<'a> {
    takes: &'a std::collections::BTreeMap<String, Vec<bool>>,
    texts: std::collections::BTreeSet<String>,
    /// The records of this body whose `string` fields are copied like a
    /// name: `owner.field` stands in `live` as that path, and `owner` alone
    /// for a use of the whole record.
    fields: TextFields,
    /// Texts of other built-ins (`let mut previous = string_from_i64(0);`).
    /// Such a name is copied only where a later statement assigns it before
    /// any read: the assignment releases the text it replaces, so the name
    /// has to own one. A later read keeps its refusal.
    renewed: std::collections::BTreeSet<String>,
    live: std::collections::BTreeSet<String>,
    replaced: std::collections::BTreeSet<String>,
    /// Inside a closure nothing is rewritten.
    frozen: bool,
}

type After = (
    std::collections::BTreeSet<String>,
    std::collections::BTreeSet<String>,
);

impl Copies<'_> {
    /// A pass of a loop is followed by the next one: every text of outside
    /// that the loop mentions is read again after the body.
    fn repeat(&mut self, parts: &[&Expr], items: &[&str]) {
        let mut inside = Vec::new();
        // The fields of a record of this body that the loop mentions, and the
        // record of each: a use of the record alone is one more `Var` than
        // these.
        let mut paths: Vec<(String, String)> = Vec::new();
        let mut bound: Vec<String> = items.iter().map(|item| (*item).to_owned()).collect();
        for part in parts {
            part.visit_all_nodes(&mut |node| match &node.kind {
                ExprKind::Var(name) => inside.push(name.clone()),
                ExprKind::Project { base, field, .. } => {
                    if let ExprKind::Var(owner) = &base.kind {
                        if self.fields.contains_key(owner) {
                            paths.push((owner.clone(), format!("{owner}.{field}")));
                        }
                    }
                }
                ExprKind::Block { statements, .. } => {
                    for statement in statements {
                        match statement {
                            Statement::Let { name, .. } => bound.push(name.clone()),
                            Statement::Assign { name, .. } => inside.push(name.clone()),
                            _ => {}
                        }
                    }
                }
                _ => {}
            });
        }
        for (owner, path) in &paths {
            if !bound.contains(owner) {
                self.live.insert(path.clone());
            }
        }
        for owner in self.fields.keys() {
            let alone = inside.iter().filter(|name| *name == owner).count()
                > paths.iter().filter(|(of, _)| of == owner).count();
            if alone && !bound.contains(owner) {
                self.live.insert(owner.clone());
            }
        }
        for name in inside {
            if self.texts.contains(&name) && !bound.contains(&name) {
                self.live.insert(name);
            }
        }
    }

    fn after(&self) -> After {
        (self.live.clone(), self.replaced.clone())
    }

    fn restore(&mut self, after: &After) {
        self.live = after.0.clone();
        self.replaced = after.1.clone();
    }

    fn join(&mut self, other: After) {
        self.live.extend(other.0);
        self.replaced.extend(other.1);
    }

    fn unbind(&mut self, name: &str) {
        self.live.remove(name);
        self.replaced.remove(name);
        if self.fields.contains_key(name) {
            let fields = format!("{name}.");
            self.live.retain(|path| !path.starts_with(&fields));
        }
    }

    fn read(&mut self, name: &str) {
        if self.texts.contains(name) {
            self.replaced.remove(name);
            self.live.insert(name.to_owned());
        } else if self.fields.contains_key(name) {
            // The whole record: each of its fields is read with it.
            self.live.insert(name.to_owned());
        } else if self.renewed.contains(name) {
            self.replaced.remove(name);
        }
    }

    /// `owner.field` of a record of this body: copied where it is a text in
    /// an owning position and that field, or the record, is read later.
    fn field(&mut self, value: &mut Expr, taken: bool) -> bool {
        let ExprKind::Project { base, field, .. } = &value.kind else {
            return false;
        };
        let ExprKind::Var(owner) = &base.kind else {
            return false;
        };
        let Some(texts) = self.fields.get(owner) else {
            return false;
        };
        let path = format!("{owner}.{field}");
        let later = self.live.contains(&path) || self.live.contains(owner);
        if taken && !self.frozen && texts.contains(field) && later {
            *value = call(FROM_STR, call(AS_STR, value.clone()));
        }
        self.live.insert(path);
        true
    }

    /// `taken`: this position takes ownership of a text.
    fn value(&mut self, value: &mut Expr, taken: bool) {
        if let ExprKind::Var(name) = &value.kind {
            let name = name.clone();
            let later = self.live.contains(&name) || self.replaced.contains(&name);
            let renewed = self.renewed.contains(&name) && self.replaced.contains(&name);
            if taken && !self.frozen && ((self.texts.contains(&name) && later) || renewed) {
                *value = text_copy(&name, value.span);
            }
            self.read(&name);
            return;
        }
        if self.field(value, taken) {
            return;
        }
        match &mut value.kind {
            ExprKind::LexicalExit { value, .. } => {
                self.live.clear();
                self.replaced.clear();
                if let Some(value) = value {
                    self.value(value, false);
                }
            }
            ExprKind::Closure { body, .. } => {
                let frozen = std::mem::replace(&mut self.frozen, true);
                self.value(body, false);
                self.frozen = frozen;
            }
            ExprKind::Call { name, args, .. } => {
                let taken: Vec<bool> = if name.as_str() == CONCAT {
                    vec![true; args.len()]
                } else if name.as_str() == PUSH && args.len() == 2 {
                    vec![false, true]
                } else if name.as_str() == FORMAT && !self.takes.contains_key(FORMAT) {
                    // A template takes each text it prints: `"{name}"` is
                    // `string_format("{}", name)` by now.
                    vec![true; args.len()]
                } else {
                    match self.takes.get(name.as_str()) {
                        Some(params) if params.len() == args.len() => params.clone(),
                        _ => vec![false; args.len()],
                    }
                };
                for (argument, taken) in args.iter_mut().zip(taken).rev() {
                    self.value(argument, taken);
                }
            }
            ExprKind::MethodCall { receiver, args, .. } => {
                for argument in args.iter_mut().rev() {
                    self.value(argument, false);
                }
                self.value(receiver, false);
            }
            ExprKind::SuperMethod { args, .. } => {
                for argument in args.iter_mut().rev() {
                    self.value(argument, false);
                }
            }
            ExprKind::Binary { left, right, .. } => {
                self.value(right, false);
                self.value(left, false);
            }
            ExprKind::Block { statements, tail } => {
                self.value(tail, false);
                for statement in statements.iter_mut().rev() {
                    self.statement(statement);
                }
            }
            ExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let after = self.after();
                self.value(then_branch, false);
                let then = self.after();
                self.restore(&after);
                self.value(else_branch, false);
                self.join(then);
                self.value(condition, false);
            }
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                let after = self.after();
                let mut joined: Option<After> = None;
                for arm in arms.iter_mut() {
                    self.restore(&after);
                    self.value(&mut arm.value, false);
                    if let Some(guard) = &mut arm.guard {
                        self.value(guard, false);
                    }
                    let mut names = Vec::new();
                    pattern_names(&arm.pattern, &mut names);
                    for name in &names {
                        self.unbind(name);
                    }
                    let arm = self.after();
                    match &mut joined {
                        Some(joined) => {
                            joined.0.extend(arm.0);
                            joined.1.extend(arm.1);
                        }
                        None => joined = Some(arm),
                    }
                }
                self.restore(&joined.unwrap_or(after));
                self.value(scrutinee, false);
            }
            ExprKind::ConstructRecord { fields, .. } => {
                for field in fields.iter_mut().rev() {
                    self.value(&mut field.value, true);
                }
            }
            // `Some(name)`, `Note::Text { body: name }`: a payload takes a
            // text as a record field does.
            ExprKind::ConstructVariant { fields, .. } => {
                for field in fields.iter_mut().rev() {
                    self.value(&mut field.value, true);
                }
            }
            ExprKind::UpdateRecord { base, fields } => {
                for field in fields.iter_mut().rev() {
                    self.value(&mut field.value, false);
                }
                self.value(base, false);
            }
            ExprKind::VecConstructor { value, .. } | ExprKind::Unary { value, .. } => {
                self.value(value, false);
            }
            ExprKind::Try { operand } => self.value(operand, false),
            ExprKind::Project { base, .. } => self.value(base, false),
            ExprKind::Yield { request } => self.value(request, false),
            ExprKind::Int(_)
            | ExprKind::Int32(_)
            | ExprKind::Char(_)
            | ExprKind::Uint8(_)
            | ExprKind::Usize(_)
            | ExprKind::ArrayU8(_)
            | ExprKind::RepeatArrayU8 { .. }
            | ExprKind::Float32(_)
            | ExprKind::Float64(_)
            | ExprKind::Bool(_)
            | ExprKind::String(_)
            | ExprKind::BorrowedUtf8Literal(_)
            | ExprKind::Var(_) => {}
        }
    }

    fn statement(&mut self, statement: &mut Statement) {
        match statement {
            Statement::Let {
                name,
                declared,
                value,
                ..
            } => {
                self.unbind(name);
                // A `let` declared as another type takes no text: its
                // refusal stays as it is.
                let text = matches!(declared, None | Some(Type::String));
                self.value(value, text);
            }
            Statement::Assign {
                name,
                field: None,
                value,
                ..
            } => {
                self.unbind(name);
                self.value(value, true);
                // `text = text + "x";` gives the text away and replaces it in
                // one statement, which is admitted as written.
                let text = self.texts.contains(name.as_str()) && !self.live.contains(name.as_str());
                if text || self.renewed.contains(name.as_str()) {
                    self.replaced.insert(name.clone());
                }
            }
            Statement::Assign {
                name,
                field: Some(field),
                value,
                ..
            } if self.fields.contains_key(name.as_str()) => {
                // A field of a record of this body: only that field is used.
                self.value(value, false);
                self.live.insert(format!("{name}.{}", field.name));
            }
            Statement::Assign { name, value, .. } => {
                self.value(value, false);
                self.read(name);
            }
            Statement::Unsafe { body, .. } => self.value(body, false),
            Statement::While {
                condition, body, ..
            } => {
                let after = self.after();
                self.repeat(&[&**condition, &**body], &[]);
                self.value(body, false);
                self.value(condition, false);
                self.join(after);
            }
            Statement::For {
                item, values, body, ..
            }
            | Statement::ForOwn {
                item, values, body, ..
            }
            | Statement::ForBorrow {
                item, values, body, ..
            } => {
                // As for `while`: the verifier compares the bindings of
                // outside after the body of every loop form.
                let after = self.after();
                self.repeat(&[&**body], &[item.as_str()]);
                self.value(body, false);
                self.unbind(item);
                self.join(after);
                self.value(values, false);
            }
        }
    }
}

/// `string_from_str(string_as_str(name))`, all of it at the place of the name.
fn text_copy(name: &str, span: Span) -> Expr {
    let call = |callee: &str, argument: Expr| Expr {
        kind: ExprKind::Call {
            name: callee.to_owned(),
            type_arguments: Vec::new(),
            args: vec![argument],
        },
        span,
    };
    let read = Expr {
        kind: ExprKind::Var(name.to_owned()),
        span,
    };
    call(FROM_STR, call(AS_STR, read))
}

/// The plain literals of `program` that hold `{name}` for a name of their
/// function, outside a template: such a text prints the braces. Each with the
/// name. A value of `string_format` is left out, since `{{name}}` in a
/// template is that literal, and so is a text with a quote or a blank in its
/// braces (`{"a": 1}`).
pub(crate) fn braced_names(program: &crate::ast::Program) -> Vec<(Span, String)> {
    use std::collections::BTreeSet;
    let mut found = Vec::new();
    for function in &program.functions {
        let mut names: BTreeSet<String> = function
            .params
            .iter()
            .map(|param| param.name.clone())
            .collect();
        let mut templates = BTreeSet::new();
        function.body.visit_all_nodes(&mut |node| match &node.kind {
            ExprKind::Block { statements, .. } => {
                for statement in statements {
                    match statement {
                        Statement::Let { name, .. } => {
                            names.insert(name.clone());
                        }
                        Statement::For { item, .. } | Statement::ForOwn { item, .. } => {
                            names.insert(item.clone());
                        }
                        Statement::ForBorrow { item, index, .. } => {
                            names.insert(item.clone());
                            names.extend(index.iter().map(|index| index.name.clone()));
                        }
                        Statement::Assign { .. }
                        | Statement::Unsafe { .. }
                        | Statement::While { .. } => {}
                    }
                }
            }
            ExprKind::Match { arms, .. } => {
                for arm in arms {
                    let mut bound = Vec::new();
                    pattern_names(&arm.pattern, &mut bound);
                    names.extend(bound);
                }
            }
            ExprKind::Closure { params, .. } => {
                names.extend(params.iter().map(|param| param.name.clone()));
            }
            ExprKind::Call { name, args, .. } if name == FORMAT => {
                templates.extend(args.iter().map(|value| (value.span.start, value.span.end)));
            }
            _ => {}
        });
        function.body.visit_all_nodes(&mut |node| {
            let (ExprKind::String(text) | ExprKind::BorrowedUtf8Literal(text)) = &node.kind else {
                return;
            };
            if templates.contains(&(node.span.start, node.span.end)) {
                return;
            }
            if let Some(name) = braced_name(text, &names) {
                found.push((node.span, name));
            }
        });
    }
    found.sort_by_key(|(span, _)| (span.start, span.end));
    found.dedup();
    found
}

/// The first `{name}`, `{name.field}` or `{name:spec}` of `text` whose name is
/// one of `names`. `{{` is no field.
fn braced_name(text: &str, names: &std::collections::BTreeSet<String>) -> Option<String> {
    let bytes = text.as_bytes();
    let mut at = 0;
    while let Some(open) = text[at..].find('{').map(|found| at + found) {
        if bytes.get(open + 1) == Some(&b'{') {
            at = open + 2;
            continue;
        }
        at = open + 1;
        let Some(close) = text[at..].find('}').map(|found| at + found) else {
            return None;
        };
        let group = &text[at..close];
        let (value, spec) = group.split_once(':').unwrap_or((group, ""));
        let name = value.split('.').next().unwrap_or("");
        let word = |part: &str| {
            !part.is_empty()
                && !part.starts_with(|first: char| first.is_ascii_digit())
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
        };
        let plain = word(name)
            && value.split('.').skip(1).all(|part| {
                !part.is_empty() && part.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
            })
            && !spec.contains(|other: char| other.is_whitespace() || matches!(other, '"' | '{'));
        if plain && names.contains(name) {
            return Some(name.to_owned());
        }
    }
    None
}
