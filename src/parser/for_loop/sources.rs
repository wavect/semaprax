//! The loop headers of other languages with one plain meaning, read from their
//! tokens before the values parse as an expression
//! (`docs/RANGE-FOR-V1.md`, other headers).
//!
//! ```text
//! for x in v.iter()                       for x in v
//! for x in string_lines(t)                let _v: Vec<string> = string_lines(t); for x in _v
//! for (i, x) in t.split(",").enumerate()  let _v: Vec<string> = string_split(t, ","); … in _v.enumerate()
//! for (i, x) in v.enumerate()             let mut c = 0usize; let n = vec_len<T>(v);
//!                                         while c < n { let i = c; let x = v[c]; c = c + 1usize; … }
//! for x in v.rev()                        let mut c = vec_len<T>(v);
//!                                         while c > 0usize { c = c - 1usize; let x = v[c]; … }
//! for i in (a..b).rev()                   let n = a; let mut c = b;
//!                                         while c > n { c = c - 1; let i = c; … }
//! for i in (a..b).step_by(3)              let mut c = a; let n = b;
//!                                         while c < n { let i = c; c = c + 3; … }
//! ```
//!
//! `for (i, x) in v.iter().enumerate()`, `for i, x in enumerate(v)`,
//! `reversed(v)` and `range(a, b, step)` are further spellings of these. The
//! counter moves before the body, as in a plain range, so `continue` cannot skip
//! the step. A step that would leave the type ends the loop instead.

use crate::ast::{BinaryOp, Expr, ExprKind, LetSyntax, Span, Statement, Type, UnaryOp};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::super::casts::is_scalar;
use super::super::Parser;
use super::binary;

/// One item name of a `for` header.
pub(super) type Item = (String, Span);

const RANGE_HELP: &str = "write `for i in (a..b).rev() { … }` to count down, `for i in \
                          (a..b).step_by(2) { … }` or `for i in range(a, b, 2) { … }` with a \
                          literal step, or `let mut i = a; while i < b { i = i + step; … }`";

/// How a range visits its values.
#[derive(Clone, Copy, Eq, PartialEq)]
pub(super) enum Step {
    /// The last value first.
    Down,
    /// From the first value on, a multiple of this literal away from it.
    By(i64),
}

/// What the header visits.
pub(super) enum Source {
    /// The loop is parsed.
    Loop,
    /// `v.iter()`: the ordinary traversal of this name.
    Name(Expr),
    /// Another source, still to be read.
    Other,
}

/// A name with the methods called on it, without `iter`.
struct Chain {
    name: Expr,
    methods: Vec<String>,
    /// The token after it.
    end: usize,
}

impl Parser {
    fn token(&self, at: usize) -> Option<&TokenKind> {
        self.tokens.get(at).map(|token| &token.kind)
    }

    fn name_at(&self, at: usize) -> Option<&str> {
        match self.token(at) {
            Some(TokenKind::Ident(word)) => Some(word),
            _ => None,
        }
    }

    /// `v.iter().enumerate()`, `enumerate(v)` and `reversed(v)` at `at`.
    fn chain(&self, at: usize) -> Option<Chain> {
        let word = self.name_at(at)?;
        let mut chain = if matches!(word, "enumerate" | "reversed")
            && self.token(at + 1) == Some(&TokenKind::LParen)
        {
            let mut inner = self.chain(at + 2)?;
            if self.introduces(word) || self.token(inner.end) != Some(&TokenKind::RParen) {
                return None;
            }
            inner.methods.push(word.to_owned());
            inner.end += 1;
            inner
        } else {
            Chain {
                name: Expr {
                    kind: ExprKind::Var(word.to_owned()),
                    span: self.tokens[at].span,
                },
                methods: Vec::new(),
                end: at + 1,
            }
        };
        while self.token(chain.end) == Some(&TokenKind::Dot)
            && self.token(chain.end + 2) == Some(&TokenKind::LParen)
            && self.token(chain.end + 3) == Some(&TokenKind::RParen)
        {
            let method = self.name_at(chain.end + 1)?;
            if method != "iter" {
                chain.methods.push(method.to_owned());
            }
            chain.end += 4;
        }
        Some(chain)
    }

