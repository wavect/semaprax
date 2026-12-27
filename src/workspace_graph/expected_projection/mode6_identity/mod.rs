//! Bounded raw identity discount for the mode-six workspace estimates.
//! The unchanged raw-identity producer remains the reference for other modes.

use super::call_identity::{primitive, roots, walk};
use super::{active_builder_limit, limit_error, AuthoredDeclaration};
use crate::ast::{
    ExprKind, MatchPattern, ModuleUseKind, Program, RecordMatchFieldPattern, Statement,
};
use crate::diagnostic::Diagnostic;
use std::collections::BTreeMap;

#[path = "../descriptor_discount.rs"]
mod descriptor_discount;
mod locals;
mod names;
use names::{reserve_exact, Names, Scratch};

const MAX_NAMES: usize = 4096;

#[cfg(test)]
pub(super) fn discount(
    program: &Program,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    include_imports: bool,
) -> Result<usize, Vec<Diagnostic>> {
    discounts(program, authored, &[], include_imports).map(|(slots, _)| slots)
}

/// Historical identity-only receiver, with no root proof or scratch.
#[cfg(test)]
pub(super) fn discounts(
    program: &Program,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    programs: &[Program],
    include_imports: bool,
) -> Result<(usize, usize), Vec<Diagnostic>> {
    with_roots(program, authored, programs, include_imports, None)
}

/// The two final uncached producers lend their own raw accumulator. Earlier
/// profiles, defaults, stubs and materializations never enter this census.
pub(super) fn with_roots(
    program: &Program,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    programs: &[Program],
    include_imports: bool,
    raw: Option<&mut super::StructuralCost>,
) -> Result<(usize, usize), Vec<Diagnostic>> {
    #[cfg(test)]
    let raw = if PRIOR_ROOTS.get() { None } else { raw };
    if crate::bounded_output::active_refused() {
        return Err(vec![limit_error("builder_bytes", active_builder_limit())]);
    }
    let scratch = Scratch::new(active_builder_limit());
    let declared = Declared {
        program,
        authored,
        include_imports,
        scratch: &scratch,
        backing: std::cell::OnceCell::new(),
    };
    let mut descriptors = descriptor_discount::Census::default();
    discount_functions(program, &declared, programs, &mut descriptors, raw)
        .map(|slots| (slots, descriptors.bytes()))
        .ok_or_else(|| vec![limit_error("builder_bytes", active_builder_limit())])
}

type Declaration<'a> = (&'a str, Option<usize>);

struct Declared<'a, 'b, 's> {
    program: &'a Program,
    authored: &'b BTreeMap<&'a str, AuthoredDeclaration<'a>>,
    include_imports: bool,
    scratch: &'s Scratch,
    backing: std::cell::OnceCell<Option<Vec<Declaration<'a>>>>,
}

impl<'a> Declared<'a, '_, '_> {
    fn directory(&self) -> Option<&[Declaration<'a>]> {
        self.backing
            .get_or_init(|| {
                declaration_directory(
                    self.program,
                    self.authored,
                    self.include_imports,
                    self.scratch,
                )
            })
            .as_deref()
    }
}

fn declaration_directory<'a>(
    program: &'a Program,
    authored: &BTreeMap<&'a str, AuthoredDeclaration<'a>>,
    include_imports: bool,
    scratch: &Scratch,
) -> Option<Vec<Declaration<'a>>> {
    let imports = program.module_uses.iter().filter_map(|item| {
        if !include_imports || item.kind != ModuleUseKind::Function {
            return None;
        }
        let target = authored.get(item.persistent_id.as_str())?;
        (target.module == item.target_module)
            .then_some(target.function)
            .flatten()
            .map(|function| (item.alias.as_str(), function))
    });
    let rows = program
        .functions
        .len()
        .checked_add(imports.clone().count())?;
    let mut declared = Vec::new();
    reserve_exact(&mut declared, rows, scratch)?;
    declared.extend(
        program
            .functions
            .iter()
            .map(|f| (f.name.as_str(), f))
            .chain(imports)
            .map(|(name, function)| {
                let signature = (function.type_parameters.is_empty()
                    && primitive(&function.return_type))
                .then_some(function.params.len());
                (name, signature)
            }),
    );
    declared.sort_unstable_by(|left, right| left.0.cmp(right.0));
    Some(declared)
}

