//! Backend-private, source-bound literal formatting for the two owned String
//! Wasm profiles. Dynamic children are evaluated and staged before rendering.
use super::*;

pub(super) fn import_type(
    program: &ResolvedProgram,
    types: &mut Vec<Signature>,
    indexes: &mut HashMap<Signature, u32>,
) -> Option<u32> {
    string_runtime::program_uses_format(program).then(|| {
        intern_type(
            Signature {
                params: vec![I32, I64, I64],
                results: vec![I64],
            },
            types,
            indexes,
        )
    })
}

pub(super) fn emit_import(output: &mut Vec<u8>, ty: Option<u32>) {
    if let Some(ty) = ty {
        function_import(output, "env", "spx_format_step_v1", ty);
    }
}

fn format_step_id() -> FunctionExecutionId {
    compiler_function(CompilerDeclaration::WasmFormatStep)
}

pub(super) fn insert_index(
    indexes: &mut HashMap<FunctionExecutionId, u32>,
    base: u32,
    uses_ordering: bool,
    toolkit_count: usize,
    ty: Option<u32>,
) {
    if ty.is_some() {
        indexes.insert(
            format_step_id(),
            base + string_runtime::IMPORT_COUNT + u32::from(uses_ordering) + toolkit_count as u32,
        );
    }
}

