//! Call-contract digests, positional resolved-expression traversal, and
//! call-site census used by the bounded capacity proofs.

use super::*;

fn valid_word_call(expression: &ResolvedExpr) -> bool {
    let ResolvedExprKind::Call {
        callee,
        type_arguments,
        instance,
        args,
        ..
    } = &expression.kind
    else {
        return false;
    };
    expression.ty == ResolvedType::I64
        && expression.ownership == OwnershipMode::Value
        && type_arguments.is_empty()
        && instance.is_none()
        && args.len()
            == if matches!(callee.as_str(), "core.num.i64_bit_not" | "core.num.i64_abs") {
                1
            } else {
                2
            }
        && args
            .iter()
            .all(|arg| arg.ty == ResolvedType::I64 && arg.ownership == OwnershipMode::Value)
}

#[allow(clippy::too_many_arguments)]
pub(in crate::implementation) fn call_digest(
    direction: &str,
    id: &str,
    parameters: &[ParameterFact],
    result: ScalarType,
    effects: &[String],
    capabilities: &[String],
    required_imports: &[String],
    required_import_contracts: &[(String, String)],
    failure: &str,
    _capacity_baseline: usize,
    target: &Target,
) -> Result<String, Diagnostic> {
    let parameter_values = parameters
        .iter()
        .map(|parameter| format!("{}:{}:value", parameter.name, scalar_text(parameter.ty)))
        .collect::<Vec<_>>();
    let params = parameter_values.join("\0");
    let target = target_json(target);
    let effects = effects.join("\0");
    let capabilities = capabilities.join("\0");
    #[cfg(test)]
    {
        let scratch = checked_owned_string_vec(&parameter_values, parameter_values.capacity())
            .and_then(|bytes| bytes.checked_add(params.capacity()))
            .and_then(|bytes| bytes.checked_add(target.capacity()))
            .and_then(|bytes| bytes.checked_add(effects.capacity()))
            .and_then(|bytes| bytes.checked_add(capabilities.capacity()))
            .ok_or_else(|| b109("max_builder_bytes", MAX_BUILDER_BYTES))?;
        note_post_hir_facts_live(_capacity_baseline, scratch);
    }
    let abi = "1\0C\0u64-domain16-code32-class8-retry1-reserved7\0u8-0-or-1\0signed-two-complement-i64\0SPXNRCTX1\0SPXNRIMP1\0caller-owned-uninitialized-success-only\0none-across-boundary\0caught-before-ffi-return\0same-thread\0rejected";
    let mut hasher = Sha256::new();
    hasher.update(CALL_DOMAIN);
    for value in [
        direction.as_bytes(),
        id.as_bytes(),
        params.as_bytes(),
        scalar_text(result).as_bytes(),
        effects.as_bytes(),
        capabilities.as_bytes(),
        failure.as_bytes(),
        target.as_bytes(),
        abi.as_bytes(),
    ] {
        frame(&mut hasher, value);
    }
    hash_count(&mut hasher, "required-imports", required_imports.len());
    for import in required_imports {
        frame(&mut hasher, import.as_bytes());
    }
    hash_count(
        &mut hasher,
        "required-import-contracts",
        required_import_contracts.len(),
    );
    for (id, digest) in required_import_contracts {
        frame(&mut hasher, id.as_bytes());
        frame(&mut hasher, digest.as_bytes());
    }
    let digest = format!(
        "sha256:{:x}",
        semaprax::digest_hex::LowerHex(hasher.finalize())
    );
    #[cfg(test)]
    {
        let scratch = checked_owned_string_vec(&parameter_values, parameter_values.capacity())
            .and_then(|bytes| bytes.checked_add(params.capacity()))
            .and_then(|bytes| bytes.checked_add(target.capacity()))
            .and_then(|bytes| bytes.checked_add(effects.capacity()))
            .and_then(|bytes| bytes.checked_add(capabilities.capacity()))
            .and_then(|bytes| bytes.checked_add(digest.capacity()))
            .ok_or_else(|| b109("max_builder_bytes", MAX_BUILDER_BYTES))?;
        note_post_hir_facts_live(_capacity_baseline, scratch);
    }
    Ok(digest)
}