    /// The vector or map type of a value that a loop may bind: a call, a list
    /// literal, a block that ends in one, or an `if` whose branches both do. A
    /// name is none of these: binding it would take it from its owner.
    fn computed_type(&mut self, value: &Expr) -> Option<Type> {
        match &value.kind {
            ExprKind::Call { .. } | ExprKind::VecConstructor { .. } => {
                let vector = self.list_element(value).map(|element| Type::Named {
                    name: "Vec".to_owned(),
                    arguments: vec![element],
                });
                vector.or_else(|| self.map_type(value))
            }
            ExprKind::Block { tail, .. } => match self.row_vector_element(value) {
                Some(element) => Some(Type::Named {
                    name: "Vec".to_owned(),
                    arguments: vec![element],
                }),
                None => self.computed_type(tail),
            },
            ExprKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                let ty = self.computed_type(then_branch)?;
                (self.computed_type(else_branch)? == ty).then_some(ty)
            }
            _ => None,
        }
    }

    /// The loop over a call with one of the methods of a named source, such as
    /// `text.split(",").enumerate()` or `reversed(primes())`, with the cursor
    /// behind it. `None` leaves `values` to the caller.
    pub(super) fn computed_source(
        &mut self,
        statements: &mut Vec<Statement>,
        start: Span,
        items: &[Item],
        values: &Expr,
    ) -> Result<Option<Source>, Diagnostic> {
        let mut source = values;
        let mut methods = Vec::new();
        loop {
            source = match &source.kind {
                ExprKind::MethodCall {
                    receiver,
                    method,
                    args,
                    ..
                } if args.is_empty() => {
                    if method != "iter" {
                        methods.insert(0, method.as_str());
                    }
                    receiver.as_ref()
                }
                ExprKind::Call { name, args, .. }
                    if matches!(name.as_str(), "enumerate" | "reversed")
                        && args.len() == 1
                        && !self.introduces(name) =>
                {
                    methods.insert(0, name.as_str());
                    &args[0]
                }
                _ => break,
            };
        }
        if std::ptr::eq(source, values) || !self.at(&TokenKind::LBrace) {
            return Ok(None);
        }
        if matches!(source.kind, ExprKind::Project { .. }) {
            return self
                .visited(statements, start, items, source.clone(), &methods)
                .map(Some);
        }
        if self.computed_type(source).is_none() {
            return Ok(None);
        }
        let name = self.named_source(statements, source.clone());
        self.visited(statements, start, items, name, &methods)
            .map(Some)
    }

    /// A call, a list literal, or a block or an `if` that ends in them, as the
    /// name of its vector or map, bound in `statements`, where the source
    /// declares that type. A loop reads its source in place, so the value needs
    /// a name that outlives it.
    pub(in crate::parser) fn named_source(
        &mut self,
        statements: &mut Vec<Statement>,
        values: Expr,
    ) -> Expr {
        let Some(ty) = self.computed_type(&values) else {
            return values;
        };
        let name = self.bind(values, statements);
        if let (Some(Statement::Let { name, declared, .. }), ty) = (statements.last_mut(), ty) {
            // The value may end with a block, whose `}` closes nothing for the name:
            // it counts in the loop body that follows as well.
            let closing = |at| self.strings.closing(at);
            let until = closing(self.cursor).max(closing(self.cursor - 1));
            self.strings.learn(name, self.cursor, until, ty.clone());
            *declared = Some(ty);
        }
        name
    }

    /// The whole loop when its header is one of these forms, with the cursor
    /// after `in`. [`Source::Other`] leaves the cursor there.
    pub(super) fn foreign_source(
        &mut self,
        statements: &mut Vec<Statement>,
        start: Span,
        items: &[Item],
    ) -> Result<Source, Diagnostic> {
        if let [item] = items {
            if self.at_ranged_call() {
                return self.ranged(statements, start, item).map(|()| Source::Loop);
            }
        }
        let Some(chain) = self.chain(self.cursor) else {
            return Ok(Source::Other);
        };
        if self.token(chain.end) != Some(&TokenKind::LBrace) || chain.end == self.cursor + 1 {
            return Ok(Source::Other);
        }
        let methods: Vec<&str> = chain.methods.iter().map(String::as_str).collect();
        let begin = std::mem::replace(&mut self.cursor, chain.end);
        let source = self.visited(statements, start, items, chain.name, &methods)?;
        if matches!(source, Source::Other) {
            self.cursor = begin;
        }
        Ok(source)
    }

    /// The loop over the vector or map `list` with these `methods`, with the
    /// cursor at the `{` of its body.
    fn visited(
        &mut self,
        statements: &mut Vec<Statement>,
        start: Span,
        items: &[Item],
        list: Expr,
        methods: &[&str],
    ) -> Result<Source, Diagnostic> {
        if let Some(map) = self.traversed_map(&list) {
            let skipped = ("_".to_owned(), start);
            let visited = match (items, methods) {
                ([key], ["keys"]) => vec![key.clone()],
                ([value], ["values"]) => vec![skipped, value.clone()],
                ([key, value], [] | ["items" | "entries"]) => vec![key.clone(), value.clone()],
                _ => return Ok(Source::Other),
            };
            return self
                .map_for(statements, start, &visited, map, &list)
                .map(|()| Source::Loop);
        }
        let field = matches!(list.kind, ExprKind::Project { .. });
        let element = if field {
            self.read_field_element(&list)
        } else {
            self.list_element(&list)
        };
        let Some(element) = element else {
            return Ok(Source::Other);
        };
        // The loop that lends rows takes a name, so those of a field are read.
        let read = field
            || element == Type::String
            || is_scalar(&element)
            || self.is_type_parameter(&element)
            || self.copies_rows(&element);
        match (items, methods) {
            ([_], []) => Ok(Source::Name(list)),
            ([index, item], ["enumerate"]) if read => self
                .indexed(statements, start, Some(index), item, &list, element)
                .map(|()| Source::Loop),
            // Rows are lent, with their position, by a form of their own.
            ([index, item], ["enumerate"]) if matches!(&element, Type::Named { arguments, .. } if arguments.is_empty()) =>
            {
                let texts = self.lent_texts(&item.0, &list);
                let views = texts.iter().map(|view| (view.as_str(), &Type::Str));
                let row = (item.0.as_str(), &element);
                let position = [(index.0.as_str(), &Type::Usize), row].into_iter();
                self.declare_parameters(position.chain(views));
                let body = self.loop_body("`for` body")?;
                let span = start.merge(body.span);
                let traversal = Statement::ForBorrow {
                    item: item.0.clone(),
                    item_span: item.1,
                    index: Some(crate::ast::TraversalIndex {
                        name: index.0.clone(),
                        span: index.1,
                    }),
                    values: Box::new(list),
                    body: Box::new(body),
                    span,
                };
                let traversal = self.with_row_vectors(traversal);
                statements.push(self.with_row_copies(traversal));
                Ok(Source::Loop)
            }
            ([item], ["rev" | "reversed"]) if read => self
                .indexed(statements, start, None, item, &list, element)
                .map(|()| Source::Loop),
            _ => Ok(Source::Other),
        }
    }

    /// Whether a loop over a vector of `element` copies each row: a vector, or a
    /// variant, which its body matches on as a whole.
    pub(super) fn copies_rows(&self, element: &Type) -> bool {
        if matches!(element, Type::Named { name, arguments }
            if arguments.is_empty() && self.declares_variant(name))
        {
            return true;
        }
        crate::vec_ops::ast_copy_vec(element) && !self.introduces(crate::vec_ops::CLONE_AT_NAME)
    }

    /// Whether `ty` is a type parameter of the function being parsed.
    pub(super) fn is_type_parameter(&self, ty: &Type) -> bool {
        matches!(ty, Type::Named { name, arguments }
            if arguments.is_empty() && self.type_names.contains(name))
    }

    /// `for (a, b) in pairs { … }` over the vector of tuples `list`, with the
    /// cursor at the `{` of its body: each row is lent, and the names are its
    /// fields, a text as a `str`.
    pub(super) fn tuple_rows(
        &mut self,
        statements: &mut Vec<Statement>,
        start: Span,
        items: &[Item],
        list: &Expr,
    ) -> Result<bool, Diagnostic> {
        if !matches!(list.kind, ExprKind::Var(_)) {
            return Ok(false);
        }
        let Some(Type::Named { name, arguments }) = self.list_element(list) else {
            return Ok(false);
        };
        let parts = super::super::tuples::parts(&name).filter(|_| arguments.is_empty());
        let Some(parts) = parts.filter(|parts| parts.len() == items.len()) else {
            return Ok(false);
        };
        let row = self.discard_name();
        let body = self.tuple_row_body(&row, items, &parts)?;
        let span = start.merge(body.span);
        statements.push(Statement::ForBorrow {
            item: row,
            item_span: start,
            index: None,
            values: Box::new(list.clone()),
            body: Box::new(body),
            span,
        });
        Ok(true)
    }

    /// Whether the cursor is at `range(…)`, `reversed(range(…))`, or `(a..b)`
    /// with or without a method.
    fn at_ranged_call(&self) -> bool {
        let call = |at: usize, name: &str| {
            self.name_at(at) == Some(name)
                && self.token(at + 1) == Some(&TokenKind::LParen)
                && !self.introduces(name)
        };
        if call(self.cursor, "range")
            || call(self.cursor, "reversed") && call(self.cursor + 2, "range")
        {
            return true;
        }
        if !self.at(&TokenKind::LParen) {
            return false;
        }
        let mut depth = 0usize;
        for at in self.cursor..self.tokens.len() {
            match self.tokens[at].kind {
                TokenKind::LParen | TokenKind::LBracket | TokenKind::LBrace => depth += 1,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace if depth == 1 => {
                    return false
                }
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace => depth -= 1,
                TokenKind::Dot if depth == 1 && self.token(at + 1) == Some(&TokenKind::Dot) => {
                    return true
                }
                TokenKind::Eof => return false,
                _ => {}
            }
        }
        false
    }

    fn step_refused(&self, span: Span) -> Diagnostic {
        Diagnostic::error(
            "SPX-P106",
            "the step of a range is a literal other than zero, and one method follows it",
            span,
        )
        .at_path(&self.path)
        .with_help(RANGE_HELP)
    }

    /// A step such as `2`, `-1` or `2usize`.
    fn step_literal(&mut self) -> Result<i64, Diagnostic> {
        let value = self.expression(0)?;
        let literal = |value: &Expr| match value.kind {
            ExprKind::Int(step) => Some(step),
            ExprKind::Usize(step) => i64::try_from(step).ok(),
            ExprKind::Int32(step) => Some(step.into()),
            ExprKind::Uint8(step) => Some(step.into()),
            _ => None,
        };
        let step = match &value.kind {
            ExprKind::Unary {
                op: UnaryOp::Neg,
                value,
            } => literal(value).and_then(i64::checked_neg),
            _ => literal(&value),
        };
        step.filter(|step| *step != 0 && *step != i64::MIN)
            .ok_or_else(|| self.step_refused(value.span))
    }

    fn ranged(
        &mut self,
        statements: &mut Vec<Statement>,
        start: Span,
        item: &Item,
    ) -> Result<(), Diagnostic> {
        let opened = self.current().span;
        let reversed = self.at_keyword("reversed");
        if reversed {
            self.bump();
            self.bump();
        }
        let mut step = None;
        let (first, limit, inclusive);
        if self.at_keyword("range") {
            self.bump();
            self.bump();
            inclusive = false;
            let one = self.expression(0)?;
            if self.take(&TokenKind::Comma) {
                first = one;
                limit = self.expression(0)?;
                if self.take(&TokenKind::Comma) {
                    step = Some(Step::By(self.step_literal()?));
                }
            } else {
                first = Expr {
                    kind: ExprKind::Int(0),
                    span: one.span,
                };
                limit = one;
            }
        } else {
            self.bump();
            first = self.expression(0)?;
            self.expect(&TokenKind::Dot, "`..` in a range")?;
            self.expect(&TokenKind::Dot, "`..` in a range")?;
            inclusive = self.take(&TokenKind::Eq);
            limit = self.expression(0)?;
        }
        self.expect(&TokenKind::RParen, "`)` after a range")?;
        if reversed {
            self.expect(&TokenKind::RParen, "`)` after a range")?;
            if step.replace(Step::Down).is_some() {
                return Err(self.step_refused(opened));
            }
        }
        while self.take(&TokenKind::Dot) {
            let (method, span) = self.ident("range method")?;
            self.expect(&TokenKind::LParen, "`(` after a range method")?;
            let next = match method.as_str() {
                "rev" => Step::Down,
                "step_by" => match self.step_literal()? {
                    step if step > 0 => Step::By(step),
                    _ => return Err(self.step_refused(span)),
                },
                _ => return Err(self.step_refused(span)),
            };
            self.expect(&TokenKind::RParen, "`)` after a range method")?;
            if step.replace(next).is_some() {
                return Err(self.step_refused(span));
            }
        }
        let step = step.filter(|step| *step != Step::By(1));
        super::counted(
            self,
            statements,
            start,
            item.clone(),
            (first, limit, inclusive),
            step,
        )
    }

    /// The loop over the positions of `list`: upwards with the position in
    /// `index`, downwards without one.
    pub(super) fn indexed(
        &mut self,
        statements: &mut Vec<Statement>,
        start: Span,
        index: Option<&Item>,
        item: &Item,
        list: &Expr,
        element: Type,
    ) -> Result<(), Diagnostic> {
        let counter = self.discard_name();
        // Only a loop upwards has a limit. A name that no statement gets would be
        // free again in the canonical text and move every later one.
        let limit = index.map(|_| self.discard_name()).unwrap_or_default();
        let text = element == Type::String;
        // A row of a nested vector is a copy that the iteration owns.
        // So is a record that owns data, which only a vector in a field gives here.
        let record = self.record_element(&element) && !self.is_type_parameter(&element);
        let row = crate::vec_ops::ast_copy_vec(&element)
            || record && self.element_owns(&element) == Some(true);
        let shown = if text { Type::Str } else { element.clone() };
        let names = index.map(|index| (index.0.as_str(), &Type::Usize));
        self.declare_parameters(names.into_iter().chain([(item.0.as_str(), &shown)]));
        let body = self.loop_body("`for` body")?;
        self.refuse_changed(&body, list)?;
        let form = Form {
            span: start.merge(body.span),
            at: list.span,
        };
        let call = |name: &str, types: Vec<Type>, args| {
            form.at(ExprKind::Call {
                name: name.to_owned(),
                type_arguments: types,
                args,
            })
        };
        let place = vec![list.clone(), form.var(&counter)];
        // The view of an element lends a vector that a name holds, so the text
        // of a field is copied and the copy is lent.
        let copy = (text && item.0 != "_" && !matches!(list.kind, ExprKind::Var(_)))
            .then(|| self.discard_name());
        let read = if let Some(copy) = &copy {
            call("string_as_str", Vec::new(), vec![form.var(copy)])
        } else if text {
            call(crate::vec_ops::string_slot::NAME, Vec::new(), place.clone())
        } else {
            let name = if row {
                crate::vec_ops::CLONE_AT_NAME
            } else {
                crate::vec_ops::GET_NAME
            };
            call(name, vec![element.clone()], place.clone())
        };
        let copied = copy.map(|copy| {
            let string_at = crate::parser::text_spellings::lists::STRING_AT;
            self.strings.text_methods.read(string_at, list.span);
            form.bind(&copy, list.span, false, call(string_at, Vec::new(), place))
        });
        let length = call(crate::vec_ops::LEN_NAME, vec![element], vec![list.clone()]);
        let one = form.at(ExprKind::Usize(1));
        let zero = form.at(ExprKind::Usize(0));
        let mut read = (item.0 != "_").then(|| form.bind(&item.0, item.1, false, read));
        if let (true, Some(Statement::Let { declared, .. })) = (row || record, &mut read) {
            *declared = Some(shown);
        }
        let mut head = Vec::new();
        let condition = if let Some(index) = index {
            if index.0 != "_" {
                head.push(form.bind(&index.0, index.1, false, form.var(&counter)));
            }
            head.extend(copied);
            head.extend(read);
            head.push(form.assign(&counter, binary(BinaryOp::Add, form.var(&counter), one)));
            statements.push(form.bind(&counter, list.span, true, zero));
            statements.push(form.bind(&limit, list.span, false, length));
            binary(BinaryOp::Lt, form.var(&counter), form.var(&limit))
        } else {
            head.push(form.assign(&counter, binary(BinaryOp::Sub, form.var(&counter), one)));
            head.extend(copied);
            head.extend(read);
            statements.push(form.bind(&counter, list.span, true, length));
            binary(BinaryOp::Gt, form.var(&counter), zero)
        };
        statements.push(form.repeat(condition, head, body));
        Ok(())
    }
}