/// The worker has independent failure cleanup after the canonical CallCommit.
/// Count every emitted guard's drops in the same bounded emission inventory.
pub(super) fn worker_cleanup_actions(function: &ResolvedFunction) -> Result<usize, Diagnostic> {
    let mut pending = std::iter::once(&function.body)
        .chain(&function.requires)
        .chain(&function.ensures)
        .collect::<Vec<_>>();
    let mut total = 0usize;
    while let Some(expression) = pending.pop() {
        if let ResolvedExprKind::LiteralFormat { template, args } = &expression.kind {
            let counts = crate::literal_format::scan_counts(template)
                .map_err(|reason| error(reason.message()))?;
            let owned = args
                .iter()
                .filter(|arg| arg.ty == ResolvedType::String)
                .count();
            // One initial-accumulator guard, then a piece and a join guard.
            let actions = counts
                .pieces
                .checked_mul(2)
                .and_then(|n| n.checked_add(1))
                .and_then(|guards| guards.checked_mul(3 + owned))
                .ok_or_else(|| error("literal format cleanup work overflows"))?;
            total = total
                .checked_add(actions)
                .ok_or_else(|| error("literal format cleanup work overflows"))?;
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    Ok(total)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Kind {
    Owned,
    Signed,
    Byte,
    Unsigned,
    Boolean,
}

impl Kind {
    fn of(arg: &ResolvedExpr) -> Result<Self, Diagnostic> {
        use crate::hir::OwnershipMode::{Own, Value};
        match (&arg.ty, arg.ownership) {
            (ResolvedType::String, Own) => Ok(Self::Owned),
            (ResolvedType::I64, Value) => Ok(Self::Signed),
            (ResolvedType::U8, Value) => Ok(Self::Byte),
            (ResolvedType::Usize, Value) => Ok(Self::Unsigned),
            (ResolvedType::Bool, Value) => Ok(Self::Boolean),
            _ => Err(error("literal format argument type changed after validation")),
        }
    }
}

// One row per authored field. Owned rows reference existing epoch carriers;
// only scalar snapshots allocate locals, consecutively just before scratch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Field {
    kind: Kind,
    index: u8,
    local: u32,
}

const _: () = assert!(size_of::<Field>() <= size_of::<Option<u32>>());

fn plan_fields(
    args: &[ResolvedExpr],
    mut local: impl FnMut(usize, &ResolvedExpr) -> Result<u32, Diagnostic>,
) -> Result<Vec<Field>, Diagnostic> {
    if args.len() > crate::literal_format::MAX_FIELDS {
        return Err(error("literal format exceeds the field limit"));
    }
    let mut fields = Vec::with_capacity(args.len());
    for (index, arg) in args.iter().enumerate() {
        fields.push(Field {
            kind: Kind::of(arg)?,
            index: u8::try_from(index).map_err(|_| error("literal format index exceeds u8"))?,
            local: local(index, arg)?,
        });
    }
    Ok(fields)
}

impl FunctionPlan {
    fn format_owner(
        &self,
        call: &ExpressionId,
        index: usize,
        argument: &ResolvedExpr,
    ) -> Result<u32, Diagnostic> {
        let epoch = crate::cleanup_plan::StorageId::CallArgument {
            call: call.clone(),
            parameter_index: u32::try_from(index)
                .map_err(|_| error("literal format argument index overflows u32"))?,
            value_expression: argument.id.clone(),
        };
        self.cleanup_call_argument_carriers
            .get(&epoch)
            .copied()
            .ok_or_else(|| error("literal format owned argument has no canonical epoch"))
    }

    fn check_format_owner(
        &self,
        call: &ExpressionId,
        index: usize,
        argument: &ResolvedExpr,
        field: &Field,
    ) -> Result<(), Diagnostic> {
        if self.format_owner(call, index, argument)? != field.local {
            return Err(error("literal format owned carrier changed before commit"));
        }
        Ok(())
    }

    fn format_fields(
        &self,
        call: &ExpressionId,
        args: &[ResolvedExpr],
    ) -> Result<(&[Field], [u32; 3]), Diagnostic> {
        let fields = self
            .literal_format_args
            .get(call)
            .ok_or_else(|| error("literal format argument snapshots are missing"))?;
        if fields.len() != args.len() {
            return Err(error("literal format plan has the wrong arity"));
        }
        let scratch = *self
            .literal_format_scratch
            .get(call)
            .ok_or_else(|| error("literal format scratch is missing"))?;
        let mut next = scratch[0];
        for (index, (field, arg)) in fields.iter().zip(args).enumerate().rev() {
            if usize::from(field.index) != index || field.kind != Kind::of(arg)? {
                return Err(error("literal format field does not match argument"));
            }
            if field.kind != Kind::Owned {
                if next.checked_sub(1) != Some(field.local) {
                    return Err(error("literal format scalar snapshot is missing"));
                }
                next = field.local;
            }
        }
        Ok((fields, scratch))
    }

    pub(super) fn collect_literal_format(
        &mut self,
        program: &ResolvedProgram,
        variant_layouts: &VariantLayoutCache,
        expression: &ResolvedExpr,
        args: &[ResolvedExpr],
        parameter_count: u32,
        frame: &mut FrameAllocator,
    ) -> Result<(), Diagnostic> {
        self.collect_exprs(program, variant_layouts, args, parameter_count, frame)?;
        let fields = plan_fields(args, |index, arg| {
            if arg.ty == ResolvedType::String {
                self.format_owner(&expression.id, index, arg)
            } else {
                self.add_local(parameter_count, scalar_wasm_type(program, &arg.ty)?)
            }
        })?;
        if self
            .literal_format_args
            .insert(expression.id.clone(), fields)
            .is_some()
        {
            return Err(error("literal-format staged argument locals repeat"));
        }
        let scratch = [
            self.add_local(parameter_count, I64)?,
            self.add_local(parameter_count, I64)?,
            self.add_local(parameter_count, I64)?,
        ];
        if self
            .literal_format_scratch
            .insert(expression.id.clone(), scratch)
            .is_some()
        {
            return Err(error("literal-format scratch repeats"));
        }
        Ok(())
    }
}

impl Emitter<'_> {
    pub(super) fn emit_literal_format(
        &mut self,
        expression: &ResolvedExpr,
        template: &str,
        args: &[ResolvedExpr],
    ) -> Result<Value, Diagnostic> {
        require_type(
            &expression.ty,
            &ResolvedType::String,
            "literal format result",
        )?;
        let rendering = crate::literal_format::Rendering::new(template)
            .map_err(|failure| error(failure.message()))?;
        if rendering.fields() != args.len() {
            return Err(error("literal format field count changed after validation"));
        }
        let (staged, scratch) = self.plan.format_fields(&expression.id, args)?;
        for (index, (argument, field)) in args.iter().zip(staged).enumerate() {
            let value = self.emit_expr(argument)?;
            require_type(value_type(&value), &argument.ty, "literal format argument")?;
            if field.kind == Kind::Owned {
                self.plan
                    .check_format_owner(&expression.id, index, argument, field)?;
            } else {
                let Value::Scalar { local, .. } = value else {
                    return Err(error("literal format scalar argument lacks a local"));
                };
                self.output.push(0x20);
                write_u32(self.output, local);
                self.output.push(0x21);
                write_u32(self.output, field.local);
            }
        }
        let transitions = self
            .cleanup_plan
            .blocks
            .iter()
            .filter(|block| {
                self.cleanup_plan
                    .lexical_block_in_context(self.lexical_resume, block.id)
            })
            .flat_map(|block| &block.transitions);
        crate::cleanup_plan::CleanupPlan::authenticate_literal_format_commit(
            transitions,
            &expression.id,
            args,
        )
        .map_err(error)?;
        self.apply_call_commit(&expression.id)?;
        let previous_failure = self.failure_expression.replace(expression.id.clone());
        let [accumulator, part, next] = scratch;
        let destination = self.plan.expr_scalar(expression)?;
        for local in [accumulator, part, next] {
            owned_strings::emit_clear(self.output, local);
        }
        self.format_literal_into("", accumulator)?;
        self.format_guard(accumulator, staged, scratch)?;
        let mut fields = staged.iter();
        let emit_piece = |piece: crate::literal_format::Piece<'_>| {
            match piece {
                crate::literal_format::Piece::Literal(value) => {
                    self.format_literal_into(&value, part)?;
                }
                crate::literal_format::Piece::Field => {
                    let field = fields
                        .next()
                        .ok_or_else(|| error("literal format field is missing"))?;
                    let source = field.local;
                    match field.kind {
                        Kind::Owned => {
                            self.output.push(0x20);
                            write_u32(self.output, source);
                            self.output.push(0x21);
                            write_u32(self.output, part);
                            owned_strings::emit_clear(self.output, source);
                        }
                        Kind::Signed | Kind::Byte | Kind::Unsigned => {
                            if !self.standalone_strings {
                                self.output.push(0x41); // i32.const operation
                                write_i64(
                                    self.output,
                                    if field.kind == Kind::Unsigned {
                                        3
                                    } else {
                                        2
                                    },
                                );
                            }
                            self.output.push(0x20);
                            write_u32(self.output, source);
                            if field.kind == Kind::Byte {
                                self.output.push(0xad); // i64.extend_i32_u
                            }
                            let operation = if field.kind == Kind::Unsigned {
                                crate::string_ops::StringOp::FromUsize
                            } else {
                                crate::string_ops::StringOp::FromI64
                            };
                            if !self.standalone_strings {
                                self.output.push(0x42); // i64.const unused operand
                                write_i64(self.output, 0);
                            }
                            let index = if self.standalone_strings {
                                self.function_indexes
                                    .get(&FunctionExecutionId::Monomorphic(operation.resolved_id()))
                                    .copied()
                                    .ok_or_else(|| {
                                        error("literal format numeric runtime is not indexed")
                                    })?
                            } else {
                                self.format_step_index()?
                            };
                            self.output.push(0x10);
                            write_u32(self.output, index);
                            self.output.push(0x21);
                            write_u32(self.output, part);
                        }
                        Kind::Boolean => {
                            self.output.push(0x20);
                            write_u32(self.output, source);
                            self.output.extend([0x04, 0x40]); // if
                            self.format_literal_into("true", part)?;
                            self.output.push(0x05); // else
                            self.format_literal_into("false", part)?;
                            self.output.push(0x0b);
                        }
                    }
                }
            }
            self.format_guard(part, staged, scratch)?;
            if !self.standalone_strings {
                self.output.push(0x41); // i32.const join operation
                write_i64(self.output, 1);
            }
            self.output.push(0x20);
            write_u32(self.output, accumulator);
            self.output.push(0x20);
            write_u32(self.output, part);
            let concat = if self.standalone_strings {
                2
            } else {
                self.format_step_index()?
            };
            self.output.push(0x10);
            write_u32(self.output, concat);
            self.output.push(0x21);
            write_u32(self.output, next);
            self.format_guard(next, staged, scratch)?;
            let drop = self.text_drop_function();
            owned_strings::emit_drop(self.output, drop, accumulator);
            owned_strings::emit_drop(self.output, drop, part);
            self.output.push(0x20);
            write_u32(self.output, next);
            self.output.push(0x21);
            write_u32(self.output, accumulator);
            owned_strings::emit_clear(self.output, next);
            Ok(())
        };
        rendering.emit(|failure| error(failure.message()), emit_piece)?;
        self.output.push(0x20);
        write_u32(self.output, accumulator);
        self.output.push(0x21);
        write_u32(self.output, destination);
        owned_strings::emit_clear(self.output, accumulator);
        self.failure_expression = previous_failure;
        Ok(Value::Scalar {
            local: destination,
            ty: ResolvedType::String,
        })
    }

    fn format_literal_into(&mut self, text: &str, destination: u32) -> Result<(), Diagnostic> {
        let literals = self
            .owned_utf8_literals
            .as_deref_mut()
            .ok_or_else(|| error("literal format requires an owned UTF-8 runtime"))?;
        let (offset, length) = literals.intern(text)?;
        if self.standalone_strings {
            self.output.push(0x41);
            write_i64(self.output, i64::from(offset));
            self.output.push(0x41);
            write_i64(self.output, i64::from(length));
            self.output.push(0x10);
            write_u32(self.output, internal_strings::LITERAL_IMPORT);
        } else {
            let carrier = (u64::from(offset) << 32) | u64::from(length);
            self.output.push(0x41); // i32.const copy-literal operation
            write_i64(self.output, 0);
            self.output.push(0x42);
            write_i64(self.output, carrier as i64);
            self.output.push(0x42);
            write_i64(self.output, 0);
            let step = self.format_step_index()?;
            self.output.push(0x10);
            write_u32(self.output, step);
        }
        self.output.push(0x21);
        write_u32(self.output, destination);
        Ok(())
    }

    fn format_step_index(&self) -> Result<u32, Diagnostic> {
        self.function_indexes
            .get(&format_step_id())
            .copied()
            .ok_or_else(|| error("literal format private host step is not indexed"))
    }

    fn format_guard(
        &mut self,
        local: u32,
        staged: &[Field],
        scratch: [u32; 3],
    ) -> Result<(), Diagnostic> {
        self.output.push(0x20);
        write_u32(self.output, local);
        self.output.push(0x50); // i64.eqz
        self.output.extend([0x04, 0x40]); // if
        let drop = self.text_drop_function();
        for owner in scratch {
            owned_strings::emit_drop(self.output, drop, owner);
        }
        for field in staged {
            if field.kind == Kind::Owned {
                owned_strings::emit_drop(self.output, drop, field.local);
            }
        }
        self.output.push(0x41);
        write_i64(self.output, 1);
        // The private host String helpers report allocation failure as zero.
        // Cleanup above is complete before the ordinary sticky status exit.
        self.control_depth += 1;
        let failed = self.fail_if(STATUS_STRING_FORMAT_FAILURE);
        self.control_depth -= 1;
        failed?;
        self.output.push(0x0b);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn with_site(count: usize, inspect: impl FnOnce(FunctionPlan, &ExpressionId, &[ResolvedExpr])) {
        let template = "é{{x}}".to_owned() + &"{}!".repeat(count);
        let operands: String = [", \"owned\"", ", 4", ", 5u8", ", 6usize", ", true"]
            .into_iter()
            .cycle()
            .take(count)
            .collect();
        let source = format!(
            r#"module format.staging;
@id("main") fn main() -> i64 {{ string_len(string_format("{template}"{operands})) }}
"#
        );
        let program = crate::hir::resolve(&crate::check(&source, "staging.spx").unwrap()).unwrap();
        let layouts = VariantLayoutCache::build(&program, VariantTarget::Wasm32).unwrap();
        let function = &program.functions[0];
        let plan = FunctionPlan::build(&program, function, &layouts).unwrap();
        let mut site = None;
        crate::hir::function_value::walk(function, |expr| {
            if let ResolvedExprKind::LiteralFormat { args, .. } = &expr.kind {
                assert!(site.replace((&expr.id, args.as_slice())).is_none());
            }
        });
        let (call, args) = site.unwrap();
        assert_eq!(args.len(), count);
        inspect(plan, call, args);
    }

    #[test]
    fn literal_format_staging_rejects_missing_or_mismatched_fields_and_epochs() {
        with_site(6, |mut plan, call, args| {
            let fields = plan.format_fields(call, args).unwrap().0.to_vec();
            plan.literal_format_args.remove(call);
            assert!(plan.format_fields(call, args).is_err());
            for change in 0..4 {
                let mut wrong = fields.clone();
                match change {
                    0 => wrong.truncate(5),
                    1 => wrong.swap(0, 5),
                    2 => wrong[1].kind = Kind::Unsigned,
                    _ => wrong[1].local = wrong[2].local,
                }
                plan.literal_format_args.insert(call.clone(), wrong);
                assert!(plan.format_fields(call, args).is_err());
            }
            plan.literal_format_args.insert(call.clone(), fields.clone());
            let mut borrowed = args.to_vec();
            borrowed[0].ownership = crate::hir::OwnershipMode::Borrow;
            assert!(plan.format_fields(call, &borrowed).is_err());
            assert!(plan.check_format_owner(call, 0, &args[0], &fields[5]).is_err());
            assert!(plan.check_format_owner(call, 0, &args[5], &fields[0]).is_err());
            plan.cleanup_call_argument_carriers.clear();
            assert!(plan.check_format_owner(call, 0, &args[0], &fields[0]).is_err());
        });
    }

    #[test]
    fn literal_format_staging_removes_the_second_buffer_through_drop() {
        use crate::test_allocation_observer::{current_metrics, measure};
        use std::hint::black_box;

        // Isolate both staging buffers. The same validated expression, carrier
        // map, scalar local numbers and function plan live outside both windows.
        for count in [0, 5, 32] {
            with_site(count, |plan, call, args| {
                let (expected, scratch) = plan.format_fields(call, args).unwrap();
                let kinds = [
                    Kind::Owned,
                    Kind::Signed,
                    Kind::Byte,
                    Kind::Unsigned,
                    Kind::Boolean,
                ];
                for (i, field) in expected.iter().enumerate() {
                    assert_eq!(field.kind, kinds[i % kinds.len()]);
                    assert_eq!(usize::from(field.index), i);
                }
                let scalars = args.iter().filter(|a| a.ty != ResolvedType::String).count();
                let first = scratch[0] - scalars as u32;
                let (extra, old) = measure(|| {
                    let mut next = first;
                    let snapshots = args
                        .iter()
                        .map(|arg| {
                            if arg.ty == ResolvedType::String {
                                Ok(None)
                            } else {
                                next += 1;
                                Ok(Some(next - 1))
                            }
                        })
                        .collect::<Result<Vec<_>, Diagnostic>>()
                        .unwrap();
                    let before = current_metrics();
                    let mut staged = Vec::with_capacity(args.len());
                    for (i, arg) in args.iter().enumerate() {
                        staged.push(if arg.ty == ResolvedType::String {
                            plan.format_owner(call, i, arg).unwrap()
                        } else {
                            snapshots[i].unwrap()
                        });
                    }
                    assert!(staged.iter().copied().eq(expected.iter().map(|f| f.local)));
                    let extra = current_metrics().allocated - before.allocated;
                    drop(black_box(staged));
                    drop(black_box(snapshots));
                    extra
                });
                let ((), new) = measure(|| {
                    let mut next = first;
                    let staged = plan_fields(args, |i, arg| {
                        if arg.ty == ResolvedType::String {
                            plan.format_owner(call, i, arg)
                        } else {
                            next += 1;
                            Ok(next - 1)
                        }
                    })
                    .unwrap();
                    assert_eq!(staged.as_slice(), expected);
                    for (i, (field, arg)) in staged.iter().zip(args).enumerate() {
                        if field.kind == Kind::Owned {
                            plan.check_format_owner(call, i, arg, field).unwrap();
                        }
                    }
                    drop(black_box(staged));
                });
                for stats in [old, new] {
                    assert!(!stats.invalid);
                    assert_eq!(stats.live, 0);
                    assert_eq!(stats.allocated, stats.freed);
                }
                assert_eq!(extra, count * size_of::<u32>());
                assert_eq!(new.allocated, count * size_of::<Field>());
                assert_eq!(new.allocations, usize::from(count != 0));
                assert_eq!(new.reallocations, 0);
                assert!(old.allocated >= new.allocated + extra);
                eprintln!("OPT3282 fields={count} staging={extra} old={old:?} new={new:?}");
            });
        }
    }

    #[test]
    fn literal_format_worker_cleanup_census_counts_all_failure_guards() {
        let ast = crate::check(
            r#"module format.cleanup_work;
@id("render") fn render(a:string,b:string)->string {string_format("{}-{}",a,b)}
@id("main") fn main()->i64 {0}
"#,
            "format-cleanup-work.spx",
        )
        .unwrap();
        let program = crate::hir::resolve(&ast).unwrap();
        let function = program
            .functions
            .iter()
            .find(|f| f.id.as_str() == "render")
            .unwrap();
        // Three pieces, two guards per piece + initial accumulator; every
        // guard settles three scratch handles and two staged owned arguments.
        assert_eq!(
            worker_cleanup_actions(function).unwrap(),
            (2 * 3 + 1) * (3 + 2)
        );
        assert_eq!(
            worker_cleanup_actions(
                program
                    .functions
                    .iter()
                    .find(|f| f.id.as_str() == "main")
                    .unwrap()
            )
            .unwrap(),
            0
        );
    }
}
