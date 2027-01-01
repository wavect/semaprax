//! Aggregate-lane function-value table planning and indirect-call ABI.

use std::collections::{BTreeMap, HashMap};

use crate::diagnostic::Diagnostic;
use crate::hir::{
    DeclarationId, FunctionExecutionId, ResolvedExpr, ResolvedExprKind, ResolvedFunction,
    ResolvedProgram, ResolvedType,
};

use super::{error, scalar_wasm_type, Signature, I32};

pub(super) struct TablePlan {
    pub(super) targets: Vec<ResolvedFunction>,
    pub(super) bodies: Vec<ResolvedFunction>,
    pub(super) captures: BTreeMap<DeclarationId, Vec<ResolvedType>>,
    pub(super) closure_profile: bool,
    pub(super) signatures: Vec<ResolvedType>,
}

/// The aggregate functions retain their checked `(args..., result-out) -> status`
/// ABI. Function carriers are table indices, and each `call_indirect` uses the
/// corresponding status ABI type rather than the core scalar return ABI.
pub(super) fn table_plan(program: &ResolvedProgram) -> Result<TablePlan, Diagnostic> {
    let mut signatures = BTreeMap::new();
    for function in program.functions.iter().chain(
        program
            .function_instances
            .iter()
            .map(|instance| &instance.function),
    ) {
        crate::hir::function_value::walk(function, |expression| {
            if let ResolvedExprKind::Invoke { callable, .. } = &expression.kind {
                signatures.insert(callable.ty.identity_key(), callable.ty.clone());
            }
        });
    }
    let mut targets = crate::hir::function_value::target_universe(program)
        .into_iter()
        .cloned()
        .collect::<Vec<_>>();
    let mut bodies = Vec::new();
    let mut captures = BTreeMap::new();
    for site in crate::hir::closure::inventory(program) {
        let ResolvedExprKind::Closure {
            captures: values, ..
        } = &site.kind
        else {
            unreachable!()
        };
        let body = crate::hir::closure::closure_function(program, site)?;
        captures.insert(
            body.id.clone(),
            values
                .iter()
                .map(|value| value.binding.ty.clone())
                .collect(),
        );
        let mut target = body.clone();
        target.params.drain(..values.len());
        crate::hir::function_value::walk(&body, |expression| {
            if let ResolvedExprKind::Invoke { callable, .. } = &expression.kind {
                signatures.insert(callable.ty.identity_key(), callable.ty.clone());
            }
        });
        targets.push(target);
        bodies.push(body);
    }
    targets.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(TablePlan {
        closure_profile: crate::hir::closure::requires_runtime_closures(program),
        targets,
        bodies,
        captures,
        signatures: signatures.into_values().collect(),
    })
}

pub(super) fn abi_signature(
    program: &ResolvedProgram,
    signature: &ResolvedType,
) -> Result<Signature, Diagnostic> {
    if signature.is_mut_function() {
        return Ok(Signature {
            params: vec![super::I64, I32],
            results: vec![I32],
        });
    }
    if signature.is_once_function() {
        return Ok(Signature {
            params: vec![I32],
            results: vec![I32],
        });
    }
    let ResolvedType::Function { parameters, .. } = signature else {
        return Err(error(
            "function invocation has a non-function callable type",
        ));
    };
    let mut params = parameters
        .iter()
        .map(|parameter| scalar_wasm_type(program, parameter))
        .collect::<Result<Vec<_>, _>>()?;
    params.push(I32);
    Ok(Signature {
        params,
        results: vec![I32],
    })
}

pub(super) fn type_indexes(
    program: &ResolvedProgram,
    signatures: &[ResolvedType],
    types: &mut Vec<Signature>,
    indexes: &mut HashMap<Signature, u32>,
    closure_profile: bool,
) -> Result<HashMap<String, u32>, Diagnostic> {
    let mut result = HashMap::new();
    for signature in signatures {
        let mut abi = abi_signature(program, signature)?;
        if closure_profile {
            abi.params.insert(0, I32);
        }
        let index = super::intern_type(abi, types, indexes);
        if result.insert(signature.identity_key(), index).is_some() {
            return Err(error("aggregate function invocation signature repeats"));
        }
    }
    Ok(result)
}

