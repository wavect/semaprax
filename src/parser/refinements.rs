//! A file-local scalar refinement is a pure predicate. Erase the type spelling
//! before inference (including quantifier capture), then bind its contract
//! calls to the final AST after all parser retries. No runtime type or ABI.
use std::collections::BTreeMap;

use super::declaration_sugar::{at, ident, kind, matching, word};
use crate::ast::{Expr, ExprKind, FunctionAnnex, Program, Span};
use crate::diagnostic::Diagnostic;
use crate::lexer::{Token, TokenKind as K};

#[derive(Default)]
pub(super) struct Declarations {
    predicates: BTreeMap<usize, String>,
    signatures: BTreeMap<usize, Uses>,
}

#[derive(Default)]
struct Uses {
    inputs: Vec<(Span, String, String)>,
    result: Option<(Span, String)>,
}

fn refused(path: &str, span: Span, name: &str, reason: &str) -> Diagnostic {
    Diagnostic::error("SPX-P104", format!("refinement `{name}` {reason}"), span)
        .at_path(path)
        .with_help("write `type Percent = i64 where self >= 0 && self <= 100;` and use Percent directly on function parameters and results")
}

fn boundary(tokens: &[Token], i: usize) -> bool {
    matches!(kind(tokens, i), Some(K::Semicolon | K::Eof | K::At))
        || matches!(
            ident(tokens, i),
            Some("fn" | "type" | "pub" | "class" | "record" | "variant" | "law")
        )
}

