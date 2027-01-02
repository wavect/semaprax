//! `a + b` over strings: parse-level spelling of `string_concat(a, b)`.
//!
//! `+` never had a string meaning, so the rewrite applies only where an operand
//! is certainly a `string` or a `str` from what the source spells: a literal, a
//! call with that result, or a name declared as one. No accepted program
//! changes meaning. Contracts keep the operator refusal, because concatenation
//! allocates and consumes.

use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{BinaryOp, Expr, ExprKind, Param, ParamMode, Type};
use crate::lexer::{Token, TokenKind};

use super::{lazy_run, list_syntax::vec_element, Parser};

pub(super) const CONCAT: &str = "string_concat";

/// Whether the compiler-owned function `name` returns a `string`.
pub(super) fn returns_string(name: &str) -> bool {
    name == crate::literal_format::NAME
        || crate::string_ops::by_name(name).is_some_and(|op| op.ast_return_type() == Type::String)
}

const VIEW_CALLS: [&str; 2] = ["string_as_str", "vec_str_at"];

/// What the source certainly declares a value to be.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Text {
    /// An owned `string`.
    Owned,
    /// A `borrow str` view.
    View,
}

/// The token range in which a name is declared, and what it is declared as.
struct Scope {
    from: usize,
    until: usize,
    ty: Type,
    /// The body owns the value: a local or an `own` parameter.
    owned: bool,
}

/// What a file declares about strings and lists, keyed by token positions so a
/// parse that rewinds the cursor sees the same facts.
#[derive(Default)]
pub(super) struct Strings {
    /// The result type token of each function name of this file. `None` when
    /// its declarations disagree.
    results: BTreeMap<String, Option<usize>>,
    /// Every name this file introduces as a function, local, alias or field.
    introduced: BTreeSet<String>,
    /// The token after `fn name` of each function name. `None` when declared
    /// more than once.
    functions: BTreeMap<String, Option<usize>>,
    /// The token closing the innermost block around each token.
    closes: Vec<usize>,
    /// The `{` of the first `record name {` of each record name.
    records: BTreeMap<String, usize>,
    /// The scopes of each name in the current function, ordered by `from`.
    names: BTreeMap<String, Vec<Scope>>,
    /// The texts in the recursive variants of this file.
    pub(super) node_texts: super::node_texts::NodeTexts,
    /// The records of other files of the Project that this file imports.
    pub(super) imported: super::project_records::Imported,
    /// Print names use the same binding rules before and after template expansion.
    print_bindings: std::cell::OnceCell<super::captured::Bindings>,
    /// The `println` calls this parse rewrote.
    pub(super) printed: super::repeated_writes::Printed,
    /// The functions `text_spellings::split` gave this parse, and the method
    /// calls on text that may bring one in.
    pub(super) provided: super::text_spellings::split::Provided,
    pub(super) text_methods: super::text_spellings::split::Methods,
    /// A precision that conflicts with a known scalar in a project.
    pub(super) invalid_precision: Option<crate::ast::Span>,
    /// The templates that held their values (`captured`).
    pub(super) written: super::captured::Written,
}

/// Methods of other languages that give a text and have no exact counterpart
/// (`docs/METHOD-CALLS-V1.md`, "Names that stay refused").
const REFUSED_TEXTS: [&str; 12] = [
    "trim",
    "strip",
    "upper",
    "lower",
    "to_uppercase",
    "to_lowercase",
    "toUpperCase",
    "toLowerCase",
    "capitalize",
    "substring",
    "substr",
    "reverse",
];

fn word(tokens: &[Token], index: usize) -> Option<&str> {
    match tokens.get(index).map(|token| &token.kind) {
        Some(TokenKind::Ident(word)) => Some(word),
        _ => None,
    }
}