/// The statements of one loop: `span` covers it, `at` is its source.
pub(super) struct Form {
    pub(super) span: Span,
    pub(super) at: Span,
}

impl Form {
    pub(super) fn at(&self, kind: ExprKind) -> Expr {
        Expr {
            kind,
            span: self.at,
        }
    }

    pub(super) fn var(&self, name: &str) -> Expr {
        self.at(ExprKind::Var(name.to_owned()))
    }

    pub(super) fn bind(
        &self,
        name: &str,
        name_span: Span,
        mutable: bool,
        value: Expr,
    ) -> Statement {
        Statement::Let {
            syntax: LetSyntax::RangeFor,
            name: name.to_owned(),
            name_span,
            mutable,
            declared: None,
            value,
            span: self.span,
        }
    }

    pub(super) fn assign(&self, name: &str, value: Expr) -> Statement {
        Statement::Assign {
            name: name.to_owned(),
            name_span: self.at,
            field: None,
            value,
            span: self.span,
        }
    }

    /// `while condition { head body }`.
    pub(super) fn repeat(
        &self,
        condition: Expr,
        head: Vec<Statement>,
        mut body: Expr,
    ) -> Statement {
        if let ExprKind::Block { statements, .. } = &mut body.kind {
            statements.splice(0..0, head);
        }
        Statement::While {
            condition: Box::new(condition),
            body: Box::new(body),
            span: self.span,
        }
    }

