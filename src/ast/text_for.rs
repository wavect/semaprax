//! The normal form of `for ch in text { body }`: a `while` over byte offsets.
//!
//! ```text
//! if true {
//!     let _if1 = string_as_str(text);
//!     let _if2 = usize_from_i64(str_len_bytes(_if1));
//!     let mut _if3 = 0usize;
//!     while _if3 < _if2 {
//!         let ch = str_char_at(_if1, _if3);
//!         _if3 = _if3 + if ch < '\u{80}' { 1usize } else { … };
//!         body
//!     }
//! }
//! ```
//!
//! The view is a shared loan of the text, so the ordinary loan rules keep the
//! body from changing it, and the `if true` scope ends the loan with the loop.
//! A name that already is a `str` view needs neither. The offset advances
//! before the body, so `continue` cannot skip the step.
//!
//! The parser builds the generated nodes here, and the formatter rebuilds them
//! to authenticate a loop before it prints the short form.

use super::{BinaryOp, Expr, ExprKind, LetSyntax, Span, Statement};

const VIEW: &str = "string_as_str";

pub(crate) struct TextFor {
    pub item: String,
    pub item_span: Span,
    pub source: Expr,
    /// Binds an owned source that is not a name.
    pub owner: Option<String>,
    /// Binds the view; `None` when the source is a `str` name.
    pub view: Option<String>,
    /// Whether the source is an owned `string`.
    pub owned: bool,
    pub limit: String,
    pub offset: String,
    /// The whole loop.
    pub span: Span,
}

impl TextFor {
    /// The bindings before the `while`.
    pub(crate) fn prologue(&self) -> Vec<Statement> {
        let mut bindings = Vec::with_capacity(4);
        let mut source = self.source.clone();
        if let Some(owner) = &self.owner {
            bindings.push(self.bind(owner, false, source));
            source = self.var(owner);
        }
        if let Some(view) = &self.view {
            if self.owned {
                source = self.call(VIEW, vec![source]);
            }
            bindings.push(self.bind(view, false, source));
        }
        let length = self.call("str_len_bytes", vec![self.text()]);
        let limit = self.call("usize_from_i64", vec![length]);
        bindings.push(self.bind(&self.limit, false, limit));
        bindings.push(self.bind(&self.offset, true, self.at(ExprKind::Usize(0))));
        bindings
    }

    pub(crate) fn condition(&self) -> Expr {
        self.binary(BinaryOp::Lt, self.var(&self.offset), self.var(&self.limit))
    }

    /// The item binding and the step that open the `while` body.
    pub(crate) fn head(&self) -> [Statement; 2] {
        let read = self.call("str_char_at", vec![self.text(), self.var(&self.offset)]);
        let mut item = self.bind(&self.item, false, read);
        if let Statement::Let { name_span, .. } = &mut item {
            *name_span = self.item_span;
        }
        let advance = Statement::Assign {
            name: self.offset.clone(),
            name_span: self.source.span,
            field: None,
            value: self.binary(BinaryOp::Add, self.var(&self.offset), self.width()),
            span: self.span,
        };
        [item, advance]
    }

    /// The UTF-8 length of the scalar bound to the item.
    fn width(&self) -> Expr {
        let bytes = |count| self.at(ExprKind::Usize(count));
        let block = |tail| {
            Box::new(self.at(ExprKind::Block {
                statements: Vec::new(),
                tail: Box::new(tail),
            }))
        };
        [(0x1_0000, 3), (0x800, 2), (0x80, 1)].into_iter().fold(
            bytes(4),
            |wider, (limit, count)| {
                let limit = self.at(ExprKind::Char(limit));
                self.at(ExprKind::If {
                    condition: Box::new(self.binary(BinaryOp::Lt, self.var(&self.item), limit)),
                    then_branch: block(bytes(count)),
                    else_branch: block(wider),
                })
            },
        )
    }

    /// The `str` name every read uses.
    fn text(&self) -> Expr {
        match &self.view {
            Some(view) => self.var(view),
            None => self.source.clone(),
        }
    }

    fn at(&self, kind: ExprKind) -> Expr {
        Expr {
            kind,
            span: self.source.span,
        }
    }

    fn var(&self, name: &str) -> Expr {
        self.at(ExprKind::Var(name.to_owned()))
    }

    fn call(&self, name: &str, args: Vec<Expr>) -> Expr {
        self.at(ExprKind::Call {
            name: name.to_owned(),
            type_arguments: Vec::new(),
            args,
        })
    }

    fn binary(&self, op: BinaryOp, left: Expr, right: Expr) -> Expr {
        self.at(ExprKind::Binary {
            op,
            left: Box::new(left),
            right: Box::new(right),
        })
    }

    fn bind(&self, name: &str, mutable: bool, value: Expr) -> Statement {
        Statement::Let {
            syntax: LetSyntax::RangeFor,
            name: name.to_owned(),
            name_span: self.source.span,
            mutable,
            declared: None,
            value,
            span: self.span,
        }
    }

    /// Rebuild the loop that `bindings`, the `while` condition and the opening
    /// of its body spell. `None` unless every generated node is exactly the
    /// parser's, so a transformed program prints its ordinary statements.
    pub(crate) fn authenticate<'a>(
        bindings: &'a [Statement],
        condition: &Expr,
        head: &[Statement],
    ) -> Option<(Self, &'a Expr)> {
        let minted = |statement: &'a Statement| match statement {
            Statement::Let {
                syntax: LetSyntax::RangeFor,
                name,
                value,
                ..
            } => Some((name.clone(), value)),
            _ => None,
        };
        let (names, [limit, offset]) = bindings.split_last_chunk()?;
        let (limit, length) = minted(limit)?;
        let (offset, _) = minted(offset)?;
        let argument = |value: &'a Expr| match &value.kind {
            ExprKind::Call { args, .. } => args.first(),
            _ => None,
        };
        let (owner, view, candidates) = match names {
            [] => (None, None, vec![(argument(argument(length)?)?, false)]),
            [view] => {
                let (view, value) = minted(view)?;
                // A generated view call shares the span of its name, which an
                // authored `string_as_str(name)` cannot.
                let mut candidates = Vec::with_capacity(2);
                candidates.extend(argument(value).map(|name| (name, true)));
                candidates.push((value, false));
                (None, Some(view), candidates)
            }
            [owner, view] => {
                let (owner, value) = minted(owner)?;
                (Some(owner), Some(minted(view)?.0), vec![(value, true)])
            }
            _ => return None,
        };
        let (
            Statement::Let {
                name: item,
                name_span: item_span,
                span,
                ..
            },
            2,
        ) = (head.first()?, head.len())
        else {
            return None;
        };
        candidates.into_iter().find_map(|(source, owned)| {
            let form = Self {
                item: item.clone(),
                item_span: *item_span,
                source: source.clone(),
                owner: owner.clone(),
                view: view.clone(),
                owned,
                limit: limit.clone(),
                offset: offset.clone(),
                span: *span,
            };
            (form.prologue() == bindings && form.condition() == *condition && form.head() == *head)
                .then_some((form, source))
        })
    }
}
