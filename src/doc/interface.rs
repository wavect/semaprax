//! Body-free inventory of authored persistent interfaces.
use serde_json::{json, Value};
use std::collections::BTreeMap;

mod compare;
pub use compare::compare_files;

type Inventory = BTreeMap<String, Value>;

/// Use the same checked declaration model as doc. Generated helpers are
/// filtered by the documentation projection, never by source-span heuristics.
fn inventory(program: &crate::ast::Program) -> Result<Inventory, &'static str> {
    if !program.agents.is_empty()
        || !program.interfaces.is_empty()
        || !program.session_protocols.is_empty()
        || !program.implementations.is_empty()
        || !program.module_uses.is_empty()
        || !program.protocols.is_empty()
    {
        return Err("unsupported_module");
    }
    for f in program.functions.iter().filter(|f| f.explicit_id) {
        if f.is_law()
            || f.session_follows().is_some()
            || f.yields.is_some()
            || f.requires
                .iter()
                .chain(&f.ensures)
                .any(|e| crate::ast::quantifiers::reads(program, e))
        {
            return Err("unsupported_function");
        }
    }
    let mut result = BTreeMap::new();
    let document = super::document(program, &crate::lexer::Comments::default());
    for entry in document.entries.into_iter().filter(|e| e.persistent) {
        if !matches!(entry.kind, "function" | "record" | "variant") {
            return Err("unsupported_declaration");
        }
        let values = |label: &str| -> Vec<String> {
            entry
                .facts
                .iter()
                .find(|f| f.label == label)
                .map_or_else(Vec::new, |f| f.values.clone())
        };
        let parameters = values("Parameters");
        let generics = values("Type parameters");
        let returns = values("Returns");
        if entry.kind == "function" && returns.len() != 1 {
            return Err("unsupported_result");
        }
        let signature = if entry.kind == "function" {
            let generic = if generics.is_empty() {
                String::new()
            } else {
                format!("<{}>", generics.join(", "))
            };
            format!(
                "fn {}{}({}) -> {}",
                entry.name,
                generic,
                parameters.join(", "),
                returns[0]
            )
        } else {
            entry
                .signature
                .lines()
                .take_while(|line| !line.starts_with("    requires "))
                .collect::<Vec<_>>()
                .join("\n")
        };
        let members: Vec<Value> = entry.members.iter().map(|m| json!({
            "kind":m.kind, "id":m.persistent.then_some(&m.id), "name":m.name, "persistent":m.persistent, "signature":m.text,
        })).collect();
        let item = json!({
            "kind":entry.kind, "name":entry.name, "signature":signature,
            "parameters":parameters, "result":returns.first(), "effects":values("Effects"),
            "requires":values("Requires"), "ensures":values("Ensures"),
            "invariants":values("Invariants"), "generics":generics, "members":members,
        });
        if entry.id.is_empty() || result.insert(entry.id, item).is_some() {
            return Err("ambiguous_identity");
        }
    }
    Ok(result)
}