/// The functions among `written` that some call reaches under a local of the
/// same name. A local of one function hides nothing from a call in another:
/// `fn cells()` may build its result in a `cells` of its own.
fn hidden_calls(
    tokens: &[Token],
    closes: &[usize],
    written: &BTreeMap<String, Vec<usize>>,
) -> BTreeSet<String> {
    let mut hidden = BTreeSet::new();
    if written.is_empty() {
        return hidden;
    }
    let before = |index: usize| index.checked_sub(1).and_then(|before| word(tokens, before));
    let functions: Vec<usize> = (0..tokens.len())
        .filter(|index| word(tokens, *index) == Some("fn") && closes[*index] == tokens.len())
        .collect();
    let sees = |binding: usize, call: usize| {
        // The name of an import holds in the whole file.
        if before(binding) == Some("as") {
            return true;
        }
        let mut until = closes[binding];
        if until == tokens.len() {
            // A parameter ends with its function, so before the next one.
            let next = functions.partition_point(|function| *function <= binding);
            until = functions.get(next).copied().unwrap_or(until);
        }
        binding < call && call <= until
    };
    let kind = |at: usize| tokens.get(at).map(|token| &token.kind);
    // Whether the arguments around `at` are those of a method.
    let of_method = |at: usize| {
        let mut depth = 0usize;
        for open in (2..at).rev() {
            match kind(open) {
                Some(TokenKind::RParen) => depth += 1,
                Some(TokenKind::LParen) if depth > 0 => depth -= 1,
                Some(TokenKind::LParen) => return kind(open - 2) == Some(&TokenKind::Dot),
                Some(TokenKind::Semicolon | TokenKind::LBrace) => return false,
                _ => {}
            }
        }
        false
    };
    for index in 1..tokens.len() {
        // `name(…)`, `name<…>(…)`, and `name` as an argument, which a method
        // such as `map` calls. An argument of a function is a value: the
        // canonical `vec_len<string>(names)` reads the local list.
        let used = match kind(index + 1) {
            Some(TokenKind::LParen | TokenKind::Lt) => true,
            Some(TokenKind::RParen | TokenKind::Comma) => {
                matches!(kind(index - 1), Some(TokenKind::LParen | TokenKind::Comma))
            }
            _ => false,
        };
        let Some(name) = word(tokens, index).filter(|_| used) else {
            continue;
        };
        let Some(bindings) = written.get(name) else {
            continue;
        };
        let called = matches!(kind(index + 1), Some(TokenKind::LParen | TokenKind::Lt));
        if !called && !of_method(index) {
            continue;
        }
        if before(index) != Some("fn")
            && !hidden.contains(name)
            && bindings.iter().any(|binding| sees(*binding, index))
        {
            hidden.insert(name.to_owned());
        }
    }
    hidden
}

impl Strings {
    pub(super) fn inventory(tokens: &[Token], brought: impl Fn(crate::ast::Span) -> bool) -> Self {
        let mut results: BTreeMap<String, Option<usize>> = BTreeMap::new();
        let mut functions = BTreeMap::new();
        let mut bound = BTreeSet::new();
        // The names that the source itself binds, and where. A local of a
        // provided function, such as `first` in `string_to_f64`, hides no
        // function of the file: `first("ab").unwrap_or(-1)` keeps its result.
        let mut written: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        let mut records = BTreeMap::new();
        for index in 0..tokens.len() {
            let Some(name) = word(tokens, index) else {
                continue;
            };
            let before = index.checked_sub(1).and_then(|before| word(tokens, before));
            if before == Some("record")
                && tokens
                    .get(index + 1)
                    .is_some_and(|token| token.kind == TokenKind::LBrace)
            {
                records.entry(name.to_owned()).or_insert(index + 1);
            }
            if before == Some("fn") {
                functions
                    .entry(name.to_owned())
                    .and_modify(|known| *known = None)
                    .or_insert(Some(index + 1));
                let result = result_type(tokens, index + 1);
                let string =
                    |at: Option<usize>| at.is_some_and(|at| word(tokens, at) == Some("string"));
                results
                    .entry(name.to_owned())
                    .and_modify(|known| {
                        if !(string(*known) && string(result)) {
                            *known = None;
                        }
                    })
                    .or_insert(result);
            } else if matches!(before, Some("let" | "mut"))
                || before == Some("as") && !is_cast(tokens, index)
                || tokens
                    .get(index + 1)
                    .is_some_and(|token| token.kind == TokenKind::Colon)
            {
                bound.insert(name.to_owned());
                // `let cells = cells();` calls the function that it hides.
                let kind = |at: usize| tokens.get(at).map(|token| &token.kind);
                let from_itself = matches!(before, Some("let" | "mut"))
                    && kind(index + 1) == Some(&TokenKind::Eq)
                    && word(tokens, index + 2) == Some(name)
                    && kind(index + 3) == Some(&TokenKind::LParen);
                if !brought(tokens[index].span) && !from_itself {
                    written.entry(name.to_owned()).or_default().push(index);
                }
            }
        }
        let mut introduced = bound.clone();
        introduced.extend(results.keys().cloned());
        let mut closes = vec![tokens.len(); tokens.len()];
        let mut open = vec![tokens.len()];
        for (index, token) in tokens.iter().enumerate().rev() {
            if token.kind == TokenKind::RBrace {
                open.push(index);
            }
            closes[index] = *open.last().expect("the file scope stays open");
            if token.kind == TokenKind::LBrace && open.len() > 1 {
                open.pop();
            }
        }
        written.retain(|name, _| results.contains_key(name));
        for name in hidden_calls(tokens, &closes, &written) {
            results.remove(&name);
        }
        Self {
            results,
            introduced,
            functions,
            closes,
            records,
            names: BTreeMap::new(),
            node_texts: super::node_texts::inventory(tokens),
            imported: Default::default(),
            invalid_precision: None,
            print_bindings: Default::default(),
            printed: Default::default(),
            provided: Default::default(),
            text_methods: Default::default(),
            written: Default::default(),
        }
    }

