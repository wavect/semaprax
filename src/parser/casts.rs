//! `value as f64`: parse-level spelling of the checked conversion functions.
//!
//! The function depends on the operand's type, so a cast is accepted where the
//! source certainly spells that type. Every conversion stays checked: a value
//! that does not fit fails and never wraps.

use crate::ast::{BinaryOp, Expr, ExprKind, MatchPattern, Span, Type, UnaryOp};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::{hints, list_syntax::vec_element, Parser};

const SCALARS: [(&str, Type); 8] = [
    ("i64", Type::I64),
    ("i32", Type::I32),
    ("u8", Type::U8),
    ("usize", Type::Usize),
    ("f64", Type::F64),
    ("f32", Type::F32),
    ("char", Type::Char),
    ("bool", Type::Bool),
];

/// The minimum precedence that parses only the operand of a unary operator.
pub(super) const UNARY_OPERAND: u8 = 12;

const COUNTS: [&str; 6] = [
    "string_len",
    "string_len_chars",
    "string_find",
    "string_byte_at",
    "string_compare",
    "str_len_bytes",
];

const SIZES: [&str; 4] = ["vec_len", "byte_len", "map_len", "args_len"];

/// The functions that convert `from` into `to`, applied in order.
fn conversion(from: &Type, to: &Type) -> Option<&'static [&'static str]> {
    Some(match (from, to) {
        (Type::I64, Type::F64) => &["f64_from_i64"],
        (Type::I64, Type::Usize) => &["usize_from_i64"],
        (Type::I64, Type::U8) => &["u8_from_i64"],
        (Type::I64, Type::Char) => &["char_from_i64"],
        (Type::F64, Type::I64) => &["i64_from_f64"],
        (Type::F64, Type::Usize) => &["i64_from_f64", "usize_from_i64"],
        (Type::Usize, Type::I64) => &["i64_from_usize"],
        (Type::Usize, Type::F64) => &["i64_from_usize", "f64_from_i64"],
        (Type::Usize, Type::U8) => &["i64_from_usize", "u8_from_i64"],
        (Type::U8, Type::I64) => &["i64_from_u8"],
        (Type::U8, Type::Usize) => &["usize_from_u8"],
        (Type::U8, Type::Char) => &["char_from_u8"],
        (Type::U8, Type::F64) => &["i64_from_u8", "f64_from_i64"],
        (Type::Char, Type::I64) => &["i64_from_char"],
        (Type::Char, Type::U8) => &["i64_from_char", "u8_from_i64"],
        (Type::Char, Type::Usize) => &["i64_from_char", "usize_from_i64"],
        (Type::I32, Type::I64) => &["i64_from_i32"],
        (Type::I32, Type::F64) => &["i64_from_i32", "f64_from_i64"],
        (Type::I32, Type::Usize) => &["i64_from_i32", "usize_from_i64"],
        _ => return None,
    })
}

/// The scalar result of a compiler function outside [`SIZES`] and [`COUNTS`]
/// whose name does not start with it; some take it from their type arguments.
fn compiler_result(name: &str, type_arguments: &[Type]) -> Option<Type> {
    let ty = match name {
        "vec_capacity" | "vec_row_len" | "set_len" | "stdout_write" | "stderr_write"
        | "stdout_append" | "stderr_append" => Type::Usize,
        "str_char_at" => Type::Char,
        "vec_cell" => vec_element(type_arguments.first()?)?.clone(),
        "box_get" => type_arguments.first()?.clone(),
        "map_get_or" | "map_value_at" => match type_arguments {
            [] => Type::I64,
            [_, value] => value.clone(),
            _ => return None,
        },
        _ => return None,
    };
    is_scalar(&ty).then_some(ty)
}

/// `value` of the type `from` as `to`, where there is a conversion.
pub(super) fn converted(mut value: Expr, from: &Type, to: &Type, span: Span) -> Option<Expr> {
    if from == to {
        value.span = span;
        return Some(value);
    }
    for function in conversion(from, to)? {
        value = Expr {
            span,
            kind: ExprKind::Call {
                name: (*function).to_owned(),
                type_arguments: Vec::new(),
                args: vec![value],
            },
        };
    }
    Some(value)
}

pub(super) fn is_scalar(ty: &Type) -> bool {
    SCALARS.iter().any(|(_, scalar)| scalar == ty)
}

pub(super) fn scalar_word(word: &str) -> Option<Type> {
    SCALARS
        .iter()
        .find(|(name, _)| *name == word)
        .map(|(_, ty)| ty.clone())
}