// One inline name, like Names::first. A direct unshadowed read of either
// view is a borrowed Place with an expression and binding identity. No
// nominal result identity exists. Keep both Place IDs, every loan and every
// other term. Never pass the view to the scalar initializer or call proofs.
fn first_view<'a>(
    function: &'a crate::ast::Function,
    declared: &Declared<'_, '_, '_>,
    shadowed: &Names<'_, ()>,
) -> Option<&'a str> {
    use crate::ast::{ParamMode, Type};
    let params = &function.params;
    if !function.type_parameters.is_empty() || params.len() > MAX_NAMES {
        return None;
    }
    let parameter = params
        .iter()
        .find(|p| p.mode == ParamMode::Borrow && matches!(p.ty, Type::Str | Type::SliceU8))?;
    let name = parameter.name.as_str();
    if name.is_empty()
        || name == "result"
        || shadowed.contains(name)
        || params.iter().filter(|p| p.name == name).count() != 1
    {
        return None;
    }
    let entry = declared.authored.get(function.stable_id.as_str())?;
    if !std::ptr::eq(entry.function?, function) {
        return None;
    }
    Some(name)
}

// A single linear pass over declaration names, independent of lazy scalar
// directory creation. Even a hidden import alias closes the corresponding
// builtin for both estimates. No directory entries or allocation are added.
const VIEWS: [crate::byte_ops::ByteOp; 4] = {
    use crate::byte_ops::ByteOp::*;
    [StringAsStr, StrAsBytes, BytesAsSlice, ArrayAsSlice]
};

fn available_views(program: &Program, programs: &[Program]) -> Option<[bool; 4]> {
    if programs.len() > crate::workspace_graph::MAX_FILES || program.module.is_empty() {
        return None;
    }
    let mut owners = programs.iter().filter(|p| p.module == program.module);
    if !std::ptr::eq(owners.next()?, program) || owners.next().is_some() {
        return None;
    }
    let mut available = [true; 4];
    for name in program
        .functions
        .iter()
        .map(|f| &f.name)
        .chain(program.module_uses.iter().map(|u| &u.alias))
        .chain(
            program
                .interfaces
                .iter()
                .flat_map(|i| i.imports.iter().map(|f| &f.name)),
        )
    {
        if let Some(index) = VIEWS.iter().position(|op| op.name() == name.as_str()) {
            available[index] = false;
        }
    }
    Some(available)
}

struct ViewCalls<'a> {
    available: [bool; 4],
    parameter: Option<&'a str>,
}

