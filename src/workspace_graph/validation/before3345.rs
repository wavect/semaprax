//! Compiled pre-3345 receiver. The source control below reconstructs the
//! entire predecessor, including the shared signature and replay helpers.
use super::*;

/// Exact cross-module facts that outlive one full resolved module only on the
/// final uncached output-carrier path.
pub(super) struct WorkspaceValidationIndex {
    expected: BTreeMap<String, WorkspaceDeclarationFact>,
    expected_compiler: BTreeMap<String, WorkspaceDeclarationFact>,
    actual: BTreeMap<String, WorkspaceDeclarationFact>,
    modules: BTreeMap<String, ModuleSignatureFacts>,
    resolved_record_iterator: bool,
}

impl WorkspaceValidationIndex {
    pub(super) fn new(programs: &[Program]) -> Result<Self, Vec<Diagnostic>> {
        let expected = expected_declaration_facts(programs)?;
        let resolved_record_iterator = prelude_binding::uses_record_iterator(programs);
        let expected_compiler = prelude_binding::expected_declaration_facts_for_programs(
            programs,
            resolved_record_iterator,
        )?;
        Ok(Self {
            expected,
            expected_compiler,
            actual: BTreeMap::new(),
            modules: BTreeMap::new(),
            resolved_record_iterator,
        })
    }

    #[cfg(test)]
    pub(super) fn record_module(
        &mut self,
        module: &str,
        resolved: &hir::ResolvedProgram,
        programs: &[Program],
    ) -> Result<(), Vec<Diagnostic>> {
        let authored = super::index_authored(programs)?;
        self.record_module_authored(module, resolved, programs, &authored, None)
    }

