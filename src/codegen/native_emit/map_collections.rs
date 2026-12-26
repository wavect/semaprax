//! Typed Map/Set lowering. Pointer owners obey the canonical call-commit plan.
use super::*;
use crate::map_ops::MapOp;
pub(super) fn emit_runtime(
    output: &mut impl COutput,
    program: &ResolvedProgram,
    strings: output_profile::StringRuntimeSelection,
) {
    let legacy = strings.length_delimited
        && string_collections::program_uses_collections(program, strings.include_instances);
    let typed = crate::map_ops::resolved_program_uses(program);
    if legacy || typed {
        output.push_str(include_str!("map_ring.c"));
        output.push_str(include_str!("map_chunks.c"));
        text_allocation::emit_map_runtime(output, program, strings);
    }
    if legacy {
        string_collections::emit_runtime(output, program, typed);
    }
    if typed {
        output.push_str(include_str!("map_runtime.c"));
    }
}
/// The infix of the helpers that take a key as its bytes, which the key operand
/// `arguments[1]` then holds as an address and a length.
pub(super) fn key_form(arguments: &[CValue]) -> &'static str {
    match arguments.get(1) {
        Some(key) if key.ty == ResolvedType::Str => "_text",
        _ => "",
    }
}
fn atom_member(ty: &ResolvedType) -> Result<&'static str, Diagnostic> {
    Ok(match ty {
        ResolvedType::String => "text",
        ResolvedType::I64 => "i64",
        ResolvedType::I32 => "i32",
        ResolvedType::U8 => "u8",
        ResolvedType::Usize => "usize",
        ResolvedType::Char => "character",
        ResolvedType::F32 => "f32",
        ResolvedType::F64 => "f64",
        ResolvedType::Bool => "boolean",
        _ => return Err(backend_error("invalid collection atom type")),
    })
}
fn tag(ty: &ResolvedType) -> Result<u32, Diagnostic> {
    Ok(match ty {
        ResolvedType::String => 1,
        ResolvedType::I64 => 2,
        ResolvedType::Bool => 3,
        ResolvedType::I32 => 4,
        ResolvedType::U8 => 5,
        ResolvedType::Usize => 6,
        ResolvedType::Char => 7,
        ResolvedType::F32 => 8,
        ResolvedType::F64 => 9,
        _ => return Err(backend_error("invalid collection atom tag")),
    })
}

/// Only the exact hit arm of an i64 bracket lookup can reuse the position.
/// Both reads use the same direct bindings and there is no intervening work
/// that could change the map or key. The miss arm remains arbitrary.
pub(super) fn same_i64_lookup(condition: &ResolvedExpr, hit: &ResolvedExpr) -> bool {
    fn arguments(expr: &ResolvedExpr, op: MapOp) -> Option<&[ResolvedExpr]> {
        let ResolvedExprKind::Call {
            callee,
            instance: None,
            type_arguments,
            args,
        } = &expr.kind
        else {
            return None;
        };
        (callee.as_str() == op.id()
            && type_arguments.as_slice() == [ResolvedType::I64, ResolvedType::I64])
            .then_some(args.as_slice())
    }

    fn same_binding(a: &ResolvedExpr, b: &ResolvedExpr) -> bool {
        matches!((&a.kind, &b.kind), (ResolvedExprKind::Place(x), ResolvedExprKind::Place(y))
            if x.projections.is_empty() && y.projections.is_empty() && x.root == y.root)
    }

    let Some([map, key]) = arguments(condition, MapOp::Has) else {
        return false;
    };
    let ResolvedExprKind::Block { statements, tail } = &hit.kind else {
        return false;
    };
    let Some([source, index, fallback]) = arguments(tail, MapOp::GetOr) else {
        return false;
    };
    statements.is_empty()
        && matches!(fallback.kind, ResolvedExprKind::Int(0))
        && same_binding(map, source)
        && same_binding(key, index)
}