pub(super) fn spelled(ty: &Type) -> &'static str {
    SCALARS
        .iter()
        .find(|(_, scalar)| scalar == ty)
        .map_or("this type", |(name, _)| name)
}

/// The key of a name whose type only `noted_scalar` reads. No name of a file
/// has a space.
pub(super) fn noted(name: &str) -> String {
    format!("as {name}")
}

/// The payload of `list[i]` in a `Vec<Option<T>>`.
fn row_payload(value: &Expr) -> Option<Type> {
    match &value.kind {
        // A block that named the index before the call.
        ExprKind::Block { tail, .. } => row_payload(tail),
        ExprKind::Call {
            name,
            type_arguments,
            ..
        } if name == crate::vec_ops::GET_NAME => match type_arguments.as_slice() {
            [Type::Named { name, arguments }] if name == "Option" => arguments.first().cloned(),
            _ => None,
        },
        _ => None,
    }
}

impl Parser {
    /// Any `as Type` after `value`. It binds tighter than every binary operator
    /// and looser than a unary one.
    pub(super) fn casts(&mut self, mut value: Expr) -> Result<Expr, Diagnostic> {
        while self.at_keyword("as") {
            self.raise(1)?;
            self.bump();
            let (word, span) = self.ident("type after `as`")?;
            let refuse = |message: String, help: &str| {
                Err(Diagnostic::error("SPX-P106", message, span)
                    .at_path(&self.path)
                    .with_help(help))
            };
            let Some(to) = scalar_word(&word) else {
                return refuse(
                    format!("`as {word}` is not a numeric conversion"),
                    hints::CAST_HELP,
                );
            };
            let known = self
                .scalar_type(&value)
                .or_else(|| self.noted_scalar(&value));
            let Some(from) = known else {
                // A text has two lengths, and `len` is the name of neither.
                if let ExprKind::MethodCall {
                    receiver, method, ..
                } = &value.kind
                {
                    if method == "len" && self.certain_text(receiver).is_some() {
                        return refuse(
                            "strings have no method `len`".to_owned(),
                            "`string_len(s)` counts UTF-8 bytes and `string_len_chars(s)` counts \
                             characters, each as an `i64`: write the one you mean",
                        );
                    }
                }
                return refuse(
                    format!("the type converted by `as {word}` is not declared here"),
                    "bind the value first with its type: `let n: i64 = …;` then `n as f64`",
                );
            };
            if from == to {
                value.span = value.span.merge(span);
                continue;
            }
            let Some(functions) = conversion(&from, &to) else {
                return refuse(
                    format!(
                        "there is no conversion from `{}` to `{word}`",
                        spelled(&from)
                    ),
                    if spelled(&from) == "char" {
                        hints::CHAR_CAST_HELP
                    } else {
                        hints::CAST_HELP
                    },
                );
            };
            for function in functions {
                value = Expr {
                    span: value.span.merge(span),
                    kind: ExprKind::Call {
                        name: (*function).to_owned(),
                        type_arguments: Vec::new(),
                        args: vec![value],
                    },
                };
            }
        }
        Ok(value)
    }

    /// The scalar type `value` certainly has, from what the source spells.
    pub(super) fn scalar_type(&self, value: &Expr) -> Option<Type> {
        if let Some(ty) = super::map_syntax::read_type(value) {
            return Some(ty.clone()).filter(|ty| *ty != Type::String);
        }
        if let Some((_, element)) = super::method_calls::taken::taken(value) {
            return Some(element.clone()).filter(is_scalar);
        }
        Some(match &value.kind {
            ExprKind::Int(_) => Type::I64,
            ExprKind::Int32(_) => Type::I32,
            ExprKind::Uint32(_) => Type::U32,
            ExprKind::Uint8(_) => Type::U8,
            ExprKind::Usize(_) => Type::Usize,
            ExprKind::Float64(_) => Type::F64,
            ExprKind::Float32(_) => Type::F32,
            ExprKind::Char(_) => Type::Char,
            ExprKind::Bool(_) => Type::Bool,
            ExprKind::Unary {
                op: UnaryOp::Neg,
                value,
            } => return self.scalar_type(value),
            ExprKind::Binary {
                op: BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem,
                left,
                right,
            } => return self.scalar_type(left).or_else(|| self.scalar_type(right)),
            ExprKind::Var(name) => {
                let declared = self.strings.declared(name, self.cursor)?;
                return is_scalar(declared).then(|| declared.clone());
            }
            // An element of a tuple whose type the source shows.
            ExprKind::Project { .. } => return scalar_word(&self.certain_type(value)?),
            ExprKind::Call {
                name,
                type_arguments,
                args,
                ..
            } => {
                if let Some(ty) = self.row_field_type(value) {
                    return is_scalar(&ty).then_some(ty);
                }
                return self.scalar_result(name, type_arguments).or_else(|| {
                    // `pick(2.5, 1.5, true)` is what its first `T` argument is.
                    let (at, listed) = type_arguments
                        .is_empty()
                        .then(|| self.strings.generic_result_argument(&self.tokens, name))
                        .flatten()?;
                    let argument = args.get(at)?;
                    if listed {
                        return self.listed_scalar(argument);
                    }
                    self.scalar_type(argument)
                });
            }
            _ => return None,
        })
    }

