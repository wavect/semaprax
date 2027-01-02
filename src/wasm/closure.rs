//! Closure-only aggregate carrier and environment adapters. Legacy function
//! values retain their original table-index ABI when no closure is retained.
use super::*;

pub(super) fn adapter_types(
    program: &ResolvedProgram,
    plan: &function_value::TablePlan,
    types: &mut Vec<Signature>,
    indexes: &mut HashMap<Signature, u32>,
) -> Result<Vec<u32>, Diagnostic> {
    if !plan.closure_profile {
        return Ok(Vec::new());
    }
    plan.targets
        .iter()
        .map(|target| {
            let signature = crate::hir::function_value::signature(target)
                .ok_or_else(|| error("closure adapter target signature is invalid"))?;
            let mut abi = function_value::abi_signature(program, &signature)?;
            abi.params.insert(0, I32);
            Ok(intern_type(abi, types, indexes))
        })
        .collect()
}

/// These wrappers have `(environment, authored arguments, result out)->status`.
/// Each environment slot has its target-authenticated scalar type; no runtime
/// tag or ambient memory allocation participates in capture interpretation.
pub(super) fn append_adapters(
    program: &ResolvedProgram,
    code: &mut Vec<u8>,
    plan: &function_value::TablePlan,
    indexes: &HashMap<FunctionExecutionId, u32>,
) -> Result<(), Diagnostic> {
    if !plan.closure_profile {
        return Ok(());
    }
    for target in &plan.targets {
        let mut body = vec![0]; // no locals
        if let Some(captures) = plan.captures.get(&target.id) {
            let cells = crate::hir::closure::composed::capture_cells(captures.iter());
            for (ordinal, ty) in cells.into_iter().zip(captures) {
                body.extend([0x20, 0x00]);
                if matches!(ty, ResolvedType::Function { .. }) {
                    // The cells from here on have the layout of a carrier. The
                    // body only invokes it, so its tail is never read.
                    body.push(0x41);
                    write_i64(&mut body, 8 + ordinal as i64 * 8);
                    body.push(0x6a);
                    continue;
                }
                let (opcode, align) = load(program, ty)?;
                body.push(opcode);
                write_u32(&mut body, align);
                write_u32(&mut body, 8 + ordinal as u32 * 8);
            }
        }
        for index in 1..=target.params.len() + 1 {
            body.push(0x20);
            write_u32(&mut body, index as u32);
        }
        body.push(0x10);
        write_u32(
            &mut body,
            *indexes
                .get(&FunctionExecutionId::Monomorphic(target.id.clone()))
                .ok_or_else(|| error("closure adapter body is not indexed"))?,
        );
        body.push(0x0b);
        write_u32(code, body.len() as u32);
        code.extend(body);
    }
    Ok(())
}

fn load(program: &ResolvedProgram, ty: &ResolvedType) -> Result<(u8, u32), Diagnostic> {
    match scalar_wasm_type(program, ty)? {
        I64 => Ok((0x29, 3)),
        F32 => Ok((0x2a, 2)),
        F64 => Ok((0x2b, 3)),
        I32 => Ok((0x28, 2)),
        _ => Err(error("closure capture scalar type is invalid")),
    }
}

