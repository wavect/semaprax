//! Standalone module assembly and String operations. Existing emitters never
//! select this mode; its drop index deliberately agrees with the reused ledger.

#![allow(clippy::items_after_test_module)]

use super::*;
// This standalone profile retains its own diagnostic namespace even when it
// reuses the private owned-data planner.
use crate::cleanup_plan::RefusalOrders;
use crate::wasm::internal_strings::error;
use crate::wasm::internal_strings::{Closure, Export};
use std::collections::{BTreeMap, HashMap};

pub(super) const LITERAL_IMPORT: u32 = 0;
pub(super) const CLONE_IMPORT: u32 = 1;
pub(super) const BYTE_LEN_IMPORT: u32 = 4;
pub(super) const EQ_IMPORT: u32 = 6;
const IMPORT_COUNT: u32 = 10;
const RESULT_OFFSET: u32 = 65_536;
const MAX_MODULE_BYTES: usize = 16 * 1024 * 1024;
const _: () = assert!(BYTE_DROP_IMPORT == 9);

const MAX_CLEANUP_EMISSION_WORK: usize = 262_144;

/// Count every canonical finalizer action that the selected program emits.
/// A CleanupPlan exit is emitted as an independent Wasm cleanup path, so a
/// live place reached by several exits is deliberately charged once per exit.
fn canonical_cleanup_emission_work(
    action_counts: impl IntoIterator<Item = usize>,
) -> Option<usize> {
    action_counts.into_iter().try_fold(0usize, |work, actions| {
        work.checked_add(actions)
            .filter(|total| *total <= MAX_CLEANUP_EMISSION_WORK)
    })
}

/// Whether a call of `id` may reach `id` again.
fn calls_itself(
    id: &FunctionExecutionId,
    calls: &BTreeMap<FunctionExecutionId, std::collections::BTreeSet<FunctionExecutionId>>,
) -> bool {
    let mut seen = std::collections::BTreeSet::new();
    let mut pending = calls.get(id).into_iter().flatten().collect::<Vec<_>>();
    while let Some(callee) = pending.pop() {
        if callee == id {
            return true;
        }
        if seen.insert(callee) {
            pending.extend(calls.get(callee).into_iter().flatten());
        }
    }
    false
}

