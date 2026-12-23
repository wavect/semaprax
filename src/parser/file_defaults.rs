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

/// The words that may open a file which leaves out its header.
const OPENERS: [&str; 13] = [
    "use",
    "permit",
    "pub",
    "fn",
    "record",
    "variant",
    "class",
    "resource",
    "interface",
    "protocol",
    "session",
    "impl",
    "agent",
];

/// The module name of a source file: its file name without `.spx`, with `_` for
/// every character except ASCII letters, digits and `_`, and before a digit at
/// the start.
fn module_of(path: &str) -> Option<String> {
    let name = path.rsplit(['/', '\\']).next()?;
    let stem = name.strip_suffix(".spx").filter(|stem| !stem.is_empty())?;
    let mut module = String::with_capacity(stem.len() + 1);
    if stem.starts_with(|first: char| first.is_ascii_digit()) {
        module.push('_');
    }
    module.extend(stem.chars().map(|letter| match letter {
        '0'..='9' | 'a'..='z' | 'A'..='Z' => letter,
        _ => '_',
    }));
    Some(module)
}

/// The refusal of a project source without its header. The manifest names the
/// module, so a name taken from the file would only hide the missing line.
pub fn missing_module_header(source: &str, path: &str) -> Option<Diagnostic> {
    let mut rest = source.trim_start();
    while let Some(comment) = rest.strip_prefix("//") {
        rest = comment
            .split_once('\n')
            .map_or("", |(_, rest)| rest)
            .trim_start();
    }
    let header = rest
        .strip_prefix("module")
        .is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_'));
    let start = source.len() - rest.len();
    let before = &source[..start];
    let line = before.rsplit('\n').next().unwrap_or_default();
    (!header).then(|| {
        Diagnostic::error(
            "SPX-P104",
            "expected `module`",
            Span {
                start,
                end: start,
                line: 1 + before.matches('\n').count(),
                column: 1 + line.chars().count(),
            },
        )
        .at_path(path)
        .with_help(hints::MODULE_HELP)
    })
}

impl Parser {
    /// `module dotted.name;`, or the name of the file. A file pasted from
    /// another language still gets the refusal that shows the first line.
    pub(super) fn module_header(&mut self) -> Result<(String, Span), Diagnostic> {
        if !self.at_keyword("module") {
            let opens = match &self.current().kind {
                TokenKind::At => true,
                TokenKind::Ident(word) => OPENERS.contains(&word.as_str()),
                _ => false,
            };
            if let Some(module) = module_of(&self.path).filter(|_| opens) {
                let start = self.current().span;
                return Ok((
                    module,
                    Span {
                        end: start.start,
                        ..start
                    },
                ));
            }
        }
        self.keyword("module")
            .map_err(|diagnostic| diagnostic.with_help(hints::MODULE_HELP))?;
        let name = self.qualified_ident("module name")?;
        self.take(&TokenKind::Semicolon);
        Ok(name)
    }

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
