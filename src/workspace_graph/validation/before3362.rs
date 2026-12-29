//! The previous owned expected rows, compiled through the same module
//! receiver and compared with the current path through release.
use super::*;

type Owned = BTreeMap<String, WorkspaceDeclarationFact>;

impl WorkspaceValidationIndex {
    pub(super) fn record_module_before3362(
        &mut self,
        module: &str,
        resolved: &hir::ResolvedProgram,
        programs: &[Program],
    ) -> Result<(), Vec<Diagnostic>> {
        let authored = super::index_authored(programs)?;
        self.record_with::<Owned>(module, resolved, programs, &authored, None)
    }
}

impl ExpectedRows for Owned {
    fn check_rows(&self, actual: &CompilerRows<'_>) -> Result<(), Vec<Diagnostic>> {
        compiler_matches(actual, self)
    }
}

type ExpectedIter<'a> = std::collections::btree_map::Iter<'a, String, WorkspaceDeclarationFact>;
type Pairs<'a> = std::iter::Zip<ActualIter<'a>, ExpectedIter<'a>>;

pub(super) const PAIR_SETUP: usize = size_of::<ActualIter<'_>>()
    + size_of::<ExpectedIter<'_>>()
    + size_of::<Pairs<'_>>()
    + 2 * size_of::<&()>()
    + 2 * size_of::<usize>();
pub(super) const PAIR_STEP: usize =
    size_of::<&mut Pairs<'_>>() + size_of::<Option<<Pairs<'_> as Iterator>::Item>>();

pub(super) fn compiler_matches(
    actual: &CompilerRows<'_>,
    expected: &BTreeMap<String, WorkspaceDeclarationFact>,
) -> Result<(), Vec<Diagnostic>> {
    compiler_charge(PAIR_SETUP)?;
    if actual.len() == expected.len() {
        let mut pairs = actual.iter().zip(expected);
        loop {
            compiler_charge(PAIR_STEP)?;
            let Some(((id, declaration), (key, fact))) = pairs.next() else {
                return Ok(());
            };
            if *id != key.as_str()
                || declaration.kind != fact.kind
                || declaration.identity_origin != fact.origin
                || declaration.owner.as_ref().map(hir::DeclarationId::as_str)
                    != fact.owner.as_deref()
                || fact.path.is_some()
                || fact.module.is_some()
            {
                break;
            }
        }
    }
    Err(vec![graph_error(
        "SPX-G173",
        "compiler-owned prelude declaration facts disagree with the independent prelude map",
    )])
}

// End of the owned comparison.
pub(super) fn previous_validation() -> String {
    let authenticated = crate::source_reflows::original_fixture_source(
        "src/workspace_graph/validation.rs",
        "a5b75dfa82ea52fe6e8b17d68f70af9f54d583acc34985fa5d957f9e5adafd15",
        include_str!("../validation.rs"),
    );
    let source = authenticated
        .strip_suffix("#[cfg(test)]\nmod before3362;\n")
        .unwrap();
    let old = include_str!("before3362.rs");
    let mut previous = source.to_owned();
    for (start, end, replacement) in [
        ("// The shared emitter returns", "// Map receiver, borrowed key",
          &old[old.find("fn compiler_matches(").unwrap()..old.find("// End of the owned comparison.").unwrap()]),
        ("type ModuleFact =", "const ROW_STEP",
          &old[old.find("type ExpectedIter").unwrap()..old.find("pub(super) const PAIR_SETUP").unwrap()]),
        ("        self.record_with::<ModulePrelude>", "        let source = programs", ""),
        ("        let expected_module_compiler =", "        let synthetic_main =",
         "        let expected_module_compiler = prelude_binding::expected_module_declaration_facts(\n            source,\n            programs,\n            resolved_record_iterator,\n        )?;\n"),
    ] {
        let begin = previous.find(start).unwrap();
        let finish = begin + previous[begin..].find(end).unwrap();
        previous.replace_range(begin..finish, replacement);
    }
    previous
        .replace("record_declarations::<F>", "record_declarations")
        .replace(
            "record_declarations<F: ExpectedRows>",
            "record_declarations",
        )
        .replace(
            "expected_module_compiler.check_rows(&compiler)",
            "compiler_matches(&compiler, &expected_module_compiler)",
        )
}