pub(in crate::wasm) fn emit(
    program: &ResolvedProgram,
    exports: &[Export],
    closure: &Closure,
    owner_limit: Option<u32>,
    copy_variants: bool,
    toolkit: bool,
) -> Result<(Vec<u8>, u32, u32), Diagnostic> {
    let selected = closure
        .calls()
        .keys()
        .map(|id| {
            let function = match id {
                FunctionExecutionId::Monomorphic(id) => {
                    program.functions.iter().find(|function| &function.id == id)
                }
                FunctionExecutionId::Generic(id) => (program.function_instances.iter())
                    .find(|instance| &instance.id == id)
                    .map(|instance| &instance.function),
            };
            let absent = || error("standalone String selected function is absent");
            Ok((id, function.ok_or_else(absent)?))
        })
        .collect::<Result<Vec<_>, Diagnostic>>()?;
    let functions = (selected.iter())
        .map(|(_, function)| *function)
        .collect::<Vec<_>>();
    // Profile admission has authenticated selected types. Discover only the
    // selected closure's concrete layouts, preserving v1's empty layout set.
    let layouts = if copy_variants {
        VariantLayoutCache::build_for_functions(
            program,
            VariantTarget::Wasm32,
            functions.iter().copied(),
        )
        .map_err(|failure| error(failure.message))?
    } else {
        VariantLayoutCache::for_scalar_only(VariantTarget::Wasm32)
    };
    let mut frames = BTreeMap::new();
    let mut owners = BTreeMap::new();
    let mut cleanup_action_counts = Vec::new();
    for (id, function) in &selected {
        let plan = FunctionPlan::build_profile(program, function, &layouts, true)?;
        cleanup_action_counts.extend(
            function
                .cleanup_plan
                .exits
                .iter()
                .map(|exit| exit.finalize_in_order.len()),
        );
        cleanup_action_counts.push(
            function
                .cleanup_plan
                .blocks
                .iter()
                .flat_map(|block| &block.transitions)
                .filter(|transition| {
                    matches!(transition, crate::cleanup_plan::CleanupTransition::Renew { at, .. }
                if crate::string_ops::replacement::binding(function, at).is_some())
                })
                .count(),
        );
        // The adapter's capacity exit visits each runtime owner once per frame.
        cleanup_action_counts.push(plan.capacity_cleanup_count());
        cleanup_action_counts.push(literal_format::worker_cleanup_actions(function)?);
        frames.insert((*id).clone(), plan.frame_size);
        owners.insert(
            (*id).clone(),
            u32::try_from(plan.cleanup_place_flags.len())
                .ok()
                // Rendering calls no authored function and starts only after
                // every child finishes. At most one worker in this function
                // owns accumulator, current piece and uncommitted join result.
                .and_then(|places| {
                    places.checked_add(if plan.literal_format_scratch.is_empty() {
                        0
                    } else {
                        3
                    })
                })
                .ok_or_else(|| error("standalone String owner count overflows"))?,
        );
    }
    canonical_cleanup_emission_work(cleanup_action_counts)
        .ok_or_else(|| error("standalone String cleanup emission exceeds its work bound"))?;
    if let Some((_, function)) = selected
        .iter()
        .find(|(id, _)| calls_itself(id, closure.calls()))
    {
        return Err(error(format!(
            "function `{}` is recursive, and a String profile reserves its stack before it runs",
            function.name
        ))
        .with_help(
            "write the recursion as a loop, or build the whole program from `main` with \
             `--target web` and neither `--profile` nor `--export`",
        )
        .placed(function.span));
    }
    let frame_paths = owned_stack::longest_paths(&frames, closure.calls())
        .map_err(|diagnostic| error(diagnostic.message))?;
    let owner_paths = owned_stack::longest_paths(&owners, closure.calls())
        .map_err(|diagnostic| error(diagnostic.message))?;
    let stack = exports
        .iter()
        .map(|export| frame_paths[&export.execution()])
        .max()
        .unwrap_or(0);
    let capacity = exports
        .iter()
        .map(|export| owner_paths[&export.execution()])
        .max()
        .unwrap_or(0)
        .checked_add(1)
        .filter(|value| *value <= 65_536)
        .ok_or_else(|| error("standalone String owner capacity exceeds 65536"))?;
    if stack > SHADOW_STACK_TOP {
        return Err(error(format!(
            "the exports need {stack} bytes of stack, and a String profile has {SHADOW_STACK_TOP}"
        ))
        .with_help(
            "use smaller byte arrays and fewer values in one function, or build the whole program \
             from `main` with `--target web` and neither `--profile` nor `--export`",
        ));
    }
    if owner_limit.is_some_and(|limit| limit == 0 || limit > capacity) {
        return Err(error(
            "standalone String owner policy must be within the derived bound",
        ));
    }

    let mut types = Vec::new();
    let mut type_indexes = HashMap::new();
    let imports = [
        ("literal", vec![I32, I32], vec![I64]),
        ("clone", vec![I64], vec![I64]),
        ("concat", vec![I64, I64], vec![I64]),
        ("from_char", vec![I32], vec![I64]),
        ("byte_len", vec![I64], vec![I64]),
        ("char_len", vec![I64], vec![I64]),
        ("eq", vec![I64, I64], vec![I32]),
        ("starts_with", vec![I64, I64], vec![I32]),
        ("contains", vec![I64, I64], vec![I32]),
        ("drop", vec![I64], vec![]),
    ];
    let mut import_types = Vec::new();
    for (_, params, results) in &imports {
        import_types.push(intern_type(
            Signature {
                params: params.clone(),
                results: results.clone(),
            },
            &mut types,
            &mut type_indexes,
        ));
    }
    // Import selection uses exactly the authenticated executable closure.
    let (toolkit_operations, toolkit_byte_get) = if toolkit {
        text_toolkit::selected_functions(functions.iter().copied())
    } else {
        (Vec::new(), false)
    };
    let toolkit_types =
        text_toolkit::import_selected_types(toolkit_operations, &mut types, &mut type_indexes);
    let toolkit_extra_types = if toolkit {
        vec![
            intern_type(
                Signature {
                    params: vec![I64],
                    results: vec![I64],
                },
                &mut types,
                &mut type_indexes,
            ),
            intern_type(
                Signature {
                    params: vec![I64, I64],
                    results: vec![I64],
                },
                &mut types,
                &mut type_indexes,
            ),
        ]
    } else {
        Vec::new()
    };
    let collection_types = (toolkit
        && map_collections::selected_functions_use(functions.iter().copied()))
    .then(|| map_collections::collection_type_indexes(&mut types, &mut type_indexes));
    let toolkit_byte_get_type = toolkit_byte_get.then(|| {
        intern_type(
            Signature {
                params: vec![I64, I64],
                results: vec![I32],
            },
            &mut types,
            &mut type_indexes,
        )
    });
    let writes_output = toolkit && text_output::selected(functions.iter().copied());
    let output_type =
        writes_output.then(|| text_output::import_type(&mut types, &mut type_indexes));
    let collection_import_count = if collection_types.is_some() {
        map_collections::IMPORT_COUNT
    } else {
        0
    };
    let selected_import_count = IMPORT_COUNT
        + if toolkit {
            3 + toolkit_types.len() as u32
        } else {
            0
        }
        + collection_import_count;
    let selected_import_count =
        selected_import_count + u32::from(toolkit_byte_get) + u32::from(writes_output);
    let mut function_types = Vec::new();
    for function in &functions {
        let mut params = function
            .params
            .iter()
            .map(|parameter| {
                if is_aggregate(program, &parameter.ty)? {
                    Ok(I32)
                } else {
                    scalar_wasm_type(program, &parameter.ty)
                }
            })
            .collect::<Result<Vec<_>, _>>()?;
        params.push(I32);
        function_types.push(intern_type(
            Signature {
                params,
                results: vec![I32],
            },
            &mut types,
            &mut type_indexes,
        ));
    }
    for export in exports {
        function_types.push(intern_type(
            Signature {
                params: export
                    .parameters
                    .iter()
                    .map(|parameter| scalar_wasm_type(program, parameter))
                    .collect::<Result<Vec<_>, _>>()?,
                results: vec![I32],
            },
            &mut types,
            &mut type_indexes,
        ));
    }
    let mut function_indexes = selected
        .iter()
        .enumerate()
        .map(|(index, (id, _))| ((*id).clone(), selected_import_count + index as u32))
        .collect::<HashMap<_, _>>();
    if toolkit {
        for (offset, operation) in [
            crate::string_ops::StringOp::FromI64,
            crate::string_ops::StringOp::FromUsize,
            crate::string_ops::StringOp::Compare,
        ]
        .iter()
        .enumerate()
        {
            function_indexes.insert(
                FunctionExecutionId::Monomorphic(operation.resolved_id()),
                IMPORT_COUNT + offset as u32,
            );
        }
        for (offset, (operation, _)) in toolkit_types.iter().enumerate() {
            function_indexes.insert(
                FunctionExecutionId::Monomorphic(operation.resolved_id()),
                IMPORT_COUNT + 3 + offset as u32,
            );
        }
        if writes_output {
            text_output::insert_index(
                &mut function_indexes,
                IMPORT_COUNT + 3 + toolkit_types.len() as u32,
            );
        }
    }
    if collection_types.is_some() {
        map_collections::insert_indexes(
            &mut function_indexes,
            selected_import_count - collection_import_count - u32::from(toolkit_byte_get),
        );
    }
    let mut module = b"\0asm\x01\0\0\0".to_vec();
    let mut section_bytes = Vec::new();
    write_u32(&mut section_bytes, types.len() as u32);
    for signature in types {
        section_bytes.push(0x60);
        write_bytes(&mut section_bytes, &signature.params);
        write_bytes(&mut section_bytes, &signature.results);
    }
    section(&mut module, 1, section_bytes);
    let mut section_bytes = Vec::new();
    write_u32(&mut section_bytes, selected_import_count);
    for ((name, _, _), ty) in imports.iter().zip(import_types) {
        function_import(&mut section_bytes, "semaprax.internal-strings.v1", name, ty);
    }
    if toolkit {
        for (name, ty) in [
            ("from_i64", toolkit_extra_types[0]),
            ("from_usize", toolkit_extra_types[0]),
            ("compare", toolkit_extra_types[1]),
        ] {
            function_import(&mut section_bytes, "semaprax.internal-strings.v1", name, ty);
        }
        for (operation, ty) in &toolkit_types {
            function_import(
                &mut section_bytes,
                "semaprax.internal-strings.v1",
                text_toolkit::import_name(*operation),
                *ty,
            );
        }
    }
    if let Some(ty) = output_type {
        function_import(
            &mut section_bytes,
            "semaprax.internal-strings.v1",
            text_output::IMPORT_NAME,
            ty,
        );
    }
    if let Some(types) = collection_types {
        map_collections::emit_imports(&mut section_bytes, types);
    }
    if let Some(ty) = toolkit_byte_get_type {
        function_import(&mut section_bytes, "env", "spx_bytes_get", ty);
    }
    section(&mut module, 2, section_bytes);
    let mut section_bytes = Vec::new();
    write_u32(&mut section_bytes, function_types.len() as u32);
    for ty in function_types {
        write_u32(&mut section_bytes, ty);
    }
    section(&mut module, 3, section_bytes);
    section(&mut module, 5, vec![1, 1, 4, 4]);
    let mut globals = vec![1, I32, 1, 0x41];
    write_i64(&mut globals, i64::from(SHADOW_STACK_TOP));
    globals.push(0x0b);
    section(&mut module, 6, globals);
    let mut export_section = Vec::new();
    write_u32(&mut export_section, exports.len() as u32 + 2);
    for (name, kind) in [("memory", 2), ("__spx_stack_pointer", 3)] {
        write_name(&mut export_section, name);
        export_section.extend([kind, 0]);
    }
    for ordinal in 0..exports.len() {
        write_name(&mut export_section, &format!("__spx_call_{ordinal}"));
        export_section.push(0);
        write_u32(
            &mut export_section,
            selected_import_count + functions.len() as u32 + ordinal as u32,
        );
    }
    section(&mut module, 7, export_section);
    let mut code = Vec::new();
    write_u32(
        &mut code,
        function_types_count(functions.len(), exports.len())?,
    );
    let mut literals = OwnedUtf8Literals::default();
    for function in functions {
        let body = emit_function_profile(
            program,
            function,
            &function_indexes,
            &HashMap::new(),
            &HashMap::new(),
            &layouts,
            None,
            None,
            Some(&mut literals),
            None,
            None,
            true,
            toolkit_byte_get.then_some(selected_import_count - 1),
            None,
            None,
        )
        .map_err(|refusal| {
            crate::build_refusal::emitted(refusal, "the String profile", program, function)
        })?;
        append_body(&mut code, body)?;
    }
    for export in exports {
        let target = function_indexes[&export.execution()];
        append_body(&mut code, wrapper(export, target))?;
    }
    section(&mut module, 10, code);
    let mut data = vec![1, 0, 0x41];
    write_i64(&mut data, i64::from(OWNED_UTF8_LITERAL_BASE));
    data.push(0x0b);
    write_bytes(&mut data, &literals.bytes);
    section(&mut module, 11, data);
    if module.len() > MAX_MODULE_BYTES {
        return Err(error("standalone String module exceeds 16 MiB"));
    }
    wasmparser::Validator::new()
        .validate_all(&module)
        .map_err(|failure| {
            error(format!(
                "standalone String module validation failed: {failure}"
            ))
        })?;
    Ok((module, stack, capacity))
}

