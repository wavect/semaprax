//! Previous recording path compiled against the unchanged index, creation,
//! signature check, finish and declarations. The source test binds them all.
use super::before3362::{compiler_matches, PAIR_SETUP, PAIR_STEP};
use super::*;

impl WorkspaceValidationIndex {
    #[cfg(test)]
    pub(super) fn record_module_before3348(
        &mut self,
        module: &str,
        resolved: &hir::ResolvedProgram,
        programs: &[Program],
    ) -> Result<(), Vec<Diagnostic>> {
        let authored = super::index_authored(programs)?;
        self.record_module_authored_before3348(module, resolved, programs, &authored, None)
    }

    /// Extract all HIR-dependent proof while `resolved` is still live.  The
    /// copied signatures retain type parameters, effects, and Vec/Box wrapper
    /// identity; bodies, contracts, cleanup plans, and resolver indexes do
    /// not survive this boundary. `authored` is the caller-held index of the
    /// same `programs` slice.
    pub(super) fn record_module_authored_before3348(
        &mut self,
        module: &str,
        resolved: &hir::ResolvedProgram,
        programs: &[Program],
        authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
        authority: Option<&Invocation<'_>>,
    ) -> Result<(), Vec<Diagnostic>> {
        let source = programs
            .iter()
            .find(|program| program.module == module)
            .expect("resolved workspace module belongs to authenticated source");
        self.record_old_rows(module, resolved, source, programs, authored, authority)?;

        let mut facts = ModuleSignatureFacts::default();
        for function in &resolved.functions {
            reserve_validation_entry::<FunctionSignature>()?;
            reserve_validation_clone(clone_cost::function_signature(
                &[],
                &function.params,
                &function.return_type,
                &function.effects,
            )?)?;
            facts.functions.insert(
                crate::bounded_output::budgeted_clone(function.id.as_str()),
                FunctionSignature {
                    type_parameters: Vec::new(),
                    params: function.params.clone(),
                    return_type: function.return_type.clone(),
                    effects: function.effects.clone(),
                    vec_wrapper: None,
                    box_wrapper: None,
                },
            );
        }
        for template in &resolved.function_templates {
            reserve_validation_entry::<FunctionSignature>()?;
            reserve_validation_clone(clone_cost::function_signature(
                &template.type_parameters,
                &template.params,
                &template.return_type,
                &template.effects,
            )?)?;
            facts.templates.insert(
                crate::bounded_output::budgeted_clone(template.id.as_str()),
                FunctionSignature {
                    type_parameters: template.type_parameters.clone(),
                    params: template.params.clone(),
                    return_type: template.return_type.clone(),
                    effects: template.effects.clone(),
                    vec_wrapper: crate::vec_ops::hir_wrapper_in_program(resolved, template),
                    box_wrapper: crate::box_ops::hir_wrapper_in_program(resolved, template),
                },
            );
        }
        for declaration in &resolved.types {
            reserve_validation_entry::<TypeSignature>()?;
            reserve_validation_clone(clone_cost::type_signature(
                &declaration.type_parameters,
                &declaration.kind,
            )?)?;
            facts.types.insert(
                crate::bounded_output::budgeted_clone(declaration.id.as_str()),
                TypeSignature {
                    type_parameters: declaration.type_parameters.clone(),
                    kind: declaration.kind.clone(),
                },
            );
        }
        reserve_validation_entry::<ModuleSignatureFacts>()?;
        if self
            .modules
            .insert(crate::bounded_output::budgeted_clone(module), facts)
            .is_some()
        {
            return Err(vec![graph_error(
                "SPX-G173",
                "resolved workspace module is retained more than once",
            )]);
        }
        Ok(())
    }

