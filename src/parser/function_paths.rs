//! `std::env::var(name)`: a `::` path in call position, which names no
//! function. The refusal names the function that does the work.

use crate::ast::ExprKind;
use crate::diagnostic::Diagnostic;
use crate::lexer::TokenKind;

use super::Parser;

impl Parser {
    /// A second `::`, after which the next word names the function.
    pub(super) fn path_refusal(&self, callee: &ExprKind) -> Diagnostic {
        let refusal = self.error_previous(
            "SPX-P204",
            "variant construction requires a named variant qualifier",
        );
        let next = self.tokens.get(self.cursor).map(|token| &token.kind);
        match (callee, next) {
            (ExprKind::ConstructVariant { case_name, .. }, Some(TokenKind::Ident(last))) => {
                refusal.with_help(crate::source_verify::foreign_path_help(case_name, last))
            }
            _ => refusal,
        }
    }

    /// A call of something other than a name.
    pub(super) fn callee_refusal(&self, callee: &ExprKind) -> Diagnostic {
        let refusal = self.error_previous("SPX-P202", "only named functions can be called");
        match callee {
            ExprKind::ConstructVariant {
                type_name,
                case_name,
                fields,
                ..
            } if fields.is_empty() => {
                let help = self
                    .class_call_help(type_name, case_name)
                    .unwrap_or_else(|| {
                        crate::source_verify::foreign_path_help(type_name, case_name)
                    });
                refusal.with_help(help)
            }
            _ => refusal,
        }
    }
}