#[test]
fn previous_receiver_emitter_and_measurements_remain_bound() {
    use sha2::{Digest, Sha256};
    let hash = |source: &str| format!("{:x}", crate::digest_hex::LowerHex(Sha256::digest(source)));
    assert_eq!(
        hash(&previous_validation()),
        "ebc03eba9eb025dde94272e9eb08f38b0f64f008fd0d5a3d791da69c7d2f3a40"
    );
    let controls = crate::source_reflows::original_fixture_source(
        "src/workspace_graph/validation/before3348.rs",
        "e548f8a8d666b2b21218f3364557fcb69ef5bf978dd62b994d861449297c5e19",
        include_str!("before3348.rs"),
    )
    .replace(
        "use super::before3362::{compiler_matches, PAIR_SETUP, PAIR_STEP};\n",
        "",
    )
    .replace(
        "let prior = super::before3362::previous_validation();\n    let current = prior",
        "let current = include_str!(\"../validation.rs\")",
    )
    .replace("record_module_before3362(", "record_module(");
    assert_eq!(
        hash(&controls),
        "2411bf16ebd4903d029d5a853b34a288795c78defd0730efb0d79df10418a849"
    );
    let source = include_str!("../prelude_binding.rs");
    let previous = [
        &source[..source.find("// Only the per-module receiver").unwrap()],
        &source[source.find("pub(super) fn emit_base<").unwrap()..],
    ].concat()
        .replace("emit_base<F: PreludeFacts>", "expected_declaration_facts")
        .replace("emit_module<F: PreludeFacts>", "expected_module_declaration_facts")
        .replace("emit_profile<F: PreludeFacts>", "expected_declaration_facts_for")
        .replace("emit_base::<F>", "expected_declaration_facts")
        .replace("emit_profile::<F>", "expected_declaration_facts_for")
        .replace("Result<F, Vec<Diagnostic>>", "Result<BTreeMap<String, WorkspaceDeclarationFact>, Vec<Diagnostic>>")
        .replace("F::empty()?", "BTreeMap::new()")
        .replace("F::row(", "insert_expected_compiler_declaration(")
        .replace("fn insert_collection_facts<F: PreludeFacts>(facts: &mut F)", "fn insert_collection_facts(\n    facts: &mut BTreeMap<String, WorkspaceDeclarationFact>,\n)");
    assert_eq!(
        hash(&previous),
        "cc74925b807aac3631d5cfbcefc5c642c2e8fa80eec54ee7edad4f0fc40a317b"
    );
}

use crate::bounded_output::{self, with_limit_usage_refusal, ReservationStage};
use crate::test_allocation_observer::measure;
use crate::workspace_graph::MAX_BUILDER_BYTES;
use prelude_binding::PreludeFacts;

const BASE: &str = r#"module top.identity;
@id("top.main") fn main() -> i64 { 7 }
"#;
const STREAM: &str = r#"module stream.input;
permit { process.stdin.read }
@id("stream.inspect") fn inspect() -> bool uses { process.stdin.read } {
    let reader = stdin_stream_open(); stdin_stream_eof(reader)
}
@id("input.main") fn main() -> i64 { 0 }
"#;

fn fixture(source: &str) -> ([Program; 1], hir::ResolvedProgram) {
    let program = crate::parse(source, "module.spx").unwrap();
    let resolved = hir::resolve(&program).unwrap();
    ([program], resolved)
}