    fn record_old_rows(
        &mut self,
        module: &str,
        resolved: &hir::ResolvedProgram,
        source: &Program,
        programs: &[Program],
        authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
        authority: Option<&Invocation<'_>>,
    ) -> Result<(), Vec<Diagnostic>> {
        let resolved_record_iterator =
            crate::iterator_ops::resolved_program_uses_record_iterator(resolved);
        if resolved_record_iterator && !self.resolved_record_iterator {
            self.expected_compiler =
                prelude_binding::expected_declaration_facts_for_programs(programs, true)?;
            self.resolved_record_iterator = true;
        }
        let private = Current::derive(authority, source, programs, authored)?;
        super::invariant_functions::verify(source, resolved)?;
        super::class_shapes::verify(source, programs, resolved)?;
        replay_invariant_clauses(source, resolved)?;
        replay_inherited_classes(source, programs, resolved)?;
        let expected_module_compiler = prelude_binding::expected_module_declaration_facts(
            source,
            programs,
            resolved_record_iterator,
        )?;
        let synthetic_main = crate::bounded_output::budgeted_format(format_args!(
            "workspace.synthetic.main.{module}"
        ));
        let synthetic_main_is_allowed = !source
            .functions
            .iter()
            .any(|function| function.name == "main")
            && !self.expected.contains_key(synthetic_main.as_str())
            && !self.expected_compiler.contains_key(synthetic_main.as_str());
        let mut compiler = BTreeMap::new();
        for declaration in resolved.declarations.workspace_declarations() {
            // An invariant function is compiler-owned, but its record declares it.
            if declaration.identity_origin == hir::IdentityOrigin::CompilerOwned
                && !self.expected.contains_key(declaration.id.as_str())
            {
                reserve_validation_entry::<WorkspaceDeclarationFact>()?;
                let fact = WorkspaceDeclarationFact {
                    kind: declaration.kind,
                    origin: declaration.identity_origin,
                    owner: declaration
                        .owner
                        .map(|owner| crate::bounded_output::budgeted_clone(owner.as_str())),
                    path: None,
                    module: None,
                };
                if compiler
                    .insert(
                        crate::bounded_output::budgeted_clone(declaration.id.as_str()),
                        fact,
                    )
                    .is_some()
                {
                    return Err(vec![graph_error(
                        "SPX-G173",
                        "compiler-owned workspace declaration identity is duplicated",
                    )]);
                }
                continue;
            }
            let top = top_level_declaration(&resolved.declarations, &declaration);
            let Some(top_fact) = self.expected.get(top.as_str()) else {
                if synthetic_main_is_allowed
                    && declaration.id.as_str() == synthetic_main.as_str()
                    && declaration.kind == hir::DeclarationKind::Function
                    && declaration.identity_origin == hir::IdentityOrigin::Explicit
                    && declaration.owner.is_none()
                {
                    continue;
                }
                return Err(vec![graph_error(
                    "SPX-G173",
                    "resolved workspace declaration has an unauthenticated synthetic or rogue root",
                )]);
            };
            if top_fact.module.as_deref() != Some(module) {
                let expected_foreign = self.expected.get(declaration.id.as_str());
                if (source
                    .module_uses
                    .iter()
                    .any(|item| item.persistent_id == top.as_str())
                    || private.contains(top.as_str(), top_fact.module.as_deref())?)
                    && expected_foreign.is_some_and(|fact| {
                        fact.kind == declaration.kind
                            && fact.origin == declaration.identity_origin
                            && fact.owner.as_deref()
                                == declaration.owner.as_ref().map(hir::DeclarationId::as_str)
                            && fact.path == top_fact.path
                            && fact.module == top_fact.module
                    })
                {
                    continue;
                }
                return Err(vec![graph_error(
                    "SPX-G173",
                    "resolved workspace declaration leaks a non-imported foreign authority",
                )]);
            }
            // Charge the borrowed lookup before use as well as both map
            // slots and the owned key. Compare the same five fields as the
            // former owned fact, but keep disagreement deferred to finish.
            let id = local_key(declaration.id.as_str())?;
            let matches = self.expected.get(id.as_str()).is_some_and(|fact| {
                fact.kind == declaration.kind
                    && fact.origin == declaration.identity_origin
                    && fact.owner.as_deref()
                        == declaration.owner.as_ref().map(hir::DeclarationId::as_str)
                    && fact.path == top_fact.path
                    && fact.module == top_fact.module
            });
            if self.actual.insert(id, matches).is_some() {
                return Err(vec![graph_error(
                    "SPX-G173",
                    "workspace declaration identity is retained more than once",
                )]);
            }
        }
        if compiler != expected_module_compiler {
            return Err(vec![graph_error(
                "SPX-G173",
                "compiler-owned prelude declaration facts disagree with the independent prelude map",
            )]);
        }
        Ok(())
    }
}

