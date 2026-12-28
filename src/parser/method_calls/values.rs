//! Methods of numbers, such as `x.abs()` and `a.min(b)`, and the ones that
//! read or order a whole vector: `v.contains(x)`, `v.sum()`, `v.sort();`.

use crate::ast::{BinaryOp, Expr, ExprKind, Span, Statement, Type};
use crate::lexer::TokenKind;
use crate::vec_ops::{CLEAR_NAME, PUSH_NAME, SORT_NAME, SORT_OWNED_NAME};

use super::super::casts::is_scalar;
use super::super::text_spellings::{lists, statistics};
use super::super::{string_plus::Text, Parser};
use super::{call, named};

impl Parser {
    /// A method of an `i64` or `f64` whose type the source shows, as the
    /// function of that type.
    pub(super) fn number_method(
        &mut self,
        receiver: &Expr,
        method: &str,
        args: &[Expr],
        span: Span,
    ) -> Option<Expr> {
        let name = match (method, args.len()) {
            ("abs", 0) => ["i64_abs", "f64_abs"],
            ("min", 1) => ["i64_min", "f64_min"],
            ("max", 1) => ["i64_max", "f64_max"],
            ("clamp", 2) => ["i64_clamp", "f64_clamp"],
            ("pow", 1) => ["i64_pow", "f64_pow"],
            ("powi", 1) => ["", "f64_powi"],
            ("powf", 1) => ["", "f64_pow"],
            ("exp", 0) => ["", "f64_exp"],
            ("ln", 0) => ["", "f64_ln"],
            ("sin", 0) => ["", "f64_sin"],
            ("cos", 0) => ["", "f64_cos"],
            ("tan", 0) => ["", "f64_tan"],
            ("asin", 0) => ["", "f64_asin"],
            ("acos", 0) => ["", "f64_acos"],
            ("atan", 0) => ["", "f64_atan"],
            ("sinh", 0) => ["", "f64_sinh"],
            ("cosh", 0) => ["", "f64_cosh"],
            ("tanh", 0) => ["", "f64_tanh"],
            ("log10", 0) => ["", "f64_log10"],
            ("log2", 0) => ["", "f64_log2"],
            ("to_degrees", 0) => ["", "f64_degrees"],
            ("to_radians", 0) => ["", "f64_radians"],
            ("hypot", 1) => ["", "f64_hypot"],
            ("cbrt", 0) => ["", "f64_cbrt"],
            ("round_to", 1) => ["", "f64_round_to"],
            ("gcd", 1) => ["i64_gcd", ""],
            ("lcm", 1) => ["i64_lcm", ""],
            ("atan2", 1) => ["", "f64_atan2"],
            ("sqrt", 0) => ["", "f64_sqrt"],
            ("floor", 0) => ["", "f64_floor"],
            ("ceil", 0) => ["", "f64_ceil"],
            ("trunc", 0) => ["", "f64_trunc"],
            _ => return None,
        };
        let name = match self.scalar_type(receiver)? {
            Type::I64 => name[0],
            Type::F64 => name[1],
            _ => return None,
        };
        // An `f64` to an `i64` power is `powi`, which the refusal names.
        let whole = method == "pow" && name == "f64_pow";
        if name.is_empty() || whole && self.scalar_type(&args[0]) == Some(Type::I64) {
            return None;
        }
        // A compiler-owned name is no provided function, and brings none in.
        self.strings.text_methods.read(name, span);
        let mut values = vec![receiver.clone()];
        values.extend_from_slice(args);
        Some(call(name, Vec::new(), values, span))
    }

    /// `contains`, `index_of`, `sum`, `reverse`, `clone` and the methods of
    /// `statistics`, such as `mean`, of a named vector whose
    /// element type the source spells. `v.reverse();` stays refused: only a
    /// compiler-owned function gives a vector back to its name.
    pub(super) fn list_method(
        &mut self,
        receiver: &Expr,
        method: &str,
        args: &[Expr],
        span: Span,
    ) -> Option<Expr> {
        if !named(receiver)
            || !matches!(
                (method, args.len()),
                ("contains" | "index_of" | "quantile", 1)
                    | ("sum" | "reverse" | "clone" | "mean" | "median", 0)
                    | ("variance" | "stddev" | "min" | "max", 0)
            )
        {
            return None;
        }
        let element = self.list_element(receiver)?;
        let mut types = Vec::new();
        let name = match method {
            "contains" | "index_of" => lists::index_of(&element)?,
            "sum" => lists::sum(&element)?,
            "clone" => lists::copied(&element)?,
            _ if method != "reverse" => statistics::named(method, args.len(), &element)?,
            _ if self.is_whole_statement() => return None,
            _ if element == Type::String => lists::REVERSE_STRING,
            _ if is_scalar(&element) => {
                types.push(element);
                lists::REVERSE
            }
            _ => return None,
        };
        self.strings.text_methods.read(name, span);
        let mut values = vec![receiver.clone()];
        values.extend_from_slice(args);
        let found = call(name, types, values, span);
        if method != "contains" {
            return Some(found);
        }
        let zero = Expr {
            kind: ExprKind::Int(0),
            span,
        };
        Some(Expr {
            kind: ExprKind::Binary {
                op: BinaryOp::Ge,
                left: Box::new(found),
                right: Box::new(zero),
            },
            span,
        })
    }