    /// The loop of a range that counts down or by a literal step. `None` when
    /// the step does not fit the type it counts in.
    pub(super) fn stepped(
        &self,
        [counter, bound]: [&str; 2],
        (first, limit): (Expr, Expr),
        item: &Item,
        step: Step,
        ty: &Type,
        body: Expr,
    ) -> Option<Vec<Statement>> {
        let c = || self.var(counter);
        let n = || self.var(bound);
        let current = self.bind(&item.0, item.1, false, c());
        let Step::By(step) = step else {
            let one = self.at(number(ty, 1)?);
            let back = self.assign(counter, binary(BinaryOp::Sub, c(), one));
            let condition = binary(BinaryOp::Gt, c(), n());
            return Some(vec![
                self.bind(bound, self.at, false, first),
                self.bind(counter, self.at, true, limit),
                self.repeat(condition, vec![back, current], body),
            ]);
        };
        let up = step > 0;
        let size = step.checked_abs()?;
        let amount = || Some(self.at(number(ty, size)?));
        let largest = match ty {
            Type::I32 => i64::from(i32::MAX),
            Type::U8 => i64::from(u8::MAX),
            _ => i64::MAX,
        };
        let edge = largest - size;
        let signed = matches!(ty, Type::I64 | Type::I32);
        if !up && !signed {
            return None;
        }
        let (go, compare) = if up {
            (BinaryOp::Add, BinaryOp::Lt)
        } else {
            (BinaryOp::Sub, BinaryOp::Gt)
        };
        let next = binary(go, c(), amount()?);
        // Whether a step from any value below this literal limit stays inside.
        let near = |limit: &Expr| match limit.kind {
            ExprKind::Int(value) => value <= edge,
            ExprKind::Int32(value) => i64::from(value) <= edge,
            ExprKind::Uint8(value) => i64::from(value) <= edge,
            ExprKind::Usize(value) => i64::try_from(value).is_ok_and(|value| value <= edge),
            // Counting down to a literal of zero or more.
            _ => false,
        };
        let safe =
            near(&limit) || !up && matches!(limit.kind, ExprKind::Int(_) | ExprKind::Int32(_));
        let next = if safe {
            next
        } else {
            let past = if !signed {
                binary(BinaryOp::Le, binary(BinaryOp::Sub, n(), c()), amount()?)
            } else if up {
                binary(BinaryOp::Gt, c(), self.at(number(ty, edge)?))
            } else {
                // -edge - 1 is the least value plus the step.
                let least = Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::Neg,
                        value: Box::new(self.at(number(ty, edge.checked_add(1)?)?)),
                    },
                    span: self.at,
                };
                binary(BinaryOp::Lt, c(), least)
            };
            let branch = |tail: Expr| {
                Box::new(Expr {
                    span: tail.span,
                    kind: ExprKind::Block {
                        statements: Vec::new(),
                        tail: Box::new(tail),
                    },
                })
            };
            self.at(ExprKind::If {
                condition: Box::new(past),
                then_branch: branch(n()),
                else_branch: branch(next),
            })
        };
        let advance = self.assign(counter, next);
        let condition = binary(compare, c(), n());
        Some(vec![
            self.bind(counter, self.at, true, first),
            self.bind(bound, self.at, false, limit),
            self.repeat(condition, vec![current, advance], body),
        ])
    }
}

/// The literal `value` of the integer type `ty`.
fn number(ty: &Type, value: i64) -> Option<ExprKind> {
    Some(match ty {
        Type::I32 => ExprKind::Int32(value.try_into().ok()?),
        Type::U8 => ExprKind::Uint8(value.try_into().ok()?),
        Type::Usize => ExprKind::Usize(value.try_into().ok()?),
        _ => ExprKind::Int(value),
    })
}
