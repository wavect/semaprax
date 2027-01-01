//! Bounded projections from already authenticated package source.
use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{json, Value};

use crate::diagnostic::Diagnostic;

fn parse(source: &str) -> Result<(crate::ast::Program, crate::lexer::Comments), Vec<Diagnostic>> {
    crate::parse_with_comments(source, Path::new("semaprax.spx")).map_err(|error| vec![error])
}

/// The linker's written-identity targets, without source bodies or comments.
pub(super) fn exports(source: &str) -> Result<Vec<Value>, Vec<Diagnostic>> {
    let (program, comments) = parse(source)?;
    let doc = crate::doc::document(&program, &comments);
    let mut result = Vec::new();
    for entry in doc.entries {
        if !entry.persistent
            || !matches!(
                entry.kind,
                "function" | "record" | "variant" | "class" | "resource" | "protocol"
            )
        {
            continue;
        }
        let facts = |label| {
            entry
                .facts
                .iter()
                .find(|fact| fact.label == label)
                .map_or_else(Vec::new, |fact| fact.values.clone())
        };
        let requires = facts("Requires");
        let ensures = facts("Ensures");
        let effects = facts("Effects");
        result.push(json!({
            "id": entry.id, "kind": entry.kind, "name": entry.name,
            "signature": entry.signature, "requires": requires,
            "ensures": ensures, "effects": effects,
        }));
    }
    result.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    Ok(result)
}

/// Direct imports naming a provider module, ordered independently of source order.
pub(super) fn aliases(
    sources: &[&str],
) -> Result<std::collections::BTreeMap<String, Vec<Value>>, Vec<Diagnostic>> {
    let mut rows = BTreeSet::new();
    for source in sources {
        let (mut program, _) = parse(source)?;
        for import in std::mem::take(&mut program.module_uses) {
            rows.insert((
                import.target_module,
                program.module.clone(),
                import.persistent_id,
                import.alias,
            ));
        }
    }
    let mut result = std::collections::BTreeMap::new();
    for (provider, module, id, alias) in rows {
        result
            .entry(provider)
            .or_insert_with(Vec::new)
            .push(json!({"module": module, "id": id, "alias": alias}));
    }
    Ok(result)
}
