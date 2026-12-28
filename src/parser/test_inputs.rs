//! `@given_…` and `@expect_…` attributes between a test's `@id` and its `fn`.

use super::*;
use crate::ast::{TestInput, TestInputKind, TestInputs};
use crate::declared_inputs::{rule_error, DeclaredInputs};

impl Parser {
    /// The attributes at the cursor. Empty for every other declaration.
    pub(super) fn test_inputs(&mut self) -> Result<Vec<TestInput>, Diagnostic> {
        let mut inputs = Vec::new();
        // A second `@id` stays the ordinary error of the declaration.
        while self.at(&TokenKind::At) && !self.follows(|name| name == "id") {
            let start = self.bump().span;
            let (name, _) = self.ident("attribute name")?;
            let Some(kind) = TestInputKind::from_name(&name) else {
                return Err(self.unknown_attribute(&name));
            };
            self.expect(&TokenKind::LParen, "`(` after a test input attribute")?;
            let mut values = Vec::new();
            while !self.at(&TokenKind::RParen) {
                match &self.bump().kind {
                    TokenKind::String(value) => values.push(value.clone()),
                    _ => {
                        return Err(rule_error(
                            self.previous_span(),
                            format!("`@{name}` takes only string literals"),
                        )
                        .with_help(format!("write `{}`", kind.shape()))
                        .at_path(&self.path))
                    }
                }
                if !self.take(&TokenKind::Comma) {
                    break;
                }
            }
            let end = self
                .expect(&TokenKind::RParen, "`)` after the test input")?
                .span;
            inputs.push(TestInput {
                kind,
                values,
                span: start.merge(end),
            });
        }
        Ok(inputs)
    }

    /// The function that carries `inputs`, checked against their rules.
    pub(super) fn test_function(
        &mut self,
        module: &str,
        stable_id: Option<String>,
        items: Vec<TestInput>,
    ) -> Result<Function, Diagnostic> {
        let first = items[0].span;
        let misplaced = |path: &str| {
            rule_error(first, "only a test function can declare inputs")
                .with_help("write the attributes between the test's `@id(\"…\")` and its `fn test_<name>() -> i64`")
                .at_path(path)
        };
        if stable_id.is_none() || !self.at_keyword("fn") {
            return Err(misplaced(&self.path));
        }
        let mut function = self.function(module, stable_id)?;
        if function.follows.is_some() {
            return Err(misplaced(&self.path));
        }
        function.follows = Some(Box::new(FunctionAnnex::TestInputs(TestInputs { items })));
        DeclaredInputs::of(&function, crate::declared_inputs::TestClock::Declared)
            .map_err(|error| error.at_path(&self.path))?;
        Ok(function)
    }

    pub(super) fn unknown_attribute(&self, attribute: &str) -> Diagnostic {
        if TestInputKind::from_name(attribute).is_some() {
            return rule_error(
                self.previous_span(),
                format!("`@{attribute}` belongs after the test's `@id(\"…\")`"),
            )
            .at_path(&self.path);
        }
        self.error_here(
            "SPX-P102",
            format!("unknown attribute `@{attribute}`; only `@id` is supported"),
        )
    }
}
