//! Explain a single mismatched closing delimiter. A token of another kind
//! (including a string or a comment) never contributes a source delimiter.
use super::Parser;
use crate::ast::Span;
use crate::diagnostic::{Diagnostic, RelatedLocation};
use crate::lexer::{lex, Token, TokenKind};

struct Mismatch {
    open: char,
    opener: Span,
    expected: char,
    found: char,
    closer: Span,
}

fn single(tokens: &[Token]) -> Option<Mismatch> {
    let mut stack = Vec::new();
    let mut mismatch = None;
    let mut end = 0;
    for token in tokens {
        let span = token.span;
        if token.kind == TokenKind::Eof {
            break;
        }
        // Reject manufactured, overlapping or reordered tokens. The fix
        // path also requires the same pair from a fresh lex of the file.
        if span.line == 0 || span.start < end || span.start >= span.end {
            return None;
        }
        end = span.end;
        let (open, close) = match token.kind {
            TokenKind::LParen | TokenKind::RParen => ('(', ')'),
            TokenKind::LBrace | TokenKind::RBrace => ('{', '}'),
            TokenKind::LBracket | TokenKind::RBracket => ('[', ']'),
            _ => continue,
        };
        if span.end - span.start != 1 {
            return None;
        }
        if matches!(
            token.kind,
            TokenKind::LParen | TokenKind::LBrace | TokenKind::LBracket
        ) {
            if stack.len() >= super::super::depth::MAX_SOURCE_NESTING {
                return None;
            }
            stack.push((open, close, span));
        } else {
            let (open, expected, opener) = stack.pop()?;
            if close != expected {
                if mismatch.is_some() {
                    return None;
                }
                mismatch = Some(Mismatch {
                    open,
                    opener,
                    expected,
                    found: close,
                    closer: span,
                });
            }
        }
    }
    if stack.is_empty() {
        mismatch
    } else {
        None
    }
}

impl Mismatch {
    fn matches(&self, row: &Diagnostic) -> bool {
        row.span == Some(self.closer)
            && row
                .message
                .starts_with(&format!("expected `{}` ", self.expected))
    }
}

impl Parser {
    pub(super) fn explain_closer(&self, diagnostic: Diagnostic) -> Diagnostic {
        if self.reordered
            || !matches!(
                self.current().kind,
                TokenKind::RParen | TokenKind::RBracket | TokenKind::RBrace
            )
        {
            return diagnostic;
        }
        let Some(pair) = single(&self.tokens).filter(|pair| pair.matches(&diagnostic)) else {
            return diagnostic;
        };
        let site = pair.opener;
        let help = format!(
            "close `{}` at {}:{} with `{}` instead of `{}`",
            pair.open, site.line, site.column, pair.expected, pair.found
        );
        diagnostic.with_help(help).with_related(RelatedLocation {
            span: site,
            label: format!("`{}` opens here", pair.open),
            path: None,
            owner: None,
        })
    }
}

impl Diagnostic {
    /// A proposed replacement only. The caller must recheck the complete
    /// candidate before offering a fix, even for an unambiguous token pair.
    #[doc(hidden)]
    pub fn delimiter_replacement(&self, source: &str) -> Option<char> {
        if self.code != "SPX-P106" {
            return None;
        }
        // Preserve the decision boundary for effects and persistent IDs.
        // A syntax error there gets a location but no unattended edit.
        if matches!(
            self.message.as_ref(),
            "expected `}` after effect set"
                | "expected `)` after stable id"
                | "expected `)` after workspace module use @id"
        ) {
            return None;
        }
        let related = self.related.as_ref()?;
        let span = self.span?;
        if !matches!(source.get(span.start..span.end)?, ")" | "]" | "}") {
            return None;
        }
        let tokens = lex(source, self.path.as_deref()?).ok()?;
        let pair = single(&tokens)?;
        (pair.matches(self) && related.to_vec().iter().any(|r| r.span == pair.opener))
            .then_some(pair.expected)
    }
}