#[cfg(test)]
mod tests {
    use super::canonical_cleanup_emission_work;

    #[test]
    fn canonical_string_cleanup_counts_each_exit_finalizer() {
        // These are actual `finalize_in_order` lengths for four generated
        // exit paths. Each path emits its own 65_536-action finalizer
        // sequence, so repeated owners are intentionally charged again.
        assert_eq!(
            canonical_cleanup_emission_work([65_536, 65_536, 65_536, 65_536]),
            Some(262_144)
        );
        assert_eq!(
            canonical_cleanup_emission_work([65_536, 65_536, 65_536, 65_536, 1]),
            None
        );
    }
}

fn function_types_count(functions: usize, exports: usize) -> Result<u32, Diagnostic> {
    u32::try_from(functions + exports)
        .map_err(|_| error("standalone String function count overflows"))
}

fn append_body(code: &mut Vec<u8>, body: Vec<u8>) -> Result<(), Diagnostic> {
    if code
        .len()
        .checked_add(body.len())
        .and_then(|size| size.checked_add(5))
        .is_none_or(|size| size > MAX_MODULE_BYTES)
    {
        return Err(error("standalone String code exceeds 16 MiB"));
    }
    write_u32(code, body.len() as u32);
    code.extend(body);
    Ok(())
}