pub(in crate::implementation) fn visit_calls(
    expression: &ResolvedExpr,
    functions: &mut BTreeSet<DeclarationId>,
    imports: &mut BTreeSet<DeclarationId>,
    _capacity_baseline: usize,
    _scratch_baseline: usize,
) -> Result<(), Diagnostic> {
    let mut frames = Vec::with_capacity(MAX_SEMANTIC_EXPRESSION_DEPTH + 1);
    frames.push((expression, 0usize));
    while let Some((expression, next)) = frames.pop() {
        if next == 0 {
            match &expression.kind {
                ResolvedExprKind::RowLoan { .. } => {
                    return Err(b107("scalar value signature required"))
                }
                ResolvedExprKind::Call { callee, .. } => {
                    if word_operator(callee.as_str()).is_some() {
                        if !valid_word_call(expression) {
                            return Err(b107("scalar value signature required"));
                        }
                    } else {
                        functions.insert(callee.clone());
                    }
                }
                ResolvedExprKind::NativeRustImportCall(call) => {
                    imports.insert(call.import.clone());
                }
                _ => {}
            }
        }
        let mut child_cursor = next;
        if let Some((_, child)) = resolved_expression_child(expression, &mut child_cursor) {
            if frames.len() + 2 > frames.capacity() {
                return Err(b109(
                    "max_semantic_expression_depth",
                    MAX_SEMANTIC_EXPRESSION_DEPTH,
                ));
            }
            frames.push((expression, child_cursor));
            frames.push((child, 0));
        }
        #[cfg(test)]
        {
            let scratch = frames.capacity() * std::mem::size_of::<(&ResolvedExpr, usize)>()
                + declaration_set_capacity(functions)
                + declaration_set_capacity(imports);
            note_post_hir_facts_scratch(_scratch_baseline.saturating_add(scratch));
            note_post_hir_facts_capacity(_capacity_baseline.saturating_add(scratch));
        }
    }
    Ok(())
}

const RESOLVED_COMPLEX_CURSOR: usize = 1usize << (usize::BITS - 1);
const RESOLVED_CURSOR_INDEX_MASK: usize = RESOLVED_COMPLEX_CURSOR - 1;