    /// The kind of the token `back` before the current one.
    fn before(&self, back: usize) -> Option<&TokenKind> {
        let at = self.cursor.checked_sub(back)?;
        self.tokens.get(at).map(|token| &token.kind)
    }

    /// Whether the call `name.method()` that ends here is a statement.
    fn is_whole_statement(&self) -> bool {
        self.at(&TokenKind::Semicolon)
            && matches!(
                self.before(6),
                Some(TokenKind::Semicolon | TokenKind::LBrace | TokenKind::RBrace)
            )
    }

    /// Whether the call `name.method()` that ends here is all that a `for`
    /// visits.
    pub(super) fn is_visited(&self, receiver: &Expr) -> bool {
        named(receiver)
            && self.at(&TokenKind::LBrace)
            && matches!(self.before(6), Some(TokenKind::Ident(word)) if word == "in")
    }

    /// The statements `name.push(value);` as `name = vec_push<T>(name, value);`,
    /// after a reserve when the vector is full (`growing_push`),
    /// `name.pop();` as `name = vec_pop<T>(name);`, `name.clear();` as
    /// `name = vec_clear<T>(name);`, `name.sort_by("key:asc");` as
    /// `name = vec_sort_by<T>(name, "key:asc");`
    /// and `name.sort();` as `name = vec_sort<T>(name);`, for texts
    /// `vec_sort_owned<string>`. `text.push(c);` and `text.push_str(more);` are
    /// `text += c;` and `text += more;`. Any other value, and any other receiver, is
    /// returned unchanged.
    pub(in crate::parser) fn push_statement(
        &mut self,
        value: Expr,
        end: Span,
    ) -> Result<Statement, Expr> {
        let ExprKind::MethodCall {
            receiver,
            method,
            type_arguments,
            args,
            ..
        } = &value.kind
        else {
            return Err(value);
        };
        let (ExprKind::Var(name), []) = (&receiver.kind, type_arguments.as_slice()) else {
            return Err(value);
        };
        if !matches!(
            (method.as_str(), args.len()),
            ("push" | "push_str" | "sort_by", 1) | ("sort" | "pop" | "clear", 0)
        ) {
            return Err(value);
        }
        if let ("push" | "push_str", [more]) = (method.as_str(), args.as_slice()) {
            if self.certain_text(receiver) == Some(Text::Owned) {
                let one = self.scalar_type(more) == Some(Type::Char);
                if one != (method == "push") {
                    return Err(value);
                }
                let joined = self.operation((**receiver).clone(), BinaryOp::Add, more.clone());
                return Ok(Statement::Assign {
                    name: name.clone(),
                    name_span: receiver.span,
                    field: None,
                    value: joined,
                    span: value.span.merge(end),
                });
            }
        }
        let Some(element) = self.list_element(receiver) else {
            return Err(value);
        };
        let function = match method.as_str() {
            "push" => PUSH_NAME,
            "pop" if element == Type::Bytes => return Err(value),
            "pop" => crate::vec_ops::pop::NAME,
            "clear" => CLEAR_NAME,
            "sort_by" => {
                let row = matches!(&element, Type::Named { arguments, .. } if arguments.is_empty());
                // Any other key keeps its refusal, which names the form.
                let literal = matches!(args[0].kind, ExprKind::String(_));
                if !row || !literal {
                    return Err(value);
                }
                crate::vec_ops::sort_keys::NAME
            }
            "push_str" => return Err(value),
            _ if element == Type::String => SORT_OWNED_NAME,
            _ if is_scalar(&element) => SORT_NAME,
            _ => return Err(value),
        };
        let mut values = vec![(**receiver).clone()];
        values.extend_from_slice(args);
        // `rows.sort_by("n")` sorts upwards, as `"n:asc"` does.
        if let (true, Some(ExprKind::String(keys))) = (
            function == crate::vec_ops::sort_keys::NAME,
            values.get_mut(1).map(|keys| &mut keys.kind),
        ) {
            let one = |key: &str| {
                let up = !key.is_empty() && !key.contains(':');
                format!("{key}{}", if up { ":asc" } else { "" })
            };
            *keys = keys.split(',').map(one).collect::<Vec<_>>().join(",");
        }
        // `rows.push([]);` adds an empty row.
        if let ("push", Some(row)) = (method.as_str(), values.get_mut(1)) {
            if self.empty_list_as(row, Some(&element)).is_err() {
                return Err(value);
            }
        }
        let prefix = if method == "push" {
            self.stage_collection_reads(name, &mut values[1..], std::slice::from_ref(&element))
        } else {
            Vec::new()
        };
        let assign = Statement::Assign {
            name: name.clone(),
            name_span: receiver.span,
            field: None,
            value: call(function, vec![element.clone()], values, value.span),
            span: value.span.merge(end),
        };
        // A push makes room first where the vector has a reserve (#3020).
        let reserve = self
            .reserve_of(&element)
            .filter(|_| method == "push" && self.is_mutable_local(name))
            .filter(|_| self.room_is_open(name, &element));
        let update = match reserve {
            Some(reserve) => self.growing_push(name, receiver, &element, reserve, assign),
            None => assign,
        };
        Ok(self.staged_update(prefix, update, value.span.merge(end)))
    }
}
