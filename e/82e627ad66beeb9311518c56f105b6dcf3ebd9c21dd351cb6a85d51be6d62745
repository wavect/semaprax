//! Compact exact evidence retained between sequential workspace HIR resolutions.
//!
//! The uncached final builder path must prove imports against their authored
//! authorities without retaining every complete `ResolvedProgram`.  This
//! module extracts only declaration and signature facts while the owning HIR
//! is live, then performs the same exact comparisons after those programs
//! have been filtered into their workspace carriers.

use super::expected_projection::private_layout::authority::invocation::scratch::{
    Current, ScratchInvocation as Invocation,
};
use std::collections::{BTreeMap, BTreeSet};

use crate::ast::{ModuleUseKind, Program, TypeDeclarationKind};
use crate::diagnostic::Diagnostic;
use crate::hir;

use super::{
    graph_error, prelude_binding, reserve_builder_structure, top_level_declaration,
    AuthoredDeclaration, ResolvedModuleInput, WorkspaceDeclarationFact,
};

#[derive(Clone, Debug, Eq, PartialEq)]
struct FunctionSignature {
    type_parameters: Vec<hir::ResolvedTypeParameterDeclaration>,
    params: Vec<hir::ResolvedParam>,
    return_type: hir::ResolvedType,
    effects: Vec<String>,
    vec_wrapper: Option<crate::vec_ops::VecOp>,
    box_wrapper: Option<crate::box_ops::BoxOp>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct TypeSignature {
    type_parameters: hir::NominalPayload<hir::ResolvedTypeParameterDeclaration>,
    kind: hir::ResolvedTypeDeclarationKind,
}

#[derive(Default)]
struct ModuleSignatureFacts {
    functions: BTreeMap<String, FunctionSignature>,
    templates: BTreeMap<String, FunctionSignature>,
    types: BTreeMap<String, TypeSignature>,
}

/// Exact cross-module facts that outlive one full resolved module only on the
/// final uncached output-carrier path.
pub(super) struct WorkspaceValidationIndex {
    expected: BTreeMap<String, WorkspaceDeclarationFact>,
    expected_compiler: BTreeMap<String, WorkspaceDeclarationFact>,
    // Expected stays immutable until finish. Keep the actual key domain
    // and the result of the complete comparison for each local declaration.
    actual: BTreeMap<String, bool>,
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
        self.record_with::<ModulePrelude>(module, resolved, programs, authored, authority)
    }

