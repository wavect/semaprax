//! Certificates for `ensures` clauses that hold on every run
//! (`semaprax.contract-certificate.v1`, rule `linear-paths.v1`, #3017).
//!
//! A certificate names one clause by function and digest, the source file it
//! was made from, and for each obligation of the clause the facts to add up.
//! Replaying walks the function again and does that addition; it never
//! searches and does not use the prover behind `check --contract-verdict`.
//! Callee clauses that it takes as true are listed under `assumes`.
//! See `docs/CONTRACT-CERTIFICATE-V1.md`.

mod produce;
mod replay;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::hir::{ResolvedExpr, ResolvedFunction};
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
    /// The callee clauses that the certificate takes as true, as
    /// `<function> <requires or ensures>[<index>]`.
    pub assumes: Vec<String>,
}

/// A clause that a caller has seen proved, by the rule that proved it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ProvedClause {
    pub function: String,
    pub phase: &'static str,
    pub clause: usize,
    pub rule: &'static str,
}

/// A proved clause that has no certificate, and why the rule has none.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LeftOutClause {
    pub proved: ProvedClause,
    pub reason: &'static str,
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
fn clause(source: CertifiedSource<'_>, clause: &ResolvedExpr) -> (String, String) {
    let span = clause.span;
    let text = source.text.get(span.start..span.end).unwrap_or_default();
    let function = source.function.id.as_str();
    let digest = digest(&["semaprax.contract-clause.v1", function, text]);
    (text.to_owned(), digest)
}

/// The functions that a certificate may name or assume from.
struct Program<'a> {
    sources: BTreeMap<&'a str, CertifiedSource<'a>>,
    callees: replay::Callees<'a>,
}