    fn declare(&mut self, name: &str, scope: Scope) {
        let scopes = self.names.entry(name.to_owned()).or_default();
        // A parse that rewinds declares again; otherwise this appends.
        let mut at = scopes.len();
        while at > 0 && scopes[at - 1].from > scope.from {
            at -= 1;
        }
        scopes.insert(at, scope);
    }

    /// A name of the body is `ty` from the token `from` to `until`.
    pub(super) fn learn(&mut self, name: &str, from: usize, until: usize, ty: Type) {
        let scope = Scope {
            from,
            until,
            ty,
            owned: true,
        };
        self.declare(name, scope);
    }

    /// The `{` of `record name { … }` in this file. A name is asked for at
    /// every list and every `push`, so the file is read for them once.
    pub(super) fn record(&self, name: &str) -> Option<usize> {
        self.records.get(name).copied()
    }

    /// The token closing the block that `open` opens.
    pub(super) fn closing(&self, open: usize) -> usize {
        self.closes.get(open).copied().unwrap_or(self.closes.len())
    }

    /// Forget a generated name that goes to something else.
    pub(super) fn forget(&mut self, name: &str) {
        self.names.remove(name);
    }

    /// End the scopes of `name` that start at `from`.
    pub(super) fn end_scope(&mut self, name: &str, from: usize, until: usize) {
        for scope in self.names.get_mut(name).into_iter().flatten().rev() {
            if scope.from < from {
                break;
            }
            if scope.from == from {
                scope.until = until;
            }
        }
    }

    /// The token after `fn name` in the only declaration of `name`.
    pub(super) fn declaration(&self, name: &str) -> Option<usize> {
        *self.functions.get(name)?
    }

    /// Whether the file has a function `name`, declared once or more.
    pub(super) fn declares_function(&self, name: &str) -> bool {
        self.functions.contains_key(name)
    }

    /// The views `names` hold from the token `from` on, until `end_scope`.
    pub(super) fn lend(&mut self, names: &[String], from: usize) {
        let until = self.closing(from);
        for name in names {
            let scope = Scope {
                from,
                until,
                ty: Type::Str,
                owned: false,
            };
            self.declare(name, scope);
        }
    }

    /// The innermost declaration of `name` that covers `cursor`.
    fn scope(&self, name: &str, cursor: usize) -> Option<&Scope> {
        self.names
            .get(name)?
            .iter()
            .rev()
            .find(|scope| scope.from <= cursor && cursor <= scope.until)
    }

    pub(super) fn declared(&self, name: &str, cursor: usize) -> Option<&Type> {
        self.scope(name, cursor).map(|scope| &scope.ty)
    }

    /// The type noted for `name` (`casts::noted`), unless a later declaration
    /// hides the name that it was noted for.
    pub(super) fn noted(&self, name: &str, cursor: usize) -> Option<&Type> {
        let noted = self.scope(&super::casts::noted(name), cursor)?;
        self.scope(name, cursor)
            .is_none_or(|own| own.from <= noted.from)
            .then_some(&noted.ty)
    }