impl<O: COutput> CEmitter<'_, O> {
    pub(super) fn emit_typed_map_op(
        &mut self,
        op: MapOp,
        types: &[ResolvedType],
        args: &[ResolvedExpr],
        result_type: &ResolvedType,
        expression: &ExpressionId,
        map_place: Option<usize>,
    ) -> Result<CValue, Diagnostic> {
        if let Some(legacy) = op.legacy(types) {
            return self.emit_string_op(legacy, args, result_type, expression);
        }
        let (params, result) = op
            .operand_signature(types)
            .ok_or_else(|| backend_error("invalid typed collection signature"))?;
        self.require_type(result_type, &result, "typed collection result")?;
        let mut arguments = Vec::new();
        for (index, arg) in args.iter().enumerate() {
            if index == 1 && op.keyed() && params[1].ty == ResolvedType::String {
                if let Some(key) = self.emit_key_in_place(args)? {
                    arguments.push(key);
                    continue;
                }
            }
            let value = self.emit_expr(arg)?;
            self.require_type(&value.ty, &params[index].ty, "typed collection operand")?;
            arguments.push(if params[index].ownership == hir::OwnershipMode::Own {
                self.stage_bytes_call_argument(
                    expression,
                    index,
                    arg,
                    hir::OwnershipMode::Own,
                    value,
                )?
            } else {
                value
            });
        }
        let temporary = if is_direct_plan_owned(self.program, result_type) {
            self.bytes_plan
                .ok_or_else(|| backend_error("collection producer has no cleanup plan"))?
                .value(&crate::cleanup_plan::StorageId::Temporary(
                    expression.clone(),
                ))?
                .to_owned()
        } else {
            self.temporary(result_type)?
        };
        let atom = |i: usize| -> Result<String, Diagnostic> {
            Ok(format!(
                "(spx_map_atom_v2){{.{} = {}}}",
                atom_member(&arguments[i].ty)?,
                arguments[i].code
            ))
        };
        let owner = || arguments[0].code.as_str();
        let text = key_form(&arguments);
        let key = || -> Result<String, Diagnostic> {
            if text.is_empty() {
                atom(1)
            } else {
                Ok(arguments[1].code.clone())
            }
        };
        match (op, map_place) {
            (MapOp::Has, Some(place)) => {
                self.line(&format!("spx_map_place spx_hit_{place} = {{0}};"));
                self.line(&format!(
                    "{temporary} = spx_collection_search_v2({}, {}, NULL, &spx_hit_{place}, false);",
                    owner(),
                    key()?
                ));
            }
            (MapOp::GetOr, Some(place)) => {
                self.line(&format!(
                    "{temporary} = spx_map_place_v2({}, spx_hit_{place})->value.i64;",
                    owner()
                ));
            }
            (_, Some(_)) => return Err(backend_error("unexpected shared map search")),
            (MapOp::New | MapOp::SetNew, None) => {
                let value_tag = if op.is_set() { 3 } else { tag(&types[1])? };
                self.line(&format!(
                    "spx_status = spx_collection_new_v2(spx_ctx, {}, {}, {}, &{temporary});",
                    tag(&types[0])?,
                    value_tag,
                    arguments[0].code
                ));
                self.emit_operation_failure_check()?;
            }
            (MapOp::Len | MapOp::SetLen, None) => {
                self.line(&format!("{temporary} = {}->len;", owner()))
            }
            (MapOp::Has | MapOp::SetHas, None) => self.line(&format!(
                "{temporary} = spx_collection_find{text}_v2({}, {});",
                owner(),
                key()?
            )),
            (MapOp::GetOr | MapOp::KeyAt | MapOp::ValueAt | MapOp::SetKeyAt, None) => {
                let out_atom = format!("{temporary}_atom");
                self.line(&format!("spx_map_atom_v2 {out_atom} = {{0}};"));
                if op == MapOp::GetOr {
                    self.line(&format!(
                        "{out_atom} = spx_collection_get{text}_v2({}, {}, {});",
                        owner(),
                        key()?,
                        atom(2)?
                    ));
                    if *result_type == ResolvedType::String {
                        self.emit_text_allocation_check(&format!("{out_atom}.text"))?;
                    }
                } else {
                    self.line(&format!(
                        "spx_status = spx_collection_at_v2(spx_ctx, {}, {}, {}, &{out_atom});",
                        owner(),
                        arguments[1].code,
                        if matches!(op, MapOp::KeyAt | MapOp::SetKeyAt) {
                            "true"
                        } else {
                            "false"
                        }
                    ));
                    self.emit_operation_failure_check()?;
                }
                self.line(&format!(
                    "{temporary} = {out_atom}.{};",
                    atom_member(result_type)?
                ));
            }
            _ => {
                let plan = self
                    .bytes_plan
                    .ok_or_else(|| backend_error("collection reopen has no cleanup plan"))?;
                let (source, flag, _) = plan.call_argument(expression, 0)?;
                let (source, flag) = (source.to_owned(), flag.to_owned());
                if source != owner() {
                    return Err(backend_error(
                        "collection reopen operand is not canonical argument",
                    ));
                }
                if matches!(op, MapOp::Remove | MapOp::SetRemove) {
                    self.line(&format!(
                        "{temporary} = spx_collection_remove{text}_v2({source}, {});",
                        key()?
                    ));
                } else {
                    let value = if op == MapOp::SetInsert {
                        "(spx_map_atom_v2){.boolean=true}".into()
                    } else {
                        atom(2)?
                    };
                    self.line(&format!("spx_status = spx_collection_put{text}_v2(spx_ctx, {source}, {}, {value}, {}, &{temporary});",key()?,if op==MapOp::Add{"true"}else{"false"}));
                    self.emit_operation_failure_check()?;
                }
                self.line(&format!("{flag} = false;"));
                self.line(&format!("{source} = NULL;"));
            }
        }
        let code = if is_direct_plan_owned(self.program, result_type) {
            // The helper writes the producer slot only on success. Execute its
            // authenticated initialization and subsequent result transfer once
            // before exposing that owner to a binding, field, or staged call.
            self.apply_owned_plan_at_value(
                expression,
                &CValue {
                    code: temporary.clone(),
                    ty: result_type.clone(),
                },
            )?;
            self.bytes_plan
                .and_then(|plan| plan.result_at(expression))
                .ok_or_else(|| {
                    backend_error("owned collection operation has no canonical result transfer")
                })?
                .to_owned()
        } else {
            temporary
        };
        Ok(CValue {
            code,
            ty: result_type.clone(),
        })
    }
}