pub(super) fn table_indexes(
    targets: &[ResolvedFunction],
) -> Result<HashMap<DeclarationId, u32>, Diagnostic> {
    let mut indexes = HashMap::new();
    for (ordinal, target) in targets.iter().enumerate() {
        crate::hir::function_value::signature(target)
            .ok_or_else(|| error("aggregate function table contains an ineligible target"))?;
        let index =
            u32::try_from(ordinal).map_err(|_| error("aggregate function table exceeds u32"))?;
        if indexes.insert(target.id.clone(), index).is_some() {
            return Err(error("aggregate function table target repeats"));
        }
    }
    Ok(indexes)
}

pub(super) fn execution_target(target: &ResolvedFunction) -> FunctionExecutionId {
    FunctionExecutionId::Monomorphic(target.id.clone())
}

pub(super) fn callable_signature(expr: &ResolvedExpr) -> Result<&ResolvedType, Diagnostic> {
    match &expr.ty {
        ResolvedType::Function { .. }
        | ResolvedType::OnceFunction
        | ResolvedType::OnceFunctionI64
        | ResolvedType::OnceFunctionI64Pair
        | ResolvedType::MutFunctionI64 => Ok(&expr.ty),
        _ => Err(error(
            "aggregate function invocation callable is not a function",
        )),
    }
}