    /// The scalar elements of a list that the source shows: `largest([1.5])`.
    fn listed_scalar(&self, list: &Expr) -> Option<Type> {
        let element = match &list.kind {
            ExprKind::VecConstructor { element, .. } => element,
            ExprKind::Var(name) => self.strings.element(name, self.cursor)?,
            _ => return None,
        };
        is_scalar(element).then(|| element.clone())
    }

    /// The scalar type of a value that a pattern or the arms of a `match` or an
    /// `if` show. Only `as`, `println` and `string_format` ask: they were
    /// refused for such a value, and every other reading keeps the text it had.
    pub(super) fn noted_scalar(&self, value: &Expr) -> Option<Type> {
        let known = |value: &Expr| self.scalar_type(value).or_else(|| self.noted_scalar(value));
        match &value.kind {
            ExprKind::Var(name) => (self.strings.noted(name, self.cursor))
                .filter(|ty| is_scalar(ty))
                .cloned(),
            ExprKind::Unary {
                op: UnaryOp::Neg,
                value,
            } => known(value),
            ExprKind::Binary {
                op: BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem,
                left,
                right,
            } => known(left).or_else(|| known(right)),
            ExprKind::Block { tail, .. } => known(tail),
            ExprKind::If {
                then_branch,
                else_branch,
                ..
            } => known(then_branch).or_else(|| known(else_branch)),
            ExprKind::Match { arms, .. } => arms.iter().find_map(|arm| known(&arm.value)),
            // `solve(a).rcond`, also of a function in another file (#4078).
            ExprKind::Project { base, field, .. } => {
                let record = self.printed_record(base)?;
                self.record_field(&record, field).filter(is_scalar)
            }
            ExprKind::Call {
                name,
                type_arguments,
                ..
            } if type_arguments.is_empty() => {
                self.strings.imported.result(name).and_then(scalar_word)
            }
            _ => None,
        }
    }

    /// Whether `value` is a name that a pattern binds to the `string` of an
    /// `Option` or a `Result` that this body owns. Only `println` asks.
    pub(super) fn noted_text(&self, value: &Expr) -> bool {
        matches!(&value.kind, ExprKind::Var(name)
            if self.strings.noted(name, self.cursor) == Some(&Type::String))
    }

    /// What hides the type noted for an outer `name` from a new one whose type
    /// the source does not show: no reader of notes takes a `str`.
    pub(super) fn hidden_note(&self, name: &str) -> Option<Type> {
        let noted = self.strings.noted(name, self.cursor);
        noted.map(|_| Type::Str)
    }

    /// The scalar or the `string` that a case of `Option` or `Result` in
    /// `pattern` binds, and the name it is noted under.
    pub(super) fn noted_payload(
        &mut self,
        pattern: &MatchPattern,
        scrutinee: &Expr,
    ) -> Option<(String, Type)> {
        let known = self.known_payload(pattern, scrutinee);
        if known.is_some() {
            return known;
        }
        let MatchPattern::Variant { fields, .. } = pattern else {
            return None;
        };
        let [field] = fields.as_slice() else {
            return None;
        };
        let hidden = self.hidden_note(&field.binding)?;
        Some((noted(&field.binding), hidden))
    }

