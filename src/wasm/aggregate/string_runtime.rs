//! Optional private String intrinsic imports for aggregate Wasm profiles.
//!
//! Aggregate String carriers use the existing pointer-high/length-low Bytes
//! representation. These imports extend that carrier runtime only; they do
//! not expose a source capability or alter the internal-arena String ABI.

use super::*;

pub(super) const IMPORT_COUNT: u32 = 7;
pub(super) const CONCAT: u32 = 0;
pub(super) const FROM_CHAR: u32 = 1;
pub(super) const LEN_CHARS: u32 = 2;
pub(super) const FROM_I64: u32 = 3;
pub(super) const FROM_USIZE: u32 = 4;
pub(super) const STARTS_WITH: u32 = 5;
pub(super) const CONTAINS: u32 = 6;
pub(super) const COMPARE: u32 = 7;

pub(super) fn program_uses_format(program: &ResolvedProgram) -> bool {
    crate::literal_format::functions_use(
        program.functions.iter().chain(
            program
                .function_instances
                .iter()
                .map(|instance| &instance.function),
        ),
    )
}

pub(super) fn import_count(program: &ResolvedProgram) -> u32 {
    import_count_from_selection(
        program_uses_ordering(program),
        text_toolkit::selected(program).len(),
        program_uses_format(program),
    )
}

pub(super) fn import_count_from_selection(
    uses_ordering: bool,
    toolkit_count: usize,
    uses_format: bool,
) -> u32 {
    IMPORT_COUNT + u32::from(uses_ordering) + toolkit_count as u32 + u32::from(uses_format)
}

