//! `v[i]`, `v[i] = x` and `[a, b]`: parse-level spellings of `vec_get<T>`,
//! `vec_set<T>` and `vec_of<T>` (`docs/LIST-SYNTAX-V1.md`).
//!
//! The explicit forms need the element type, so a spelling is accepted only
//! where the source declares it: the vector's own declaration, a declared
//! `let` type, a declared function result, an unsuffixed integer literal,
//! which is always `i64`, elements that are all texts, which a `Vec<string>`
//! holds, or elements that all show one scalar, record or vector type. Nothing
//! is inferred from later uses. A literal that starts with a
//! `u8` literal stays the byte array it always was, and an empty `[]` stays one
//! unless its place declares a `Vec<T>`.

use crate::ast::{BinaryOp, Expr, ExprKind, Span, Statement, Type, UnaryOp};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;
use crate::vec_ops::nested::ROW_LEN_NAME;
use crate::vec_ops::{by_name, string_slot, VecOp, CLONE_AT_NAME, GET_NAME, SET_NAME};

use super::bit_operators::Compound;
use super::row_writes::repeatable;
use super::text_spellings::lists::STRING_AT;
use super::{hints, Parser};

/// No operation reads or replaces one element of a `Vec<Bytes>`.
const BYTES_HELP: &str =
    "a `Vec<Bytes>` gives its elements only to `vec_into_iter`; keep each in a \
                          record, `record Chunk { data: Bytes }`, and read `chunks[index].data`";

/// A bracket literal of the current function whose place may still declare
/// its element type.
struct Literal {
    span: Span,
    /// The element type is known, from the first element or from the place.
    typed: bool,
    /// The declaration to write for the kind of literal the list starts with.
    declare: Option<&'static str>,
    /// What an empty byte-array literal means where a `Vec<T>` is declared.
    /// Built while parsing, so generated names keep their source order.
    empty: Option<Expr>,
}

#[derive(Default)]
pub(super) struct Lists {
    literals: Vec<Literal>,
    /// The element type the enclosing `let` or function result declares.
    expected: Option<Type>,
    /// Maps that the `for` loops around the cursor visit.
    pub(super) traversed: Vec<String>,
    pub(super) open: super::open_lists::OpenLists,
}

impl Lists {
    pub(super) fn with_open(open: super::open_lists::OpenLists) -> Self {
        Self {
            open,
            ..Self::default()
        }
    }
}

/// The element type of `Vec<T>`.
pub(super) fn vec_element(ty: &Type) -> Option<&Type> {
    match ty {
        Type::Named { name, arguments } if name == "Vec" => match arguments.as_slice() {
            [element] => Some(element),
            _ => None,
        },
        _ => None,
    }
}

impl Parser {
    /// Declare what the enclosing place expects; the previous expectation is
    /// returned so the caller can restore it.
    pub(super) fn expect_list_type(&mut self, declared: Option<&Type>) -> Option<Type> {
        let expected = declared.and_then(vec_element).cloned();
        std::mem::replace(&mut self.lists.expected, expected)
    }

    pub(super) fn restore_list_type(&mut self, expected: Option<Type>) {
        self.lists.expected = expected;
    }

    /// A literal whose `[` was consumed.
    pub(super) fn bracket_literal(&mut self, start: Span) -> Result<Expr, Diagnostic> {
        if self.at(&TokenKind::RBracket) {
            return self.empty_literal(start);
        }
        if !self.in_function_body || matches!(self.current().kind, TokenKind::Uint8(_)) {
            return self.byte_array_literal(start);
        }
        let mut items = Vec::new();
        loop {
            let mut item = self.expression(0)?;
            // The declared type of a row, or the type of the row before it.
            let row = match items.last() {
                Some(row) => self.shown_element(std::slice::from_ref(row)),
                None => self.lists.expected.clone(),
            };
            self.empty_list_as(&mut item, row.as_ref())?;
            items.push(item);
            if self.at(&TokenKind::Semicolon) {
                if let (Some(item), true) = (items.pop(), items.is_empty()) {
                    // The declared element of the list that this literal is.
                    let expected = self.lists.expected.clone();
                    return self.repeated_list(start, item, expected);
                }
                return Err(self.error_here("SPX-P106", "expected `]` after list literal"));
            }
            if !self.take(&TokenKind::Comma) || self.at(&TokenKind::RBracket) {
                break;
            }
        }
        if self.at_keyword("for") {
            // `[x * 2 for x in v]`.
            return Err(self
                .error_here("SPX-P106", "expected `]` after list literal")
                .with_help(hints::STAGE_HELP));
        }
        let end = self
            .expect(&TokenKind::RBracket, "`]` after list literal")?
            .span;
        let span = start.merge(end);
        let text = self.are_texts(&items);
        let integer = is_integer_literal(&items[0]);
        let shown = if text || integer {
            None
        } else {
            self.shown_element(&items)
        };
        let typed = text || integer || shown.is_some();
        let declare = match &items[0].kind {
            ExprKind::String(_) => Some("let items: Vec<string> = [\"a\", \"b\"];"),
            ExprKind::Bool(_) => Some("let items: Vec<bool> = [true, false];"),
            ExprKind::Char(_) => Some("let items: Vec<char> = ['a', 'b'];"),
            _ => None,
        };
        let element = if text {
            Type::String
        } else {
            shown.unwrap_or(Type::I64)
        };
        let literal = self.vec_constructor(vec![element], items, span)?;
        self.lists.literals.push(Literal {
            span,
            typed,
            declare,
            empty: None,
        });
        Ok(literal)
    }

