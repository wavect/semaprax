//! What a file means when it leaves out the identity of `main` or its header.
//!
//! ```text
//! fn main() -> i64 { … }     @id("app.tool.main") fn main() -> i64 { … }
//! (no header in tool.spx)    module tool;
//! ```
//!
//! The formatter prints both. Neither needs the author: the entry function must
//! be named `main`, so renaming cannot change its identity.

use crate::ast::Span;
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::{hints, Parser};

impl Parser {
    /// The identity of a `main` without `@id`: `<module>.main`. A file that
    /// already writes this identity somewhere keeps the automatic one.
    pub(super) fn entry_identity(&self, module: &str) -> Option<String> {
        if !self.at_keyword("fn")
            || !matches!(&self.tokens.get(self.cursor + 1)?.kind,
                TokenKind::Ident(name) if name == "main")
        {
            return None;
        }
        let id = format!("{module}.main");
        let taken = self.tokens.windows(4).any(|tokens| {
            tokens[0].kind == TokenKind::At
                && matches!(&tokens[3].kind, TokenKind::String(written) if *written == id)
        });
        (!taken).then_some(id)
    }
}