fn wrapper(export: &Export, target: u32) -> Vec<u8> {
    let mut body = vec![0, 0x41];
    write_i64(&mut body, i64::from(RESULT_OFFSET));
    body.extend([0x42, 0, 0x37, 3, 0]); // zero all eight public result bytes
    for (index, parameter) in export.parameters.iter().enumerate() {
        if *parameter == ResolvedType::Bool {
            body.push(0x20);
            write_u32(&mut body, index as u32);
            body.extend([0x41, 1, 0x4b, 0x04, 0x40, 0, 0x0b]); // unsigned >1 traps
        }
    }
    for index in 0..export.parameters.len() {
        body.push(0x20);
        write_u32(&mut body, index as u32);
    }
    body.push(0x41);
    write_i64(&mut body, i64::from(RESULT_OFFSET));
    body.push(0x10);
    write_u32(&mut body, target);
    body.push(0x0b);
    body
}

impl FunctionPlan {
    fn capacity_cleanup_count(&self) -> usize {
        self.cleanup_place_flags
            .keys()
            .filter(|place| self.runtime_cleanup_storage.contains(&place.storage))
            .count()
    }
}

impl Emitter<'_> {
    /// Host mint refusal can occur between any two source transitions. At
    /// status 11, and after a plain write over the output budget, only the canonical flags still set in this frame own values.
    /// This also covers a staged argument while evaluating its later sibling.
    /// They are released in the order that the plan builder has for them.
    pub(super) fn emit_string_capacity_cleanup(&mut self) -> Result<(), Diagnostic> {
        if self.plan.capacity_cleanup_count() == 0 {
            return Ok(());
        }
        // Without a common order each refusal released its own owners.
        let orders = self.refusal_orders()?;
        let Some(mut actions) = orders.shared().map(<[_]>::to_vec) else {
            return Ok(());
        };
        let runtime = &self.plan.runtime_cleanup_storage;
        actions.retain(|action| runtime.contains(&action.source.storage));
        self.output.push(0x20);
        write_u32(self.output, self.plan.status);
        self.output.extend([0x41, 11, 0x46]); // status == 11
        self.or_status_over_output_budget();
        self.output.extend([0x04, 0x40]);
        self.emit_cleanup_actions(&actions)?;
        self.output.push(0x0b);
        Ok(())
    }

    fn refusal_orders(&mut self) -> Result<std::rc::Rc<RefusalOrders>, Diagnostic> {
        if self.refusal_orders.is_none() {
            let orders = RefusalOrders::of(self.program, self.function)?;
            self.refusal_orders = Some(std::rc::Rc::new(orders));
        }
        (self.refusal_orders.clone()).ok_or_else(|| error("refused operation has no release order"))
    }

    /// Refuse the String operation `site` whose host call returned no token.
    pub(super) fn string_capacity_guard(
        &mut self,
        local: u32,
        site: &ExpressionId,
    ) -> Result<(), Diagnostic> {
        self.output.push(0x20);
        write_u32(self.output, local);
        self.output.push(0x50);
        // Allocation policy is not a source CleanupPlan failure source.
        self.refuse_if(11, site)
    }

    /// Fails an operation that has no exit in the cleanup plan. The frame's
    /// capacity exit settles it, in the one order that all such refusals share.
    /// Without a common order the refusal releases at `site`.
    pub(super) fn refuse_if(&mut self, status: i32, site: &ExpressionId) -> Result<(), Diagnostic> {
        let plan = self.cleanup_plan;
        let orders = self.refusal_orders()?;
        if orders.shares(site) {
            let source = self.failure_expression.take();
            let result = self.fail_if(status);
            self.failure_expression = source;
            return result;
        }
        let mut actions = orders
            .at(plan, site, self.lexical_resume)
            .ok_or_else(|| error("refused operation has no release order in the plan"))?;
        let runtime = &self.plan.runtime_cleanup_storage;
        actions.retain(|action| runtime.contains(&action.source.storage));
        self.output.extend([0x04, 0x40, 0x41]);
        write_i64(self.output, i64::from(status));
        self.output.push(0x21);
        write_u32(self.output, self.plan.status);
        self.emit_cleanup_actions(&actions)?;
        self.output.push(0x0c);
        write_u32(
            self.output,
            self.control_depth + self.status_exit_extra_depth,
        );
        self.output.push(0x0b);
        Ok(())
    }

    pub(super) fn drop_internal_string(&mut self, value: &Value) -> Result<(), Diagnostic> {
        if let Value::Scalar {
            local,
            ty: ResolvedType::String,
        } = value
        {
            let drop = self.text_drop_function();
            owned_strings::emit_drop(self.output, drop, *local);
            Ok(())
        } else {
            Err(error("standalone String finalizer requires a local owner"))
        }
    }

    pub(super) fn emit_internal_string_operation(
        &mut self,
        expr: &ResolvedExpr,
        operation: crate::string_ops::StringOp,
        args: &[ResolvedExpr],
    ) -> Result<Value, Diagnostic> {
        use crate::string_ops::StringOp;
        if self
            .function_indexes
            .contains_key(&FunctionExecutionId::Monomorphic(
                StringOp::Compare.resolved_id(),
            ))
        {
            if text_toolkit::admitted(operation) {
                return self.emit_checked_text_operation(expr, operation, args);
            }
            if conversions::admitted(operation) {
                return self.emit_scalar_conversion(expr, operation, args);
            }
        }
        if operation.is_wasm_refused()
            && operation != StringOp::Take
            && !(operation == StringOp::Compare
                && self
                    .function_indexes
                    .contains_key(&FunctionExecutionId::Monomorphic(operation.resolved_id())))
        {
            return Err(crate::string_ops::text_toolkit_wasm_refusal(operation));
        }
        if args.len() != operation.arity() {
            return Err(error("standalone String operation arity disagrees"));
        }
        require_type(
            &expr.ty,
            &operation.return_type(),
            "String operation result",
        )?;
        let mut values = Vec::with_capacity(args.len());
        for (parameter_index, (argument, expected)) in
            args.iter().zip(operation.param_types()).enumerate()
        {
            // An operand that is read in place is the view itself: the cleanup
            // plan holds no copy of it, so a copy made here was never released
            // and the package refused to settle the call.
            let read = if operation.consumes_arguments() {
                None
            } else {
                self.emit_view_operand(argument)?
            };
            let value = match read {
                Some(view) => view,
                None => {
                    let value = self.emit_expr(argument)?;
                    require_type(value_type(&value), expected, "String operation argument")?;
                    value
                }
            };
            if operation.consumes_arguments() {
                let epoch = crate::cleanup_plan::StorageId::CallArgument {
                    call: expr.id.clone(),
                    parameter_index: u32::try_from(parameter_index)
                        .map_err(|_| error("String operation argument index overflows u32"))?,
                    value_expression: argument.id.clone(),
                };
                let carrier = self
                    .plan
                    .cleanup_call_argument_carriers
                    .get(&epoch)
                    .copied()
                    .ok_or_else(|| {
                        error("consuming String operation has no canonical call epoch carrier")
                    })?;
                values.push(Value::Scalar {
                    local: carrier,
                    ty: expected.clone(),
                });
            } else {
                values.push(value);
            }
        }
        // `concat` owns its arguments. The child expression transitions have
        // already moved their carriers into these epochs; commit before the
        // host operation so a later finalizer cannot see a consumed source.
        self.apply_call_commit(&expr.id)?;
        let destination = self.plan.expr_scalar(expr)?;
        if expr.ty == ResolvedType::String {
            owned_strings::emit_empty_guard(self.output, destination);
        }
        if operation == StringOp::Take {
            self.get_scalar(&values[0]);
            self.output.push(0x21);
            write_u32(self.output, destination);
            let Value::Scalar { local, .. } = &values[0] else {
                return Err(error("String transfer carrier is not scalar"));
            };
            owned_strings::emit_clear(self.output, *local);
            return Ok(Value::Scalar {
                local: destination,
                ty: expr.ty.clone(),
            });
        }
        for value in &values {
            self.get_scalar(value);
        }
        if operation == StringOp::I64FromU8 {
            self.output.extend([0xad, 0x21]); // i64.extend_i32_u; local.set
            write_u32(self.output, destination);
            return Ok(Value::Scalar {
                local: destination,
                ty: expr.ty.clone(),
            });
        }
        let index = match operation {
            StringOp::Concat => 2,
            StringOp::FromChar => 3,
            StringOp::Len | StringOp::IsEmpty => 4,
            StringOp::LenChars => 5,
            StringOp::StartsWith => 7,
            StringOp::Contains => 8,
            StringOp::FromI64 | StringOp::FromUsize | StringOp::Compare
                if self
                    .function_indexes
                    .contains_key(&FunctionExecutionId::Monomorphic(operation.resolved_id())) =>
            {
                self.function_indexes[&FunctionExecutionId::Monomorphic(operation.resolved_id())]
            }
            _ => return Err(crate::string_ops::text_toolkit_wasm_refusal(operation)),
        };
        self.output.push(0x10);
        write_u32(self.output, index);
        if operation == StringOp::IsEmpty {
            self.output.push(0x50);
        }
        self.output.push(0x21);
        write_u32(self.output, destination);
        if operation == StringOp::Concat {
            // The host concat reads both staged carriers and returns a fresh
            // carrier. These committed call epochs are then physically
            // consumed once; their canonical flags were cleared above.
            for value in &values {
                self.drop_internal_string(value)?;
            }
        }
        if expr.ty == ResolvedType::String {
            self.string_capacity_guard(destination, &expr.id)?;
        }
        Ok(Value::Scalar {
            local: destination,
            ty: expr.ty.clone(),
        })
    }
}