pub(super) fn normalize(
    mut tokens: Vec<Token>,
    path: &str,
) -> Result<(Vec<Token>, Declarations), Diagnostic> {
    let mut declarations = Declarations::default();
    if !tokens
        .iter()
        .any(|token| matches!(&token.kind, K::Ident(name) if name == "where"))
    {
        return Ok((tokens, declarations));
    }
    let mut bases = BTreeMap::new();
    let mut replacements = Vec::new();
    let mut depth = 0usize;
    for i in 0..tokens.len() {
        match tokens[i].kind {
            K::LBrace | K::LParen | K::LBracket => depth += 1,
            K::RBrace | K::RParen | K::RBracket => depth = depth.saturating_sub(1),
            _ => {}
        }
        // Excludes `use type`, agent type roles and ordinary aliases.
        if depth != 0
            || ident(&tokens, i) != Some("type")
            || kind(&tokens, i + 2) != Some(&K::Eq)
            || ident(&tokens, i + 4) != Some("where")
        {
            continue;
        }
        let Some(name) = ident(&tokens, i + 1) else {
            continue;
        };
        let span = tokens[i + 1].span;
        let error = |why| refused(path, span, name, why);
        let Some(base @ ("i64" | "i32" | "usize" | "u8" | "f32" | "f64" | "char" | "bool")) =
            ident(&tokens, i + 3)
        else {
            return Err(error("needs a scalar base type"));
        };
        if !name.starts_with(char::is_uppercase)
            || matches!(
                name,
                "Vec" | "Option" | "Result" | "Bytes" | "Map" | "Slice"
            )
        {
            return Err(error("needs a fresh uppercase type name"));
        }
        if bases.insert(name.to_owned(), base.to_owned()).is_some() {
            return Err(error("is declared more than once"));
        }
        let end = (i + 5..tokens.len())
            .find(|j| boundary(&tokens, *j))
            .unwrap_or(tokens.len());
        if end == i + 5 {
            return Err(error("needs a condition after `where`"));
        }
        let mut predicate = vec![
            word("fn", tokens[i].span),
            tokens[i + 1].clone(),
            at(K::LParen, span),
            word("self", span),
            at(K::Colon, span),
            tokens[i + 3].clone(),
            at(K::RParen, tokens[i + 3].span),
            at(K::Arrow, tokens[i + 4].span),
            word("bool", tokens[i + 4].span),
            at(K::LBrace, tokens[i + 4].span),
        ];
        predicate.extend_from_slice(&tokens[i + 5..end]);
        let semicolon = kind(&tokens, end) == Some(&K::Semicolon);
        predicate.push(at(
            K::RBrace,
            tokens[if semicolon { end } else { end - 1 }].span,
        ));
        declarations.predicates.insert(span.start, name.to_owned());
        replacements.push((i..end + usize::from(semicolon), predicate));
    }
    if bases.is_empty() {
        return Ok((tokens, declarations));
    }
    for (range, predicate) in replacements.into_iter().rev() {
        tokens.splice(range, predicate);
    }
    // Only whole parameters and results of file functions. Nested types retain
    // their spelling and go through the ordinary unknown-type diagnostic.
    let mut depth = 0usize;
    for i in 0..tokens.len() {
        match tokens[i].kind {
            K::LBrace | K::LParen | K::LBracket => depth += 1,
            K::RBrace | K::RParen | K::RBracket => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth != 0 {
            continue;
        }
        if matches!(
            ident(&tokens, i),
            Some("class" | "record" | "variant" | "resource")
        ) {
            if let Some(name) = ident(&tokens, i + 1).filter(|name| bases.contains_key(*name)) {
                return Err(refused(
                    path,
                    tokens[i + 1].span,
                    name,
                    "conflicts with another type",
                ));
            }
        }
        if ident(&tokens, i) != Some("fn")
            || ident(&tokens, i + 1).is_none()
            || kind(&tokens, i + 2) != Some(&K::LParen)
        {
            continue;
        }
        let Some(close) = matching(&tokens, i + 2) else {
            continue;
        };
        let mut uses = Uses::default();
        let mut j = i + 3;
        while j < close {
            if matches!(tokens[j].kind, K::LParen | K::LBracket | K::LBrace) {
                j = matching(&tokens, j).unwrap_or(close) + 1;
                continue;
            }
            if kind(&tokens, j + 1) == Some(&K::Colon)
                && matches!(kind(&tokens, j + 3), Some(K::RParen | K::Comma))
            {
                if let (Some(param), Some(name)) = (ident(&tokens, j), ident(&tokens, j + 2)) {
                    if let Some(base) = bases.get(name) {
                        let span = tokens[j + 2].span;
                        uses.inputs.push((span, param.to_owned(), name.to_owned()));
                        tokens[j + 2] = word(base, span);
                    }
                }
            }
            j += 1;
        }
        if kind(&tokens, close + 1) == Some(&K::Arrow) {
            if let Some(name) = ident(&tokens, close + 2) {
                if let Some(base) = bases.get(name) {
                    let span = tokens[close + 2].span;
                    uses.result = Some((span, name.to_owned()));
                    tokens[close + 2] = word(base, span);
                }
            }
        }
        if !uses.inputs.is_empty() || uses.result.is_some() {
            declarations
                .signatures
                .insert(tokens[i + 1].span.start, uses);
        }
    }
    Ok((tokens, declarations))
}

fn guard(span: Span, name: &str, value: &str) -> Expr {
    Expr {
        span,
        kind: ExprKind::Call {
            name: name.to_owned(),
            type_arguments: Vec::new(),
            args: vec![Expr {
                kind: ExprKind::Var(value.to_owned()),
                span,
            }],
        },
    }
}

impl Declarations {
    pub(super) fn attach(mut self, program: &mut Program) -> Result<(), Diagnostic> {
        if self.predicates.is_empty() {
            return Ok(());
        }
        for f in &mut program.functions {
            let at = f.name_span.start;
            if let Some(name) = self.predicates.remove(&at) {
                if f.name != name || !f.effects.is_empty() || f.follows.is_some() {
                    return Err(refused(
                        &program.path,
                        f.name_span,
                        &name,
                        "must be a pure predicate",
                    ));
                }
                f.follows = Some(Box::new(FunctionAnnex::Refinement));
            }
            let Some(uses) = self.signatures.remove(&at) else {
                continue;
            };
            let error = || {
                refused(
                    &program.path,
                    f.name_span,
                    &f.name,
                    "requires an ordinary function signature",
                )
            };
            if f.follows.is_some() {
                return Err(error());
            }
            let mut guards = Vec::new();
            let mut inputs = Vec::new();
            for (span, value, name) in uses.inputs {
                let position = f
                    .params
                    .iter()
                    .position(|p| p.name == value)
                    .ok_or_else(error)?;
                guards.push(guard(span, &name, &value));
                inputs.push((position, name));
            }
            f.requires.splice(..0, guards);
            let result = uses.result.map(|(span, name)| {
                f.ensures.insert(0, guard(span, &name, "result"));
                name
            });
            f.follows = Some(Box::new(FunctionAnnex::Refined { inputs, result }));
        }
        if !self.predicates.is_empty() || !self.signatures.is_empty() {
            return Err(refused(
                &program.path,
                Span::default(),
                "type",
                "could not be bound to a function",
            ));
        }
        Ok(())
    }
}