pub(in crate::implementation) fn resolved_expression_child<'a>(
    expression: &'a ResolvedExpr,
    cursor: &mut usize,
) -> Option<(usize, &'a ResolvedExpr)> {
    let complex = *cursor & RESOLVED_COMPLEX_CURSOR != 0;
    let mut index = *cursor & RESOLVED_CURSOR_INDEX_MASK;
    let mut advance = |next: usize, path_index: usize, child| {
        *cursor = usize::from(complex)
            .checked_mul(RESOLVED_COMPLEX_CURSOR)?
            .checked_add(next)?;
        Some((path_index, child))
    };
    match &expression.kind {
        ResolvedExprKind::Closure { captures, body, .. } => {
            let child = if index < captures.len() {
                &captures.get(index)?.value
            } else if index == captures.len() {
                body.as_ref()
            } else {
                return None;
            };
            advance(index.checked_add(1)?, index, child)
        }
        ResolvedExprKind::LexicalExit { value, .. } => {
            (index == 0).then_some(())?;
            advance(1, 0, value.as_deref()?)
        }
        ResolvedExprKind::Invoke { callable, args } => {
            let child = if index == 0 {
                callable.as_ref()
            } else {
                args.get(index.checked_sub(1)?)?
            };
            advance(index.checked_add(1)?, index, child)
        }
        ResolvedExprKind::Call { args, .. } => {
            advance(index.checked_add(1)?, index, args.get(index)?)
        }
        ResolvedExprKind::LiteralFormat { args, .. }
        | ResolvedExprKind::VecFieldRead { args, .. }
        | ResolvedExprKind::RowLoan { args, .. } => {
            advance(index.checked_add(1)?, index, args.get(index)?)
        }
        ResolvedExprKind::NativeRustImportCall(call) => {
            advance(index.checked_add(1)?, index, call.args.get(index)?)
        }
        ResolvedExprKind::HostCommandCall(call) => {
            advance(index.checked_add(1)?, index, call.args.get(index)?)
        }
        ResolvedExprKind::ByteRange {
            source, start, end, ..
        } => {
            let child = [source.as_ref(), start.as_ref(), end.as_ref()]
                .get(index)
                .copied()?;
            advance(index.checked_add(1)?, index, child)
        }
        ResolvedExprKind::Unary { value, .. }
        | ResolvedExprKind::Try { operand: value, .. }
        | ResolvedExprKind::TryOption { operand: value, .. }
        | ResolvedExprKind::Project { base: value, .. }
        | ResolvedExprKind::Upcast { source: value }
        | ResolvedExprKind::Yield { request: value } => {
            (index == 0).then(|| advance(1, 0, value.as_ref()))?
        }
        ResolvedExprKind::Binary { left, right, .. } => {
            let child = [left.as_ref(), right.as_ref()].get(index).copied()?;
            advance(index.checked_add(1)?, index, child)
        }
        ResolvedExprKind::Block { statements, tail }
        | ResolvedExprKind::VecConstructor {
            statements, tail, ..
        } => {
            let has_while = complex
                || (index == 0
                    && statements.iter().any(|statement| {
                        matches!(
                            statement,
                            ResolvedStatement::While { .. }
                                | ResolvedStatement::LexicalWhile { .. }
                        )
                    }));
            if has_while {
                if !complex {
                    *cursor = RESOLVED_COMPLEX_CURSOR;
                    index = 0;
                }
                loop {
                    let slot_limit = statements.len().checked_mul(2)?;
                    if index < slot_limit {
                        let statement_index = index / 2;
                        let statement_child = index % 2;
                        let path_index = index;
                        index = index.checked_add(1)?;
                        *cursor = RESOLVED_COMPLEX_CURSOR.checked_add(index)?;
                        if let Some(child) = statements[statement_index].child(statement_child) {
                            return Some((path_index, child));
                        }
                        continue;
                    }
                    if index == slot_limit {
                        *cursor = RESOLVED_COMPLEX_CURSOR.checked_add(index.checked_add(1)?)?;
                        return Some((index, tail));
                    }
                    return None;
                }
            }
            let child = if index < statements.len() {
                statements[index].child(0)?
            } else if index == statements.len() {
                tail
            } else {
                return None;
            };
            advance(index.checked_add(1)?, index, child)
        }
        ResolvedExprKind::If {
            condition,
            then_branch,
            else_branch,
        } => [
            condition.as_ref(),
            then_branch.as_ref(),
            else_branch.as_ref(),
        ]
        .get(index)
        .copied()
        .and_then(|child| advance(index.checked_add(1)?, index, child)),
        ResolvedExprKind::ConstructRecord { fields, .. }
        | ResolvedExprKind::ConstructVariant { fields, .. } => {
            let child = &fields.get(index)?.value;
            advance(index.checked_add(1)?, index, child)
        }
        ResolvedExprKind::Match {
            scrutinee, arms, ..
        } => {
            let has_guard = complex || (index == 0 && arms.iter().any(|arm| arm.guard.is_some()));
            if has_guard {
                if !complex {
                    *cursor = RESOLVED_COMPLEX_CURSOR;
                    index = 0;
                }
                loop {
                    if index == 0 {
                        *cursor = RESOLVED_COMPLEX_CURSOR + 1;
                        return Some((0, scrutinee));
                    }
                    let arm_slot = index.checked_sub(1)?;
                    let arm_index = arm_slot / 2;
                    let arm_child = arm_slot % 2;
                    let arm = arms.get(arm_index)?;
                    let path_index = index;
                    index = index.checked_add(1)?;
                    *cursor = RESOLVED_COMPLEX_CURSOR.checked_add(index)?;
                    if arm_child == 0 {
                        if let Some(guard) = &arm.guard {
                            return Some((path_index, guard));
                        }
                    } else {
                        return Some((path_index, &arm.value));
                    }
                }
            }
            let child = if index == 0 {
                scrutinee.as_ref()
            } else {
                &arms.get(index - 1)?.value
            };
            advance(index.checked_add(1)?, index, child)
        }
        ResolvedExprKind::UpdateRecord { base, fields, .. } => {
            let child = if index == 0 {
                base.as_ref()
            } else {
                &fields.get(index - 1)?.value
            };
            advance(index.checked_add(1)?, index, child)
        }
        ResolvedExprKind::FunctionReference { .. }
        | ResolvedExprKind::Int(_)
        | ResolvedExprKind::Int32(_)
        | ResolvedExprKind::Char(_)
        | ResolvedExprKind::Uint8(_)
        | ResolvedExprKind::Uint32(_)
        | ResolvedExprKind::Usize(_)
        | ResolvedExprKind::ArrayU8(_)
        | ResolvedExprKind::RepeatArrayU8 { .. }
        | ResolvedExprKind::Float32(_)
        | ResolvedExprKind::Float64(_)
        | ResolvedExprKind::Bool(_)
        | ResolvedExprKind::String(_)
        | ResolvedExprKind::BorrowedUtf8Literal(_)
        | ResolvedExprKind::Place(_)
        | ResolvedExprKind::BorrowPlace { .. } => None,
    }
}

