//! `test --affected-by`: the named cases that can reach a declaration.
//!
//! Call edges are the persistent call index that `query --called-by` and
//! impact use, taken over the linked test closure. Every other declaration a
//! function or type mentions in its checked form (signature and value types,
//! constants, contracts, function values, imports) is an edge too. A target
//! this cannot follow selects the whole suite. A law is a case too.

use std::collections::{BTreeMap, BTreeSet};

use super::{cases, ProjectRevision};
use crate::call_index::PersistentCallIndex;
use crate::diagnostic::Diagnostic;
use crate::hir::ResolvedProgram;

/// What one `--affected-by` request runs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AffectedTests {
    /// Stable IDs of the named cases and laws that can reach a requested
    /// declaration.
    pub cases: Vec<String>,
    /// Named cases the test module declares, and laws of the Project.
    pub available: usize,
    /// Why nothing may be left out; the suite `main` and every case then run.
    pub whole_suite: Option<&'static str>,
}

type Edges = BTreeMap<String, BTreeSet<String>>;

/// Declarations of the project sources: a type or interface with its methods
/// and members, and whether reachability follows its kind.
#[derive(Default)]
struct Declared {
    known: BTreeMap<String, bool>,
    members: BTreeMap<String, BTreeSet<String>>,
}

fn declared(revision: &ProjectRevision) -> Result<Declared, Vec<Diagnostic>> {
    const FOLLOWED: [&str; 7] = [
        "function",
        "method",
        "record",
        "class",
        "variant",
        "resource",
        "interface",
    ];
    let mut declared = Declared::default();
    for source in revision.sources() {
        if source.source_graph_schema() == "semaprax.native-law.v1" {
            continue;
        }
        let (program, comments) = crate::parse_with_comments(source.source(), source.path())
            .map_err(|error| vec![error])?;
        for entry in crate::doc::document(&program, &comments).entries {
            let followed = FOLLOWED.contains(&entry.kind);
            for owner in entry.facts.iter().filter(|fact| fact.label == "Owner") {
                for owner in &owner.values {
                    declared
                        .members
                        .entry(owner.clone())
                        .or_default()
                        .insert(entry.id.clone());
                }
            }
            for member in entry.members.iter().filter(|member| !member.id.is_empty()) {
                declared.known.insert(member.id.clone(), followed);
                declared
                    .members
                    .entry(entry.id.clone())
                    .or_default()
                    .insert(member.id.clone());
            }
            declared.known.insert(entry.id, followed);
        }
    }
    Ok(declared)
}

/// Every declaration identity in the checked form of one value. Reading the
/// `Debug` form covers each node kind, including ones added later.
fn mentions(value: &impl std::fmt::Debug, into: &mut BTreeSet<String>) {
    let text = format!("{value:?}");
    for rest in text.split("DeclarationId(\"").skip(1) {
        if let Some(end) = rest.find('"') {
            into.insert(rest[..end].to_owned());
        }
    }
}

fn edges(program: &ResolvedProgram, index: &PersistentCallIndex) -> Edges {
    let mut edges = Edges::new();
    for (owner, callees) in index.calls_by_owner() {
        edges
            .entry(owner.as_str().to_owned())
            .or_default()
            .extend(callees.iter().map(|callee| callee.as_str().to_owned()));
    }
    for function in &program.functions {
        let into = edges.entry(function.id.as_str().to_owned()).or_default();
        mentions(&function.params, into);
        mentions(&function.return_type, into);
        mentions(&function.requires, into);
        mentions(&function.ensures, into);
        mentions(&function.body, into);
    }
    for template in &program.function_templates {
        let into = edges.entry(template.id.as_str().to_owned()).or_default();
        mentions(template, into);
    }
    for instance in &program.function_instances {
        let into = edges
            .entry(instance.template.as_str().to_owned())
            .or_default();
        mentions(&instance.type_arguments, into);
        mentions(&instance.function.body, into);
    }
    for declaration in &program.types {
        let id = declaration.id.as_str().to_owned();
        let invariant = format!("{id}#invariant");
        let has_invariant = edges.contains_key(&invariant);
        let into = edges.entry(id).or_default();
        mentions(&declaration.kind, into);
        if has_invariant {
            into.insert(invariant);
        }
    }
    edges
}