impl super::Emitter<'_> {
    pub(super) fn emit_function_reference(
        &mut self,
        expr: &ResolvedExpr,
        target: &DeclarationId,
    ) -> Result<super::Value, Diagnostic> {
        if self.closure_profile() {
            return self.emit_closure_reference(expr, target);
        }
        let local = self.plan.expr_scalar(expr)?;
        let table = *self
            .function_tables
            .get(target)
            .ok_or_else(|| error("function reference has no aggregate WebAssembly table slot"))?;
        self.output.push(0x41);
        super::write_i64(self.output, i64::from(table));
        self.output.push(0x21);
        super::write_u32(self.output, local);
        Ok(super::Value::Scalar {
            local,
            ty: expr.ty.clone(),
        })
    }

    pub(super) fn emit_function_invoke(
        &mut self,
        expr: &ResolvedExpr,
        callable: &ResolvedExpr,
        args: &[ResolvedExpr],
    ) -> Result<super::Value, Diagnostic> {
        crate::hir::function_value::validate_invocation(expr)?;
        let signature = callable_signature(callable)?;
        let (parameters, result) = match signature {
            ResolvedType::Function { parameters, result } => {
                (parameters.as_slice(), result.as_ref())
            }
            ResolvedType::OnceFunction
            | ResolvedType::OnceFunctionI64
            | ResolvedType::OnceFunctionI64Pair => (&[][..], &ResolvedType::I64),
            ResolvedType::MutFunctionI64 => (&[ResolvedType::I64][..], &ResolvedType::I64),
            _ => unreachable!(),
        };
        if parameters.len() != args.len() || *result != expr.ty {
            return Err(error(
                "aggregate function invocation disagrees with its signature",
            ));
        }
        let callable_value = if signature.is_mut_function() {
            let ResolvedExprKind::Place(place) = &callable.kind else {
                unreachable!()
            };
            // Invocation borrows the unique receiver storage; it does not
            // materialize or transfer the callback owner.
            self.place_value(place)?
        } else if let (true, ResolvedExprKind::Place(place)) = (
            self.function
                .id
                .as_str()
                .starts_with(crate::hir::closure::ID_PREFIX),
            &callable.kind,
        ) {
            // A captured callable points into the environment of this body,
            // which is shorter than a carrier. It is immutable: do not copy it.
            self.place_value(place)?
        } else {
            self.emit_expr(callable)?
        };
        if !self.closure_profile() {
            self.require_scalar(&callable_value, signature, "function invocation callable")?;
        }
        let scratch = *self
            .plan
            .function_callables
            .get(&expr.id)
            .ok_or_else(|| error("aggregate function invocation has no callable scratch"))?;
        if self.closure_profile() {
            let super::Value::Aggregate { pointer, .. } = &callable_value else {
                return Err(error("closure invocation carrier is not aggregate"));
            };
            self.emit_pointer(*pointer);
        } else {
            self.get_scalar(&callable_value);
        }
        self.output.push(0x21);
        super::write_u32(self.output, scratch);

        if signature.is_mut_function() {
            // Reject active entry before argument evaluation. The independent
            // use checker prevents an argument from entering this receiver.
            self.output.push(0x20);
            super::write_u32(self.output, scratch);
            self.output
                .extend([0x28, 0x02, 0x04, 0x04, 0x40, 0x00, 0x0b]);
        }
        // Each argument snapshots into its dedicated local before the next
        // expression executes, preserving left-to-right value evaluation even
        // when a later argument mutates a binding read by an earlier one.
        let mut stages = Vec::with_capacity(args.len());
        for (argument, parameter) in args.iter().zip(parameters) {
            let value = self.emit_expr(argument)?;
            self.require_scalar(&value, parameter, "function invocation argument")?;
            let stage = *self
                .plan
                .function_arguments
                .get(&argument.id)
                .ok_or_else(|| error("aggregate function invocation has no argument scratch"))?;
            self.get_scalar(&value);
            self.output.push(0x21);
            super::write_u32(self.output, stage);
            stages.push(stage);
        }
        self.apply_call_commit(&expr.id)?;
        if signature.is_mut_function() {
            // The guard occupies the carrier's padding word; capture zero
            // remains the state cell at byte offset eight.
            self.output.push(0x20);
            super::write_u32(self.output, scratch);
            self.output
                .extend([0x28, 0x02, 0x04, 0x04, 0x40, 0x00, 0x0b]);
            self.output.push(0x20);
            super::write_u32(self.output, scratch);
            self.output.extend([0x41, 0x01, 0x36, 0x02, 0x04]);
        }
        if self.closure_profile() {
            self.output.push(0x20);
            super::write_u32(self.output, scratch);
        }
        for stage in stages {
            self.output.push(0x20);
            super::write_u32(self.output, stage);
        }
        let offset = *self
            .plan
            .call_out
            .get(&expr.id)
            .ok_or_else(|| error("aggregate function invocation has no result slot"))?;
        let pointer = super::Pointer {
            local: self.plan.frame_base,
            offset,
        };
        self.emit_pointer(pointer);
        self.output.push(0x20);
        super::write_u32(self.output, scratch);
        if self.closure_profile() {
            self.output.extend([0x28, 0x02, 0x00]);
        }
        self.output.push(0x11);
        super::write_u32(
            self.output,
            *self
                .function_type_indexes
                .get(&signature.identity_key())
                .ok_or_else(|| {
                    error("aggregate function invocation has no WebAssembly signature type")
                })?,
        );
        self.output.push(0x00);
        self.output.push(0x22);
        super::write_u32(self.output, self.plan.status);
        if signature.is_mut_function() {
            // Keep the selected status on the operand stack while releasing
            // the receiver, including every ordinary checked failure.
            self.output.push(0x20);
            super::write_u32(self.output, scratch);
            self.output.extend([0x41, 0x00, 0x36, 0x02, 0x04]);
        }
        self.output.extend([0x04, 0x40]);
        self.emit_failure_cleanup(&expr.id, crate::cleanup_plan::StatusLane::OperationFailure)?;
        self.output.push(0x0c);
        super::write_u32(
            self.output,
            self.control_depth + self.status_exit_extra_depth,
        );
        self.output.push(0x0b);
        let local = self.plan.expr_scalar(expr)?;
        self.emit_pointer(pointer);
        self.load_scalar(&expr.ty);
        self.output.push(0x21);
        super::write_u32(self.output, local);
        if signature.is_mut_function() {
            self.output.push(0x20);
            super::write_u32(self.output, scratch);
            self.output.push(0x20);
            super::write_u32(self.output, local);
            self.output.extend([0x37, 0x03, 0x08]);
        }
        Ok(super::Value::Scalar {
            local,
            ty: expr.ty.clone(),
        })
    }
}

pub(super) fn program_uses_byte_range(program: &ResolvedProgram) -> bool {
    crate::program_scope::fact(program, crate::program_scope::Fact::ByteRange, || {
        program
            .functions
            .iter()
            .chain(
                program
                    .function_instances
                    .iter()
                    .map(|instance| &instance.function),
            )
            .any(|function| {
                function.cleanup_plan.status_sources.iter().any(|source| {
                    matches!(
                        &source.producer,
                        crate::cleanup_plan::StatusProducer::PropagatedCall { callee }
                            if callee.as_str() == crate::byte_ops::RANGE_ID
                    )
                })
            })
    })
}