    fn empty_literal(&mut self, start: Span) -> Result<Expr, Diagnostic> {
        let returned = self.cursor >= 2
            && matches!(&self.tokens[self.cursor - 2].kind, TokenKind::Ident(word) if word == "return");
        // `None => [],` is the whole value of its arm.
        let arm = self.cursor >= 2 && self.tokens[self.cursor - 2].kind == TokenKind::FatArrow;
        let array = self.byte_array_literal(start)?;
        let expected = if returned {
            self.return_type.as_ref().and_then(vec_element).cloned()
        } else {
            self.lists.expected.clone()
        };
        // Only a literal that ends its place can be the declared value.
        let ends = matches!(
            self.current().kind,
            TokenKind::Semicolon | TokenKind::RBrace
        ) || arm && self.at(&TokenKind::Comma);
        if let Some(element) = expected.filter(|_| ends && self.in_function_body) {
            let empty = match self.roomy_rows(&element, array.span) {
                Some(rows) => rows,
                None => self.vec_constructor(vec![element], Vec::new(), array.span)?,
            };
            self.lists.literals.push(Literal {
                span: array.span,
                typed: true,
                declare: None,
                empty: Some(empty),
            });
        }
        Ok(array)
    }

    /// The value of `name = value;`, which is a list of the type that `name`
    /// was declared with, as after `let`: `row = [];`.
    pub(super) fn assigned_value(&mut self, name: Option<&str>) -> Result<Expr, Diagnostic> {
        let declared = name
            .and_then(|name| self.strings.declared(name, self.cursor))
            .filter(|ty| vec_element(ty).is_some())
            .cloned();
        let Some(declared) = declared else {
            return self.expression(0);
        };
        let outer = self.expect_list_type(Some(&declared));
        let value = self.expression(0);
        self.restore_list_type(outer);
        let mut value = value?;
        self.expect_constructors(&mut value, &declared)?;
        Ok(value)
    }

    /// `value` stands where the source declares a `Vec` of `element`.
    pub(super) fn expect_list(
        &mut self,
        value: &mut Expr,
        element: &Type,
    ) -> Result<(), Diagnostic> {
        // A second parse of the same body records its literals again.
        let mut found = false;
        for literal in &mut self.lists.literals {
            if literal.span == value.span {
                found = true;
                literal.typed = true;
                if let Some(empty) = literal.empty.take() {
                    *value = empty;
                }
            }
        }
        let ExprKind::VecConstructor {
            element: current,
            count,
            value: block,
        } = &mut value.kind
        else {
            return Ok(());
        };
        if !found || current == element {
            return Ok(());
        }
        let clones = *count as usize + 2;
        let paid = crate::ast::vec_constructor::type_backing_bytes(element)
            .and_then(|bytes| bytes.checked_add(std::mem::size_of::<Type>()))
            .and_then(|bytes| bytes.checked_mul(clones))
            .is_some_and(|bytes| self.reserve_constructor_bytes(bytes));
        if !paid {
            return Err(self.error_previous(
                "SPX-P220",
                "list literal expansion exceeds the active source budget",
            ));
        }
        current.clone_from(element);
        let ExprKind::Block { statements, .. } = &mut block.kind else {
            unreachable!("a constructor expands to a block");
        };
        for statement in statements {
            if let Statement::Let { value, .. } = statement {
                if let ExprKind::Call { type_arguments, .. } = &mut value.kind {
                    type_arguments[0].clone_from(element);
                }
            }
        }
        Ok(())
    }