// End of the previous methods.
#[test]
fn previous_complete_receiver_and_3345_differential_stay_bound() {
    use sha2::{Digest, Sha256};
    let digest = |text: &str| format!("{:x}", crate::digest_hex::LowerHex(Sha256::digest(text)));
    let prior = super::before3362::previous_validation();
    let current = prior
        .strip_suffix("#[cfg(test)]\nmod before3348;\n")
        .unwrap();
    let methods = include_str!("before3348.rs")
        .split_once("impl WorkspaceValidationIndex {\n")
        .unwrap()
        .1
        .split_once("\n}\n\n// End of the previous methods.")
        .unwrap()
        .0
        .replace("_before3348(", "(")
        .replace("record_old_rows(", "record_declarations(");
    let restored = [
        &current[..current
            .find("    #[cfg(test)]\n    pub(super) fn record_module(")
            .unwrap()],
        &methods,
        "\n\n",
        &current[current
            .find("    #[cfg(test)]\n    pub(super) fn validate_stub_signatures(")
            .unwrap()..current.find("// A compiler row is needed").unwrap()],
        &current[current.find("// Map receiver, borrowed key").unwrap()..],
    ]
    .concat();
    assert_eq!(
        digest(&restored),
        "d2f8dc0bd8b575ab8b69ff496cd1912dbcbc9a480e371a281ac6e8a5983f04ef"
    );
    assert_eq!(
        digest(
            &crate::source_reflows::original_fixture_source(
                "src/workspace_graph/validation/before3345.rs",
                "c7e2ce3b17f8a2738581f637044f87cd2ed48c7f8d0bedc8047253e3a0302385",
                include_str!("before3345.rs")
            )
            .replace("record_module_before3348(", "record_module(")
        ),
        "43f06051127332285601fdcec0bb07935dcc2b5097e001bc76379c4f42641cbc"
    );
}

use crate::bounded_output::{self, with_limit_usage_refusal, ReservationStage};
use crate::test_allocation_observer::measure;
use crate::workspace_graph::MAX_BUILDER_BYTES;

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
fn borrowed_preludes_match_full_receivers_and_invoice_through_drop() {
    // A wide module pays a row step even for each non-prelude declaration.
    // Report its net reservation change independently of the real heap saving.
    let mut wide = String::from(BASE);
    for n in 0..48 {
        wide.push_str(&format!("@id(\"top.f{n}\") fn f{n}() -> i64 {{ {n} }}\n"));
    }
    for source in [BASE, STREAM, wide.as_str()] {
        let (programs, resolved) = fixture(source);
        let rows = resolved.declarations.declarations();
        let count = rows.len();
        let mut old_charge = 0;
        let mut n = 0;
        let mut new_charge = size_of::<CompilerRows<'_>>()
            + size_of::<&hir::DeclarationIndex>()
            + std::mem::size_of_val(&rows)
            + (count + 1) * ROW_STEP;
        for row in rows {
            if row.identity_origin == hir::IdentityOrigin::CompilerOwned {
                n += 1;
                old_charge += 2 * size_of::<(String, WorkspaceDeclarationFact)>()
                    + row.id.as_str().len()
                    + row.owner.as_ref().map_or(0, |id| id.as_str().len());
            }
        }
        if source != STREAM {
            assert_eq!(n, crate::prelude::all_ids_v1().len());
        } else {
            assert!(n > crate::prelude::all_ids_v1().len());
        }
        new_charge += n * INSERT + PAIR_SETUP + (n + 1) * PAIR_STEP;
        let run = |current: bool| {
            let mut receiver = WorkspaceValidationIndex::new(&programs)?;
            let name = &programs[0].module;
            if current {
                receiver.record_module_before3362(name, &resolved, &programs)?;
            } else {
                receiver.record_module_before3348(name, &resolved, &programs)?;
            }
            receiver.validate_stub_signatures(&programs)?;
            receiver.finish(&programs)
        };
        let expected = run(false).unwrap();
        assert_eq!(run(true).unwrap(), expected);
        assert_eq!(
            expected.contains_key(crate::stdin_stream_ops::READER_ID),
            source == STREAM
        );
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
            if source != wide.as_str() {
                assert!(new.2 < old.2);
            }
            assert!(new.0 .1.allocated < old.0 .1.allocated);
            assert!(new.0 .1.allocations < old.0 .1.allocations);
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
            eprintln!("3348 total={count} compiler={n} previous={old_charge} borrowed={new_charge} old={old:?} new={new:?}");
        }
    }
}