pub(in crate::wasm) fn program_uses_owned_buffer(program: &ResolvedProgram) -> bool {
    // A settled timeout needs a fresh zero-length owner even if the source
    // constructs its inputs entirely from borrowed slices.
    if program
        .permits
        .iter()
        .any(|p| p == crate::process_ops::EFFECT)
        && crate::process_ops::uses_checked_run(program)
    {
        return true;
    }
    super::executable_functions(program)
        .iter()
        .any(|(function, _)| {
            function
                .requires
                .iter()
                .chain(std::iter::once(&function.body))
                .chain(&function.ensures)
                .any(|expression| {
                    let mut found = false;
                    crate::hir::visit_resolved_calls(expression, &mut |callee, instance, _| {
                        found |= instance.is_none()
                            && crate::byte_ops::by_id(callee.as_str())
                                .is_some_and(crate::byte_ops::ByteOp::is_owned_buffer_chain);
                    });
                    found
                })
        })
}

pub(super) fn hex_identity(id: &DeclarationId) -> String {
    let mut output = String::new();
    for byte in id.as_str().bytes() {
        use std::fmt::Write as _;
        write!(output, "{byte:02x}").expect("writing to String cannot fail");
    }
    output
}

pub(super) fn hex_execution_identity(id: &FunctionExecutionId) -> String {
    if let FunctionExecutionId::Monomorphic(declaration) = id {
        return hex_identity(declaration);
    }
    let mut output = String::new();
    for byte in id.identity_key().bytes() {
        use std::fmt::Write as _;
        write!(output, "{byte:02x}").expect("writing to String cannot fail");
    }
    output
}

pub(in crate::wasm) fn vec_import_base(program: &ResolvedProgram) -> u32 {
    super::SCALAR_IMPORT_COUNT
        // A test module has the byte imports whether or not it needs them.
        + if super::super::declared_io::active()
            || super::super::program_uses_byte_data(program)
            || super::super::aggregate_uses_strings(program)
            || super::super::vec_ops::program_uses_owned_leaf_vec(program)
            || crate::iterator_ops::resolved_program_uses_record_iterator(program)
            || super::map_collections::uses(program)
            || super::web_input::Needs::of(program).has_imports()
        {
            super::BYTE_IMPORT_COUNT
        } else {
            0
        }
        + if program_uses_owned_buffer(program) {
            super::OWNED_BUFFER_IMPORT_COUNT
        } else {
            0
        }
}

pub(in crate::wasm) fn box_import_base(program: &ResolvedProgram) -> u32 {
    vec_import_base(program)
        + super::vec_imports::program_count(program)
        + if crate::iterator_ops::resolved_program_uses_owned_iterator(program) {
            super::OWNED_ITER_IMPORT_COUNT
        } else {
            0
        }
        + super::iterator_ops::record_import_count(
            crate::iterator_ops::resolved_program_uses_record_iterator(program),
        )
}

pub(super) fn executable_functions(
    program: &ResolvedProgram,
) -> Vec<(&ResolvedFunction, FunctionExecutionId)> {
    program
        .functions
        .iter()
        .map(|function| {
            (
                function,
                FunctionExecutionId::Monomorphic(function.id.clone()),
            )
        })
        .chain(program.function_instances.iter().map(|instance| {
            (
                &instance.function,
                FunctionExecutionId::Generic(instance.id.clone()),
            )
        }))
        .collect()
}

pub(super) fn value_type(value: &super::Value) -> &ResolvedType {
    match value {
        super::Value::Bottom => &ResolvedType::Never,
        super::Value::Scalar { ty, .. }
        | super::Value::ScalarMemory { ty, .. }
        | super::Value::Aggregate { ty, .. } => ty,
    }
}

pub(super) fn value_at(
    pointer: super::Pointer,
    ty: ResolvedType,
    program: &ResolvedProgram,
) -> Result<super::Value, Diagnostic> {
    if super::is_aggregate(program, &ty)? {
        Ok(super::Value::Aggregate { pointer, ty })
    } else {
        scalar_wasm_type(program, &ty)?;
        Ok(super::Value::ScalarMemory { pointer, ty })
    }
}