    /// Whether `row.field` is a view that the loop over `row` lends. A closure
    /// parameter may reuse the name of the row and hides its views.
    pub(super) fn lends_field(&self, row: &str, field: &str, cursor: usize) -> bool {
        let view = super::row_fields::view_name(row, field);
        let Some(lent) = self.scope(&view, cursor) else {
            return false;
        };
        self.scope(row, cursor)
            .is_none_or(|own| own.from <= lent.from)
    }

    /// The type of `name` when the body owns its value.
    pub(super) fn owned(&self, name: &str, cursor: usize) -> Option<&Type> {
        self.scope(name, cursor)
            .filter(|scope| scope.owned)
            .map(|scope| &scope.ty)
    }

    /// The element type of a name declared as `Vec<T>`.
    pub(super) fn element(&self, name: &str, cursor: usize) -> Option<&Type> {
        vec_element(self.declared(name, cursor)?)
    }

    /// The token of the declared result type of a function of this file, when
    /// it starts with `ty`.
    pub(super) fn returns(&self, tokens: &[Token], name: &str, ty: &str) -> Option<usize> {
        let at = (*self.results.get(name)?)?;
        (word(tokens, at) == Some(ty)).then_some(at)
    }

    /// Which type parameter the only `fn name<…>(…) -> T` of the file returns,
    /// counted from zero; a result such as `Vec<T>` is none.
    pub(super) fn generic_result(&self, tokens: &[Token], name: &str) -> Option<usize> {
        let open = self.declaration(name)?;
        if tokens.get(open).map(|token| &token.kind) != Some(&TokenKind::Lt) {
            return None;
        }
        let mut parameters = Vec::new();
        let mut at = open + 1;
        loop {
            parameters.push(word(tokens, at)?);
            match tokens.get(at + 1).map(|token| &token.kind) {
                Some(TokenKind::Comma) => at += 2,
                Some(TokenKind::Gt) => break,
                _ => return None,
            }
        }
        let result = result_type(tokens, at + 2)?;
        if tokens.get(result + 1).map(|token| &token.kind) == Some(&TokenKind::Lt) {
            return None;
        }
        let result = word(tokens, result)?;
        parameters.iter().position(|parameter| *parameter == result)
    }

    /// The first parameter of that function whose type is the bare type
    /// parameter it returns, or a `Vec` of it, counted from zero, and whether it
    /// is the `Vec`: its argument spells the result of a call without type
    /// arguments.
    pub(super) fn generic_result_argument(
        &self,
        tokens: &[Token],
        name: &str,
    ) -> Option<(usize, bool)> {
        let index = self.generic_result(tokens, name)?;
        let open = self.declaration(name)?;
        let parameter = word(tokens, open + 1 + 2 * index)?;
        let (mut depth, mut angle, mut ordinal) = (0usize, 0usize, 0usize);
        for (at, token) in tokens.iter().enumerate().skip(open + 1) {
            match token.kind {
                TokenKind::LParen => depth += 1,
                TokenKind::RParen => {
                    depth = depth.checked_sub(1)?;
                    if depth == 0 {
                        return None;
                    }
                }
                TokenKind::Lt if depth > 0 => angle += 1,
                TokenKind::Gt if depth > 0 => angle = angle.saturating_sub(1),
                TokenKind::Comma if depth == 1 && angle == 0 => ordinal += 1,
                TokenKind::Colon
                    if depth == 1
                        && angle == 0
                        && word(tokens, at + 1) == Some(parameter)
                        && matches!(
                            tokens.get(at + 2).map(|token| &token.kind),
                            Some(TokenKind::Comma | TokenKind::RParen)
                        ) =>
                {
                    return Some((ordinal, false));
                }
                TokenKind::Colon if depth == 1 && angle == 0 => {
                    // `own Vec<T>` or `borrow Vec<T>`.
                    let mode = matches!(word(tokens, at + 1), Some("own" | "borrow"));
                    let vector = at + 1 + usize::from(mode);
                    let kind = |at: usize| tokens.get(at).map(|token| &token.kind);
                    if word(tokens, vector) == Some("Vec")
                        && kind(vector + 1) == Some(&TokenKind::Lt)
                        && word(tokens, vector + 2) == Some(parameter)
                        && kind(vector + 3) == Some(&TokenKind::Gt)
                    {
                        return Some((ordinal, true));
                    }
                }
                TokenKind::LBrace | TokenKind::Eof => return None,
                _ => {}
            }
        }
        None
    }
}

