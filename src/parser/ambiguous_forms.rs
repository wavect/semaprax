//! Forms that other languages read in different ways, refused with the forms
//! to choose from: `text[1]`.

use crate::ast::Expr;
use crate::diagnostic::Diagnostic;

use super::Parser;

const TEXT_INDEX_HELP: &str =
    "`s[1]` is a byte in some languages and a character in others, so write the one you mean: \
     `let chars = s.chars();` and then `chars[1]` is the character; `string_byte_at(s, 1)` on a \
     `string` is the byte, an `i64`; `string_slice(s, 1, 3)` is the text from byte 1 up to byte \
     3; `for c in s { … }` visits every character";

impl Parser {
    /// `text[index]` with the cursor on its `[`.
    pub(super) fn text_index(&self, text: &Expr) -> Result<(), Diagnostic> {
        if !self.in_function_body || self.certain_text(text).is_none() {
            return Ok(());
        }
        Err(self
            .error_here("SPX-P106", "an index does not read a text")
            .with_help(TEXT_INDEX_HELP))
    }
}