pub(super) fn program_uses_ordering(program: &ResolvedProgram) -> bool {
    let mut pending = Vec::new();
    for function in program.functions.iter().chain(
        program
            .function_instances
            .iter()
            .map(|instance| &instance.function),
    ) {
        pending.push(&function.body);
        pending.extend(function.requires.iter().chain(&function.ensures));
    }
    while let Some(expression) = pending.pop() {
        if matches!(&expression.kind, ResolvedExprKind::Call { callee, .. } if callee.as_str() == crate::string_ops::COMPARE_ID)
            || matches!(&expression.kind, ResolvedExprKind::Binary { op: BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge, left, .. } if matches!(left.ty, ResolvedType::String | ResolvedType::Str))
        {
            return true;
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    false
}

/// The additive aggregate runtime admits comparison; frozen standalone
/// selectors retain the original refusal walk until their explicit profile
/// opts into a different import contract.
pub(in crate::wasm) fn refuse_unimplemented_collections(
    program: &ResolvedProgram,
) -> Result<(), Diagnostic> {
    let mut pending = Vec::new();
    for function in program.functions.iter().chain(
        program
            .function_instances
            .iter()
            .map(|instance| &instance.function),
    ) {
        pending.push(&function.body);
        pending.extend(function.requires.iter().chain(&function.ensures));
    }
    pending.reverse();
    while let Some(expression) = pending.pop() {
        if let ResolvedExprKind::Call { callee, .. } = &expression.kind {
            if let Some(operation) = crate::string_ops::by_id(callee.as_str()).filter(|operation| {
                (operation.is_collection()
                    && *operation != crate::string_ops::StringOp::Compare
                    && map_collections::legacy_op(*operation).is_none())
                    || (operation.is_conversion()
                        && !operation.is_integer_conversion()
                        && !conversions::admitted(*operation)
                        && !text_toolkit::admitted(*operation))
            }) {
                return Err(
                    crate::string_ops::text_toolkit_wasm_refusal(operation).placed(expression.span)
                );
            }
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    Ok(())
}

pub(super) fn requires_runtime(operation: crate::string_ops::StringOp) -> bool {
    text_toolkit::admitted(operation)
        || matches!(
            operation,
            crate::string_ops::StringOp::Concat
                | crate::string_ops::StringOp::FromChar
                | crate::string_ops::StringOp::LenChars
                | crate::string_ops::StringOp::FromI64
                | crate::string_ops::StringOp::FromUsize
                | crate::string_ops::StringOp::StartsWith
                | crate::string_ops::StringOp::Contains
                | crate::string_ops::StringOp::Compare
        )
}

pub(super) fn program_uses_runtime(program: &ResolvedProgram) -> bool {
    (super::super::functions_use_strings(
        program.functions.iter().chain(
            program
                .function_instances
                .iter()
                .map(|instance| &instance.function),
        ),
    ) && super::program_uses_str_ops(program))
        || program
            .functions
            .iter()
            .chain(
                program
                    .function_instances
                    .iter()
                    .map(|instance| &instance.function),
            )
            .any(|function| {
                expression_uses_runtime(&function.body)
                    || function.requires.iter().any(expression_uses_runtime)
                    || function.ensures.iter().any(expression_uses_runtime)
            })
}

/// Whether `left op …` orders two views. A module has the comparison of owned
/// texts for it, which reads the carrier of a view as well.
fn orders_views(op: BinaryOp, left: &ResolvedExpr) -> bool {
    left.ty == ResolvedType::Str
        && matches!(
            op,
            BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge
        )
}

/// Whether a function of `program` orders two views, which only the aggregate
/// lowering has.
pub(in crate::wasm) fn program_orders_views(program: &ResolvedProgram) -> bool {
    let mut pending = Vec::new();
    let instances = program.function_instances.iter().map(|item| &item.function);
    for function in program.functions.iter().chain(instances) {
        pending.push(&function.body);
        pending.extend(function.requires.iter().chain(&function.ensures));
    }
    while let Some(expression) = pending.pop() {
        if matches!(&expression.kind, ResolvedExprKind::Binary { op, left, .. } if orders_views(*op, left))
        {
            return true;
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    false
}

fn expression_uses_runtime(expression: &ResolvedExpr) -> bool {
    let mut pending = vec![expression];
    while let Some(expression) = pending.pop() {
        if matches!(expression.kind, ResolvedExprKind::LiteralFormat { .. }) {
            return true;
        }
        if let ResolvedExprKind::Call { callee, .. } = &expression.kind {
            if crate::string_ops::by_id(callee.as_str()).is_some_and(requires_runtime)
                || callee.as_str() == crate::list_ops::TEXT_ID
            {
                return true;
            }
        }
        if let ResolvedExprKind::Binary { op, left, .. } = &expression.kind {
            let compares = matches!(
                op,
                BinaryOp::Eq
                    | BinaryOp::Ne
                    | BinaryOp::Lt
                    | BinaryOp::Le
                    | BinaryOp::Gt
                    | BinaryOp::Ge
            );
            if compares && left.ty == ResolvedType::String || orders_views(*op, left) {
                return true;
            }
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    false
}

pub(super) fn import_name(offset: u32) -> Option<&'static str> {
    match offset {
        CONCAT => Some("spx_string_concat_v1"),
        FROM_CHAR => Some("spx_string_from_char_v1"),
        LEN_CHARS => Some("spx_string_len_chars_v1"),
        FROM_I64 => Some("spx_string_from_i64_v1"),
        FROM_USIZE => Some("spx_string_from_usize_v1"),
        STARTS_WITH => Some("spx_string_starts_with_v1"),
        CONTAINS => Some("spx_string_contains_v1"),
        COMPARE => Some("spx_string_compare_v2"),
        _ => None,
    }
}

pub(super) fn import_offset(operation: crate::string_ops::StringOp) -> Option<u32> {
    match operation {
        crate::string_ops::StringOp::Concat => Some(CONCAT),
        crate::string_ops::StringOp::FromChar => Some(FROM_CHAR),
        crate::string_ops::StringOp::LenChars => Some(LEN_CHARS),
        crate::string_ops::StringOp::FromI64 => Some(FROM_I64),
        crate::string_ops::StringOp::FromUsize => Some(FROM_USIZE),
        crate::string_ops::StringOp::StartsWith => Some(STARTS_WITH),
        crate::string_ops::StringOp::Contains => Some(CONTAINS),
        crate::string_ops::StringOp::Compare => Some(COMPARE),
        _ => None,
    }
}

pub(super) fn emit_imports(
    output: &mut Vec<u8>,
    binary: u32,
    unary: u32,
    from_char: u32,
    text_binary: u32,
    compare: bool,
) {
    for offset in 0..(IMPORT_COUNT + u32::from(compare)) {
        let ty = if offset == FROM_CHAR {
            from_char
        } else if offset == CONCAT || offset == COMPARE {
            binary
        } else if offset == STARTS_WITH || offset == CONTAINS {
            text_binary
        } else {
            unary
        };
        function_import(
            output,
            "env",
            import_name(offset).expect("String runtime import offset is bounded"),
            ty,
        );
    }
}

pub(super) fn insert_function_indexes(
    indexes: &mut HashMap<FunctionExecutionId, u32>,
    base: u32,
    compare: bool,
) {
    for operation in crate::string_ops::StringOp::ALL
        .into_iter()
        .chain(compare.then_some(crate::string_ops::StringOp::Compare))
    {
        if let Some(offset) = import_offset(operation) {
            if offset == COMPARE && !compare {
                continue;
            }
            indexes.insert(
                FunctionExecutionId::Monomorphic(operation.resolved_id()),
                base + offset,
            );
        }
    }
}

/// The String imports of a test on declared inputs. Its module answers
/// `file_read_text` itself and imports the UTF-8 check for it.
pub(super) struct Imports {
    binary: u32,
    unary: u32,
    from_char: u32,
    text_binary: u32,
    ordering: bool,
    toolkit: Vec<(crate::string_ops::StringOp, u32)>,
    format: Option<u32>,
    reads_text: bool,
}

impl Imports {
    pub(super) fn select(
        program: &ResolvedProgram,
        types: &mut Vec<Signature>,
        indexes: &mut HashMap<Signature, u32>,
    ) -> Option<Self> {
        use crate::string_ops::StringOp;
        if !program_uses_runtime(program) {
            return None;
        }
        let mut selected = text_toolkit::selected(program);
        let used = selected.len();
        selected.retain(|operation| *operation != StringOp::FileReadText);
        let reads_text = selected.len() != used;
        if reads_text && !selected.contains(&StringOp::FromStr) {
            selected.push(StringOp::FromStr);
        }
        let mut ty = |params: &[u8], result: u8| {
            let signature = Signature {
                params: params.to_vec(),
                results: vec![result],
            };
            intern_type(signature, types, indexes)
        };
        Some(Self {
            binary: ty(&[I64, I64], I64),
            unary: ty(&[I64], I64),
            from_char: ty(&[I32], I64),
            text_binary: ty(&[I64, I64], I32),
            ordering: program_uses_ordering(program),
            toolkit: text_toolkit::import_selected_types(selected, types, indexes),
            format: literal_format::import_type(program, types, indexes),
            reads_text,
        })
    }

    pub(super) fn count(&self) -> u32 {
        import_count_from_selection(self.ordering, self.toolkit.len(), self.format.is_some())
    }

    pub(super) fn emit(&self, output: &mut Vec<u8>) {
        emit_imports(
            output,
            self.binary,
            self.unary,
            self.from_char,
            self.text_binary,
            self.ordering,
        );
        for (operation, ty) in &self.toolkit {
            function_import(output, "env", text_toolkit::import_name(*operation), *ty);
        }
        literal_format::emit_import(output, self.format);
    }

    /// Index these imports, the last ones before the module's own functions
    /// from `first_local`. Gives the UTF-8 check when `file_read_text` needs it.
    pub(super) fn insert(
        &self,
        indexes: &mut HashMap<FunctionExecutionId, u32>,
        first_local: u32,
    ) -> Option<u32> {
        use crate::string_ops::StringOp;
        let base = first_local - self.count();
        insert_function_indexes(indexes, base, self.ordering);
        let toolkit = base + IMPORT_COUNT + u32::from(self.ordering);
        let mut check = None;
        for (index, (operation, _)) in (toolkit..).zip(&self.toolkit) {
            let id = FunctionExecutionId::Monomorphic(operation.resolved_id());
            indexes.insert(id, index);
            check = check.or((*operation == StringOp::FromStr).then_some(index));
        }
        literal_format::insert_index(
            indexes,
            base,
            self.ordering,
            self.toolkit.len(),
            self.format,
        );
        check.filter(|_| self.reads_text).inspect(|_| {
            indexes.insert(
                FunctionExecutionId::Monomorphic(StringOp::FileReadText.resolved_id()),
                super::super::declared_io::file_read_text(first_local),
            );
        })
    }
}

impl Emitter<'_> {
    pub(super) fn emit_aggregate_string_ordering(
        &mut self,
        op: BinaryOp,
        left: &Value,
        right: &Value,
        destination: u32,
    ) -> Result<(), Diagnostic> {
        // The comparison reads the carrier of a view and of an owned text alike.
        if value_type(left) != &ResolvedType::Str {
            require_type(value_type(left), &ResolvedType::String, "String ordering")?;
        }
        require_type(value_type(right), value_type(left), "String ordering")?;
        let runtime = self
            .function_indexes
            .get(&FunctionExecutionId::Monomorphic(
                crate::string_ops::StringOp::Compare.resolved_id(),
            ))
            .copied()
            .ok_or_else(|| {
                error("this profile has no order of texts").with_help(
                    "`--profile text-toolkit-v1` has it, and so has `--target web` without a \
                     profile",
                )
            })?;
        self.get_scalar(left);
        self.get_scalar(right);
        self.output.push(0x10);
        write_u32(self.output, runtime);
        self.output.extend([0x42, 0x00]);
        self.output.push(match op {
            BinaryOp::Lt => 0x53,
            BinaryOp::Le => 0x57,
            BinaryOp::Gt => 0x55,
            BinaryOp::Ge => 0x59,
            _ => {
                return Err(error(
                    "String ordering helper received a non-ordering operator",
                ))
            }
        });
        self.output.push(0x21);
        write_u32(self.output, destination);
        Ok(())
    }

    pub(super) fn emit_aggregate_string_equality(
        &mut self,
        op: BinaryOp,
        left: &Value,
        right: &Value,
        destination: u32,
    ) -> Result<(), Diagnostic> {
        require_type(value_type(right), &ResolvedType::String, "String equality")?;
        self.get_scalar(left);
        self.output.push(0xa7); // i32.wrap_i64: left byte length
        self.get_scalar(right);
        self.output.extend([0xa7, 0x47, 0x04, I32]); // length !=; if (result i32)
        self.control_depth += 1;
        self.output.extend([0x41, 0x00]); // unequal lengths cannot have equal text
        self.output.push(0x05);
        self.get_scalar(left);
        self.get_scalar(right);
        let runtime = self
            .function_indexes
            .get(&FunctionExecutionId::Monomorphic(
                crate::string_ops::StringOp::StartsWith.resolved_id(),
            ))
            .copied()
            .ok_or_else(|| error("aggregate String starts-with runtime import is not indexed"))?;
        self.output.push(0x10);
        write_u32(self.output, runtime);
        self.output.push(0x0b);
        self.control_depth -= 1;
        if op == BinaryOp::Ne {
            self.output.push(0x45); // i32.eqz
        }
        self.output.push(0x21);
        write_u32(self.output, destination);
        Ok(())
    }

    pub(super) fn emit_aggregate_string_operation(
        &mut self,
        expr: &ResolvedExpr,
        operation: crate::string_ops::StringOp,
        args: &[ResolvedExpr],
    ) -> Result<Value, Diagnostic> {
        use crate::string_ops::StringOp;
        if text_toolkit::admitted(operation) {
            return self.emit_checked_text_operation(expr, operation, args);
        }
        if conversions::admitted(operation) {
            return self.emit_scalar_conversion(expr, operation, args);
        }
        if operation == StringOp::FileStatus && self.asks_file_status() {
            return self.emit_web_file_status(expr, args);
        }
        if operation.is_wasm_refused() && !matches!(operation, StringOp::Compare | StringOp::Take) {
            return Err(crate::string_ops::text_toolkit_wasm_refusal(operation));
        }
        if args.len() != operation.arity() {
            return Err(error("String operation arity disagrees with resolved HIR"));
        }
        require_type(
            &expr.ty,
            &operation.return_type(),
            "String operation result",
        )?;
        let join = self.text_join_function();
        let joins = operation == StringOp::Concat && join.is_some();
        let mut values = Vec::with_capacity(args.len());
        for (parameter_index, (argument, expected)) in
            args.iter().zip(operation.param_types()).enumerate()
        {
            if let Some(view) = self.emit_view_operand(argument)? {
                values.push(view);
                continue;
            }
            // Nothing can fail between the last operand and the join, so a literal
            // there stays where it is.
            if joins && parameter_index == 1 && matches!(argument.kind, ResolvedExprKind::String(_))
            {
                self.borrowed_literal = Some(argument.id.clone());
            }
            let value = self.emit_expr(argument)?;
            self.borrowed_literal = None;
            require_type(value_type(&value), expected, "String operation argument")?;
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
                        error("consuming aggregate String operation has no canonical call epoch")
                    })?;
                values.push(Value::Scalar {
                    local: carrier,
                    ty: expected.clone(),
                });
            } else {
                values.push(value);
            }
        }
        self.apply_call_commit(&expr.id)?;
        let destination = self.plan.expr_scalar(expr)?;
        match operation {
            // Aggregate String carriers use the existing Bytes runtime's
            // pointer-high/byte-length-low representation. These borrowed
            // operations therefore require no second owner runtime.
            StringOp::Take => {
                self.get_scalar(&values[0]);
            }
            StringOp::I64FromU8 => {
                self.get_scalar(&values[0]);
                self.output.push(0xad); // i64.extend_i32_u
            }
            StringOp::Len => {
                self.get_scalar(&values[0]);
                self.output.extend([0xa7, 0xad]); // i32.wrap_i64; i64.extend_i32_u
            }
            StringOp::IsEmpty => {
                self.get_scalar(&values[0]);
                self.output.extend([0xa7, 0x45]); // i32.wrap_i64; i32.eqz
            }
            StringOp::StartsWith | StringOp::Contains => {
                self.get_scalar(&values[0]);
                self.get_scalar(&values[1]);
                let runtime = self
                    .function_indexes
                    .get(&FunctionExecutionId::Monomorphic(operation.resolved_id()))
                    .copied()
                    .ok_or_else(|| error("aggregate String text runtime import is not indexed"))?;
                self.output.push(0x10);
                write_u32(self.output, runtime);
            }
            StringOp::Concat
            | StringOp::LenChars
            | StringOp::FromChar
            | StringOp::FromI64
            | StringOp::FromUsize
            | StringOp::Compare => {
                for value in &values {
                    self.get_scalar(value);
                }
                let offset = import_offset(operation).ok_or_else(|| {
                    error("aggregate String runtime operation has no import offset")
                })?;
                let runtime = self
                    .function_indexes
                    .get(&FunctionExecutionId::Monomorphic(operation.resolved_id()))
                    .copied()
                    .ok_or_else(|| {
                        error(format!(
                            "aggregate String runtime import {} is not indexed",
                            offset
                        ))
                    })?;
                self.output.push(0x10);
                write_u32(self.output, join.filter(|_| joins).unwrap_or(runtime));
            }
            _ => return Err(crate::string_ops::text_toolkit_wasm_refusal(operation)),
        }
        self.output.push(0x21);
        write_u32(self.output, destination);
        if operation == StringOp::Take {
            let Value::Scalar { local, .. } = &values[0] else {
                return Err(error("String transfer carrier is not scalar"));
            };
            owned_strings::emit_clear(self.output, *local);
        }
        if matches!(
            operation,
            StringOp::FromChar | StringOp::FromI64 | StringOp::FromUsize
        ) {
            self.memory_guard(destination, &expr.id)?;
        }
        if operation == StringOp::Concat {
            let checks = self.checks_host_memory();
            if checks {
                self.select_join_failure(destination, &values);
            }
            for value in &values {
                match value {
                    // The join ended both operands.
                    Value::Scalar { local, .. } if joins => {
                        owned_strings::emit_clear(self.output, *local);
                    }
                    _ => self.drop_internal_string(value)?,
                }
            }
            // The import returns zero for a text over the bound. The plan has
            // an exit for a refused join.
            if checks {
                self.fail_join(destination, &expr.id)?;
                return Ok(Value::Scalar {
                    local: destination,
                    ty: expr.ty.clone(),
                });
            }
            self.output.push(0x20);
            write_u32(self.output, destination);
            self.output.push(0x50); // i64.eqz
            self.emit_vec_failure_if(expr, STATUS_TEXT_LIMIT)?;
        }
        Ok(Value::Scalar {
            local: destination,
            ty: expr.ty.clone(),
        })
    }
}

#[cfg(test)]
mod ordering_selection_tests {
    use super::*;
    use std::path::Path;

    fn resolved(body: &str) -> ResolvedProgram {
        let source = format!("module test.string_import_selection;\n@id(\"app.main\") fn main() -> i64 {{ {body} }}\n");
        let source = crate::parse(&source, Path::new("selection.spx")).unwrap();
        crate::hir::resolve(&source).unwrap()
    }

    #[test]
    fn comparison_is_additive_to_the_frozen_seven_import_group() {
        let old = resolved("string_len(string_concat(\"a\", \"b\"))");
        assert_eq!(import_count(&old), IMPORT_COUNT);
        assert!(!program_uses_ordering(&old));
        let mut indexes = HashMap::new();
        insert_function_indexes(&mut indexes, 31, false);
        assert!(
            !indexes.contains_key(&FunctionExecutionId::Monomorphic(DeclarationId::new(
                crate::string_ops::COMPARE_ID
            )))
        );
        let ordering = resolved("string_compare(\"a\0\", \"a\")");
        assert_eq!(import_count(&ordering), IMPORT_COUNT + 1);
        assert!(program_uses_ordering(&ordering));
        insert_function_indexes(&mut indexes, 31, true);
        assert_eq!(
            indexes[&FunctionExecutionId::Monomorphic(DeclarationId::new(
                crate::string_ops::COMPARE_ID
            ))],
            31 + COMPARE
        );
    }
}
