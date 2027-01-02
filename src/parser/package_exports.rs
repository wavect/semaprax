//! `permit { … }` and the versioned `export v1 { … }` block after the imports.
use super::{Diagnostic, Parser, TokenKind};
use crate::ast::package_exports::{PackageExports, MAX_EXPORTS, VERSION};
use crate::package_interface::DECLARATION_CODE as CODE;

type Policy = (Vec<String>, Option<Box<PackageExports>>);

impl Parser {
    pub(super) fn module_policy(&mut self) -> Result<Policy, Diagnostic> {
        let permits = if self.at_keyword("permit") {
            self.bump();
            self.effect_set()?
        } else {
            Vec::new()
        };
        let exports = if self.at_package_exports() {
            Some(Box::new(self.package_exports()?))
        } else {
            None
        };
        Ok((permits, exports))
    }

    /// `export fn` is a habit of other languages and keeps its own hint.
    fn at_package_exports(&self) -> bool {
        self.at_keyword("export")
            && match self.tokens.get(self.cursor + 1).map(|token| &token.kind) {
                Some(TokenKind::LBrace) => true,
                Some(TokenKind::Ident(word)) => word
                    .strip_prefix('v')
                    .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit())),
                _ => false,
            }
    }

    fn package_exports(&mut self) -> Result<PackageExports, Diagnostic> {
        let start = self.keyword("export")?.span;
        if !self.at_keyword(VERSION) {
            return Err(self.error_here(
                CODE,
                "a package export declaration names its version: `export v1 { … }`",
            ));
        }
        self.bump();
        self.expect(&TokenKind::LBrace, "`{` before the package exports")?;
        let mut exports = PackageExports::default();
        let mut effects = None;
        let mut count = 0usize;
        while !self.at(&TokenKind::RBrace) {
            if self.at_keyword("effects") {
                if effects.is_some() {
                    return Err(self.error_here(CODE, "package exports state `effects` once"));
                }
                self.bump();
                effects = Some(self.effect_set()?);
                continue;
            }
            let list = if self.at_keyword("function") {
                &mut exports.functions
            } else if self.at_keyword("type") {
                &mut exports.types
            } else if self.at_keyword("protocol") {
                &mut exports.protocols
            } else {
                return Err(self.error_here(
                    CODE,
                    "package exports list `function \"<id>\";`, `type \"<id>\";`, `protocol \"<id>\";` and `effects { … }`",
                ));
            };
            self.bump();
            if count == MAX_EXPORTS {
                return Err(self.error_here(
                    CODE,
                    format!("package exports exceed {MAX_EXPORTS} identities"),
                ));
            }
            count += 1;
            list.push(self.identity_text(CODE, "a package export expects a string identity")?);
            self.expect(&TokenKind::Semicolon, "`;` after a package export")?;
        }
        let end = self
            .expect(&TokenKind::RBrace, "`}` after the package exports")?
            .span;
        exports.span = start.merge(end);
        exports.effects = effects.ok_or_else(|| {
            Diagnostic::error(
                CODE,
                "package exports must state the effects that public functions may use",
                exports.span,
            )
            .at_path(&self.path)
            .with_help("write `effects {}` for a pure interface")
        })?;
        for list in [
            &mut exports.functions,
            &mut exports.types,
            &mut exports.protocols,
            &mut exports.effects,
        ] {
            list.sort();
            if let Some(pair) = list.windows(2).find(|pair| pair[0] == pair[1]) {
                return Err(Diagnostic::error(
                    CODE,
                    format!("package exports list `{}` twice", pair[0]),
                    exports.span,
                )
                .at_path(&self.path));
            }
        }
        Ok(exports)
    }
}
