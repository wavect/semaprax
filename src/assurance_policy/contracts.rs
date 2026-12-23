//! Clause-level contract comparison for `semaprax.assurance-policy-delta.v2`.
//!
//! An Assurance Manifest obligation names a contract clause by its position
//! (`ensure:0`), so an envelope cannot show that the clause at that position
//! says something else. This module compares the canonical clause texts of the
//! two programs the envelopes were generated from. It compares text, never
//! meaning; `docs/ASSURANCE-POLICY-V1.md` lists what that leaves out.

use std::collections::BTreeMap;

use serde_json::{json, Value};

use crate::ast::{Expr, Function, Program, TypeDeclarationKind};
use crate::doc::contract_text;

struct Contracts {
    name: String,
    requires: Vec<String>,
    ensures: Vec<String>,
}

#[derive(Default)]
pub(super) struct ContractDelta {
    functions: Vec<Value>,
    added: usize,
    changed: usize,
    removed: usize,
    weakened: usize,
    failing: usize,
}

impl ContractDelta {
    pub(super) fn violates_policy(&self) -> bool {
        self.failing > 0
    }

    pub(super) fn into_json(self) -> Value {
        json!({
            "counts": {
                "added": self.added,
                "changed": self.changed,
                "policy_violations": self.failing,
                "removed": self.removed,
                "weakened": self.weakened,
            },
            "functions": self.functions,
        })
    }
}

/// Every function, and every class method as `Class.method`, of one module.
pub(crate) fn functions(program: &Program) -> impl Iterator<Item = (String, &Function)> {
    let methods = program.types.iter().flat_map(|declaration| {
        let methods = match &declaration.kind {
            TypeDeclarationKind::Class { methods, .. } => methods.as_slice(),
            _ => &[],
        };
        methods
            .iter()
            .map(move |method| (format!("{}.{}", declaration.name, method.name), method))
    });
    program
        .functions
        .iter()
        .map(|function| (function.name.clone(), function))
        .chain(methods)
}

/// Every function and class method with its canonical clause texts, by stable
/// identity. The verifier already rejected duplicate identities.
fn contracts(program: &Program) -> BTreeMap<&str, Contracts> {
    let texts = |clauses: &[Expr]| clauses.iter().map(contract_text).collect();
    functions(program)
        .map(|(name, function)| {
            let entry = Contracts {
                name,
                requires: texts(&function.requires),
                ensures: texts(&function.ensures),
            };
            (function.stable_id.as_str(), entry)
        })
        .collect()
}

/// Clauses of `from` left after pairing off each equal text in `other` once.
pub(crate) fn unmatched<'a>(from: &'a [String], other: &[String]) -> Vec<(usize, &'a str)> {
    let mut available: BTreeMap<&str, usize> = BTreeMap::new();
    for text in other {
        *available.entry(text).or_default() += 1;
    }
    from.iter()
        .enumerate()
        .filter_map(|(index, text)| match available.get_mut(text.as_str()) {
            Some(count) if *count > 0 => {
                *count -= 1;
                None
            }
            _ => Some((index, text.as_str())),
        })
        .collect()
}

pub(super) fn compare(base: &Program, candidate: &Program) -> ContractDelta {
    let base = contracts(base);
    let candidate = contracts(candidate);
    let mut delta = ContractDelta::default();
    let mut ids: Vec<&str> = base.keys().chain(candidate.keys()).copied().collect();
    ids.sort_unstable();
    ids.dedup();
    for id in ids {
        let (before, after) = (base.get(id), candidate.get(id));
        let mut clauses = Vec::new();
        for kind in ["requires", "ensures"] {
            compare_kind(kind, before, after, &mut delta, &mut clauses);
        }
        if clauses.is_empty() {
            continue;
        }
        delta.functions.push(json!({
            "base_name": before.map(|function| &function.name),
            "candidate_name": after.map(|function| &function.name),
            "clauses": clauses,
            "function": match (before, after) {
                (Some(_), None) => "removed",
                (None, Some(_)) => "added",
                _ => "kept",
            },
            "stable_id": id,
        }));
    }
    delta
}

fn compare_kind(
    kind: &str,
    before: Option<&Contracts>,
    after: Option<&Contracts>,
    delta: &mut ContractDelta,
    clauses: &mut Vec<Value>,
) {
    let ensures = kind == "ensures";
    let texts = |side: Option<&'_ Contracts>| -> Vec<String> {
        side.map_or_else(Vec::new, |side| {
            if ensures {
                side.ensures.clone()
            } else {
                side.requires.clone()
            }
        })
    };
    let (base_texts, candidate_texts) = (texts(before), texts(after));
    let gone = unmatched(&base_texts, &candidate_texts);
    let new = unmatched(&candidate_texts, &base_texts);
    // A guarantee is certainly no longer stated only when the surviving
    // function states nothing new that could have absorbed it.
    let nothing_replaces =
        ensures && after.is_some() && new.iter().all(|(_, text)| *text == "true");
    let side = |clause: Option<&(usize, &str)>| {
        clause.map(|(index, text)| json!({ "index": index, "text": text }))
    };
    // Pairing is positional among the unmatched clauses. It only labels
    // entries: the verdict depends on whether `gone` (for `ensures`) or `new`
    // (for `requires`) is empty, which no pairing can alter.
    for position in 0..gone.len().max(new.len()) {
        let (old, fresh) = (gone.get(position), new.get(position));
        let change = match (old, fresh) {
            (Some(_), Some(_)) => {
                delta.changed += 1;
                "changed"
            }
            (Some(_), None) => {
                delta.removed += 1;
                "removed"
            }
            _ => {
                delta.added += 1;
                "added"
            }
        };
        let weakened = nothing_replaces
            && old.is_some_and(|(_, text)| {
                *text != "true" && !candidate_texts.iter().any(|kept| kept == text)
            });
        // A new function has no existing callers for its `requires` to break.
        let violates = if ensures {
            old.is_some()
        } else {
            fresh.is_some() && before.is_some()
        };
        delta.weakened += usize::from(weakened);
        delta.failing += usize::from(violates);
        clauses.push(json!({
            "base": side(old),
            "candidate": side(fresh),
            "change": change,
            "kind": kind,
            "policy_violation": violates,
            "weakened": weakened,
        }));
    }
}