#[test]
fn malformed_compiler_rows_and_duplicate_before_deferred_mismatch() {
    let (programs, resolved) = fixture(BASE);
    let expected =
        prelude_binding::expected_module_declaration_facts(&programs[0], &programs, false).unwrap();
    let mut rows = resolved.declarations.workspace_declarations();
    rows.retain(|row| row.identity_origin == hir::IdentityOrigin::CompilerOwned);
    rows.reverse();
    let mismatch = vec![graph_error(
        "SPX-G173",
        "compiler-owned prelude declaration facts disagree with the independent prelude map",
    )];
    for change in 0..9 {
        let mut facts = expected.clone();
        let mut sample = rows.clone();
        let row = &mut sample[0];
        let fact = facts.get_mut(row.id.as_str()).unwrap();
        match change {
            0 => row.id = hir::DeclarationId::new("other\0λ"),
            1 => row.kind = hir::DeclarationKind::Resource,
            2 => row.identity_origin = hir::IdentityOrigin::Explicit,
            3 => row.owner = Some(hir::DeclarationId::new("forged.owner")),
            4 => fact.path = Some(String::new()),
            5 => fact.module = Some(String::new()),
            6 => {
                sample.pop();
            }
            7 => {
                facts.pop_first();
            }
            _ => {}
        }
        let mut actual = BTreeMap::new();
        for row in &sample {
            compiler_insert(&mut actual, row).unwrap();
        }
        if change == 8 {
            compiler_matches(&actual, &facts).unwrap();
        } else {
            assert_eq!(compiler_matches(&actual, &facts).unwrap_err(), mismatch);
        }
        let mut duplicate = sample[0].clone();
        duplicate.kind = hir::DeclarationKind::Function;
        assert_eq!(
            compiler_insert(&mut actual, &duplicate).unwrap_err(),
            vec![graph_error(
                "SPX-G173",
                "compiler-owned workspace declaration identity is duplicated",
            )]
        );
    }
}

#[test]
fn compiler_rows_short_and_sticky_refuse_before_insertion_and_final_step() {
    let (programs, resolved) = fixture(BASE);
    let facts =
        prelude_binding::expected_module_declaration_facts(&programs[0], &programs, false).unwrap();
    let setup = size_of::<CompilerRows<'_>>()
        + size_of::<&hir::DeclarationIndex>()
        + std::mem::size_of_val(&resolved.declarations.declarations());
    let mut opened = false;
    let (result, refused, paid, first) = with_limit_usage_refusal(setup - 1, || {
        compiler_rows(&resolved.declarations, |index| {
            opened = true;
            index.declarations()
        })
    });
    assert!(result.is_err() && !opened && refused && paid == 0);
    assert_eq!(first.unwrap().requested, setup);
    let rows = resolved
        .declarations
        .declarations()
        .filter(|row| row.identity_origin == hir::IdentityOrigin::CompilerOwned)
        .collect::<Vec<_>>();
    let insert = rows.len() * INSERT;
    let exact = insert + PAIR_SETUP + (rows.len() + 1) * PAIR_STEP;
    for (limit, paid, requested) in [
        (0, 0, INSERT),
        (insert - 1, insert - INSERT, INSERT),
        (insert + PAIR_SETUP - 1, insert, PAIR_SETUP),
        (exact - 1, exact - PAIR_STEP, PAIR_STEP),
    ] {
        let (errors, refused, used, first) = with_limit_usage_refusal(limit, || {
            bounded_output::with_reservation_stage(
                ReservationStage::AuthoredModuleValidation,
                || {
                    let mut actual = BTreeMap::new();
                    let result = rows
                        .iter()
                        .copied()
                        .try_for_each(|row| compiler_insert(&mut actual, row))
                        .and_then(|()| compiler_matches(&actual, &facts));
                    assert_eq!(actual.len(), (paid / INSERT).min(rows.len()));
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
    let receipt = with_limit_usage_refusal(exact, || {
        let mut actual = BTreeMap::new();
        for row in rows {
            compiler_insert(&mut actual, row)?;
        }
        compiler_matches(&actual, &facts)
    });
    assert_eq!(receipt, (Ok(()), false, exact, None));
}