#[derive(Clone, Copy, Default)]
pub(in crate::implementation) struct TraversalCallSiteCensus {
    pub(in crate::implementation) function_sites: usize,
    pub(in crate::implementation) function_id_bytes: usize,
    pub(in crate::implementation) import_sites: usize,
    pub(in crate::implementation) import_id_bytes: usize,
}

pub(in crate::implementation) fn expression_call_site_census(
    root: &ResolvedExpr,
) -> Result<TraversalCallSiteCensus, Diagnostic> {
    let mut frames = [None; MAX_SEMANTIC_EXPRESSION_DEPTH + 1];
    let mut frame_len = 1usize;
    frames[0] = Some((root, 0usize));
    let mut census = TraversalCallSiteCensus::default();
    while frame_len > 0 {
        let (expression, next) = frames[frame_len - 1]
            .take()
            .ok_or_else(|| b109("max_builder_bytes", MAX_BUILDER_BYTES))?;
        frame_len -= 1;
        if next == 0 {
            match &expression.kind {
                ResolvedExprKind::RowLoan { .. } => {
                    return Err(b107("scalar value signature required"))
                }
                ResolvedExprKind::Call { callee, .. } => {
                    if word_operator(callee.as_str()).is_some() {
                        if !valid_word_call(expression) {
                            return Err(b107("scalar value signature required"));
                        }
                    } else {
                        census.function_sites = census
                            .function_sites
                            .checked_add(1)
                            .ok_or_else(|| b109("max_builder_bytes", MAX_BUILDER_BYTES))?;
                        census.function_id_bytes = census
                            .function_id_bytes
                            .checked_add(callee.as_str().len())
                            .ok_or_else(|| b109("max_builder_bytes", MAX_BUILDER_BYTES))?;
                    }
                }
                ResolvedExprKind::NativeRustImportCall(call) => {
                    census.import_sites = census
                        .import_sites
                        .checked_add(1)
                        .ok_or_else(|| b109("max_builder_bytes", MAX_BUILDER_BYTES))?;
                    census.import_id_bytes = census
                        .import_id_bytes
                        .checked_add(call.import.as_str().len())
                        .ok_or_else(|| b109("max_builder_bytes", MAX_BUILDER_BYTES))?;
                }
                _ => {}
            }
        }
        let mut child_cursor = next;
        if let Some((_, child)) = resolved_expression_child(expression, &mut child_cursor) {
            if frame_len + 2 > frames.len() {
                return Err(b109(
                    "max_semantic_expression_depth",
                    MAX_SEMANTIC_EXPRESSION_DEPTH,
                ));
            }
            frames[frame_len] = Some((expression, child_cursor));
            frames[frame_len + 1] = Some((child, 0));
            frame_len += 2;
        }
    }
    Ok(census)
}

pub(in crate::implementation) fn traversal_call_site_census(
    closure: &[&ResolvedFunction],
) -> Result<TraversalCallSiteCensus, Diagnostic> {
    closure
        .iter()
        .try_fold(TraversalCallSiteCensus::default(), |mut total, function| {
            for expression in function
                .requires
                .iter()
                .chain(std::iter::once(&function.body))
                .chain(&function.ensures)
            {
                let current = expression_call_site_census(expression)?;
                total.function_sites = total
                    .function_sites
                    .checked_add(current.function_sites)
                    .ok_or_else(|| b109("max_builder_bytes", MAX_BUILDER_BYTES))?;
                total.function_id_bytes = total
                    .function_id_bytes
                    .checked_add(current.function_id_bytes)
                    .ok_or_else(|| b109("max_builder_bytes", MAX_BUILDER_BYTES))?;
                total.import_sites = total
                    .import_sites
                    .checked_add(current.import_sites)
                    .ok_or_else(|| b109("max_builder_bytes", MAX_BUILDER_BYTES))?;
                total.import_id_bytes = total
                    .import_id_bytes
                    .checked_add(current.import_id_bytes)
                    .ok_or_else(|| b109("max_builder_bytes", MAX_BUILDER_BYTES))?;
            }
            Ok(total)
        })
}

