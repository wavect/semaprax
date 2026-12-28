//! Hexadecimal, octal, binary, and digit-grouped integer spellings.
//!
//! `0xff`, `0o17`, `0b1010`, and `1_000` name the same tokens as their plain
//! decimal spelling, with the same suffixes, bounds, and stable codes. A
//! separator stands between two digits; every other placement keeps the
//! rejection of a malformed suffix. Plain decimal digits never reach this path.

use super::{Lexer, Token, TokenKind};
use crate::diagnostic::Diagnostic;

/// The fix for digits followed by a letter or `_` that completes no literal.
pub(super) fn malformed_help(digits: &str, next: Option<char>) -> &'static str {
    match (digits, next) {
        (_, Some('_')) => "`_` separates two digits, one at a time, as in `1_000`",
        ("0", Some('b' | 'o' | 'x')) => {
            "`0b` takes the digits 0 and 1, `0o` 0 to 7 and `0x` 0 to 9 and a to f, as in `0b10`"
        }
        _ => "an unsuffixed integer is `i64`: write `4` instead of `4i64`; explicit integer suffixes are `i32`, `u32`, `u8`, and `usize`",
    }
}

impl Lexer<'_> {
    /// Consume the rest of a radix-prefixed or grouped integer whose first
    /// digit was just read, or leave the cursor alone and return `None`.
    pub(super) fn spelled_integer(
        &mut self,
        start: usize,
        line: usize,
        column: usize,
    ) -> Option<Result<Token, Diagnostic>> {
        let bytes = self.source.as_bytes();
        let radix = match (bytes[start], bytes.get(start + 1)) {
            (b'0', Some(b'x')) => 16,
            (b'0', Some(b'o')) => 8,
            (b'0', Some(b'b')) => 2,
            _ => 10,
        };
        let digit = |index: usize| {
            bytes
                .get(index)
                .is_some_and(|byte| char::from(*byte).is_digit(radix))
        };
        let first = if radix == 10 { start } else { start + 2 };
        if !digit(first) {
            return None;
        }
        let mut end = first + 1;
        while digit(end) || (bytes.get(end) == Some(&b'_') && digit(end - 1) && digit(end + 1)) {
            end += 1;
        }
        let spelled = &self.source[first..end];
        if radix == 10 && !spelled.contains('_') {
            return None;
        }
        // Grouped fractions keep the plain floating-point spelling.
        if radix == 10
            && bytes.get(end) == Some(&b'.')
            && bytes.get(end + 1).is_some_and(u8::is_ascii_digit)
        {
            while self.offset < end {
                self.bump();
            }
            return Some(Err(self
                .error(
                    "SPX-P003",
                    "floating-point literals do not group digits",
                    self.span_from(start, line, column),
                )
                .with_help("write the digits without `_`, as in `1000.5`")));
        }
        let value = u128::from_str_radix(&spelled.replace('_', ""), radix).ok();
        while self.offset < end {
            self.bump();
        }
        Some(self.finish_integer(value, start, line, column))
    }

    pub(super) fn finish_integer(
        &mut self,
        value: Option<u128>,
        start: usize,
        line: usize,
        column: usize,
    ) -> Result<Token, Diagnostic> {
        let suffix = ["i32", "u32", "u8", "usize"]
            .into_iter()
            .find(|suffix| self.starts_with(suffix))
            .unwrap_or("");
        for _ in 0..suffix.len() {
            self.bump();
        }
        if self.peek().is_some_and(super::is_ident_continue) {
            return Err(self
                .error(
                    "SPX-P003",
                    "integer literals accept only an `i32`, `u32`, `u8`, or `usize` suffix",
                    self.span_from(start, line, column),
                )
                .with_help(
                    "an unsuffixed integer is `i64`; `_` separates two digits, as in `1_000`",
                ));
        }
        let kind = value.and_then(|value| match suffix {
            "i32" => match i32::try_from(value) {
                Ok(value) => Some(TokenKind::Int32(value)),
                Err(_) if value == 1 << 31 => Some(TokenKind::Int32MinMagnitude),
                Err(_) => None,
            },
            "u32" => u32::try_from(value).ok().map(TokenKind::Uint32),
            "u8" => u8::try_from(value).ok().map(TokenKind::Uint8),
            "usize" => u64::try_from(value).ok().map(TokenKind::Usize),
            _ => match i64::try_from(value) {
                Ok(value) => Some(TokenKind::Int(value)),
                Err(_) if value == 1 << 63 => Some(TokenKind::IntMinMagnitude),
                Err(_) => None,
            },
        });
        let span = self.span_from(start, line, column);
        match (kind, suffix) {
            (Some(kind), _) => Ok(Token { kind, span }),
            (None, "usize") => Err(self.error(
                "SPX-T260",
                "usize literal is outside the target-independent u64 range",
                span,
            )),
            (None, suffix) => {
                let ty = if suffix.is_empty() { "i64" } else { suffix };
                Err(self.error(
                    "SPX-P003",
                    format!("integer literal is outside the {ty} range"),
                    span,
                ))
            }
        }
    }
}