    /// Extract all HIR-dependent proof while `resolved` is still live.  The
    /// copied signatures retain type parameters, effects, and Vec/Box wrapper
    /// identity; bodies, contracts, cleanup plans, and resolver indexes do
    /// not survive this boundary. `authored` is the caller-held index of the
    /// same `programs` slice.
    pub(super) fn record_module_authored(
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
        self.record_declarations(module, resolved, source, programs, authored, authority)?;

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

    fn record_declarations(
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
            let fact = WorkspaceDeclarationFact {
                kind: declaration.kind,
                origin: declaration.identity_origin,
                owner: declaration
                    .owner
                    .map(|owner| crate::bounded_output::budgeted_clone(owner.as_str())),
                path: top_fact
                    .path
                    .as_deref()
                    .map(crate::bounded_output::budgeted_clone),
                module: top_fact
                    .module
                    .as_deref()
                    .map(crate::bounded_output::budgeted_clone),
            };
            reserve_validation_entry::<WorkspaceDeclarationFact>()?;
            if self
                .actual
                .insert(
                    crate::bounded_output::budgeted_clone(declaration.id.as_str()),
                    fact,
                )
                .is_some()
            {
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

    #[cfg(test)]
    pub(super) fn validate_stub_signatures(
        &self,
        programs: &[Program],
    ) -> Result<(), Vec<Diagnostic>> {
        let authored = super::index_authored(programs)?;
        self.validate_stub_signatures_authored(programs, &authored, None)
    }

    pub(super) fn validate_stub_signatures_authored(
        &self,
        programs: &[Program],
        authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
        authority: Option<&Invocation<'_>>,
    ) -> Result<(), Vec<Diagnostic>> {
        for caller in programs {
            let caller_facts = self.modules.get(caller.module.as_str()).ok_or_else(|| {
                vec![graph_error(
                    "SPX-G173",
                    "resolved caller module is absent from the workspace HIR",
                )]
            })?;
            for module_use in &caller.module_uses {
                if module_use.kind == ModuleUseKind::Protocol {
                    continue;
                }
                let target_facts = self
                    .modules
                    .get(module_use.target_module.as_str())
                    .ok_or_else(|| {
                        vec![graph_error(
                            "SPX-G173",
                            "resolved target module is absent from the workspace HIR",
                        )]
                    })?;
                match module_use.kind {
                    ModuleUseKind::Function => {
                        let monomorphic_matches = caller_facts
                            .functions
                            .get(module_use.persistent_id.as_str())
                            .zip(
                                target_facts
                                    .functions
                                    .get(module_use.persistent_id.as_str()),
                            )
                            .is_some_and(|(stub, authority)| {
                                stub.params == authority.params
                                    && stub.return_type == authority.return_type
                                    && stub.effects == authority.effects
                            });
                        let generic_matches = caller_facts
                            .templates
                            .get(module_use.persistent_id.as_str())
                            .zip(
                                target_facts
                                    .templates
                                    .get(module_use.persistent_id.as_str()),
                            )
                            .is_some_and(|(stub, authority)| {
                                stub.type_parameters == authority.type_parameters
                                    && stub.params == authority.params
                                    && stub.return_type == authority.return_type
                                    && stub.effects == authority.effects
                                    && stub.vec_wrapper == authority.vec_wrapper
                                    && stub.box_wrapper == authority.box_wrapper
                            });
                        if !monomorphic_matches && !generic_matches {
                            return Err(vec![graph_error(
                                "SPX-G173",
                                "workspace function signature stub disagrees with authored HIR authority",
                            )]);
                        }
                    }
                    ModuleUseKind::Type => {
                        let matches = caller_facts
                            .types
                            .get(module_use.persistent_id.as_str())
                            .zip(target_facts.types.get(module_use.persistent_id.as_str()))
                            .is_some_and(|(stub, authority)| {
                                stub.type_parameters == authority.type_parameters
                                    && stub.kind == authority.kind
                                    && class_methods(&stub.kind).iter().all(|method| {
                                        let (stub, authority) = (
                                            caller_facts.functions.get(method.as_str()),
                                            target_facts.functions.get(method.as_str()),
                                        );
                                        stub.is_some() && stub == authority
                                    })
                            });
                        if !matches {
                            return Err(vec![graph_error(
                                "SPX-G173",
                                "workspace type signature stub disagrees with authored HIR authority",
                            )]);
                        }
                    }
                    ModuleUseKind::Protocol => unreachable!(),
                }
            }
            let private = Current::derive(authority, caller, programs, authored)?;
            private.validate_signatures(|module, id| {
                caller_facts
                    .types
                    .get(id)
                    .zip(
                        self.modules
                            .get(module)
                            .and_then(|facts| facts.types.get(id)),
                    )
                    .is_some_and(|(stub, authority)| {
                        stub.type_parameters == authority.type_parameters
                            && stub.kind == authority.kind
                    })
            })?;
        }
        Ok(())
    }

    pub(super) fn finish(
        self,
        programs: &[Program],
    ) -> Result<BTreeMap<String, WorkspaceDeclarationFact>, Vec<Diagnostic>> {
        if self.actual != self.expected {
            let differing = self
                .actual
                .keys()
                .chain(self.expected.keys())
                .find(|id| self.actual.get(id.as_str()) != self.expected.get(id.as_str()))
                .expect("unequal declaration maps have a differing identity");
            return Err(vec![graph_error(
                "SPX-G173",
                format!(
                    "authored workspace declaration facts disagree with retained HIR at `{differing}`"
                ),
            )]);
        }
        let compiler_ids = self
            .expected_compiler
            .keys()
            .map(String::as_str)
            .collect::<BTreeSet<_>>();
        if compiler_ids != prelude_binding::ids(programs, self.resolved_record_iterator) {
            return Err(vec![graph_error(
                "SPX-G173",
                "compiler-owned workspace declaration facts disagree with the exact shared prelude",
            )]);
        }
        let mut facts = self.expected;
        for (id, fact) in self.expected_compiler {
            if facts.insert(id, fact).is_some() {
                return Err(vec![graph_error(
                    "SPX-G173",
                    "compiler-owned and authored workspace declaration identities overlap",
                )]);
            }
        }
        Ok(facts)
    }
}

// End of the complete prior receiver.
pub(in crate::workspace_graph) fn compact(
    programs: &[Program],
    modules: &[(String, ResolvedModuleInput)],
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
) -> Result<BTreeMap<String, WorkspaceDeclarationFact>, Vec<Diagnostic>> {
    let mut receiver = WorkspaceValidationIndex::new(programs)?;
    for (module, resolved) in modules {
        receiver.record_module_authored(module, resolved, programs, authored, None)?;
    }
    receiver.validate_stub_signatures_authored(programs, authored, None)?;
    receiver.finish(programs)
}

#[test]
fn prior_receiver_reconstructs_complete_validation_source() {
    use sha2::{Digest, Sha256};
    let current = crate::source_reflows::original_fixture_source(
        "src/workspace_graph/validation.rs",
        "a5b75dfa82ea52fe6e8b17d68f70af9f54d583acc34985fa5d957f9e5adafd15",
        include_str!("../validation.rs"),
    );
    let prior = include_str!("before3345.rs");
    let start = "/// Exact cross-module facts";
    let end = "fn reserve_validation_entry<T>";
    let restored = [
        &current[..current.find(start).unwrap()],
        &prior[prior.find(start).unwrap()
            ..prior
                .find("// End of the complete prior receiver.")
                .unwrap()],
        &current[current.find(end).unwrap()
            ..current
                .find("\n#[cfg(test)]\nuse super::{class_shapes,")
                .unwrap()],
    ]
    .concat();
    assert_eq!(
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(restored))
        ),
        "3bf16f478865bf8b690b9c3690b67551ad9fae8ac6bde5fdd777676f84a9b4ba"
    );
}

mod differential {
    use super::super::WorkspaceValidationIndex as CurrentIndex;
    use super::*;
    use crate::bounded_output::{self, with_limit_usage_refusal, ReservationStage};
    use crate::test_allocation_observer::measure;
    use crate::workspace_graph::MAX_BUILDER_BYTES;
    use std::mem::size_of;