/// Whether `from` reaches a target without entering a declaration of `stop`.
fn reaches(edges: &Edges, from: &str, targets: &BTreeSet<String>, stop: &BTreeSet<&str>) -> bool {
    let mut seen = BTreeSet::from([from]);
    let mut pending = vec![from];
    while let Some(id) = pending.pop() {
        if targets.contains(id) {
            return true;
        }
        for next in edges.get(id).into_iter().flatten() {
            if !stop.contains(next.as_str()) && seen.insert(next) {
                pending.push(next);
            }
        }
    }
    false
}

impl ProjectRevision {
    /// The named test cases and laws that can reach any of `ids`.
    pub fn affected_test_cases(&self, ids: &[String]) -> Result<AffectedTests, Vec<Diagnostic>> {
        let program = self.test_program();
        let declared = declared(self)?;
        let linked: BTreeSet<&str> = program
            .declarations
            .declarations()
            .map(|declaration| declaration.id.as_str())
            .collect();
        let mut targets = BTreeSet::new();
        let mut followed = true;
        for id in ids {
            let known = declared.known.get(id);
            if known.is_none() && !linked.contains(id.as_str()) {
                let nearest = declared.known.keys().min_by_key(|candidate| {
                    crate::source_verify::edit_distance(id.as_bytes(), candidate.as_bytes())
                });
                return Err(vec![Diagnostic::io(
                    "SPX-F117",
                    format!(
                        "test --affected-by `{id}` names no declaration; the nearest stable ID is `{}`",
                        nearest.map_or(program.entrypoint.as_str(), String::as_str)
                    ),
                )]);
            }
            followed &= known.copied().unwrap_or(true);
            targets.insert(id.clone());
            targets.extend(declared.members.get(id).into_iter().flatten().cloned());
            // A changed field or case changes its type.
            for (owner, members) in &declared.members {
                let method = program.functions.iter().any(|f| f.id.as_str() == id);
                if !method && members.contains(id) {
                    targets.insert(owner.clone());
                }
            }
        }
        let module = self.manifest().test_module();
        let available: Vec<&str> = cases::case_selection(self, program, module)
            .map(|function| function.id.as_str())
            .collect();
        let law_sources = self.law_sources()?;
        let laws: Vec<&str> = law_sources
            .iter()
            .flat_map(|source| &source.functions)
            .filter(|function| function.is_law())
            .map(|law| law.stable_id.as_str())
            .collect();
        let whole = |reason| {
            Ok(AffectedTests {
                cases: available
                    .iter()
                    .chain(&laws)
                    .map(|id| (*id).to_owned())
                    .collect(),
                available: available.len() + laws.len(),
                whole_suite: Some(reason),
            })
        };
        if !followed {
            return whole("reachability of this declaration kind is not tracked");
        }
        let Ok(index) = PersistentCallIndex::build(program) else {
            return whole("the call graph of the test closure is unavailable");
        };
        let mut edges = edges(program, &index);
        let case_ids: BTreeSet<&str> = available.iter().copied().collect();
        if reaches(&edges, program.entrypoint.as_str(), &targets, &case_ids) {
            return whole("the suite entry reaches it outside the named cases");
        }
        let mut cases: Vec<String> = available
            .iter()
            .filter(|case| reaches(&edges, case, &targets, &BTreeSet::new()))
            .map(|id| (*id).to_owned())
            .collect();
        // The entry program holds the laws of the modules that no test reaches.
        let holds = |program: &ResolvedProgram, law: &str| {
            program.functions.iter().any(|f| f.id.as_str() == law)
        };
        let entry = self.entry_program();
        let mut entry_followed = false;
        if laws.iter().any(|law| !holds(program, law)) {
            if let Ok(index) = PersistentCallIndex::build(entry) {
                entry_followed = true;
                for (owner, callees) in self::edges(entry, &index) {
                    edges.entry(owner).or_default().extend(callees);
                }
            }
        }
        // A law that neither program holds cannot be followed, so it runs.
        cases.extend(
            laws.iter()
                .filter(|law| {
                    let followed = holds(program, law) || (entry_followed && holds(entry, law));
                    !followed || reaches(&edges, law, &targets, &BTreeSet::new())
                })
                .map(|id| (*id).to_owned()),
        );
        Ok(AffectedTests {
            cases,
            available: available.len() + laws.len(),
            whole_suite: None,
        })
    }
}
