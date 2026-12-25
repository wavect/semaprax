//! Certificates for `ensures` clauses that hold on every run
//! (`semaprax.contract-certificate.v1`, rule `linear-paths.v1`, #3017).
//!
//! A certificate names one clause by function and digest, the source file it
//! was made from, and for each obligation of the clause the facts to add up.
//! Replaying walks the function again and does that addition; it never
//! searches and does not use the prover behind `check --contract-verdict`.
//! See `docs/CONTRACT-CERTIFICATE-V1.md`.

mod produce;
mod replay;

use std::collections::BTreeMap;

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::hir::ResolvedFunction;
use crate::project::{CheckedModule, ProjectSource};

pub const CONTRACT_CERTIFICATE_SCHEMA: &str = "semaprax.contract-certificate.v1";
pub const CONTRACT_CERTIFICATE_RULE: &str = "linear-paths.v1";
/// The evidence file of a Project, beside `semaprax.toml`.
pub const CONTRACT_CERTIFICATE_FILE: &str = "semaprax.proof.json";
pub const MAX_CONTRACT_CERTIFICATE_BYTES: usize = 1024 * 1024;
pub const CONTRACT_CERTIFICATE_SCOPE: &str =
    "the named ensures clauses, on every run that meets requires and returns";
pub const CONTRACT_CERTIFICATE_PREMISES: &str =
    "the checker itself, and arithmetic that stops instead of wrapping; nothing about the \
     host, foreign functions, other compiled targets or their ABI";

/// One checked function and the text of the source file that declares it.
#[derive(Clone, Copy)]
pub struct CertifiedSource<'a> {
    pub text: &'a str,
    pub function: &'a ResolvedFunction,
}

/// The functions of a Project's checked modules, each with its source text.
pub fn certified_sources<'a>(
    sources: &'a [ProjectSource],
    modules: &[CheckedModule<'a>],
) -> Vec<CertifiedSource<'a>> {
    let mut functions = Vec::new();
    for module in modules {
        let Some(source) = sources.iter().find(|source| source.path() == module.path) else {
            continue;
        };
        let text = source.source();
        functions.extend(
            module
                .functions
                .iter()
                .map(|&function| CertifiedSource { text, function }),
        );
    }
    functions
}

/// One `ensures` clause; `clause` counts from zero within its function.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CertificateClause {
    pub function: String,
    pub clause: usize,
    pub text: String,
}

/// Which clauses a certificate file settles and which it says nothing about.
#[derive(Debug, Default)]
pub struct ReplayedCertificates {
    pub replayed: Vec<CertificateClause>,
    pub without: Vec<CertificateClause>,
}

fn digest(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for (index, part) in parts.iter().enumerate() {
        if index > 0 {
            hasher.update([0]);
        }
        hasher.update(part.as_bytes());
    }
    let hex: String = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    format!("sha256:{hex}")
}

/// The clause as written, so the digest does not depend on a compiler.
fn clause(source: CertifiedSource<'_>, index: usize) -> (CertificateClause, String) {
    let span = source.function.ensures[index].span;
    let text = source.text.get(span.start..span.end).unwrap_or_default();
    let function = source.function.id.as_str().to_owned();
    let digest = digest(&["semaprax.contract-clause.v1", &function, text]);
    let text = text.to_owned();
    let clause = CertificateClause {
        function,
        clause: index,
        text,
    };
    (clause, digest)
}

/// Why `implementation` states a weaker contract than `interface`, under the
/// same rule; nothing when every required clause is shown. A clause the rule
/// cannot read or show counts as weaker.
pub fn weaker_contract(
    interface: &ResolvedFunction,
    implementation: &ResolvedFunction,
) -> Vec<String> {
    let signature = |function: &ResolvedFunction| {
        let params: Vec<_> = function.params.iter().map(|p| p.ty.clone()).collect();
        (params, function.return_type.clone())
    };
    if signature(interface) != signature(implementation) {
        return vec!["the parameter or result types differ".to_owned()];
    }
    if !implementation.effects.is_empty() || implementation.yields.is_some() {
        return vec!["the implementation has effects".to_owned()];
    }
    let unshown = |rows: Vec<Option<Vec<replay::Obligation>>>, reason: &'static str| {
        rows.into_iter()
            .enumerate()
            .filter_map(move |(index, obligations)| {
                let shown = obligations.is_some_and(|obligations| {
                    obligations
                        .iter()
                        .all(|obligation| produce::combination(obligation).is_some())
                });
                (!shown).then(|| reason.replace('#', &index.to_string()))
            })
    };
    let requires = unshown(
        replay::preconditions(interface, implementation),
        "requires[#] may refuse a call that the interface admits",
    );
    let ensures = unshown(
        replay::postconditions(interface, implementation),
        "the interface's ensures[#] is not implied by the implementation's ensures",
    );
    requires.chain(ensures).collect()
}