impl<'a> Program<'a> {
    fn new(functions: &[CertifiedSource<'a>]) -> Self {
        let sources: BTreeMap<_, _> = functions
            .iter()
            .map(|&source| (source.function.id.as_str(), source))
            .collect();
        let callees = sources
            .iter()
            .map(|(&id, source)| (id, source.function))
            .collect();
        Self { sources, callees }
    }

    /// The `assumes` rows of `premises`, each with its clause digest.
    fn assumes(&self, premises: &[replay::Premise]) -> Value {
        premises
            .iter()
            .filter_map(|(function, phase, index)| {
                let source = *self.sources.get(function.as_str())?;
                let clauses = match *phase {
                    "requires" => &source.function.requires,
                    _ => &source.function.ensures,
                };
                let (_, digest) = clause(source, clauses.get(*index)?);
                Some(json!({
                    "function": function, "phase": phase,
                    "clause": index, "clause_digest": digest,
                }))
            })
            .collect()
    }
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

/// The certificate file for every clause the rule can show, and those of
/// `proved` that it leaves out. The file names the latter under `left_out`.
pub fn certify_contracts(
    functions: &[CertifiedSource<'_>],
    proved: &[ProvedClause],
) -> (String, Vec<LeftOutClause>) {
    let program = Program::new(functions);
    let mut certificates = Vec::new();
    let mut certified = BTreeSet::new();
    let mut reasons = BTreeMap::new();
    for &source in functions {
        if source.function.ensures.is_empty() {
            continue;
        }
        let function = source.function.id.as_str();
        let heads = produce::heads(source.function, &program.callees);
        let rows = replay::obligations(source.function, &program.callees, &heads);
        let assumes = program.assumes(&rows.assumed);
        let kept: Vec<_> = rows.kept.iter().map(|kept| &kept.obligation).collect();
        for (index, obligations) in rows.clauses.into_iter().enumerate() {
            let obligations = match obligations {
                Ok(obligations) => obligations,
                Err(reason) => {
                    reasons.insert((function, index), reason);
                    continue;
                }
            };
            let combinations: Option<Vec<Value>> = kept
                .iter()
                .copied()
                .chain(&obligations)
                .map(|obligation| {
                    let (facts, goal) = produce::combination(obligation)?;
                    Some(json!({"facts": facts, "goal": goal}))
                })
                .collect();
            let Some(combinations) = combinations else {
                reasons.insert(
                    (function, index),
                    "no linear combination of the facts shows it",
                );
                continue;
            };
            let (_, clause_digest) = clause(source, &source.function.ensures[index]);
            certified.insert((function, index));
            let mut certificate = json!({
                "function": function,
                "clause": index,
                "clause_digest": clause_digest,
                "source_digest": digest(&[source.text]),
                "assumes": assumes,
                "obligations": combinations,
            });
            if !heads.is_empty() {
                certificate["loops"] = listed(&heads);
            }
            certificates.push(certificate);
        }
    }
    let left_out: Vec<LeftOutClause> = proved
        .iter()
        .filter_map(|proved| {
            let key = (proved.function.as_str(), proved.clause);
            let reason = match proved.phase {
                "ensures" if certified.contains(&key) => return None,
                "ensures" => reasons
                    .get(&key)
                    .copied()
                    .unwrap_or("a generic function or one without a source"),
                _ => "certificates are for ensures clauses only",
            };
            Some(LeftOutClause {
                proved: proved.clone(),
                reason,
            })
        })
        .collect();
    let rows: Vec<Value> = left_out
        .iter()
        .map(|left| {
            json!({
                "function": left.proved.function, "phase": left.proved.phase,
                "clause": left.proved.clause, "rule": left.proved.rule,
                "reason": left.reason,
            })
        })
        .collect();
    let file = json!({
        "schema": CONTRACT_CERTIFICATE_SCHEMA,
        "rule": CONTRACT_CERTIFICATE_RULE,
        "scope": CONTRACT_CERTIFICATE_SCOPE,
        "premises": CONTRACT_CERTIFICATE_PREMISES,
        "certificates": certificates,
        "left_out": rows,
    });
    (format!("{file}\n"), left_out)
}

/// The `loops` rows of a certificate.
fn listed(heads: &replay::Heads) -> Value {
    heads
        .iter()
        .map(|(site, head)| {
            let facts: Vec<Value> = head
                .facts
                .iter()
                .map(|fact| json!({"terms": fact.terms, "constant": fact.constant}))
                .collect();
            json!({"loop": site, "changed": head.changed, "facts": facts})
        })
        .collect()
}

/// The loop heads a certificate lists; without `loops` it lists none.
fn stated(entry: &Value) -> Option<replay::Heads> {
    let mut heads = replay::Heads::new();
    let Some(rows) = entry.get("loops") else {
        return Some(heads);
    };
    for row in rows.as_array()? {
        let changed = row.get("changed")?.as_array()?;
        let changed = changed
            .iter()
            .map(|name| name.as_str().map(str::to_owned))
            .collect::<Option<_>>()?;
        let mut facts = Vec::new();
        for fact in row.get("facts")?.as_array()? {
            let terms = fact
                .get("terms")?
                .as_array()?
                .iter()
                .map(|term| match term.as_array()?.as_slice() {
                    [name, coefficient] => Some((name.as_str()?.to_owned(), coefficient.as_i64()?)),
                    _ => None,
                })
                .collect::<Option<_>>()?;
            let constant = fact.get("constant")?.as_i64()?;
            facts.push(replay::Fact { terms, constant });
        }
        let site = row.get("loop")?.as_str()?.to_owned();
        let head = replay::Head { changed, facts };
        if heads.insert(site, head).is_some() {
            return None;
        }
    }
    Some(heads)
}

/// Whether `combinations` shows every obligation, in order.
fn replays<'a>(
    obligations: impl ExactSizeIterator<Item = &'a replay::Obligation>,
    combinations: &Value,
) -> Option<bool> {
    let combinations = combinations.as_array()?;
    if combinations.len() != obligations.len() {
        return Some(false);
    }
    for (obligation, combination) in obligations.zip(combinations) {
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
    let program = Program::new(functions);
    let mut result = ReplayedCertificates::default();
    for &source in functions {
        let function = source.function.id.as_str();
        if source.function.ensures.is_empty() {
            continue;
        }
        for (index, ensured) in source.function.ensures.iter().enumerate() {
            let (text, clause_digest) = clause(source, ensured);
            let mut clause = CertificateClause {
                function: function.to_owned(),
                clause: index,
                text,
                assumes: Vec::new(),
            };
            let Some(entry) = named.remove(&(function, index)) else {
                result.without.push(clause);
                continue;
            };
            let failing = || format!("certificate fails to replay: ensures {index} of {function}");
            let heads = stated(entry).ok_or_else(malformed)?;
            let rows = replay::obligations(source.function, &program.callees, &heads);
            let field = |name: &str| entry.get(name).and_then(Value::as_str);
            if field("clause_digest") != Some(&clause_digest)
                || field("source_digest") != Some(&digest(&[source.text]))
                || entry.get("assumes") != Some(&program.assumes(&rows.assumed))
            {
                return Err(format!(
                    "stale certificate: ensures {index} of {function}, its source or a \
                     clause it assumes changed"
                ));
            }
            let obligations = rows.clauses.get(index).and_then(|rows| rows.as_ref().ok());
            let holds = obligations
                .filter(|_| !rows.refused)
                .zip(entry.get("obligations"))
                .and_then(|(obligations, combinations)| {
                    let kept = rows.kept.iter().map(|kept| &kept.obligation);
                    let all: Vec<_> = kept.chain(obligations).collect();
                    replays(all.into_iter(), combinations)
                });
            if holds != Some(true) {
                return Err(failing());
            }
            clause.assumes = rows
                .assumed
                .iter()
                .map(|(function, phase, index)| format!("{function} {phase}[{index}]"))
                .collect();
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