#[test]
fn complete_owned_and_borrowed_expected_receivers_through_drop() {
    for source in [BASE, STREAM] {
        let (programs, resolved) = fixture(source);
        let facts =
            prelude_binding::expected_module_declaration_facts(&programs[0], &programs, false)
                .unwrap();
        let count = facts.len();
        assert_eq!(
            facts.contains_key(crate::stdin_stream_ops::READER_ID),
            source == STREAM
        );
        let old_charge = facts
            .iter()
            .map(|(key, fact)| {
                2 * size_of::<(String, WorkspaceDeclarationFact)>()
                    + key.len()
                    + fact.owner.as_ref().map_or(0, String::len)
            })
            .sum::<usize>()
            + PAIR_SETUP
            + (count + 1) * PAIR_STEP;
        let new_charge = 3 * size_of::<ModulePrelude>()
            + count
                * (3 * size_of::<(&str, ModuleFact)>()
                    + size_of::<&mut ModulePrelude>()
                    + size_of::<Option<ModuleFact>>())
            + super::PAIR_SETUP
            + (count + 1) * super::PAIR_STEP;
        let run = |current: bool| {
            let mut receiver = WorkspaceValidationIndex::new(&programs)?;
            let name = &programs[0].module;
            if current {
                receiver.record_module(name, &resolved, &programs)?;
            } else {
                receiver.record_module_before3362(name, &resolved, &programs)?;
            }
            receiver.validate_stub_signatures(&programs)?;
            receiver.finish(&programs)
        };
        let expected = run(false).unwrap();
        assert_eq!(run(true).unwrap(), expected);
        let observe = |current, limit| {
            with_limit_usage_refusal(limit, || {
                measure(|| {
                    let result = run(current);
                    let same = result.as_ref() == Ok(&expected);
                    drop(result);
                    same
                })
            })
        };
        for reverse in [false, true] {
            let a = observe(reverse, MAX_BUILDER_BYTES);
            let b = observe(!reverse, MAX_BUILDER_BYTES);
            let (old, new) = if reverse { (b, a) } else { (a, b) };
            assert_eq!(old.2 + new_charge, new.2 + old_charge);
            assert!(new.2 < old.2);
            assert!(new.0 .1.allocated < old.0 .1.allocated);
            assert!(new.0 .1.allocations < old.0 .1.allocations);
            eprintln!("3362 compiler={count} previous={old_charge} borrowed={new_charge} old={old:?} new={new:?}");
            for (current, ((same, observed), refused, exact, first)) in [(false, old), (true, new)]
            {
                assert!(same && !refused && first.is_none());
                assert!(
                    !observed.invalid && observed.live == 0 && observed.allocated == observed.freed
                );
                for limit in [0, exact - 1, exact] {
                    let ((same, m), refused, paid, first) = observe(current, limit);
                    assert_eq!(refused, limit < exact);
                    assert_eq!(first.is_some(), refused);
                    assert!(!m.invalid && m.live == 0 && m.allocated == m.freed);
                    if !refused {
                        assert!(same);
                        assert_eq!(paid, exact);
                    }
                }
            }
        }
    }
}

#[test]
fn every_profile_and_malformed_compiler_rows_match_owned() {
    for bits in 0..64 {
        let [v, b, i, l, s, r] = [1, 2, 4, 8, 16, 32].map(|mask| bits & mask != 0);
        let owned = prelude_binding::expected_declaration_facts_for(v, b, i, l, s, r).unwrap();
        let borrowed = prelude_binding::emit_profile::<ModulePrelude>(v, b, i, l, s, r).unwrap();
        assert_eq!(owned.len(), borrowed.len());
        for (key, fact) in &owned {
            assert_eq!(
                borrowed.get(key.as_str()).copied(),
                Some((fact.kind, fact.owner.as_deref()))
            );
            assert_eq!(fact.origin, hir::IdentityOrigin::CompilerOwned);
            assert!(fact.path.is_none() && fact.module.is_none());
        }
    }
    for source in [BASE, STREAM] {
        let (programs, resolved) = fixture(source);
        let owned =
            prelude_binding::expected_module_declaration_facts(&programs[0], &programs, false)
                .unwrap();
        let borrowed =
            prelude_binding::emit_module::<ModulePrelude>(&programs[0], &programs, false).unwrap();
        let mut rows = resolved.declarations.workspace_declarations();
        rows.retain(|d| d.identity_origin == hir::IdentityOrigin::CompilerOwned);
        for change in 0..7 {
            let mut sample = rows.clone();
            match change {
                0 => sample[0].kind = hir::DeclarationKind::Resource,
                1 => sample[0].identity_origin = hir::IdentityOrigin::Explicit,
                2 => sample[0].owner = Some(hir::DeclarationId::new("other.owner")),
                3 => sample[0].id = hir::DeclarationId::new("other.id"),
                4 => {
                    sample.pop();
                }
                5 => {
                    sample[0].kind = hir::DeclarationKind::Resource;
                    sample.push(sample[0].clone());
                }
                _ => {}
            }
            let mut actual = BTreeMap::new();
            let built = sample
                .iter()
                .try_for_each(|row| compiler_insert(&mut actual, row));
            let old = built.clone().and_then(|()| owned.check_rows(&actual));
            let new = built.and_then(|()| borrowed.check_rows(&actual));
            assert_eq!(old, new);
            assert_eq!(new.is_ok(), change == 6);
            if change == 5 {
                assert_eq!(
                    new.unwrap_err(),
                    vec![graph_error(
                        "SPX-G173",
                        "compiler-owned workspace declaration identity is duplicated"
                    )]
                );
            }
        }
    }
}