    type Facts = BTreeMap<String, WorkspaceDeclarationFact>;
    type Verdict = Result<Facts, Vec<Diagnostic>>;

    fn fixture() -> (Vec<Program>, hir::ResolvedProgram) {
        let source = r#"module top.identity;
@id("row") record Row {
    @id("row.a") a: i64,
    @id("row.b") b: i64,
}
@id("main") fn main() -> i64 { 7 }
"#;
        let program = crate::parse(source, "local.spx").unwrap();
        let resolved = hir::resolve(&program).unwrap();
        (vec![program], resolved)
    }

    fn run(current: bool, programs: &[Program], resolved: &hir::ResolvedProgram) -> Verdict {
        let module = &programs[0].module;
        if current {
            let mut receiver = CurrentIndex::new(programs)?;
            receiver.record_module_before3348(module, resolved, programs)?;
            receiver.validate_stub_signatures(programs)?;
            receiver.finish(programs)
        } else {
            let mut receiver = WorkspaceValidationIndex::new(programs)?;
            receiver.record_module(module, resolved, programs)?;
            receiver.validate_stub_signatures(programs)?;
            receiver.finish(programs)
        }
    }

    #[test]
    fn exact_five_fields_key_domain_and_delayed_error_order_match_prior_receiver() {
        let (programs, resolved) = fixture();
        let module = &programs[0].module;
        for change in 0..9 {
            let mut old = WorkspaceValidationIndex::new(&programs).unwrap();
            let mut new = CurrentIndex::new(&programs).unwrap();
            for map in [&mut old.expected, &mut new.expected] {
                let field = map.get_mut("row.a").unwrap();
                match change {
                    0 => field.kind = hir::DeclarationKind::Function,
                    1 => field.origin = hir::IdentityOrigin::Automatic,
                    2 => field.owner = None,
                    3 => field.path = None,
                    4 => field.module = None,
                    5 => {
                        map.remove("row.a");
                    }
                    6 => {}
                    _ => field.path = Some("wrong.spx".into()),
                }
                if change >= 5 {
                    // A missing expected key sorts before both bad actuals.
                    let missing = map["row.b"].clone();
                    map.insert("absent".into(), missing);
                    if change >= 7 {
                        map.get_mut("row.b").unwrap().owner = None;
                    }
                }
            }
            old.record_module(module, &resolved, &programs).unwrap();
            new.record_module(module, &resolved, &programs).unwrap();
            let (before, after) = if change == 8 {
                (
                    old.record_module(module, &resolved, &programs).unwrap_err(),
                    new.record_module(module, &resolved, &programs).unwrap_err(),
                )
            } else {
                (
                    old.finish(&programs).unwrap_err(),
                    new.finish(&programs).unwrap_err(),
                )
            };
            assert_eq!(before, after);
            assert_eq!(after[0].code, "SPX-G173");
            let suffix = match change {
                6 => "`absent`",
                8 => "workspace declaration identity is retained more than once",
                _ => "`row.a`",
            };
            assert!(after[0].message.ends_with(suffix), "{after:?}");
        }
    }