    /// `[1, 2]` where a byte array is declared keeps the byte-array refusal.
    pub(super) fn refuse_list_as_bytes(&self, value: &Expr) -> Result<(), Diagnostic> {
        if !matches!(value.kind, ExprKind::VecConstructor { .. })
            || !self.lists.literals.iter().any(|one| one.span == value.span)
        {
            return Ok(());
        }
        Err(Diagnostic::error(
            "SPX-T262",
            "fixed byte-array elements must be `u8` literals",
            value.span,
        )
        .at_path(&self.path)
        .with_help(hints::ARRAY_LITERAL_HELP))
    }

    /// Every literal of the finished function needs a known element type.
    pub(super) fn settle_lists(&mut self) -> Result<(), Diagnostic> {
        let literals = std::mem::take(&mut self.lists.literals);
        match literals.iter().find(|literal| !literal.typed) {
            Some(literal) => Err(Diagnostic::error(
                "SPX-T262",
                "the element type of this list literal is not declared",
                literal.span,
            )
            .at_path(&self.path)
            .with_help(match literal.declare {
                // The example has the element type the list was written with.
                Some(declare) => format!(
                    "a list is a `Vec` of a declared element type: `{declare}`; a parameter \
                     or result type declares it as well"
                ),
                None => hints::ARRAY_LITERAL_HELP.to_owned(),
            })),
            None => Ok(()),
        }
    }