fn discount_functions(
    program: &Program,
    declared: &Declared<'_, '_, '_>,
    programs: &[Program],
    descriptors: &mut descriptor_discount::Census,
    mut raw: Option<&mut super::StructuralCost>,
) -> Option<usize> {
    if let Some(cost) = raw.as_deref_mut() {
        entry_headers::account(declared.scratch, cost)?;
    }
    if raw.is_some() {
        declared.scratch.reserve(ROOT_STEP)?;
        // Record-invariant lowering can resolve a transformed module a
        // second time. Imports of invariant records are rejected at source
        // validation, including private layouts. Check local types once.
        if !super::shared_local_callees::modular_session::Session::eligible(program)
            || program.types.len() > MAX_NAMES
        {
            raw = None;
        } else {
            for ty in &program.types {
                declared.scratch.reserve(ROOT_STEP)?;
                if !ty.invariants().is_empty() {
                    raw = None;
                    break;
                }
            }
        }
    }
    let available = available_views(program, programs);
    program
        .functions
        .iter()
        .try_fold(0usize, |total, function| {
            let scratch = declared.scratch;
            let mut shadowed = Names::<()>::default();
            let mut refused = false;
            let mut complete = true;
            let mut has_closure = false;
            for root in roots(function) {
                complete &= walk(root, &mut |expression| {
                    match &expression.kind {
                        ExprKind::Block { statements, .. } => {
                            for statement in statements {
                                let name = match statement {
                                    Statement::Let { name, .. }
                                    | Statement::Assign { name, .. } => Some(name),
                                    Statement::For { item, .. }
                                    | Statement::ForBorrow { item, .. }
                                    | Statement::ForOwn { item, .. } => Some(item),
                                    _ => None,
                                };
                                if let Statement::ForBorrow {
                                    index: Some(index), ..
                                } = statement
                                {
                                    if shadowed.entry(&index.name, scratch).is_none() {
                                        refused = true;
                                        return false;
                                    }
                                }
                                if let Some(name) = name {
                                    if shadowed.entry(name, scratch).is_none() {
                                        refused = true;
                                        return false;
                                    }
                                }
                            }
                        }
                        ExprKind::Closure { params, .. } => {
                            has_closure = true;
                            for param in params {
                                if shadowed.entry(&param.name, scratch).is_none() {
                                    refused = true;
                                    return false;
                                }
                            }
                        }
                        ExprKind::Match { arms, .. } => {
                            for arm in arms {
                                match complete_pattern(&arm.pattern, &mut shadowed, 0, scratch) {
                                    Some(true) => {}
                                    Some(false) => return false,
                                    None => {
                                        refused = true;
                                        return false;
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                    shadowed.len() <= MAX_NAMES
                });
                if refused {
                    return None;
                }
            }
            if !complete || shadowed.len() > MAX_NAMES {
                return Some(total);
            }
            // Parameters are in scope in contracts and the body. No declaration
            // anywhere may reuse a candidate name (including closure/pattern
            // scopes), so binding-first resolution is sufficient: no inference.
            let view = if has_closure || programs.is_empty() {
                None
            } else {
                first_view(function, declared, &shadowed)
            };
            let calls = available.and_then(|available| {
                if has_closure
                    || !function.type_parameters.is_empty()
                    || function.params.len() > MAX_NAMES
                    || !std::ptr::eq(
                        declared
                            .authored
                            .get(function.stable_id.as_str())?
                            .function?,
                        function,
                    )
                {
                    return None;
                }
                // One inline parameter witness. Unique locals use their
                // existing declaration-order walk, independently of #3262.
                let parameter = function.params.first().and_then(|p| {
                    let name = p.name.as_str();
                    (!shadowed.contains(name)
                        && function.params.iter().filter(|q| q.name == name).count() == 1)
                        .then_some(name)
                });
                Some(ViewCalls {
                    available,
                    parameter,
                })
            });
            // The completed first walk excludes closure captures and the
            // calls witness above authenticates this exact monomorphic
            // function in the unique current module. Reject annexes and
            // generated helpers with synthetic or coincident token spans.
            let mut direct = if let Some(cost) = raw.as_deref_mut() {
                scratch.reserve(ROOT_STEP)?;
                (calls.is_some()
                    && function.explicit_id
                    && !function.stable_id.is_empty()
                    && function.follows.is_none()
                    && function.yields.is_none()
                    && function.span.start < function.name_span.start
                    && function.name_span.start < function.name_span.end
                    && function.name_span.end < function.body.span.start
                    && function.body.span.end == function.span.end)
                    .then_some(cost)
            } else {
                None
            };
            let mut scalar_parameters = Names::<()>::default();
            for parameter in function.params.iter().filter(|parameter| {
                parameter.mode == crate::ast::ParamMode::Value
                    && primitive(&parameter.ty)
                    && !shadowed.contains(parameter.name.as_str())
                    && function
                        .params
                        .iter()
                        .filter(|other| other.name == parameter.name)
                        .count()
                        == 1
            }) {
                scalar_parameters.entry(&parameter.name, scratch)?;
            }
            for parameter in &function.params {
                shadowed.entry(&parameter.name, scratch)?;
            }
            let (mut count, method_free) = locals::discount(
                function,
                program,
                &scalar_parameters,
                declared,
                &shadowed,
                calls,
            )?;
            if !method_free {
                direct = None;
            }
            // BEGIN exact function header
            if let Some(cost) = direct.as_deref_mut() {
                #[cfg(test)]
                let current = !header_tests::previous_selected();
                #[cfg(not(test))]
                let current = true;
                if current && HEADER_SLACK != 0 {
                    scratch.reserve(HEADER_STEP)?;
                    if function.body.span.start < function.body.span.end
                        && matches!(function.body.kind, ExprKind::Block { .. })
                    {
                        cost.exact_fixed_discount =
                            cost.exact_fixed_discount.checked_add(HEADER_SLACK)?;
                        statement_headers::account(scratch, cost, function)?;
                    }
                }
            }
            // END exact function header
            for root in roots(function) {
                // ast_function_contract_cost_into charged these exact roots
                // as Delegated. The resolver places them directly in the
                // function or contract Vec. No parent creates a binding,
                // statement, field or arm. Reuse the closed kind filter and
                // counters, never pass this position on to a descendant.
                if let Some(cost) = direct.as_deref_mut() {
                    scratch.reserve(ROOT_STEP)?;
                    if function.name_span.end < root.span.start
                        && root.span.start < root.span.end
                        && root.span.end <= function.span.end
                    {
                        cost.account_carrier_free_root(&root.kind, true, true)
                            .ok()?;
                    }
                }
                if !walk(root, &mut |expression| {
                    if let ExprKind::Var(name) = &expression.kind {
                        // BEGIN parameter storage
                        let scalar = view != Some(name.as_str());
                        if !scalar || scalar_parameters.contains(name.as_str()) {
                            let Some(next) = count.checked_add(1) else {
                                refused = true;
                                return false;
                            };
                            count = next;
                            if scalar {
                                if let Some(cost) = direct.as_deref_mut() {
                                    if parameter_reads::observe(
                                        scratch, cost, function, root, expression, name,
                                    )
                                    .is_none()
                                    {
                                        refused = true;
                                        return false;
                                    }
                                }
                            }
                        }
                        // END parameter storage
                    }
                    if let ExprKind::Call {
                        name,
                        type_arguments,
                        args,
                    } = &expression.kind
                    {
                        if (crate::vec_ops::field_unique::literal_call(name)
                            || name == crate::vec_ops::field_update::NAME)
                            && descriptors
                                .observe(declared, programs, name, type_arguments, args, || {
                                    function.type_parameters.is_empty()
                                        && !shadowed.contains(name.as_str())
                                })
                                .is_none()
                        {
                            refused = true;
                            return false;
                        }
                        if type_arguments.is_empty()
                            && !shadowed.contains(name.as_str())
                            && !program
                                .interfaces
                                .iter()
                                .any(|i| i.imports.iter().any(|f| f.name == *name))
                        {
                            // BEGIN static byte callee
                            if direct.is_some()
                                && matches!(
                                    name.as_str(),
                                    crate::byte_ops::LEN_NAME | crate::byte_ops::GET_NAME
                                )
                                && byte_reads::enabled()
                            {
                                if declared.scratch.reserve(byte_reads::STEP).is_none() {
                                    refused = true;
                                    return false;
                                }
                                if byte_reads::proved(
                                    program,
                                    function,
                                    root,
                                    expression,
                                    view,
                                    &scalar_parameters,
                                ) {
                                    let Some(next) = count.checked_add(1) else {
                                        refused = true;
                                        return false;
                                    };
                                    count = next;
                                }
                            }
                            // END static byte callee
                            match scalar_callee(name, args.len(), declared) {
                                Some(true) => {
                                    let Some(next) = count.checked_add(2) else {
                                        refused = true;
                                        return false;
                                    };
                                    count = next;
                                }
                                Some(false) => {}
                                None => {
                                    refused = true;
                                    return false;
                                }
                            }
                        }
                    }
                    true
                }) {
                    return if refused { None } else { Some(total) };
                }
            }
            total.checked_add(count)
        })
}

fn scalar_callee(name: &str, arity: usize, declared: &Declared<'_, '_, '_>) -> Option<bool> {
    // Resolver priority is binding, native import, frozen compiler operations,
    // then ordinary declaration. Keep every other compiler operation closed.
    if let Some(op) = crate::byte_ops::by_name(name) {
        return Some(op.arity() == arity && primitive(&op.ast_return_type()));
    }
    if crate::string_ops::by_name(name).is_some()
        || crate::str_ops::by_name(name).is_some()
        || crate::vec_ops::by_name(name).is_some()
        || crate::box_ops::by_name(name).is_some()
        || crate::iterator_ops::by_name(name).is_some()
        || crate::host_io_ops::by_name(name).is_some()
        || crate::command_io_ops::by_name(name).is_some()
    {
        return Some(false);
    }
    let directory = declared.directory()?;
    let first = directory.partition_point(|row| row.0 < name);
    Some(
        directory
            .get(first)
            .is_some_and(|row| row.0 == name && row.1 == Some(arity))
            && directory.get(first + 1).is_none_or(|row| row.0 != name),
    )
}

fn complete_pattern<'a>(
    pattern: &'a MatchPattern,
    names: &mut Names<'a, ()>,
    depth: usize,
    scratch: &Scratch,
) -> Option<bool> {
    if depth >= 128 {
        return Some(false);
    }
    match pattern {
        MatchPattern::Binding { name, .. } => {
            names.entry(name, scratch)?;
        }
        MatchPattern::Variant { fields, .. } => {
            for field in fields {
                names.entry(&field.binding, scratch)?;
                if names.len() > MAX_NAMES {
                    return Some(false);
                }
            }
        }
        MatchPattern::Record { fields, .. } => {
            for field in fields {
                if !record_pattern(&field.pattern, names, depth + 1, scratch)? {
                    return Some(false);
                }
            }
        }
        MatchPattern::Or { alternatives, .. } => {
            for pattern in alternatives {
                if !complete_pattern(pattern, names, depth + 1, scratch)? {
                    return Some(false);
                }
            }
        }
        _ => {}
    }
    Some(names.len() <= MAX_NAMES)
}

fn record_pattern<'a>(
    pattern: &'a RecordMatchFieldPattern,
    names: &mut Names<'a, ()>,
    depth: usize,
    scratch: &Scratch,
) -> Option<bool> {
    if depth >= 128 {
        return Some(false);
    }
    match pattern {
        RecordMatchFieldPattern::Binding { name, .. } => {
            names.entry(name, scratch)?;
        }
        RecordMatchFieldPattern::Record { fields, .. } => {
            for field in fields {
                if !record_pattern(&field.pattern, names, depth + 1, scratch)? {
                    return Some(false);
                }
            }
        }
        RecordMatchFieldPattern::Wildcard { .. } => {}
    }
    Some(names.len() <= MAX_NAMES)
}

// Same local/active scratch payer as descriptor proofs. Per arm, local type,
// completed owner selector (even a miss), and each attempted direct root,
// 64 eight-byte words cover the borrowed raw receiver, predicates, span
// scalars, counter update and checked result slots. No new AST walk or heap.
const ROOT_STEP: usize = 512;

#[cfg(test)]
thread_local! {
    static PRIOR_ROOTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(super) fn prior_roots<T>(body: impl FnOnce() -> T) -> T {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            PRIOR_ROOTS.set(self.0);
        }
    }
    let _restore = Restore(PRIOR_ROOTS.replace(true));
    body()
}

#[cfg(test)]
mod root_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod view_call_tests;
#[cfg(test)]
mod view_tests;

// ast_program_cost calls function_signature once per program.functions entry.
// Its inline-values charge already excludes the body Expr and return Type.
// The direct owner proof above rules out re-entry, generic templates and
// generated roots. resolve_program_methods pushes one monomorphic result.
// Keep the full fixed function bundle (including template, instance, cleanup
// and queue carriers) plus its declaration. All eight bookkeeping footprints,
// heap children, every synthetic/import/default/instance cost and each live
// validation debit remain independent. A narrow layout may have no surplus.
const HEADER_SLACK: usize = {
    use crate::workspace_graph::{HIR_FIXED_EXPANSION_FACTOR, HIR_FUNCTION_FIXED_BUNDLE};
    use std::mem::size_of;
    let header = size_of::<crate::ast::Function>()
        - size_of::<crate::ast::Expr>()
        - size_of::<crate::ast::Type>();
    (header * HIR_FIXED_EXPANSION_FACTOR)
        .saturating_sub(HIR_FUNCTION_FIXED_BUNDLE + size_of::<crate::hir::Declaration>())
};

// Additional scratch for one completed direct owner. Include the reborrow,
// span and kind checks, arithmetic, active payer and result receivers.
const HEADER_STEP: usize =
    std::mem::size_of::<([usize; 8], [Option<usize>; 4], [bool; 8], [Option<()>; 4])>();

#[cfg(test)]
mod byte_callee_tests;
mod byte_reads;
mod entry_headers;
#[cfg(test)]
mod header_tests;
mod parameter_reads;
mod statement_headers;