#[test]
fn borrowed_expected_rows_prepay_hits_misses_and_sticky_refusals() {
    let first_row = EXPECTED_SETUP + EXPECTED_INSERT;
    let exact = first_row + EXPECTED_INSERT;
    for (limit, paid, requested) in [
        (0, 0, EXPECTED_SETUP),
        (first_row - 1, EXPECTED_SETUP, EXPECTED_INSERT),
        (exact - 1, first_row, EXPECTED_INSERT),
    ] {
        let (errors, refused, used, first) = with_limit_usage_refusal(limit, || {
            bounded_output::with_reservation_stage(
                ReservationStage::AuthoredModuleValidation,
                || {
                    let result = ModulePrelude::empty().and_then(|mut facts| {
                        let write = |facts: &mut ModulePrelude| {
                            ModulePrelude::row(facts, "id", hir::DeclarationKind::Record, None)
                        };
                        write(&mut facts)?;
                        write(&mut facts)
                    });
                    assert!(!bounded_output::reserve_active_required(1));
                    result.unwrap_err()
                },
            )
        });
        assert!(refused && used == paid);
        assert_eq!(errors[0].code, "SPX-G171");
        assert_eq!(
            first,
            Some(bounded_output::ReservationRefusal {
                requested,
                remaining: limit - paid,
                floor: 0,
                stage: Some(ReservationStage::AuthoredModuleValidation),
            })
        );
    }
    let (result, refused, paid, first) = with_limit_usage_refusal(exact, || {
        let mut facts = ModulePrelude::empty()?;
        ModulePrelude::row(&mut facts, "id", hir::DeclarationKind::Record, None)?;
        ModulePrelude::row(&mut facts, "id", hir::DeclarationKind::Record, None)
    });
    assert_eq!(
        result.unwrap_err(),
        vec![graph_error(
            "SPX-G173",
            "independent compiler prelude declaration identity is duplicated"
        )]
    );
    assert!(!refused && paid == exact && first.is_none());
}

#[test]
fn borrowed_expected_comparison_funds_the_terminal_miss() {
    let (programs, resolved) = fixture(BASE);
    let expected =
        prelude_binding::emit_module::<ModulePrelude>(&programs[0], &programs, false).unwrap();
    let mut actual = BTreeMap::new();
    for row in resolved.declarations.declarations() {
        if row.identity_origin == hir::IdentityOrigin::CompilerOwned {
            compiler_insert(&mut actual, row).unwrap();
        }
    }
    let exact = super::PAIR_SETUP + (actual.len() + 1) * super::PAIR_STEP;
    for limit in [0, exact - 1, exact] {
        let (result, refused, paid, first) = with_limit_usage_refusal(limit, || {
            bounded_output::with_reservation_stage(
                ReservationStage::AuthoredModuleValidation,
                || expected.check_rows(&actual),
            )
        });
        if limit == exact {
            assert_eq!(result, Ok(()));
            assert!(!refused && first.is_none() && paid == exact);
        } else {
            let requested = if limit == 0 {
                super::PAIR_SETUP
            } else {
                super::PAIR_STEP
            };
            assert!(refused);
            assert_eq!(result.unwrap_err()[0].code, "SPX-G171");
            assert_eq!(
                first,
                Some(bounded_output::ReservationRefusal {
                    requested,
                    remaining: limit - paid,
                    floor: 0,
                    stage: Some(ReservationStage::AuthoredModuleValidation),
                })
            );
        }
    }
}