    fn record_with<F: ExpectedRows>(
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
        self.record_declarations::<F>(module, resolved, source, programs, authored, authority)?;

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

    fn record_declarations<F: ExpectedRows>(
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
        let expected_module_compiler =
            prelude_binding::emit_module::<F>(source, programs, resolved_record_iterator)?;
        let synthetic_main = crate::bounded_output::budgeted_format(format_args!(
            "workspace.synthetic.main.{module}"
        ));
        let synthetic_main_is_allowed = !source
            .functions
            .iter()
            .any(|function| function.name == "main")
            && !self.expected.contains_key(synthetic_main.as_str())
            && !self.expected_compiler.contains_key(synthetic_main.as_str());
        let mut rows = compiler_rows(&resolved.declarations, hir::DeclarationIndex::declarations)?;
        let mut compiler = BTreeMap::new();
        loop {
            compiler_charge(ROW_STEP)?;
            let Some(declaration) = rows.next() else {
                break;
            };
            // An invariant function is compiler-owned, but its record declares it.
            if declaration.identity_origin == hir::IdentityOrigin::CompilerOwned
                && !self.expected.contains_key(declaration.id.as_str())
            {
                compiler_insert(&mut compiler, declaration)?;
                continue;
            }
            let top = top_level_declaration(&resolved.declarations, declaration);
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
        expected_module_compiler.check_rows(&compiler)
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
        // A true row proves key membership. With duplicates rejected, equal
        // cardinality then proves coverage. Preserve actual-first byte order
        // even when an earlier key is absent from the resolved declarations.
        let differing = self
            .actual
            .iter()
            .find_map(|(id, matches)| (!*matches).then_some(id))
            .or_else(|| {
                if self.actual.len() == self.expected.len() {
                    return None;
                }
                self.expected
                    .keys()
                    .find(|id| !self.actual.contains_key(*id))
            });
        if let Some(differing) = differing {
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

// A compiler row is needed only until the end of this module. Index by
// its actual ID, not by the enclosing index key or a pointer. No borrowed
// reference escapes into the cross-module signature or authored fact maps.
type CompilerRows<'a> = BTreeMap<&'a str, &'a hir::Declaration>;
type ActualIter<'a> = std::collections::btree_map::Iter<'a, &'a str, &'a hir::Declaration>;
type ModuleFact = (hir::DeclarationKind, Option<&'static str>);
type ModulePrelude = BTreeMap<&'static str, ModuleFact>;
type ExpectedIter<'a> = std::collections::btree_map::Iter<'a, &'static str, ModuleFact>;
type Pairs<'a> = std::iter::Zip<ActualIter<'a>, ExpectedIter<'a>>;

const ROW_STEP: usize = size_of::<&mut ()>() + size_of::<Option<&hir::Declaration>>();
const INSERT: usize = 2 * size_of::<(&str, &hir::Declaration)>()
    + size_of::<&mut CompilerRows<'_>>()
    + size_of::<(&str, &hir::Declaration)>()
    + size_of::<Option<&hir::Declaration>>();
const PAIR_SETUP: usize = size_of::<ActualIter<'_>>()
    + size_of::<ExpectedIter<'_>>()
    + size_of::<Pairs<'_>>()
    + 2 * size_of::<&()>()
    + 2 * size_of::<usize>();
const PAIR_STEP: usize =
    size_of::<&mut Pairs<'_>>() + size_of::<Option<<Pairs<'_> as Iterator>::Item>>();

fn compiler_charge(bytes: usize) -> Result<(), Vec<Diagnostic>> {
    if crate::bounded_output::reserve_active_required(bytes) {
        Ok(())
    } else {
        Err(vec![super::limit_error(
            "builder_bytes",
            super::active_builder_limit(),
        )])
    }
}

// Infer the opaque iterator layout without constructing it before payment.
fn compiler_rows<'a, I: ExactSizeIterator<Item = &'a hir::Declaration>>(
    index: &'a hir::DeclarationIndex,
    open: impl FnOnce(&'a hir::DeclarationIndex) -> I,
) -> Result<I, Vec<Diagnostic>> {
    compiler_charge(
        size_of::<CompilerRows<'_>>() + size_of::<&hir::DeclarationIndex>() + size_of::<I>(),
    )?;
    Ok(open(index))
}

fn compiler_insert<'a>(
    actual: &mut CompilerRows<'a>,
    declaration: &'a hir::Declaration,
) -> Result<(), Vec<Diagnostic>> {
    compiler_charge(INSERT)?;
    if actual
        .insert(declaration.id.as_str(), declaration)
        .is_some()
    {
        return Err(vec![graph_error(
            "SPX-G173",
            "compiler-owned workspace declaration identity is duplicated",
        )]);
    }
    Ok(())
}

// The shared emitter returns its map through base, profile and module.
// Pay all three carriers, including collection extension. Each row funds
// two map slots under the existing validation tariff, the insert receiver,
// both arguments and the full result on a hit or miss. The pair walk above
// retains its setup and per-step debit, including the terminal miss.
const EXPECTED_SETUP: usize = 3 * size_of::<ModulePrelude>();
const EXPECTED_INSERT: usize = 2 * size_of::<(&str, ModuleFact)>()
    + size_of::<&mut ModulePrelude>()
    + size_of::<(&str, ModuleFact)>()
    + size_of::<Option<ModuleFact>>();

impl prelude_binding::PreludeFacts for ModulePrelude {
    fn empty() -> Result<Self, Vec<Diagnostic>> {
        compiler_charge(EXPECTED_SETUP)?;
        Ok(Self::new())
    }

    fn row(
        facts: &mut Self,
        id: &'static str,
        kind: hir::DeclarationKind,
        owner: Option<&'static str>,
    ) -> Result<(), Vec<Diagnostic>> {
        compiler_charge(EXPECTED_INSERT)?;
        if facts.insert(id, (kind, owner)).is_some() {
            return Err(vec![graph_error(
                "SPX-G173",
                "independent compiler prelude declaration identity is duplicated",
            )]);
        }
        Ok(())
    }
}

trait ExpectedRows: prelude_binding::PreludeFacts {
    fn check_rows(&self, actual: &CompilerRows<'_>) -> Result<(), Vec<Diagnostic>>;
}

impl ExpectedRows for ModulePrelude {
    fn check_rows(&self, actual: &CompilerRows<'_>) -> Result<(), Vec<Diagnostic>> {
        compiler_matches(actual, self)
    }
}

fn compiler_matches(
    actual: &CompilerRows<'_>,
    expected: &ModulePrelude,
) -> Result<(), Vec<Diagnostic>> {
    compiler_charge(PAIR_SETUP)?;
    if actual.len() == expected.len() {
        let mut pairs = actual.iter().zip(expected);
        loop {
            compiler_charge(PAIR_STEP)?;
            let Some(((id, declaration), (key, fact))) = pairs.next() else {
                return Ok(());
            };
            if *id != *key
                || declaration.kind != fact.0
                || declaration.identity_origin != hir::IdentityOrigin::CompilerOwned
                || declaration.owner.as_ref().map(hir::DeclarationId::as_str) != fact.1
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

// Map receiver, borrowed key, lookup result and comparison result.
const LOCAL_LOOKUP: usize = std::mem::size_of::<&BTreeMap<String, WorkspaceDeclarationFact>>()
    + std::mem::size_of::<&str>()
    + std::mem::size_of::<Option<&WorkspaceDeclarationFact>>()
    + std::mem::size_of::<bool>();

fn local_key(id: &str) -> Result<String, Vec<Diagnostic>> {
    use crate::bounded_output::reserve_active_required;
    if !reserve_active_required(2 * std::mem::size_of::<(String, bool)>())
        || !reserve_active_required(LOCAL_LOOKUP)
        || !reserve_active_required(id.len())
    {
        return Err(vec![super::limit_error(
            "builder_bytes",
            super::active_builder_limit(),
        )]);
    }
    Ok(id.to_owned())
}

fn reserve_validation_entry<T>() -> Result<(), Vec<Diagnostic>> {
    reserve_builder_structure(
        std::mem::size_of::<(String, T)>()
            .checked_mul(2)
            .ok_or_else(|| {
                vec![graph_error(
                    "SPX-G171",
                    "workspace validation facts exceed the builder budget",
                )]
            })?,
    )
}

/// Charge heap reachable from a compact-proof value before its raw `Clone`.
/// The enclosing BTreeMap entry is reserved separately, while `budgeted_clone`
/// accounts its String key at the point it allocates that key.
fn reserve_validation_clone(payload: usize) -> Result<(), Vec<Diagnostic>> {
    reserve_builder_structure(payload)
}

/// Exact heap accounting for the signature-only HIR retained by
/// `WorkspaceValidationIndex`.  Every vector is cloned with one slot per
/// source element, and every cloned `String`, `DeclarationId`, and boxed type
/// receives its own carrier.  `ValueId` is Arc-backed, so cloning it does not
/// allocate its shared identity bytes again.
mod clone_cost {
    use crate::diagnostic::Diagnostic;
    use crate::hir;

    use super::graph_error;

    pub(super) fn limit_error() -> Vec<Diagnostic> {
        vec![graph_error(
            "SPX-G171",
            "workspace validation facts exceed the builder budget",
        )]
    }

    pub(super) type Cost = Result<usize, Vec<Diagnostic>>;

    fn add(left: usize, right: usize) -> Cost {
        left.checked_add(right).ok_or_else(limit_error)
    }

    fn slots<T>(len: usize) -> Cost {
        len.checked_mul(std::mem::size_of::<T>())
            .ok_or_else(limit_error)
    }

    fn strings(values: &[String]) -> Cost {
        values
            .iter()
            .try_fold(slots::<String>(values.len())?, |bytes, value| {
                add(bytes, value.len())
            })
    }

    fn declaration(id: &hir::DeclarationId) -> usize {
        id.as_str().len()
    }

    fn type_parameters(values: &[hir::ResolvedTypeParameterDeclaration]) -> Cost {
        values.iter().try_fold(
            slots::<hir::ResolvedTypeParameterDeclaration>(values.len())?,
            |bytes, parameter| add(bytes, parameter.name.len()),
        )
    }

    fn types(values: &[hir::ResolvedType]) -> Cost {
        values
            .iter()
            .try_fold(slots::<hir::ResolvedType>(values.len())?, |bytes, ty| {
                add(bytes, resolved_type(ty)?)
            })
    }

    fn resolved_type(ty: &hir::ResolvedType) -> Cost {
        match ty {
            hir::ResolvedType::Function { parameters, result } => add(
                types(parameters)?,
                add(
                    std::mem::size_of::<hir::ResolvedType>(),
                    resolved_type(result)?,
                )?,
            ),
            hir::ResolvedType::TypeParameter { owner, .. } => Ok(declaration(owner)),
            hir::ResolvedType::Nominal {
                declaration: id,
                arguments,
            } => add(declaration(id), types(arguments)?),
            hir::ResolvedType::OnceFunction
            | hir::ResolvedType::OnceFunctionI64
            | hir::ResolvedType::OnceFunctionI64Pair
            | hir::ResolvedType::MutFunctionI64
            | hir::ResolvedType::Never
            | hir::ResolvedType::Unit
            | hir::ResolvedType::I64
            | hir::ResolvedType::I32
            | hir::ResolvedType::U32
            | hir::ResolvedType::Char
            | hir::ResolvedType::U8
            | hir::ResolvedType::Usize
            | hir::ResolvedType::ArrayU8(_)
            | hir::ResolvedType::F32
            | hir::ResolvedType::F64
            | hir::ResolvedType::Bool
            | hir::ResolvedType::String
            | hir::ResolvedType::Bytes
            | hir::ResolvedType::Str
            | hir::ResolvedType::SliceU8
            | hir::ResolvedType::StringMap => Ok(0),
        }
    }

    fn params(values: &[hir::ResolvedParam]) -> Cost {
        values.iter().try_fold(
            slots::<hir::ResolvedParam>(values.len())?,
            |bytes, parameter| {
                add(
                    bytes,
                    add(parameter.name.len(), resolved_type(&parameter.ty)?)?,
                )
            },
        )
    }

    pub(super) fn function_signature(
        type_parameter_values: &[hir::ResolvedTypeParameterDeclaration],
        parameter_values: &[hir::ResolvedParam],
        return_type: &hir::ResolvedType,
        effects: &[String],
    ) -> Cost {
        add(
            type_parameters(type_parameter_values)?,
            add(
                params(parameter_values)?,
                add(resolved_type(return_type)?, strings(effects)?)?,
            )?,
        )
    }

    fn fields(values: &[hir::ResolvedFieldDeclaration]) -> Cost {
        values.iter().try_fold(
            slots::<hir::ResolvedFieldDeclaration>(values.len())?,
            |bytes, field| {
                add(
                    bytes,
                    add(
                        declaration(&field.id),
                        add(field.name.len(), resolved_type(&field.ty)?)?,
                    )?,
                )
            },
        )
    }

    fn cases(values: &[hir::ResolvedVariantCaseDeclaration]) -> Cost {
        values.iter().try_fold(
            slots::<hir::ResolvedVariantCaseDeclaration>(values.len())?,
            |bytes, case| {
                add(
                    bytes,
                    add(
                        declaration(&case.id),
                        add(case.name.len(), fields(&case.fields)?)?,
                    )?,
                )
            },
        )
    }

    fn resource_drop(drop: &hir::ResolvedResourceDrop) -> Cost {
        let base = declaration(&drop.id);
        match &drop.kind {
            hir::ResolvedResourceDropKind::Trivial => Ok(base),
            hir::ResolvedResourceDropKind::Imported { import, import_key } => {
                add(base, add(declaration(import), import_key.len())?)
            }
        }
    }

    fn type_kind(kind: &hir::ResolvedTypeDeclarationKind) -> Cost {
        match kind {
            hir::ResolvedTypeDeclarationKind::Resource { drop } => resource_drop(drop),
            hir::ResolvedTypeDeclarationKind::Record {
                fields: field_values,
            } => fields(field_values),
            hir::ResolvedTypeDeclarationKind::Class {
                fields: field_values,
                methods,
            } => {
                let methods = methods.iter().try_fold(
                    slots::<hir::DeclarationId>(methods.len())?,
                    |bytes, method| add(bytes, declaration(method)),
                )?;
                add(fields(field_values)?, methods)
            }
            hir::ResolvedTypeDeclarationKind::Variant { cases: case_values } => cases(case_values),
        }
    }

    pub(super) fn type_signature(
        type_parameter_values: &[hir::ResolvedTypeParameterDeclaration],
        kind: &hir::ResolvedTypeDeclarationKind,
    ) -> Cost {
        add(type_parameters(type_parameter_values)?, type_kind(kind)?)
    }
}

/// An imported class repeats the signature of every method.
fn class_methods(kind: &hir::ResolvedTypeDeclarationKind) -> &[hir::DeclarationId] {
    match kind {
        hir::ResolvedTypeDeclarationKind::Class { methods, .. } => methods,
        _ => &[],
    }
}

fn method_signature<'a>(
    program: &'a hir::ResolvedProgram,
    method: &hir::DeclarationId,
) -> Option<(
    &'a [hir::ResolvedParam],
    &'a hir::ResolvedType,
    &'a [String],
)> {
    let found = program.functions.iter().find(|item| item.id == *method)?;
    Some((&found.params, &found.return_type, &found.effects))
}

#[cfg(test)]
pub(super) fn validate_stub_signatures(
    programs: &[Program],
    modules: &[(String, ResolvedModuleInput)],
) -> Result<(), Vec<Diagnostic>> {
    let authored = super::index_authored(programs)?;
    validate_stub_signatures_authored(programs, modules, &authored, None)
}

pub(super) fn validate_stub_signatures_authored(
    programs: &[Program],
    modules: &[(String, ResolvedModuleInput)],
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    authority: Option<&Invocation<'_>>,
) -> Result<(), Vec<Diagnostic>> {
    for caller in programs {
        let caller_hir = modules
            .iter()
            .find(|(module, _)| module == &caller.module)
            .map(|(_, resolved)| resolved)
            .ok_or_else(|| {
                vec![graph_error(
                    "SPX-G173",
                    "resolved caller module is absent from the workspace HIR",
                )]
            })?;
        for module_use in &caller.module_uses {
            if module_use.kind == ModuleUseKind::Protocol {
                continue;
            }
            let target_hir = modules
                .iter()
                .find(|(module, _)| module == &module_use.target_module)
                .map(|(_, resolved)| resolved)
                .ok_or_else(|| {
                    vec![graph_error(
                        "SPX-G173",
                        "resolved target module is absent from the workspace HIR",
                    )]
                })?;
            // Keep the original reservation for the authored spelling. The stub and
            // provider comparisons only need its bytes.
            let id = crate::bounded_output::borrowed_clone_view(&module_use.persistent_id);
            match module_use.kind {
                ModuleUseKind::Function => {
                    let monomorphic_matches = caller_hir
                        .functions
                        .iter()
                        .find(|item| item.id.as_str() == id)
                        .zip(
                            target_hir
                                .functions
                                .iter()
                                .find(|item| item.id.as_str() == id),
                        )
                        .is_some_and(|(stub, authority)| {
                            stub.params == authority.params
                                && stub.return_type == authority.return_type
                                && stub.effects == authority.effects
                        });
                    // Import admission proved that this body may be copied; the
                    // two templates still have to agree on what they wrap.
                    let generic_matches = caller_hir
                        .function_templates
                        .iter()
                        .find(|item| item.id.as_str() == id)
                        .zip(
                            target_hir
                                .function_templates
                                .iter()
                                .find(|item| item.id.as_str() == id),
                        )
                        .is_some_and(|(stub, authority)| {
                            crate::vec_ops::hir_wrapper_in_program(caller_hir, stub)
                                == crate::vec_ops::hir_wrapper_in_program(target_hir, authority)
                                && crate::box_ops::hir_wrapper_in_program(caller_hir, stub)
                                    == crate::box_ops::hir_wrapper_in_program(target_hir, authority)
                                && stub.type_parameters == authority.type_parameters
                                && stub.params == authority.params
                                && stub.return_type == authority.return_type
                                && stub.effects == authority.effects
                        });
                    if !monomorphic_matches && !generic_matches {
                        return Err(vec![graph_error(
                            "SPX-G173",
                            "workspace function signature stub disagrees with authored HIR authority",
                        )]);
                    }
                }
                ModuleUseKind::Type => {
                    if !caller_hir
                        .types
                        .iter()
                        .find(|item| item.id.as_str() == id)
                        .zip(target_hir.types.iter().find(|item| item.id.as_str() == id))
                        .is_some_and(|(stub, authority)| {
                            stub.type_parameters == authority.type_parameters
                                && stub.kind == authority.kind
                                && class_methods(&stub.kind).iter().all(|method| {
                                    let stub = method_signature(caller_hir, method);
                                    stub.is_some() && stub == method_signature(target_hir, method)
                                })
                        })
                    {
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
            caller_hir
                .types
                .iter()
                .find(|t| t.id.as_str() == id)
                .zip(
                    modules
                        .iter()
                        .find(|(m, _)| m == module)
                        .and_then(|(_, p)| p.types.iter().find(|t| t.id.as_str() == id)),
                )
                .is_some_and(|(stub, authority)| {
                    stub.type_parameters == authority.type_parameters && stub.kind == authority.kind
                })
        })?;
    }
    Ok(())
}

/// A second reading of Record Invariants v1, sharing nothing with
/// `invariant_functions`: every authored clause occurs as one precondition, in
/// order and at its authored span, and no other precondition claims to be one.
/// The spans come from the parser, so a derivation that lost, moved or invented
/// a clause cannot satisfy both readings.
fn replay_invariant_clauses(
    source: &Program,
    resolved: &hir::ResolvedProgram,
) -> Result<(), Vec<Diagnostic>> {
    let mut authored = Vec::new();
    for item in &source.types {
        for clause in item.invariants.iter().flat_map(|clauses| clauses.iter()) {
            authored.push((item.stable_id.as_str(), clause.span));
        }
    }
    let mut stated = Vec::new();
    for function in &resolved.functions {
        if let Some((record, "invariant")) = function.id.as_str().rsplit_once('#') {
            stated.extend(function.requires.iter().map(|clause| (record, clause.span)));
        }
    }
    // Both sorts are stable, so clauses keep their order within one record.
    authored.sort_by_key(|(record, _)| *record);
    stated.sort_by_key(|(record, _)| *record);
    if authored != stated {
        return Err(vec![graph_error(
            "SPX-G173",
            "record invariant preconditions disagree with the authored clauses",
        )]);
    }
    Ok(())
}

#[cfg(test)]
#[path = "invariant_functions/clause_replay_tests.rs"]
mod clause_replay_tests;

/// A second reading of Class Inheritance v1, sharing nothing with
/// `class_shapes`. It takes the members of each resolved class off from the
/// back, one declaring class at a time, until none remains. Then it looks for
/// the target of each `super` call by climbing the declarations.
fn replay_inherited_classes(
    source: &Program,
    programs: &[Program],
    resolved: &hir::ResolvedProgram,
) -> Result<(), Vec<Diagnostic>> {
    let refuse = |class: &str| {
        Err(vec![graph_error(
            "SPX-G173",
            format!("class `{class}` disagrees with the classes it extends"),
        )])
    };
    for class in &resolved.types {
        let hir::ResolvedTypeDeclarationKind::Class { fields, .. } = &class.kind else {
            continue;
        };
        let mut rest = fields.as_slice();
        let mut level = authored_class(programs, class.id.as_str());
        let mut stated = Some(&class.id);
        while let Some(authored) = level {
            if stated.map(hir::DeclarationId::as_str) != Some(authored.id) {
                return refuse(class.id.as_str());
            }
            for field in authored.fields.iter().rev() {
                match rest.split_last() {
                    Some((last, before))
                        if last.id.as_str() == field.stable_id && last.name == field.name =>
                    {
                        rest = before;
                    }
                    _ => return refuse(class.id.as_str()),
                }
            }
            stated = stated.and_then(|class| resolved.declarations.class_parent(class));
            level = authored.parent(programs);
        }
        if stated.is_some() || !rest.is_empty() {
            return refuse(class.id.as_str());
        }
    }
    for declaration in source
        .types
        .iter()
        .filter(|item| item.class_parent().is_some())
    {
        let class = declaration.stable_id.as_str();
        let Some(authored) = authored_class(programs, class) else {
            return refuse(class);
        };
        for method in authored.methods {
            let mut expected = Vec::new();
            let mut pending = method.requires.iter().collect::<Vec<_>>();
            pending.extend(&method.ensures);
            pending.push(&method.body);
            while let Some(expression) = pending.pop() {
                if let crate::ast::ExprKind::SuperMethod { method, .. } = &expression.kind {
                    let mut ancestor = authored.parent(programs);
                    while let Some(level) = &ancestor {
                        if let Some(target) = level.methods.iter().find(|m| m.name == *method) {
                            let at = (expression.span.start, expression.span.end);
                            expected.push((at, target.stable_id.as_str()));
                            break;
                        }
                        ancestor = level.parent(programs);
                    }
                }
                pending.extend(expression.children());
            }
            let mut resolved_methods = resolved.functions.iter();
            let Some(function) = resolved_methods.find(|item| item.id.as_str() == method.stable_id)
            else {
                return refuse(class);
            };
            let mut actual = Vec::new();
            let mut pending = function.requires.iter().collect::<Vec<_>>();
            pending.extend(&function.ensures);
            pending.push(&function.body);
            while let Some(expression) = pending.pop() {
                if let hir::ResolvedExprKind::Call { callee, .. } = &expression.kind {
                    let at = (expression.span.start, expression.span.end);
                    if expected.iter().any(|(authored, _)| *authored == at) {
                        actual.push((at, callee.as_str()));
                    }
                }
                if let hir::ResolvedExprKind::Closure { body, .. } = &expression.kind {
                    pending.push(body);
                }
                hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
            }
            expected.sort_unstable();
            actual.sort_unstable();
            if expected != actual {
                return refuse(class);
            }
        }
    }
    Ok(())
}

/// One authored class and the module that gives its names their meaning.
struct AuthoredClass<'a> {
    module: &'a Program,
    id: &'a str,
    extends: Option<&'a crate::ast::Type>,
    fields: &'a [crate::ast::FieldDeclaration],
    methods: &'a [crate::ast::Function],
}

fn authored_class<'a>(programs: &'a [Program], id: &str) -> Option<AuthoredClass<'a>> {
    programs.iter().find_map(|module| {
        let declaration = module.types.iter().find(|item| item.stable_id == id)?;
        let TypeDeclarationKind::Class { fields, methods } = &declaration.kind else {
            return None;
        };
        Some(AuthoredClass {
            module,
            id: &declaration.stable_id,
            extends: declaration.extends.as_ref(),
            fields,
            methods,
        })
    })
}

impl AuthoredClass<'_> {
    /// Source verification refuses a cycle before any graph exists.
    fn parent<'a>(&self, programs: &'a [Program]) -> Option<AuthoredClass<'a>> {
        let Some(crate::ast::Type::Named { name, .. }) = self.extends else {
            return None;
        };
        let mut imports = self.module.module_uses.iter();
        match imports.find(|item| item.kind == ModuleUseKind::Type && item.alias == *name) {
            Some(import) => authored_class(programs, &import.persistent_id),
            None => {
                let local = self.module.types.iter().find(|item| item.name == *name)?;
                authored_class(programs, &local.stable_id)
            }
        }
    }
}

#[cfg(test)]
#[path = "class_shapes/replay_tests.rs"]
mod class_replay_tests;

pub(super) fn expected_declaration_facts(
    programs: &[Program],
) -> Result<BTreeMap<String, WorkspaceDeclarationFact>, Vec<Diagnostic>> {
    let mut facts = BTreeMap::new();
    for program in programs {
        for declaration in &program.types {
            let kind = match declaration.kind {
                TypeDeclarationKind::Resource { .. } => hir::DeclarationKind::Resource,
                TypeDeclarationKind::Record { .. } => hir::DeclarationKind::Record,
                TypeDeclarationKind::Class { .. } => hir::DeclarationKind::Class,
                TypeDeclarationKind::Variant { .. } => hir::DeclarationKind::Variant,
            };
            insert_expected_declaration(
                &mut facts,
                program,
                &declaration.stable_id,
                kind,
                identity_origin(declaration.explicit_id),
                None,
            )?;
            match &declaration.kind {
                TypeDeclarationKind::Resource { lifecycles } => {
                    let [lifecycle] = lifecycles.as_slice() else {
                        return Err(vec![graph_error(
                            "SPX-G173",
                            "authored workspace resource has no exact lifecycle identity",
                        )]);
                    };
                    let id = lifecycle.stable_id.as_deref().ok_or_else(|| {
                        vec![graph_error(
                            "SPX-G173",
                            "authored workspace resource lifecycle identity is missing",
                        )]
                    })?;
                    insert_expected_declaration(
                        &mut facts,
                        program,
                        id,
                        hir::DeclarationKind::ResourceDrop,
                        hir::IdentityOrigin::Explicit,
                        Some(&declaration.stable_id),
                    )?;
                }
                TypeDeclarationKind::Record { fields }
                | TypeDeclarationKind::Class { fields, .. } => {
                    for field in fields {
                        insert_expected_declaration(
                            &mut facts,
                            program,
                            &field.stable_id,
                            hir::DeclarationKind::Field,
                            identity_origin(field.explicit_id),
                            Some(&declaration.stable_id),
                        )?;
                    }
                    if let TypeDeclarationKind::Class { methods, .. } = &declaration.kind {
                        for method in methods {
                            insert_expected_declaration(
                                &mut facts,
                                program,
                                &method.stable_id,
                                hir::DeclarationKind::Function,
                                identity_origin(method.explicit_id),
                                Some(&declaration.stable_id),
                            )?;
                        }
                    }
                }
                TypeDeclarationKind::Variant { cases } => {
                    for case in cases {
                        insert_expected_declaration(
                            &mut facts,
                            program,
                            &case.stable_id,
                            hir::DeclarationKind::VariantCase,
                            identity_origin(case.explicit_id),
                            Some(&declaration.stable_id),
                        )?;
                        for field in &case.fields {
                            insert_expected_declaration(
                                &mut facts,
                                program,
                                &field.stable_id,
                                hir::DeclarationKind::CaseField,
                                identity_origin(field.explicit_id),
                                Some(&case.stable_id),
                            )?;
                        }
                    }
                }
            }
        }
        for derived in super::invariant_functions::derive(program) {
            for id in derived.function_ids() {
                insert_expected_declaration(
                    &mut facts,
                    program,
                    &id,
                    hir::DeclarationKind::Function,
                    hir::IdentityOrigin::CompilerOwned,
                    None,
                )?;
            }
        }
        for interface in &program.interfaces {
            insert_expected_declaration(
                &mut facts,
                program,
                &interface.stable_id,
                hir::DeclarationKind::Interface,
                identity_origin(interface.explicit_id),
                None,
            )?;
            for import in &interface.imports {
                insert_expected_declaration(
                    &mut facts,
                    program,
                    &import.stable_id,
                    hir::DeclarationKind::Import,
                    identity_origin(import.explicit_id),
                    Some(&interface.stable_id),
                )?;
            }
        }
        for function in &program.functions {
            insert_expected_declaration(
                &mut facts,
                program,
                &function.stable_id,
                hir::DeclarationKind::Function,
                identity_origin(function.explicit_id),
                None,
            )?;
        }
    }
    Ok(facts)
}

fn identity_origin(explicit: bool) -> hir::IdentityOrigin {
    if explicit {
        hir::IdentityOrigin::Explicit
    } else {
        hir::IdentityOrigin::Automatic
    }
}

fn insert_expected_declaration(
    facts: &mut BTreeMap<String, WorkspaceDeclarationFact>,
    program: &Program,
    id: &str,
    kind: hir::DeclarationKind,
    origin: hir::IdentityOrigin,
    owner: Option<&str>,
) -> Result<(), Vec<Diagnostic>> {
    reserve_validation_entry::<WorkspaceDeclarationFact>()?;
    let fact = WorkspaceDeclarationFact {
        kind,
        origin,
        owner: owner.map(crate::bounded_output::budgeted_clone),
        path: Some(crate::bounded_output::budgeted_clone(&program.path)),
        module: Some(crate::bounded_output::budgeted_clone(&program.module)),
    };
    if facts
        .insert(crate::bounded_output::budgeted_clone(id), fact)
        .is_some()
    {
        return Err(vec![graph_error(
            "SPX-G173",
            "independent authored workspace declaration identity is duplicated",
        )]);
    }
    Ok(())
}

pub(super) fn insert_expected_compiler_declaration(
    facts: &mut BTreeMap<String, WorkspaceDeclarationFact>,
    id: &str,
    kind: hir::DeclarationKind,
    owner: Option<&str>,
) -> Result<(), Vec<Diagnostic>> {
    reserve_validation_entry::<WorkspaceDeclarationFact>()?;
    let fact = WorkspaceDeclarationFact {
        kind,
        origin: hir::IdentityOrigin::CompilerOwned,
        owner: owner.map(crate::bounded_output::budgeted_clone),
        path: None,
        module: None,
    };
    if facts
        .insert(crate::bounded_output::budgeted_clone(id), fact)
        .is_some()
    {
        return Err(vec![graph_error(
            "SPX-G173",
            "independent compiler prelude declaration identity is duplicated",
        )]);
    }
    Ok(())
}

#[cfg(test)]
pub(in crate::workspace_graph) mod before_roots;

#[cfg(test)]
use super::{class_shapes, index_authored, invariant_functions};
#[cfg(test)]
pub(super) mod before3345;
#[cfg(test)]
mod before3348;
#[cfg(test)]
mod before3362;