impl Emitter<'_> {
    pub(super) fn closure_profile(&self) -> bool {
        crate::hir::closure::requires_runtime_closures(self.program)
    }

    fn closure_destination(&self, expression: &ResolvedExpr) -> Result<Pointer, Diagnostic> {
        self.plan.expr_pointer(expression)
    }

    pub(super) fn emit_closure_reference(
        &mut self,
        expression: &ResolvedExpr,
        target: &DeclarationId,
    ) -> Result<Value, Diagnostic> {
        let pointer = self.closure_destination(expression)?;
        self.fill(pointer, 0, 80);
        self.emit_pointer(pointer);
        self.output.push(0x41);
        write_i64(
            self.output,
            i64::from(
                *self
                    .function_tables
                    .get(target)
                    .ok_or_else(|| error("closure carrier target is absent"))?,
            ),
        );
        self.output.extend([0x36, 0x02, 0x00]);
        Ok(Value::Aggregate {
            pointer,
            ty: expression.ty.clone(),
        })
    }

    pub(super) fn emit_closure(&mut self, expression: &ResolvedExpr) -> Result<Value, Diagnostic> {
        let ResolvedExprKind::Closure { captures, .. } = &expression.kind else {
            return Err(error("closure lowering received another expression"));
        };
        let value = self
            .emit_closure_reference(expression, &crate::hir::closure::closure_id(&expression.id))?;
        let Value::Aggregate { pointer, .. } = &value else {
            unreachable!()
        };
        let cells = crate::hir::closure::composed::capture_cells(
            captures.iter().map(|capture| &capture.binding.ty),
        );
        for (ordinal, capture) in cells.into_iter().zip(captures) {
            let snapshot = self.emit_expr(&capture.value)?;
            if matches!(capture.binding.ty, ResolvedType::Function { .. }) {
                let Value::Aggregate {
                    pointer: source,
                    ty,
                } = &snapshot
                else {
                    return Err(error("captured callable has no closure carrier"));
                };
                require_type(ty, &capture.binding.ty, "captured callable")?;
                // Table index and environment are contiguous in both places.
                let cell = ordinal as u32 * 8;
                self.copy_bytes(
                    &capture.binding.ty,
                    Pointer {
                        local: pointer.local,
                        offset: pointer.offset + 8 + cell,
                    },
                    *source,
                    72 - cell,
                );
                continue;
            }
            self.require_scalar(&snapshot, &capture.binding.ty, "closure snapshot")?;
            self.emit_pointer(Pointer {
                local: pointer.local,
                offset: pointer.offset + 8 + ordinal as u32 * 8,
            });
            self.get_scalar(&snapshot);
            self.store_scalar(&capture.binding.ty);
        }
        if expression.ty.is_once_function() {
            self.apply_call_commit(&expression.id)?;
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    #[test]
    fn wasm_closures_failure_retains_status_output_sentinel_and_restores_frames() {
        let source = r#"
module test.wasm_closure_failure;
@id("closure.probe") fn probe(divisor:i64)->i64 {
    let numerator=42;
    let callback=fn(value:i64)->i64 { numerator/value };
    callback(divisor)
}
@id("app.main") fn main()->i64 { probe(2) }
"#;
        closure_failure_probe(source, 21, None);
    }

    #[test]
    fn wasm_mutable_closures_failure_retains_output_and_restores_frames() {
        let source = r#"
module test.wasm_mutable_failure;
@id("closure.divide") fn divide(state:i64,divisor:i64)->i64 { state/divisor }
@id("closure.probe") fn probe(divisor:i64)->i64 {
    let state=42;
    let mut callback=mut fn(value:i64)->i64 { divide(state,value) };
    let first=callback(2);
    callback(divisor)
}
@id("app.main") fn main()->i64 { probe(2) }
"#;
        closure_failure_probe(source, 10, Some(21));
    }

    fn closure_failure_probe(source: &str, expected: i64, prior_state: Option<i64>) {
        let checked = crate::check(source, "closure-failure.spx").unwrap();
        let program = crate::hir::resolve(&checked).unwrap();
        let receiver_check = prior_state.map(|expected| {
            let function = program.functions.iter().find(|f| f.id.as_str() == "closure.probe").unwrap();
            let ResolvedExprKind::Block { statements, .. } = &function.body.kind else { panic!() };
            let binding = statements.iter().find_map(|s| match s {
                ResolvedStatement::Let { binding, .. } if binding.ty.is_mut_function() => Some(binding),
                _ => None,
            }).unwrap();
            let layouts = VariantLayoutCache::build(&program, VariantTarget::Wasm32).unwrap();
            let plan = FunctionPlan::build(&program, function, &layouts).unwrap();
            let offset = plan.aggregate_bindings[&binding.id];
            format!("const receiver=top-{}+{}; if(view.getBigInt64(receiver+8,true)!=={}n)throw Error('failed transition committed receiver state'); if(view.getUint32(receiver+4,true)!==0)throw Error('failure retained active guard');", plan.frame_size, offset, expected)
        }).unwrap_or_default();
        let bytes = emit_profile(&program, true, false).unwrap();
        assert_eq!(bytes, emit_profile(&program, true, false).unwrap());
        let available = Command::new("node").arg("--version").output().is_ok();
        assert!(available || std::env::var_os("SPX_REQUIRE_NODE").is_none());
        if !available {
            return;
        }
        let root = std::env::temp_dir().join(format!(
            "semaprax-closure-failure-{}-{expected}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("module.wasm"), bytes).unwrap();
        let name = function_value::hex_identity(&DeclarationId::new("closure.probe"));
        let script = format!(
            r#"
import {{readFile}} from 'node:fs/promises';
const bytes=await readFile(new URL('./module.wasm',import.meta.url));
const fail=()=>{{throw Error('unexpected host operation')}};
const {{instance}}=await WebAssembly.instantiate(bytes,{{env:{{spx_add:fail,spx_sub:fail,spx_mul:fail,spx_div:fail,spx_rem:fail,spx_neg:fail,spx_contract_fail:fail}}}});
const output=2048,memory=instance.exports.__spx_test_memory,view=new DataView(memory.buffer);
const top=instance.exports.__spx_test_shadow_stack.value;
for(let run=0;run<3;run++){{
  new Uint8Array(memory.buffer,output,8).fill(0xa5);
  const status=instance.exports.__spx_test_{name}(0n,output);
  if(status!=={status})throw Error(`wrong closure failure status ${{status}}`);
  {receiver_check}
  for(const byte of new Uint8Array(memory.buffer,output,8))if(byte!==0xa5)throw Error('failure published provisional result');
  if(instance.exports.__spx_test_shadow_stack.value!==top)throw Error('failure leaked closure frame');
  if(instance.exports.__spx_test_{name}(2n,output)!==0||view.getBigInt64(output,true)!=={expected}n)throw Error('success after failure changed');
  if(instance.exports.__spx_test_shadow_stack.value!==top)throw Error('success leaked closure frame');
}}
"#,
            status = STATUS_DIV_ZERO,
            expected = expected
        );
        std::fs::write(root.join("probe.mjs"), script).unwrap();
        let output = Command::new("node")
            .arg(root.join("probe.mjs"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