/// The certificate file for every clause the rule can show.
pub fn certify_contracts(functions: &[CertifiedSource<'_>]) -> String {
    let mut certificates = Vec::new();
    for &source in functions {
        for (index, obligations) in replay::obligations(source.function).into_iter().enumerate() {
            let Some(obligations) = obligations else {
                continue;
            };
            let combinations: Option<Vec<Value>> = obligations
                .iter()
                .map(|obligation| {
                    let (facts, goal) = produce::combination(obligation)?;
                    Some(json!({"facts": facts, "goal": goal}))
                })
                .collect();
            let Some(combinations) = combinations else {
                continue;
            };
            let (clause, clause_digest) = clause(source, index);
            certificates.push(json!({
                "function": clause.function,
                "clause": index,
                "clause_digest": clause_digest,
                "source_digest": digest(&[source.text]),
                "obligations": combinations,
            }));
        }
    }
    let file = json!({
        "schema": CONTRACT_CERTIFICATE_SCHEMA,
        "rule": CONTRACT_CERTIFICATE_RULE,
        "scope": CONTRACT_CERTIFICATE_SCOPE,
        "premises": CONTRACT_CERTIFICATE_PREMISES,
        "certificates": certificates,
    });
    format!("{file}\n")
}

/// Whether `combinations` shows every obligation, in order.
fn replays(obligations: &[replay::Obligation], combinations: &Value) -> Option<bool> {
    let combinations = combinations.as_array()?;
    if combinations.len() != obligations.len() {
        return Some(false);
    }
    for (obligation, combination) in obligations.iter().zip(combinations) {
        let facts: Option<Vec<(usize, u64)>> = combination
            .get("facts")?
            .as_array()?
            .iter()
            .map(|fact| match fact.as_array()?.as_slice() {
                [index, multiplier] => {
                    Some((usize::try_from(index.as_u64()?).ok()?, multiplier.as_u64()?))
                }
                _ => None,
            })
            .collect();
        if !replay::holds(obligation, &facts?, combination.get("goal")?.as_u64()?) {
            return Some(false);
        }
    }
    Some(true)
}

/// Replay every certificate of `file` against `functions`. A certificate that
/// names no clause of them, was made from other bytes, or does not add up is
/// an error.
pub fn replay_contract_certificates(
    file: &str,
    functions: &[CertifiedSource<'_>],
) -> Result<ReplayedCertificates, String> {
    let malformed = || "the contract certificate file is malformed".to_owned();
    if file.len() > MAX_CONTRACT_CERTIFICATE_BYTES {
        return Err("the contract certificate file is larger than 1 MiB".to_owned());
    }
    let file: Value = serde_json::from_str(file).map_err(|_| malformed())?;
    let field = |name: &str| file.get(name).and_then(Value::as_str);
    if field("schema") != Some(CONTRACT_CERTIFICATE_SCHEMA)
        || field("rule") != Some(CONTRACT_CERTIFICATE_RULE)
    {
        return Err(format!(
            "expected schema {CONTRACT_CERTIFICATE_SCHEMA} with rule {CONTRACT_CERTIFICATE_RULE}"
        ));
    }
    let mut named = BTreeMap::new();
    for entry in file
        .get("certificates")
        .and_then(Value::as_array)
        .ok_or_else(malformed)?
    {
        let function = entry.get("function").and_then(Value::as_str);
        let index = entry.get("clause").and_then(Value::as_u64);
        let (function, index) = function.zip(index).ok_or_else(malformed)?;
        let index = usize::try_from(index).map_err(|_| malformed())?;
        if named.insert((function, index), entry).is_some() {
            return Err(format!(
                "two certificates name ensures {index} of {function}"
            ));
        }
    }
    let mut result = ReplayedCertificates::default();
    for &source in functions {
        let function = source.function.id.as_str();
        if source.function.ensures.is_empty() {
            continue;
        }
        let mut obligations = replay::obligations(source.function);
        for (index, obligations) in obligations.drain(..).enumerate() {
            let (clause, clause_digest) = clause(source, index);
            let Some(entry) = named.remove(&(function, index)) else {
                result.without.push(clause);
                continue;
            };
            let field = |name: &str| entry.get(name).and_then(Value::as_str);
            if field("clause_digest") != Some(&clause_digest)
                || field("source_digest") != Some(&digest(&[source.text]))
            {
                return Err(format!(
                    "stale certificate: ensures {index} of {function} or its source changed"
                ));
            }
            let holds = obligations
                .zip(entry.get("obligations"))
                .and_then(|(obligations, combinations)| replays(&obligations, combinations));
            if holds != Some(true) {
                return Err(format!(
                    "certificate fails to replay: ensures {index} of {function}"
                ));
            }
            result.replayed.push(clause);
        }
    }
    if let Some((function, index)) = named.keys().next() {
        return Err(format!(
            "stale certificate: there is no ensures {index} of {function}"
        ));
    }
    Ok(result)
}