impl Emitter<'_> {
    /// The additive profile admits only authenticated fixed-array views.
    /// Their raw memory span is bounded inside private shadow-stack frames;
    /// host Byte/arena token imports are not interchangeable with Strings.
    pub(super) fn emit_internal_copy_byte_op(
        &mut self,
        expr: &ResolvedExpr,
        operation: crate::byte_ops::ByteOp,
        values: &[Value],
    ) -> Result<Value, Diagnostic> {
        let slice = values
            .first()
            .ok_or_else(|| error("array byte operation has no slice"))?;
        require_type(value_type(slice), &ResolvedType::SliceU8, "array byte view")?;
        // len <= stack limit; pointer <= stack limit - len. These checks
        // reject tagged arena/range carriers before any guest-memory load.
        self.get_scalar(slice);
        self.output.extend([0xa7, 0xad, 0x42]);
        write_i64(self.output, i64::from(SHADOW_STACK_TOP));
        self.output.extend([0x56, 0x04, 0x40, 0x00, 0x0b]);
        self.get_scalar(slice);
        self.output.extend([0x42, 0x20, 0x88, 0x42]);
        write_i64(self.output, i64::from(SHADOW_STACK_TOP));
        self.get_scalar(slice);
        self.output
            .extend([0xa7, 0xad, 0x7d, 0x56, 0x04, 0x40, 0x00, 0x0b]);
        if operation == crate::byte_ops::ByteOp::Len {
            let local = self.plan.expr_scalar(expr)?;
            self.get_scalar(slice);
            self.output.extend([0xa7, 0xad, 0x21]);
            write_u32(self.output, local);
            return Ok(Value::Scalar {
                local,
                ty: ResolvedType::Usize,
            });
        }
        if operation != crate::byte_ops::ByteOp::Get || values.len() != 2 {
            return Err(error(
                "internal array byte operation is outside its exact profile",
            ));
        }
        require_type(
            value_type(&values[1]),
            &ResolvedType::Usize,
            "array byte index",
        )?;
        let layout = variant_layout(self.variant_layouts, &expr.ty)?;
        let none = layout
            .case(&DeclarationId::compiler(
                crate::hir::CompilerDeclaration::OptionNone,
            ))
            .ok_or_else(|| error("array byte Option has no None case"))?;
        let some = layout
            .case(&DeclarationId::compiler(
                crate::hir::CompilerDeclaration::OptionSome,
            ))
            .ok_or_else(|| error("array byte Option has no Some case"))?;
        let field = some
            .field(&DeclarationId::compiler(
                crate::hir::CompilerDeclaration::OptionSomeValue,
            ))
            .ok_or_else(|| error("array byte Option has no payload"))?;
        let pointer = self.plan.expr_pointer(expr)?;
        self.fill(pointer, 0, layout.size);
        self.emit_pointer(pointer);
        self.output.push(0x41);
        write_i64(self.output, i64::from(none.tag));
        self.output.extend([0x36, 0x02, 0x00]);
        self.get_scalar(&values[1]);
        self.get_scalar(slice);
        self.output.extend([0xa7, 0xad, 0x54, 0x04, 0x40]);
        self.emit_pointer(Pointer {
            local: pointer.local,
            offset: pointer.offset + layout.payload_offset + field.offset,
        });
        self.get_scalar(slice);
        self.output.extend([0x42, 0x20, 0x88, 0xa7]);
        self.get_scalar(&values[1]);
        self.output
            .extend([0xa7, 0x6a, 0x2d, 0x00, 0x00, 0x3a, 0x00, 0x00]);
        self.emit_pointer(pointer);
        self.output.push(0x41);
        write_i64(self.output, i64::from(some.tag));
        self.output.extend([0x36, 0x02, 0x00, 0x0b]);
        Ok(Value::Aggregate {
            pointer,
            ty: expr.ty.clone(),
        })
    }
}