    #[test]
    fn lookup_slots_key_and_first_refusal_are_paid_before_use() {
        let key = "row.λ";
        let slots = 2 * size_of::<(String, bool)>();
        let lookup = size_of::<&Facts>()
            + size_of::<&str>()
            + size_of::<Option<&WorkspaceDeclarationFact>>()
            + size_of::<bool>();
        let exact = slots + lookup + key.len();
        for (limit, paid, request) in [
            (0, 0, slots),
            (slots - 1, 0, slots),
            (slots + lookup - 1, slots, lookup),
            (exact - 1, slots + lookup, key.len()),
        ] {
            let (errors, refused, used, first) = with_limit_usage_refusal(limit, || {
                bounded_output::with_reservation_stage(
                    ReservationStage::AuthoredModuleValidation,
                    || {
                        let errors = local_key(key).unwrap_err();
                        assert!(!bounded_output::reserve_active_required(1));
                        errors
                    },
                )
            });
            assert_eq!(errors[0].code, "SPX-G171");
            assert!(refused);
            assert_eq!(used, paid);
            assert_eq!(
                first,
                Some(bounded_output::ReservationRefusal {
                    requested: request,
                    remaining: limit - paid,
                    floor: 0,
                    stage: Some(ReservationStage::AuthoredModuleValidation),
                })
            );
        }
        let (_, refused, paid, first) = with_limit_usage_refusal(exact, || {
            assert!(bounded_output::set_active_floor(1));
            assert!(local_key(key).is_err());
            bounded_output::clear_active_floor();
            assert!(local_key(key).is_err());
        });
        assert!(refused);
        assert_eq!(paid, slots + lookup);
        assert_eq!(first.unwrap().floor, 1);
        let (_, refused, paid, first) = with_limit_usage_refusal(exact, || {
            assert!(!bounded_output::reserve_active_required(exact + 1));
            assert!(local_key(key).is_err());
        });
        assert!(refused);
        assert_eq!(paid, 0);
        assert_eq!(first.unwrap().requested, exact + 1);
        let receipt = with_limit_usage_refusal(exact, || local_key(key));
        assert_eq!(receipt, (Ok(key.into()), false, exact, None));
    }

    #[test]
    fn whole_receiver_invoice_exact_short_and_actual_backing_through_drop() {
        let (programs, resolved) = fixture();
        let expected = expected_declaration_facts(&programs).unwrap();
        assert_eq!(expected.len(), 4);
        let removed = expected
            .values()
            .map(|fact| {
                2 * size_of::<(String, WorkspaceDeclarationFact)>()
                    + fact.owner.as_deref().map_or(0, str::len)
                    + fact.path.as_ref().unwrap().len()
                    + fact.module.as_ref().unwrap().len()
            })
            .sum::<usize>();
        let added = expected.len() * (2 * size_of::<(String, bool)>() + LOCAL_LOOKUP);
        let invoke = |current| run(current, &programs, &resolved);
        let output = invoke(false).unwrap();
        assert_eq!(invoke(true).unwrap(), output);
        let observe = |current, limit| {
            with_limit_usage_refusal(limit, || {
                measure(|| {
                    let result = invoke(current);
                    let same = result.as_ref() == Ok(&output);
                    drop(result);
                    same
                })
            })
        };
        for reverse in [false, true] {
            let a = observe(reverse, MAX_BUILDER_BYTES);
            let b = observe(!reverse, MAX_BUILDER_BYTES);
            let (old, new) = if reverse { (b, a) } else { (a, b) };
            assert_eq!(old.2 + added, new.2 + removed);
            assert!(old.2 > new.2);
            assert!(old.0 .1.allocated > new.0 .1.allocated);
            assert!(old.0 .1.allocations > new.0 .1.allocations);
            for (current, receipt) in [(false, old), (true, new)] {
                assert!(receipt.0 .0 && !receipt.1 && receipt.3.is_none());
                let exact = receipt.2;
                for limit in [0, exact - 1, exact] {
                    let ((same, metrics), refused, used, first) = observe(current, limit);
                    assert_eq!(refused, limit < exact);
                    assert_eq!(first.is_some(), refused);
                    assert!(
                        !metrics.invalid && metrics.live == 0 && metrics.allocated == metrics.freed
                    );
                    if !refused {
                        assert!(same);
                        assert_eq!(used, exact);
                    }
                }
            }
            eprintln!(
                "3345 local={} removed={removed} added={added} before={old:?} after={new:?}",
                expected.len()
            );
        }
    }
}
