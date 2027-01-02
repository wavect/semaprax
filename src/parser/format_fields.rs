//! Precision and width in a `string_format` template: parse-level spellings
//! (`docs/STRING-PLUS-V1.md`).
//!
//! ```text
//! string_format("{:.2}", x)  string_format("{}", <x with two decimals>)
//! string_format("{:>8}", n)  string_format("{}", { let text = string_format("{}", n);
//!                              let size = string_len_chars(text);
//!                              let fill = string_slice("        ", 0, if size < 8 { 8 - size } else { 0 });
//!                              string_concat(fill, text) })
//! ```
//!
//! A field is `{:` with an optional width, an optional `.` and precision, and
//! `}`. The width follows `>` for the right side, `<` for the left side, `^` for
//! the middle or `0` for zeros after the sign, and counts characters. A character
//! in front of `>`, `<` or `^` fills instead of a space. A longer text stays whole.
//! The precision belongs to an `f64`. The checked template keeps `{}` fields
//! only, so any other field reaches the refusal of the verifier.

use crate::ast::{BinaryOp, Expr, ExprKind, Span, Type};

use super::string_plus::CONCAT;
use super::text_spellings::At;
use super::Parser;

const MAX_WIDTH: usize = 64;
/// Up to 17 decimals the scale of `f64_fixed_text` is exact as an `f64` and the
/// text is right; 17 digits also tell any two values from 0.1 to 1 apart.
const MAX_DIGITS: u32 = 17;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Side {
    Right,
    Left,
    Middle,
    Zeros,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
struct Field {
    /// The side, the width and the character that fills.
    width: Option<(Side, usize, char)>,
    digits: Option<u32>,
}

/// A decimal number without a sign or a leading zero, except `0` itself.
fn number(text: &str) -> Option<usize> {
    let plain = !text.is_empty()
        && text.len() <= 2
        && text.bytes().all(|byte| byte.is_ascii_digit())
        && (text == "0" || !text.starts_with('0'));
    plain.then(|| text.parse().ok()).flatten()
}

fn side(mark: u8) -> Option<Side> {
    Some(match mark {
        b'>' => Side::Right,
        b'<' => Side::Left,
        b'^' => Side::Middle,
        _ => return None,
    })
}

/// A character that a field may fill with. One that opens, closes or separates
/// something could not stand in `{name:…}`.
fn fills(mark: u8) -> bool {
    (mark == b' ' || mark.is_ascii_graphic()) && !b"\"'\\(){}[],".contains(&mark)
}

/// The field between its braces: empty, or `:` and a width or a precision.
fn field(text: &str) -> Option<Field> {
    if text.is_empty() {
        return Some(Field::default());
    }
    let text = text.strip_prefix(':')?;
    // The filling character may be the `.` that a precision starts with.
    let (fill, text) = match text.as_bytes() {
        [fill, mark, ..] if fills(*fill) && side(*mark).is_some() => {
            (Some(char::from(*fill)), &text[1..])
        }
        _ => (None, text),
    };
    let (width, digits) = match text.split_once('.') {
        Some((width, digits)) => {
            let digits = u32::try_from(number(digits)?).ok()?;
            (width, Some(digits))
        }
        None => (text, None),
    };
    if digits.is_some_and(|digits| digits > MAX_DIGITS) {
        return None;
    }
    let width = if width.is_empty() {
        digits?;
        None
    } else {
        let (side, blank) = match width.as_bytes()[0] {
            b'0' => (Side::Zeros, '0'),
            mark => (side(mark)?, ' '),
        };
        let size = number(&width[1..]).filter(|size| (1..=MAX_WIDTH).contains(size))?;
        Some((side, size, fill.unwrap_or(blank)))
    };
    Some(Field { width, digits })
}

/// A positional field, including its width or precision, never reads a name.
pub(super) fn positional_only(template: &str) -> bool {
    fields(template).is_some()
}

/// The template with `{}` for every field, and the fields in their order.
fn fields(template: &str) -> Option<(String, Vec<Field>)> {
    let mut plain = String::new();
    let mut found = Vec::new();
    let mut rest = template;
    while let Some(at) = rest.find(['{', '}']) {
        plain.push_str(&rest[..at]);
        rest = &rest[at..];
        if rest.starts_with("{{") || rest.starts_with("}}") {
            plain.push_str(&rest[..2]);
            rest = &rest[2..];
            continue;
        }
        let end = rest.find('}').filter(|end| *end > 0)?;
        found.push(field(&rest[1..end])?);
        plain.push_str("{}");
        rest = &rest[end + 1..];
    }
    plain.push_str(rest);
    Some((plain, found))
}

impl Parser {
    /// Rewrites the operands of `string_format` whose template has a precision
    /// or a width. A template or a value it does not cover stays as written.
    pub(super) fn format_fields(&mut self, args: &mut [Expr]) {
        let Some(ExprKind::String(template)) = args.first().map(|first| &first.kind) else {
            return;
        };
        let Some((plain, found)) = fields(template) else {
            return;
        };
        if found.iter().all(|field| *field == Field::default()) {
            return;
        }
        let mut values = Vec::new();
        for (argument, field) in args[1..].iter().zip(found) {
            let Some(value) = self.formatted(argument, field) else {
                return;
            };
            values.push(value);
        }
        args[0].kind = ExprKind::String(plain);
        for (argument, value) in args[1..].iter_mut().zip(values) {
            *argument = value;
        }
    }

    fn formatted(&mut self, argument: &Expr, field: Field) -> Option<Expr> {
        if field == Field::default() {
            return Some(argument.clone());
        }
        let span = argument.span;
        let at = At(span);
        let known = self.written_scalar(argument);
        // The precision itself says `f64`, so only another known type refuses.
        let value = match field.digits {
            Some(_) if known.as_ref().is_some_and(|ty| *ty != Type::F64) => {
                // A later parse of this file alone need not know an imported
                // result. It would infer f64 from the precision, changing the
                // canonical program and hiding the actual error behind G170.
                if self.strings.imported.has_type_information() {
                    self.strings.invalid_precision.get_or_insert(span);
                }
                return None;
            }
            Some(digits) => self.decimal_text(argument, digits, span),
            None => match self.float_text(argument, span) {
                Some(text) => text,
                None => at.call(
                    crate::literal_format::NAME,
                    vec![
                        at.text("{}"),
                        self.char_text(argument).unwrap_or_else(|| argument.clone()),
                    ],
                ),
            },
        };
        let Some((side, width, fill)) = field.width else {
            return Some(value);
        };
        let numeric = field.digits.is_some()
            || matches!(known, Some(Type::I64 | Type::U8 | Type::Usize | Type::F64));
        if side == Side::Zeros && !numeric {
            return None;
        }
        Some(self.padded(value, (side, width, fill), span))
    }

    fn padded(&mut self, value: Expr, field: (Side, usize, char), span: Span) -> Expr {
        let (side, width, filled) = field;
        let at = At(span);
        let zero = || at.int(0);
        let concat = |left, right| at.call(CONCAT, vec![left, right]);
        let slice = |text, from, to| at.call("string_slice", vec![text, from, to]);
        let mut statements = Vec::new();
        let text = self.bind(value, &mut statements);
        let size = self.bind(
            at.call("string_len_chars", vec![text.clone()]),
            &mut statements,
        );
        let width_value = || at.int(width as i64);
        let missing = at.choose(
            at.binary(BinaryOp::Lt, size.clone(), width_value()),
            at.binary(BinaryOp::Sub, width_value(), size),
            zero(),
        );
        let blank = filled.to_string().repeat(width);
        if side == Side::Middle {
            // An odd number of characters has the longer part behind the text.
            let missing = self.bind(missing, &mut statements);
            let half = at.binary(BinaryOp::Div, missing.clone(), at.int(2));
            let half = self.bind(half, &mut statements);
            let before = slice(at.text(&blank), zero(), half.clone());
            let behind = at.binary(BinaryOp::Sub, missing, half);
            let behind = slice(at.text(&blank), zero(), behind);
            let whole = concat(concat(before, text), behind);
            return at.block(statements, whole);
        }
        let fill = slice(at.text(&blank), zero(), missing);
        let whole = match side {
            Side::Right => concat(fill, text),
            Side::Left | Side::Middle => concat(text, fill),
            Side::Zeros => {
                let negative = at.call("string_starts_with", vec![text.clone(), at.text("-")]);
                let sign = self.bind(at.choose(negative, at.int(1), zero()), &mut statements);
                let end = at.call("string_len", vec![text.clone()]);
                concat(
                    concat(slice(text.clone(), zero(), sign.clone()), fill),
                    slice(text, sign, end),
                )
            }
        };
        at.block(statements, whole)
    }
}

#[cfg(test)]
mod tests {
    use super::{field, fields, Field, Side};

    #[test]
    fn a_field_is_a_width_a_precision_or_both() {
        let read = |width, digits| Some(Field { width, digits });
        for (text, expected) in [
            ("", read(None, None)),
            (":.2", read(None, Some(2))),
            (":.0", read(None, Some(0))),
            (":>8", read(Some((Side::Right, 8, ' ')), None)),
            (":<12.3", read(Some((Side::Left, 12, ' ')), Some(3))),
            (":08", read(Some((Side::Zeros, 8, '0')), None)),
            (":08.2", read(Some((Side::Zeros, 8, '0')), Some(2))),
            (":^8", read(Some((Side::Middle, 8, ' ')), None)),
            (":-^30", read(Some((Side::Middle, 30, '-')), None)),
            (":0>5", read(Some((Side::Right, 5, '0')), None)),
            (":.<9.1", read(Some((Side::Left, 9, '.')), Some(1))),
            (":>>4", read(Some((Side::Right, 4, '>')), None)),
            (":,>8", None),
            (":^", None),
            (":*^", None),
            (":*8", None),
            (":é>8", None),
            (":", None),
            (":8", None),
            (":.", None),
            (":.17", read(None, Some(17))),
            (":.18", None),
            (":.2f", None),
            (":>0", None),
            (":>65", None),
            (":^08", None),
            (":>é", None),
            (":?", None),
            ("0", None),
            ("name", None),
        ] {
            assert_eq!(field(text), expected, "{text}");
        }
    }

    #[test]
    fn a_template_keeps_its_escapes_and_its_text() {
        let (plain, found) = fields("{{é}} {:.2}|{}|{:>4}}}").unwrap();
        assert_eq!(plain, "{{é}} {}|{}|{}}}");
        assert_eq!(found.len(), 3);
        for refused in ["{", "}", "{:.2", "a } b", "{:.2} {name}"] {
            assert!(fields(refused).is_none(), "{refused}");
        }
    }
}
