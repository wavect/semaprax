//! What a file means when it leaves out the identity of `main` or its header.
//!
//! ```text
//! fn main() -> i64 { … }     @id("app.tool.main") fn main() -> i64 { … }
//! (no header in tool.spx)    module tool;
//! ```
//!
//! The formatter prints both. Neither needs the author: the entry function must
//! be named `main`, so renaming cannot change its identity. Until the text is
//! formatted, such a `main` has the automatic identity `auto:app.tool.main`, so
//! revisions, reports and stored files keep their bytes.

use crate::ast::{Function, Program, Span};
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::{hints, Parser};

/// The words that may open a file which leaves out its header.
const OPENERS: [&str; 14] = [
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
    "law",
];

/// The module name of a source file: its file name without `.spx`, with `_` for
/// every character except ASCII letters, digits and `_`, and before a digit at
/// the start.
pub(super) fn module_of(path: &str) -> Option<String> {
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

pub(crate) use super::text_spellings::left_out::left_out;
pub(crate) use super::text_spellings::quantified::clauses_written;

/// Give a `main` without `@id` the identity `<module>.main`, for the text that
/// a formatter prints. A program that already writes this identity somewhere
/// stays as it is.
pub fn write_main_identity(program: &mut Program) {
    let id = format!("{}.main", program.module);
    let open = |function: &Function| function.name == "main" && !function.explicit_id;
    if !program.functions.iter().any(open)
        || crate::format::canonical(program).contains(&format!("@id(\"{id}\")"))
    {
        return;
    }
    if let Some(main) = program.functions.iter_mut().find(|main| open(main)) {
        main.stable_id = id;
        main.explicit_id = true;
    }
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
}
