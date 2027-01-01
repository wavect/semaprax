//! Compact same-provider imports expand to ordinary, individually spanned uses.
use super::{Diagnostic, ModuleUse, ModuleUseKind, Parser, Span, TokenKind};

impl Parser {
    pub(super) fn module_use(&mut self) -> Result<Vec<ModuleUse>, Diagnostic> {
        self.module_use_inner().map_err(|mut diagnostic| {
            diagnostic.code = "SPX-G170";
            diagnostic
        })
    }
    fn module_use_inner(&mut self) -> Result<Vec<ModuleUse>, Diagnostic> {
        let start = self.keyword("use")?.span;
        let kind = if self.at_keyword("function") {
            self.bump();
            ModuleUseKind::Function
        } else if self.at_keyword("type") {
            self.bump();
            ModuleUseKind::Type
        } else if self.at_keyword("protocol") {
            self.bump();
            ModuleUseKind::Protocol
        } else {
            return Err(Self::use_path_help(self.error_here(
                "SPX-G170",
                "workspace module use expects `function`, `type`, or `protocol`",
            )));
        };
        if self.at_keyword("from") {
            return self.grouped_module_use(start, kind);
        }
        if !self.take(&TokenKind::At) {
            return Err(self.error_here(
                "SPX-G170",
                "workspace module use requires `@id(\"<persistent-id>\")`",
            ));
        }
        let (attribute, _) = self.ident("workspace module use attribute")?;
        if attribute != "id" {
            return Err(self.error_previous(
                "SPX-G170",
                "workspace module use requires the `@id` attribute",
            ));
        }
        self.expect(&TokenKind::LParen, "`(` after workspace module use @id")?;
        let persistent_id = self.identity_text(
            "SPX-G170",
            "workspace module use @id expects a string literal",
        )?;
        self.expect(&TokenKind::RParen, "`)` after workspace module use @id")?;
        self.keyword("from")?;
        let (target_module, _) = self.qualified_ident("workspace module use target")?;
        self.keyword("as")?;
        let (alias, _) = self.module_use_alias(kind)?;
        let end = self
            .expect(&TokenKind::Semicolon, "`;` after workspace module use")?
            .span;
        Ok(vec![ModuleUse {
            kind,
            persistent_id,
            target_module,
            alias,
            span: start.merge(end),
        }])
    }
    pub(super) fn grouped_module_use(
        &mut self,
        start: Span,
        kind: ModuleUseKind,
    ) -> Result<Vec<ModuleUse>, Diagnostic> {
        self.keyword("from")?;
        let (target_module, _) = self.qualified_ident("workspace module use target")?;
        self.expect(&TokenKind::LBrace, "`{` before grouped workspace uses")?;
        if target_module.len() > 256 {
            return Err(self.error_here("SPX-G170", "grouped workspace provider exceeds 256 bytes"));
        }
        let mut uses = Vec::new();
        while !self.at(&TokenKind::RBrace) {
            if uses.len() == 64 {
                return Err(
                    self.error_here("SPX-G170", "grouped workspace use exceeds 64 identities")
                );
            }
            let item_start = if uses.is_empty() {
                start
            } else {
                self.current().span
            };
            let persistent_id = self.identity_text(
                "SPX-G170",
                "grouped workspace use expects a string identity",
            )?;
            self.keyword("as")?;
            let (alias, end) = self.module_use_alias(kind)?;
            uses.push(ModuleUse {
                kind,
                persistent_id,
                target_module: target_module.clone(),
                alias,
                span: item_start.merge(end),
            });
            if !self.take(&TokenKind::Comma) {
                break;
            }
        }
        if uses.is_empty() {
            return Err(self.error_here(
                "SPX-G170",
                "grouped workspace use requires at least one identity",
            ));
        }
        self.expect(&TokenKind::RBrace, "`}` after grouped workspace uses")?;
        let end = self
            .expect(&TokenKind::Semicolon, "`;` after grouped workspace uses")?
            .span;
        let last = uses.last_mut().expect("group is nonempty");
        last.span = last.span.merge(end);
        Ok(uses)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn grouped_uses_expand_and_keep_distinct_source_spans() {
        let source = "module app;\nuse function from lib { \"lib.first\" as one, \"lib.second\" as two, };\n@id(\"main\") fn main() -> i64 { 0 }\n";
        let program = crate::parse(source, "grouped.spx").unwrap();
        assert_eq!(program.module_uses.len(), 2);
        assert_eq!(program.module_uses[0].persistent_id, "lib.first");
        assert_eq!(program.module_uses[1].persistent_id, "lib.second");
        for (import, id, alias) in program
            .module_uses
            .iter()
            .zip([("lib.first", "one"), ("lib.second", "two")])
            .map(|(item, (id, name))| (item, id, name))
        {
            let text = &source[import.span.start..import.span.end];
            assert!(text.contains(id) && text.contains(alias), "{text}");
        }
        assert!(program.module_uses[0].span.end <= program.module_uses[1].span.start);
        let canonical = crate::format::canonical(&program);
        assert!(canonical.contains("use function @id(\"lib.first\") from lib as one;"));
        assert!(canonical.contains("use function @id(\"lib.second\") from lib as two;"));
        let reparsed = crate::parse(&canonical, "canonical.spx").unwrap();
        assert_eq!(crate::format::canonical(&reparsed), canonical);
    }

    #[test]
    fn malformed_grouped_uses_keep_workspace_diagnostic() {
        for import in [
            "use function from lib {};",
            "use function from lib { \"lib.one\" };",
            "use function from lib { \"lib.one\" as one \"lib.two\" as two };",
            "use function from lib { \"lib.one\" as one, }; use function from lib { ",
        ] {
            let source = format!("module app; {import} @id(\"main\") fn main() -> i64 {{ 0 }}");
            assert_eq!(
                crate::parse(&source, "bad.spx").unwrap_err().code,
                "SPX-G170"
            );
        }
    }
}