    fn known_payload(
        &mut self,
        pattern: &MatchPattern,
        scrutinee: &Expr,
    ) -> Option<(String, Type)> {
        let MatchPattern::Variant {
            type_name,
            case_name,
            fields,
            ..
        } = pattern
        else {
            return None;
        };
        let [field] = fields.as_slice() else {
            return None;
        };
        if let Some(record) = self.held_record(scrutinee, type_name, case_name) {
            return Some((field.binding.clone(), record));
        }
        // A list or a map of an outcome is the type of the name (#3068).
        if let Some(held) = self.held_collection(scrutinee, type_name, case_name) {
            return Some((field.binding.clone(), held));
        }
        let ty = match (type_name.as_str(), case_name.as_str()) {
            ("Option", "Some") => match self
                .optional_scalar(scrutinee)
                .or_else(|| row_payload(scrutinee))
            {
                Some(ty) => ty,
                None => match self.prelude_result(scrutinee)? {
                    Type::Named { mut arguments, .. } if arguments.len() == 1 => {
                        arguments.remove(0)
                    }
                    _ => return None,
                },
            },
            ("Result", "Ok" | "Err") => {
                let declared = match &scrutinee.kind {
                    ExprKind::Var(name) => self.strings.declared(name, self.cursor).cloned(),
                    // Also of two scalars: `Ok(c)` of a `Result<char, i64>`.
                    _ => self.outcome_result(scrutinee),
                };
                let Some(Type::Named { name, arguments }) = declared else {
                    return None;
                };
                let at = usize::from(case_name == "Err");
                arguments.get(at).filter(|_| name == "Result").cloned()?
            }
            _ => return None,
        };
        let lent = || {
            matches!(&scrutinee.kind, ExprKind::Var(name)
                if self.strings.owned(name, self.cursor).is_none())
        };
        (is_scalar(&ty) || ty == Type::String && !lent()).then(|| (noted(&field.binding), ty))
    }

    /// The list or the map that a case of an `Option` or a `Result` holds, and
    /// the one that `operand?` gives where `case` is `Ok` or `Some`.
    pub(super) fn held_collection(
        &mut self,
        scrutinee: &Expr,
        owner: &str,
        case: &str,
    ) -> Option<Type> {
        let declared = match &scrutinee.kind {
            ExprKind::Var(name) => self.strings.declared(name, self.cursor).cloned(),
            _ => self.outcome_result(scrutinee),
        };
        let Some(Type::Named { name, arguments }) = declared else {
            return None;
        };
        let held = arguments.into_iter().nth(usize::from(case == "Err"))?;
        let collection = matches!(&held, Type::StringMap)
            || matches!(&held, Type::Named { name, arguments }
                if matches!(name.as_str(), "Vec" | "Map") && !arguments.is_empty());
        (collection && (owner.is_empty() || name == owner)).then_some(held)
    }

    /// The record that a case of an `Option` or a `Result` holds. Only
    /// `inferred::record_outcomes` admits such a type.
    fn held_record(&mut self, scrutinee: &Expr, owner: &str, case: &str) -> Option<Type> {
        let declared = match &scrutinee.kind {
            ExprKind::Var(name) => self.strings.declared(name, self.cursor).cloned(),
            _ => self.outcome_result(scrutinee),
        };
        let Some(Type::Named { name, arguments }) = declared else {
            return None;
        };
        let held = arguments.into_iter().nth(usize::from(case == "Err"))?;
        let Type::Named {
            name: record,
            arguments,
        } = &held
        else {
            return None;
        };
        let word = |index: usize| match self.tokens.get(index).map(|token| &token.kind) {
            Some(TokenKind::Ident(word)) => word.as_str(),
            _ => "",
        };
        let declared = (1..self.tokens.len())
            .any(|at| word(at) == record && matches!(word(at - 1), "record" | "class"));
        (name == owner && arguments.is_empty() && declared).then_some(held)
    }

    pub(super) fn scalar_result(&self, name: &str, type_arguments: &[Type]) -> Option<Type> {
        if name == crate::vec_ops::GET_NAME {
            return type_arguments.first().cloned();
        }
        if SIZES.contains(&name) {
            return Some(Type::Usize);
        }
        if COUNTS.contains(&name) {
            return Some(Type::I64);
        }
        if !self.introduces(name) {
            if let Some(ty) = compiler_result(name, type_arguments) {
                return Some(ty);
            }
        }
        // `pick<f64>(…)` of `fn pick<T>(…) -> T` is the argument the call spells.
        if let Some(index) = self.strings.generic_result(&self.tokens, name) {
            return type_arguments
                .get(index)
                .filter(|ty| is_scalar(ty))
                .cloned();
        }
        if let Some((_, ty)) = SCALARS
            .iter()
            .find(|(word, _)| self.strings.returns(&self.tokens, name, word).is_some())
        {
            return Some(ty.clone());
        }
        // Compiler functions such as `f64_sqrt` and `u8_from_i64` start with
        // their result type; a function of this file was answered above.
        let compiler = name.contains("_from_")
            || crate::string_ops::by_name(name).is_some_and(|op| op.is_numeric_function());
        compiler
            .then(|| name.split_once('_').and_then(|(word, _)| scalar_word(word)))
            .flatten()
    }
}