/// The token after `(…) ->` in the signature after a function name.
pub(super) fn result_type(tokens: &[Token], open: usize) -> Option<usize> {
    if tokens.get(open).map(|token| &token.kind) != Some(&TokenKind::LParen) {
        return None;
    }
    let mut depth = 0usize;
    for (index, token) in tokens.iter().enumerate().skip(open) {
        match token.kind {
            TokenKind::LParen => depth += 1,
            TokenKind::RParen => {
                depth -= 1;
                if depth == 0 {
                    return (tokens.get(index + 1).map(|token| &token.kind)
                        == Some(&TokenKind::Arrow))
                    .then_some(index + 2);
                }
            }
            TokenKind::LBrace | TokenKind::RBrace | TokenKind::Eof => return None,
            _ => {}
        }
    }
    None
}

impl Parser {
    /// Record the parameters of the body whose `{` the cursor is on. A closure
    /// parameter may reuse an outer name, so every type is recorded.
    pub(super) fn declare_parameters<'a>(
        &mut self,
        params: impl Iterator<Item = (&'a str, &'a Type)>,
    ) {
        let until = self.strings.closes[self.cursor];
        self.declare_names(params, until);
    }

    /// Mark the `own` parameters that `declare_parameters` just recorded.
    pub(super) fn own_parameters(&mut self, params: &[Param]) {
        for param in params.iter().filter(|param| param.mode == ParamMode::Own) {
            let scopes = self.strings.names.get_mut(&param.name);
            for scope in scopes.into_iter().flatten() {
                scope.owned |= scope.from == self.cursor;
            }
        }
    }

    /// Record the parameters and `result` for the contract clauses at the
    /// cursor. The body declares its own names again.
    pub(super) fn declare_contract_names(&mut self, params: &[Param], result: &Type) {
        let names = params.iter().map(|param| (param.name.as_str(), &param.ty));
        self.declare_clause_names(names.chain([("result", result)]));
    }

    /// Record the names the clauses at the cursor may read.
    pub(super) fn declare_clause_names<'a>(
        &mut self,
        names: impl Iterator<Item = (&'a str, &'a Type)>,
    ) {
        // No scope of an earlier function reaches this one.
        self.strings.names.clear();
        let until = (self.cursor..self.tokens.len())
            .find(|index| word(&self.tokens, *index) == Some("fn"))
            .unwrap_or(self.tokens.len());
        self.declare_names(names, until);
    }

    fn declare_names<'a>(
        &mut self,
        names: impl Iterator<Item = (&'a str, &'a Type)>,
        until: usize,
    ) {
        for (name, ty) in names {
            let scope = Scope {
                from: self.cursor,
                until,
                ty: ty.clone(),
                owned: false,
            };
            self.strings.declare(name, scope);
        }
    }

    /// Record a local for the rest of its block.
    pub(super) fn declare_local(&mut self, name: &str, declared: Option<&Type>, value: &Expr) {
        let ty = declared.cloned().or_else(|| {
            if self.is_string_text(value) {
                return Some(Type::String);
            }
            if self.is_str_text(value) {
                return Some(Type::Str);
            }
            let list = self.list_element(value).map(|element| Type::Named {
                name: "Vec".to_owned(),
                arguments: vec![element],
            });
            let known = list.or_else(|| self.map_type(value));
            // `let sale = Sale { … };` is what `let sale: Sale = …;` declares.
            let known = known.or_else(|| match &value.kind {
                ExprKind::ConstructRecord {
                    type_name,
                    type_arguments,
                    ..
                } if type_arguments.is_empty() => Some(word_type(type_name)),
                // `let first = people[0];`, a copy of the row.
                ExprKind::Call {
                    name,
                    type_arguments,
                    ..
                } if name == crate::vec_ops::CLONE_AT_NAME => type_arguments.first().cloned(),
                // `let next = first with { … };`
                ExprKind::UpdateRecord { base, .. } => match &base.kind {
                    ExprKind::Var(base) => self
                        .strings
                        .declared(base, self.cursor)
                        .filter(|ty| matches!(ty, Type::Named { .. }))
                        .cloned(),
                    _ => None,
                },
                _ => None,
            });
            // Text from a tuple counts too, so the `let` a destructuring prints
            // declares what the destructuring declared.
            known
                .or_else(|| self.scalar_type(value))
                .or_else(|| self.certain_type(value).as_deref().map(word_type))
                .or_else(|| super::method_calls::ok_or::built(value).cloned())
                .or_else(|| super::method_calls::in_place::optional(value))
                // `let w = row.scores;`: the list of a field.
                .or_else(|| self.field_list(value))
                .or_else(|| self.outcome_result(value))
                // `let v = evens(n)?;` of a `Result<Vec<i64>, string>`.
                .or_else(|| match &value.kind {
                    ExprKind::Try { operand } => self.held_collection(operand, "", "Ok"),
                    _ => None,
                })
        });
        if ty.is_none() {
            let noted = self.noted_scalar(value);
            // `let answer = solve(a);` of another file, for `answer.rcond`.
            let noted = noted.or_else(|| self.printed_record(value));
            let noted = noted.or_else(|| self.hidden_note(name));
            self.declare_type(&super::casts::noted(name), noted);
        }
        self.declare_type(name, ty);
    }

    pub(super) fn declare_known(&mut self, name: &str, known: Option<&str>) {
        self.declare_type(name, known.map(word_type));
    }

    pub(super) fn declare_type(&mut self, name: &str, ty: Option<Type>) {
        if let Some(ty) = ty {
            let scope = Scope {
                from: self.cursor,
                // Locals and tuple bindings have consumed their semicolon.
                // The next token can open a sibling block with a shorter scope.
                until: self.strings.closing(self.cursor - 1),
                ty,
                owned: true,
            };
            self.strings.declare(name, scope);
        }
    }

    /// Only print templates distinguish local bindings by function.
    pub(super) fn introduces(&self, name: &str) -> bool {
        if super::captured::print_name(name) {
            return self
                .strings
                .print_bindings
                .get_or_init(|| super::captured::Bindings::of(&self.tokens))
                .owns(name, self.cursor);
        }
        self.strings.introduced.contains(name)
    }

    /// The declared type of `name` when one word spells it.
    pub(super) fn known_name(&self, name: &str) -> Option<String> {
        let word = self.strings.declared(name, self.cursor)?.to_string();
        (!word.contains(['<', '(', '['])).then_some(word)
    }

    /// The result of a call without type arguments when one word spells it.
    pub(super) fn known_call(&self, name: &str) -> Option<String> {
        if returns_string(name) {
            return Some("string".to_owned());
        }
        let Some(Some(at)) = self.strings.results.get(name) else {
            return match self.strings.imported.tuple(name) {
                Some(tuple) => Some(tuple.to_owned()),
                None => self.scalar_result(name, &[]).map(|ty| ty.to_string()),
            };
        };
        let longer = matches!(
            self.tokens.get(at + 1).map(|token| &token.kind),
            Some(TokenKind::Lt | TokenKind::Dot | TokenKind::LParen)
        );
        word(&self.tokens, *at)
            .filter(|_| !longer)
            .map(str::to_owned)
    }

    /// `left op right`, with string `+` spelled as the call it means.
    pub(super) fn operation(&mut self, mut left: Expr, op: BinaryOp, mut right: Expr) -> Expr {
        if let Some(compared) = self.compared_lists(&mut left, op, &mut right) {
            return compared;
        }
        let (left, right) = self.compared(left, op, right);
        let (left, right) = self.joined_char(left, op, right);
        let joins = op == BinaryOp::Add
            && self.joins(&left, &right)
            && !certainly_scalar(&left)
            && !certainly_scalar(&right);
        if !joins {
            return lazy_run::pair(left, op, right);
        }
        Expr {
            span: left.span.merge(right.span),
            kind: ExprKind::Call {
                name: CONCAT.to_owned(),
                type_arguments: Vec::new(),
                args: vec![self.owned_text(left), self.owned_text(right)],
            },
        }
    }

    /// `text + c` of a `char`: the `string` of that one character.
    fn joined_char(&self, left: Expr, op: BinaryOp, right: Expr) -> (Expr, Expr) {
        let text = |value: &Expr| self.certain_text(value).is_some();
        let one = |value: &Expr| self.scalar_type(value) == Some(Type::Char);
        if op != BinaryOp::Add || !self.in_function_body {
            return (left, right);
        }
        if text(&left) && one(&right) {
            let right = self.shown_scalar(&right, right.span).unwrap_or(right);
            return (left, right);
        }
        if one(&left) && text(&right) {
            let left = self.shown_scalar(&left, left.span).unwrap_or(left);
            return (left, right);
        }
        (left, right)
    }

    pub(super) fn certainly_string(&self, value: &Expr) -> bool {
        self.certain_text(value) == Some(Text::Owned)
    }

    /// The text a function or method of this file returns, by its declared
    /// result: `string` is owned and `str` is a view.
    fn declared_text(&self, name: &str) -> Option<Text> {
        if self.strings.returns(&self.tokens, name, "string").is_some() {
            return Some(Text::Owned);
        }
        self.strings
            .returns(&self.tokens, name, "str")
            .map(|_| Text::View)
    }

    /// The text `value` certainly is from what the source spells.
    pub(super) fn certain_text(&self, value: &Expr) -> Option<Text> {
        match &value.kind {
            ExprKind::String(_) => Some(Text::Owned),
            ExprKind::BorrowedUtf8Literal(_) => Some(Text::View),
            ExprKind::Var(name) => match self.strings.declared(name, self.cursor)? {
                Type::String => Some(Text::Owned),
                Type::Str => Some(Text::View),
                _ => None,
            },
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } if type_arguments.is_empty() => {
                if VIEW_CALLS.contains(&name.as_str()) {
                    return Some(Text::View);
                }
                if returns_string(name) {
                    return Some(Text::Owned);
                }
                self.declared_text(name)
            }
            // A method of a class of this file, by the result every `fn` of
            // that name in the file declares.
            ExprKind::MethodCall {
                receiver,
                method,
                type_arguments,
                ..
            } if type_arguments.is_empty() => self.declared_text(method).or_else(|| {
                // Refused with the function to write; a use of the result is
                // not refused before that for an unknown type.
                (REFUSED_TEXTS.contains(&method.as_str()) && self.certain_text(receiver).is_some())
                    .then_some(Text::Owned)
            }),
            // `row.name` in a loop that lends the rows of a record vector.
            ExprKind::Project { base, field, .. } => match &base.kind {
                ExprKind::Var(row) if self.strings.lends_field(row, field, self.cursor) => {
                    Some(Text::View)
                }
                _ => None,
            },
            // A block that ends in a call is what that call is, as the canonical
            // text of `string_from_f64(x)` spells it.
            ExprKind::Block { tail, .. } if matches!(tail.kind, ExprKind::Call { .. }) => {
                self.certain_text(tail)
            }
            // `rows[i].name` where the rows own their texts.
            ExprKind::Call { .. } if self.row_field_type(value) == Some(Type::Str) => {
                Some(Text::View)
            }
            _ => super::map_syntax::read_type(value)
                .is_some_and(|ty| *ty == Type::String)
                .then_some(Text::Owned),
        }
    }
}