pub(super) fn direct_calls(
    function: &ResolvedFunction,
    _capacity_baseline: usize,
    _scratch_baseline: usize,
) -> Result<(BTreeSet<DeclarationId>, BTreeSet<DeclarationId>), Diagnostic> {
    let mut functions = BTreeSet::new();
    let mut imports = BTreeSet::new();
    for contract in &function.requires {
        let mut contract_functions = BTreeSet::new();
        let mut contract_imports = BTreeSet::new();
        #[cfg(test)]
        let nested_baseline = _capacity_baseline
            + declaration_set_capacity(&functions)
            + declaration_set_capacity(&imports);
        #[cfg(not(test))]
        let nested_baseline = 0;
        #[cfg(test)]
        let nested_scratch = _scratch_baseline
            + declaration_set_capacity(&functions)
            + declaration_set_capacity(&imports);
        #[cfg(not(test))]
        let nested_scratch = 0;
        visit_calls(
            contract,
            &mut contract_functions,
            &mut contract_imports,
            nested_baseline,
            nested_scratch,
        )?;
        #[cfg(test)]
        note_post_hir_facts_live(
            _capacity_baseline,
            _scratch_baseline
                .saturating_add(declaration_set_capacity(&functions))
                .saturating_add(declaration_set_capacity(&imports))
                .saturating_add(declaration_set_capacity(&contract_functions))
                .saturating_add(declaration_set_capacity(&contract_imports)),
        );
        if !contract_imports.is_empty() {
            imports.insert(DeclarationId::new("\0native-rust-contract-call".to_owned()));
        }
        functions.extend(contract_functions);
    }
    visit_calls(
        &function.body,
        &mut functions,
        &mut imports,
        _capacity_baseline,
        _scratch_baseline,
    )?;
    for contract in &function.ensures {
        let mut contract_functions = BTreeSet::new();
        let mut contract_imports = BTreeSet::new();
        #[cfg(test)]
        let nested_baseline = _capacity_baseline
            + declaration_set_capacity(&functions)
            + declaration_set_capacity(&imports);
        #[cfg(not(test))]
        let nested_baseline = 0;
        #[cfg(test)]
        let nested_scratch = _scratch_baseline
            + declaration_set_capacity(&functions)
            + declaration_set_capacity(&imports);
        #[cfg(not(test))]
        let nested_scratch = 0;
        visit_calls(
            contract,
            &mut contract_functions,
            &mut contract_imports,
            nested_baseline,
            nested_scratch,
        )?;
        #[cfg(test)]
        note_post_hir_facts_live(
            _capacity_baseline,
            _scratch_baseline
                .saturating_add(declaration_set_capacity(&functions))
                .saturating_add(declaration_set_capacity(&imports))
                .saturating_add(declaration_set_capacity(&contract_functions))
                .saturating_add(declaration_set_capacity(&contract_imports)),
        );
        if !contract_imports.is_empty() {
            imports.insert(DeclarationId::new("\0native-rust-contract-call".to_owned()));
        }
        functions.extend(contract_functions);
    }
    Ok((functions, imports))
}

// The value above the bridge limit means inconclusive, never a sufficient
// number of crossings. Even a shallow, acyclic call DAG can expand enormously.
const INCONCLUSIVE: u16 = MAX_CALLS_PER_BRIDGE as u16 + 1;

// Keep failures allocation-free for bundle construction. Only the explicit
// call-plan preview materializes these diagnostics.
pub(in crate::implementation) enum CrossingError {
    Descriptor,
    Unsupported,
    Depth,
    ExpressionDepth,
}

impl CrossingError {
    pub(in crate::implementation) fn diagnostic(self) -> Diagnostic {
        match self {
            Self::Descriptor => b108(),
            Self::Unsupported => b107("unsupported call plan expression"),
            Self::Depth => b109("max_call_depth", MAX_CALL_DEPTH),
            Self::ExpressionDepth => b109(
                "max_semantic_expression_depth",
                MAX_SEMANTIC_EXPRESSION_DEPTH,
            ),
        }
    }
}