    /// The element type of a value whose vector type the source spells.
    pub(super) fn list_element(&mut self, value: &Expr) -> Option<Type> {
        match &value.kind {
            ExprKind::Block { .. } => self
                .row_vector_element(value)
                .or_else(|| Self::filled_block_element(value)),
            ExprKind::VecConstructor { element, .. } => Some(element.clone()),
            ExprKind::Var(name) => self.strings.element(name, self.cursor).cloned(),
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } => match type_arguments.as_slice() {
                [element]
                    if name == super::text_spellings::lists::REVERSE
                        || by_name(name).is_some_and(returns_the_vector) =>
                {
                    Some(element.clone())
                }
                // A copied row of `grid`.
                [row] if name == CLONE_AT_NAME => vec_element(row).cloned(),
                [] => self
                    .declared_result(name, "Vec")
                    .as_ref()
                    .and_then(vec_element)
                    .cloned(),
                _ => None,
            },
            _ => None,
        }
    }

    /// The element type of a vector operation that leaves it out, where the
    /// source declares the vector it reads or takes: `vec_len(v)`.
    pub(super) fn vec_call(&mut self, name: &str, type_arguments: &mut Vec<Type>, args: &[Expr]) {
        let typed = match by_name(name) {
            Some(op) => !matches!(op, VecOp::WithCapacity | VecOp::StrAt),
            None => name == crate::vec_field::NAME,
        };
        if !typed || !type_arguments.is_empty() || self.introduces(name) {
            return;
        }
        if let Some(element) = args.first().and_then(|vector| self.list_element(vector)) {
            type_arguments.push(element);
        }
    }

    /// `vec_sort<string>(names)` is the sort of owned texts that
    /// `names.sort();` is: one spelling for every element that sorts.
    pub(super) fn sorted_texts(&mut self, name: &mut String, type_arguments: &[Type]) {
        if name.as_str() == crate::vec_ops::SORT_NAME
            && type_arguments == [Type::String]
            && !self.introduces(name)
        {
            *name = crate::vec_ops::SORT_OWNED_NAME.to_owned();
        }
    }

    /// The declared result of a function of this file when it starts with `ty`.
    pub(super) fn declared_result(&mut self, name: &str, ty: &str) -> Option<Type> {
        let at = self.strings.returns(&self.tokens, name, ty)?;
        let cursor = std::mem::replace(&mut self.cursor, at);
        let result = self.ty().ok();
        self.cursor = cursor;
        result
    }

    /// `name[index]` or `name.field[index]`, a vector of a declared element type.
    pub(super) fn index_read(&mut self, base: &Expr) -> Result<Option<Expr>, Diagnostic> {
        let element = match &base.kind {
            ExprKind::Var(name) => self.strings.element(name, self.cursor).cloned(),
            _ => self.path_element(base),
        };
        let Some(element) = element else {
            return Ok(None);
        };
        if element == Type::Bytes {
            return Err(self
                .error_here("SPX-P106", "an index does not read owned elements")
                .with_help(BYTES_HELP));
        }
        let (index, mut end) = self.bracket_index()?;
        let mut args = vec![base.clone(), index];
        // `grid[row][column]` reads one cell of a declared vector of rows.
        let cell = crate::vec_ops::ast_copy_vec(&element) && self.at(&TokenKind::LBracket);
        if cell {
            let (column, close) = self.bracket_index()?;
            args.push(column);
            end = close;
        }
        let span = base.span.merge(end);
        if !cell {
            if let Some(read) = self.row_vector_read(&element, &args, span)? {
                return Ok(Some(read));
            }
            if let Some(row) = self.whole_row(&element, &args, span) {
                return Ok(Some(row));
            }
        }
        let (name, type_arguments) = match element {
            Type::String if matches!(base.kind, ExprKind::Var(_)) => {
                (string_slot::NAME, Vec::new())
            }
            // A view lends a named vector, so a path gives a copy.
            Type::String => {
                self.strings.text_methods.read(STRING_AT, span);
                (STRING_AT, Vec::new())
            }
            element if cell => (crate::vec_ops::nested::CELL_NAME, vec![element]),
            element => (GET_NAME, vec![element]),
        };
        Ok(Some(Expr {
            kind: ExprKind::Call {
                name: name.to_owned(),
                type_arguments,
                args,
            },
            span,
        }))
    }

    /// `rows[index]` of an element that owns data, once its `]` is read.
    /// `grid[i].len()` and `grid[i].is_empty()` read the length in place, and the
    /// row as a value is a copy, which `fmt` prints. A field is read in place.
    fn whole_row(&mut self, element: &Type, args: &[Expr], span: Span) -> Option<Expr> {
        if *element == Type::String || self.element_owns(element) != Some(true) {
            return None;
        }
        let call = |name: &str, span: Span| Expr {
            kind: ExprKind::Call {
                name: name.to_owned(),
                type_arguments: vec![element.clone()],
                args: args.to_vec(),
            },
            span,
        };
        if self.at(&TokenKind::Dot) {
            let kind = |ahead: usize| {
                self.tokens
                    .get(self.cursor + ahead)
                    .map(|token| &token.kind)
            };
            let empty = match kind(1) {
                Some(TokenKind::Ident(word)) if word == "len" => false,
                Some(TokenKind::Ident(word)) if word == "is_empty" => true,
                _ => return None,
            };
            if !crate::vec_ops::ast_copy_vec(element)
                || self.introduces(ROW_LEN_NAME)
                || (kind(2), kind(3)) != (Some(&TokenKind::LParen), Some(&TokenKind::RParen))
            {
                return None;
            }
            let span = span.merge(self.tokens[self.cursor + 3].span);
            for _ in 0..4 {
                self.bump();
            }
            let length = call(ROW_LEN_NAME, span);
            let zero = Expr {
                kind: ExprKind::Usize(0),
                span,
            };
            return Some(if empty {
                super::lazy_run::pair(length, BinaryOp::Eq, zero)
            } else {
                length
            });
        }
        (!self.introduces(CLONE_AT_NAME)).then(|| call(CLONE_AT_NAME, span))
    }

    /// `[index]`. An unsuffixed literal can only be meant as a `usize`; every
    /// other index keeps its own type and is checked like the call argument.
    pub(super) fn bracket_index(&mut self) -> Result<(Expr, Span), Diagnostic> {
        self.bump();
        let mut index = self.expression(0)?;
        if let ExprKind::Int(value) = index.kind {
            if let Ok(value) = u64::try_from(value) {
                index.kind = ExprKind::Usize(value);
            }
        }
        let end = self.expect(&TokenKind::RBracket, "`]` after index")?.span;
        Ok((index, end))
    }

    /// Whether the statement at the cursor is `name[…] =` or `name[…] op=`, or
    /// the same with one field, which `index_assignment` refuses.
    pub(super) fn at_index_assignment(&self) -> bool {
        self.assigned_index(self.cursor + 1).is_some()
    }

    /// Where the target of the index assignment whose `[` is at `open` goes on
    /// behind its `]`.
    pub(super) fn assigned_index(&self, open: usize) -> Option<usize> {
        let mut depth = 0usize;
        for index in open..self.tokens.len() {
            match self.tokens[index].kind {
                TokenKind::LBracket => depth += 1,
                TokenKind::RBracket if depth == 1 => {
                    let after = |at: usize| self.tokens.get(at).map(|token| &token.kind);
                    let end = match (after(index + 1), after(index + 2)) {
                        (Some(TokenKind::Dot), Some(TokenKind::Ident(_))) => index + 3,
                        _ => index + 1,
                    };
                    let assigns =
                        after(end) == Some(&TokenKind::Eq) || self.compound_operator(end).is_some();
                    return assigns.then_some(index + 1);
                }
                TokenKind::Semicolon | TokenKind::Eof => return None,
                _ if depth == 0 => return None,
                TokenKind::RBracket => depth -= 1,
                _ => {}
            }
        }
        None
    }

    /// `name[index] = value;` is `name = vec_set<T>(name, index, value);`.
    pub(super) fn index_assignment(
        &mut self,
        name: String,
        name_span: Span,
    ) -> Result<Statement, Diagnostic> {
        let Some(element) = self.strings.element(&name, self.cursor).cloned() else {
            return Err(self
                .error_here(
                    "SPX-P106",
                    "index assignment requires a list whose element type is declared",
                )
                .with_help(hints::INDEX_HELP));
        };
        if matches!(element, Type::String | Type::Bytes) {
            let help = if element == Type::String {
                format!("write `{name} = vec_replace<string>({name}, index, value);`")
            } else {
                BYTES_HELP.to_owned()
            };
            return Err(self
                .error_here(
                    "SPX-P106",
                    "index assignment does not replace owned elements",
                )
                .with_help(help));
        }
        let (index, close) = self.bracket_index()?;
        if self.at(&TokenKind::Dot) {
            return Err(self.row_field_assignment(&name, &element));
        }
        // `v[i] += x` is `v[i] = v[i] + x`, so the index is read twice.
        let compound = self.compound_operator(self.cursor);
        if compound.is_some() {
            if !super::casts::is_scalar(&element) || !repeatable(&index) {
                return Err(self
                    .error_here(
                        "SPX-P106",
                        "compound assignment takes a scalar element and an index of names and numbers",
                    )
                    .with_help(format!(
                        "bind the index first: `let at = …; {name}[at] = {name}[at] + value;`"
                    )));
            }
            self.bump();
            self.bump();
        } else {
            self.expect(&TokenKind::Eq, "`=` in assignment")?;
        }
        let mut value = self.expression(0)?;
        if let Some(op) = compound {
            let list = Expr {
                kind: ExprKind::Var(name.clone()),
                span: name_span,
            };
            let read = Expr {
                kind: ExprKind::Call {
                    name: GET_NAME.to_owned(),
                    type_arguments: vec![element.clone()],
                    args: vec![list, index.clone()],
                },
                span: name_span.merge(close),
            };
            value = match op {
                Compound::Plain(op) => self.operation(read, op, value),
                Compound::Bit(op) => self.bit_operation(read, op, value)?,
            };
        }
        let end = self.assignment_end()?;
        let span = name_span.merge(end);
        Ok(Statement::Assign {
            value: Expr {
                kind: ExprKind::Call {
                    name: SET_NAME.to_owned(),
                    type_arguments: vec![element],
                    args: vec![
                        Expr {
                            kind: ExprKind::Var(name.clone()),
                            span: name_span,
                        },
                        index,
                        value,
                    ],
                },
                span,
            },
            name,
            name_span,
            field: None,
            span,
        })
    }
}

fn is_integer_literal(value: &Expr) -> bool {
    match &value.kind {
        ExprKind::Int(_) => true,
        ExprKind::Unary {
            op: UnaryOp::Neg,
            value,
        } => matches!(value.kind, ExprKind::Int(_)),
        _ => false,
    }
}

/// Operations whose result is a `Vec` of their one type argument.
fn returns_the_vector(op: VecOp) -> bool {
    matches!(
        op,
        VecOp::WithCapacity
            | VecOp::Push
            | VecOp::ReserveExact
            | VecOp::Set
            | VecOp::Clear
            | VecOp::Pop
            | VecOp::Sort
            | VecOp::Replace
            | VecOp::ReserveOwned
            | VecOp::SortOwned
            | VecOp::SortBy
            | VecOp::UpdateField
    )
}