/// Whether the type word at `index`, after an `as`, is the target of a cast and
/// not the local name of `use function … from module as name;`.
fn is_cast(tokens: &[Token], index: usize) -> bool {
    let word = |at: usize| match &tokens.get(at)?.kind {
        TokenKind::Ident(word) => Some(word.as_str()),
        _ => None,
    };
    let scalar = word(index).is_some_and(|name| {
        matches!(name, "int" | "float") || super::casts::scalar_word(name).is_some()
    });
    if !scalar {
        return false;
    }
    // `from a.b as name`: back over the module to its first name.
    let mut first = index.saturating_sub(2);
    while first >= 2 && tokens[first - 1].kind == TokenKind::Dot {
        first -= 2;
    }
    first == 0 || word(first - 1) != Some("from")
}

/// The type one word spells.
pub(super) fn word_type(word: &str) -> Type {
    super::casts::scalar_word(word).unwrap_or_else(|| match word {
        "string" => Type::String,
        "u32" => Type::U32,
        _ => Type::Named {
            name: word.to_owned(),
            arguments: Vec::new(),
        },
    })
}

fn certainly_scalar(value: &Expr) -> bool {
    matches!(
        value.kind,
        ExprKind::Int(_)
            | ExprKind::Int32(_)
            | ExprKind::Uint32(_)
            | ExprKind::Uint8(_)
            | ExprKind::Usize(_)
            | ExprKind::Bool(_)
            | ExprKind::Char(_)
            | ExprKind::Float32(_)
            | ExprKind::Float64(_)
            | ExprKind::Binary { .. }
    )
}