pub(in crate::implementation) fn unknown_crossings(exports: usize) -> [u16; MAX_EXPORTS] {
    let mut bounds = [0; MAX_EXPORTS];
    bounds[..exports.min(MAX_EXPORTS)].fill(INCONCLUSIVE);
    bounds
}

/// After selected_closure and scalar validation. Contract calls
/// cannot reach an import (including transitively). Only the body can cross.
/// The selected closure is ID-sorted. Each sweep finishes
/// at least the next dependency depth, without expanding repeated callees.
pub(in crate::implementation) fn crossing_bounds(
    closure: &[&ResolvedFunction],
    exports: &[String],
) -> Result<[u16; MAX_EXPORTS], CrossingError> {
    let mut bounds = [0; MAX_EXPORTS];
    if closure.len() > MAX_CLOSURE_FUNCTIONS || exports.len() > bounds.len() {
        return Err(CrossingError::Descriptor);
    }
    let mut memo = [None; MAX_CLOSURE_FUNCTIONS];
    for _ in 0..MAX_CALL_DEPTH {
        let mut complete = true;
        for (index, function) in closure.iter().enumerate() {
            if memo[index].is_none() {
                memo[index] = body_crossings(&function.body, closure, &memo)?;
                complete &= memo[index].is_some();
            }
        }
        if complete {
            for (bound, id) in bounds.iter_mut().zip(exports) {
                let index = closure
                    .binary_search_by(|function| function.id.as_str().cmp(id.as_str()))
                    .map_err(|_| CrossingError::Descriptor)?;
                // Only entry through the Rust bridge pays for the export.
                let imports = memo[index].ok_or(CrossingError::Descriptor)?;
                *bound = imports.saturating_add(1).min(INCONCLUSIVE);
            }
            return Ok(bounds);
        }
    }
    Err(CrossingError::Depth)
}

// One fixed positional stack, irrespective of call depth or block width.
// C lowering stages each import/helper result once. Count both arms of an
// if and both lazy operands, even if execution would skip a subtree.
fn body_crossings(
    root: &ResolvedExpr,
    closure: &[&ResolvedFunction],
    memo: &[Option<u16>; MAX_CLOSURE_FUNCTIONS],
) -> Result<Option<u16>, CrossingError> {
    let mut frames = [(root, 0usize); MAX_SEMANTIC_EXPRESSION_DEPTH + 1];
    let mut depth = 0usize;
    let mut total = 0u16;
    loop {
        let (expr, mut cursor) = frames[depth];
        if cursor == 0 {
            let cost = match &expr.kind {
                ResolvedExprKind::NativeRustImportCall(_) => 1,
                ResolvedExprKind::Call { callee, .. } => {
                    if word_operator(callee.as_str()).is_some() {
                        if !valid_word_call(expr) {
                            return Err(CrossingError::Descriptor);
                        }
                        0
                    } else {
                        let index = closure
                            .binary_search_by(|function| function.id.cmp(callee))
                            .map_err(|_| CrossingError::Descriptor)?;
                        let Some(count) = memo[index] else {
                            return Ok(None);
                        };
                        count
                    }
                }
                ResolvedExprKind::Int(_)
                | ResolvedExprKind::Bool(_)
                | ResolvedExprKind::Place(_)
                | ResolvedExprKind::Unary { .. }
                | ResolvedExprKind::Binary { .. }
                | ResolvedExprKind::If { .. } => 0,
                ResolvedExprKind::Block { statements, .. }
                    if statements.iter().all(|statement| {
                        matches!(
                            statement,
                            ResolvedStatement::Let { .. } | ResolvedStatement::Assign { .. }
                        )
                    }) =>
                {
                    0
                }
                // Never assume a newly admitted form executes children once.
                _ => return Err(CrossingError::Unsupported),
            };
            total = total.saturating_add(cost).min(INCONCLUSIVE);
        }
        if let Some((_, child)) = resolved_expression_child(expr, &mut cursor) {
            if depth == MAX_SEMANTIC_EXPRESSION_DEPTH {
                return Err(CrossingError::ExpressionDepth);
            }
            frames[depth].1 = cursor;
            depth += 1;
            frames[depth] = (child, 0);
        } else if depth == 0 {
            return Ok(Some(total));
        } else {
            depth -= 1;
        }
    }
}
