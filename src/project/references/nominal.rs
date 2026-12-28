//! Reference sites of records, variants, cases and fields.
//!
//! The occurrence proof of the Operations collector joins each use in the text
//! with its checked declaration. The rename of a type uses the same proof, so
//! a query shows the sites a rename would change.
use super::{invalid, literal, Result, Selector, Site, MAX_SITES};
use crate::ast::{Program, TypeDeclarationKind};
use crate::lexer::{Token, TokenKind};
use crate::project::{ProjectRevision, ProjectSource};
use crate::workspace_graph::{project_operation_sidecar, WorkspaceSource};
use std::collections::{BTreeMap, BTreeSet};

const MAX_PROOF_BYTES: usize = 64 << 20;
const REFUSAL: &str = "project references cannot join every use of the types of this Project with its declaration; a native import, a command expression and a few other forms are outside the occurrence proof";

fn declares(program: &Program, id: &str) -> bool {
    program.types.iter().any(|declaration| {
        declaration.stable_id == id
            || match &declaration.kind {
                TypeDeclarationKind::Record { fields }
                | TypeDeclarationKind::Class { fields, .. } => {
                    fields.iter().any(|f| f.stable_id == id)
                }
                TypeDeclarationKind::Variant { cases } => cases.iter().any(|case| {
                    case.stable_id == id || case.fields.iter().any(|f| f.stable_id == id)
                }),
                _ => false,
            }
    })
}

/// Every type and member site, or none when the selector names no type.
pub(super) fn sites<'a>(
    revision: &'a ProjectRevision,
    selector: &Selector,
) -> Result<Vec<Site<'a>>> {
    let own = |path: &str| revision.manifest().sources().iter().any(|p| p == path);
    let mut files = BTreeMap::<&str, (&'a ProjectSource, Vec<Token>)>::new();
    let mut programs = Vec::new();
    let mut sources = Vec::new();
    for source in revision.sources() {
        if source.source_graph_schema() == "semaprax.native-law.v1" {
            continue;
        }
        let mut program =
            crate::parse(source.source(), source.path()).map_err(|error| vec![error])?;
        if !own(source.path()) {
            // The build drops the unused functions of a dependency.
            let module = revision
                .semantic
                .image_modules()
                .iter()
                .find(|module| module.path() == source.path())
                .ok_or_else(|| invalid(REFUSAL))?;
            let functions = module.functions().iter().map(|f| f.id.as_str());
            let templates = module.function_templates().iter().map(|f| f.id.as_str());
            let kept = functions.chain(templates).collect::<BTreeSet<_>>();
            program
                .functions
                .retain(|f| kept.contains(f.stable_id.as_str()));
        }
        let tokens =
            crate::lexer::lex(source.source(), source.path()).map_err(|error| vec![error])?;
        files.insert(source.path(), (source, tokens));
        sources.push(WorkspaceSource {
            path: source.path().to_owned(),
            source: source.source().to_owned(),
        });
        programs.push(program);
    }
    let relevant = match selector {
        Selector::Id(id) => programs.iter().any(|program| declares(program, id)),
        Selector::At { path, .. } => own(path),
    };
    if !relevant {
        return Ok(Vec::new());
    }
    let (proof, overflow) = crate::bounded_output::with_limit(MAX_PROOF_BYTES, || {
        project_operation_sidecar(
            &programs,
            &sources,
            revision.semantic.image_modules(),
            false,
        )
    });
    if overflow {
        return Err(super::capacity(
            "project reference occurrence proof exceeds its byte limit",
        ));
    }
    let proof = proof.map_err(|_| invalid(REFUSAL))?;

    let mut sites = Vec::new();
    let mut targets = BTreeSet::new();
    for declaration in &proof.declarations {
        if !declaration.explicit
            || !matches!(
                declaration.kind,
                "record"
                    | "variant"
                    | "class"
                    | "record_field"
                    | "variant_case"
                    | "variant_field"
                    | "class_field"
            )
        {
            continue;
        }
        let id = declaration.id.as_str();
        targets.insert(id);
        let mut declared = false;
        for occurrence in &declaration.occurrences {
            let &(source, ref tokens) = files
                .get(occurrence.path.as_str())
                .ok_or_else(|| invalid(REFUSAL))?;
            let at = token_at(tokens, occurrence.span.start)?;
            // `@id("...") record Name`, or `@id("...") name` for a member.
            let attribute = tokens[at.saturating_sub(3)..at]
                .iter()
                .find(|token| occurrence.owner.as_deref() == Some(id) && literal(token, id));
            if let Some(attribute) = attribute {
                if std::mem::replace(&mut declared, true) {
                    return Err(invalid(REFUSAL));
                }
                sites.push(Site::new(source, id, "declaration_id", attribute.span));
                sites.push(Site::new(source, id, "declaration", occurrence.span));
            } else if own(source.path()) {
                sites.push(Site {
                    used: occurrence
                        .owner
                        .clone()
                        .map(|owner| (owner, occurrence.shorthand_binding.is_some())),
                    ..Site::new(source, id, "use", occurrence.span)
                });
            }
        }
        if !declared {
            return Err(invalid(REFUSAL));
        }
    }
    for import in &proof.imports {
        let id = import.target_id.as_str();
        if import.kind != "type" || !targets.contains(id) || !own(&import.path) {
            continue;
        }
        let &(source, ref tokens) = files
            .get(import.path.as_str())
            .ok_or_else(|| invalid(REFUSAL))?;
        for occurrence in &import.occurrences {
            if let Some(owner) = &occurrence.owner {
                sites.push(Site {
                    used: Some((owner.clone(), false)),
                    ..Site::new(source, id, "use", occurrence.span)
                });
                continue;
            }
            let at = token_at(tokens, occurrence.span.start)?;
            let clause = tokens[..at]
                .iter()
                .rev()
                .take_while(|token| token.kind != TokenKind::Semicolon)
                .find(|token| literal(token, id))
                .ok_or_else(|| invalid(REFUSAL))?;
            sites.push(Site::new(source, id, "import_id", clause.span));
            sites.push(Site::new(source, id, "alias", occurrence.span));
        }
    }
    if sites.len() > MAX_SITES {
        return Err(super::capacity(
            "project reference sites exceed their limit",
        ));
    }
    sites.sort_by_key(|site| (site.source.path(), site.span.start));
    Ok(sites)
}

/// The token that holds a site. A key inside a literal is a part of its token.
fn token_at(tokens: &[Token], start: usize) -> Result<usize> {
    let at = tokens.partition_point(|token| token.span.end <= start);
    tokens
        .get(at)
        .filter(|token| token.span.start <= start)
        .map(|_| at)
        .ok_or_else(|| invalid(REFUSAL))
}
