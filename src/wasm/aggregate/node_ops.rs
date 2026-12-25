//! Nodes of Recursive Variants v1 (`docs/RECURSIVE-VARIANTS-V1.md`) in the memory
//! of a Web module, where `node_memory.txt` makes them.
//!
//! A case field holds the address of its node. The value of a node call is that
//! address too: the call has four bytes of the frame for it, and only the field
//! that the call belongs to reads them.

use super::*;
use crate::recursive_variants;
use crate::variant_layout::VariantFieldValueKind;

pub(super) const STATUS_NODE_LIMIT: i32 = 37;
/// Bytes and alignment of the address of a node.
pub(super) const HANDLE: (u32, u32) = (4, 4);

/// Refuse a program whose module has no memory for nodes.
pub(in crate::wasm) fn require_web_package(
    program: &ResolvedProgram,
    web_package: bool,
) -> Result<(), Diagnostic> {
    if web_package || !recursive_variants::program_uses(program) {
        return Ok(());
    }
    Err(Diagnostic::io(
        "SPX-W130",
        "a recursive variant needs the memory of a Web package",
    )
    .with_help("a program with a recursive variant builds only for `--target web` without `--export`; use that target, or run the program with `semaprax run` or build a native target"))
}

/// Where the emitter finds the function that makes a node.
pub(super) fn new_id() -> DeclarationId {
    DeclarationId::new("core.node.wasm.new.v1")
}

/// The function that gives a node a text.
pub(super) fn text_id() -> DeclarationId {
    DeclarationId::new("core.node.wasm.text.v1")
}

/// The function that frees the nodes of the call before.
pub(super) fn reset_id() -> DeclarationId {
    DeclarationId::new("core.node.wasm.reset.v1")
}

/// Whether the field that `binding` names in `case` of `ty` refers to a node.
pub(super) fn is_node_field(
    variant_layouts: &VariantLayoutCache,
    ty: &ResolvedType,
    case: &DeclarationId,
    field: &DeclarationId,
) -> Result<bool, Diagnostic> {
    Ok(variant_layouts
        .layout(ty)?
        .case(case)
        .and_then(|case| case.field(field))
        .is_some_and(|field| field.value_kind == VariantFieldValueKind::Node))
}

impl Emitter<'_> {
    pub(super) fn emit_node(
        &mut self,
        expr: &ResolvedExpr,
        value: &ResolvedExpr,
    ) -> Result<Value, Diagnostic> {
        let make = *self
            .function_indexes
            .get(&FunctionExecutionId::Monomorphic(new_id()))
            .ok_or_else(|| error("recursive variant node function is missing"))?;
        let source = self.emit_expr(value)?;
        if matches!(source, Value::Bottom) {
            return Ok(source);
        }
        require_type(value_type(&source), &expr.ty, "recursive variant node")?;
        let Value::Aggregate { pointer: from, .. } = source else {
            return Err(error("recursive variant node has a scalar value"));
        };
        let size = variant_layout(self.variant_layouts, &expr.ty)?.size;
        let handle = self.plan.expr_pointer(expr)?;
        self.emit_pointer(handle);
        self.emit_pointer(from);
        self.output.push(0x41);
        write_i64(self.output, i64::from(size));
        self.output.push(0x10);
        write_u32(self.output, make);
        self.output.extend([0x36, 0x02, 0x00]); // i32.store
        self.emit_pointer(handle);
        self.output.extend([0x28, 0x02, 0x00, 0x45]); // i32.load, i32.eqz
        self.emit_vec_failure_if(expr, STATUS_NODE_LIMIT)?;
        Ok(Value::Aggregate {
            pointer: handle,
            ty: expr.ty.clone(),
        })
    }

    /// The text of one field: a `str` that the module keeps for the node. The
    /// operand stays with its owner or in its planned temporary.
    pub(super) fn emit_node_text(
        &mut self,
        expr: &ResolvedExpr,
        value: &ResolvedExpr,
    ) -> Result<Value, Diagnostic> {
        let make = *self
            .function_indexes
            .get(&FunctionExecutionId::Monomorphic(text_id()))
            .ok_or_else(|| error("recursive variant text function is missing"))?;
        let source = self.emit_expr(value)?;
        if matches!(source, Value::Bottom) {
            return Ok(source);
        }
        self.require_scalar(&source, &ResolvedType::String, "recursive variant text")?;
        self.apply_call_commit(&expr.id)?;
        let local = self.plan.expr_scalar(expr)?;
        self.get_scalar(&source);
        self.output.push(0x10);
        write_u32(self.output, make);
        self.output.push(0x22); // local.tee
        write_u32(self.output, local);
        self.output.push(0x50); // i64.eqz
        self.emit_vec_failure_if(expr, STATUS_NODE_LIMIT)?;
        Ok(Value::Scalar {
            local,
            ty: expr.ty.clone(),
        })
    }

    /// Stores the address that a node call gave into its field.
    pub(super) fn store_node(&mut self, field: Pointer, node: &Value) -> Result<(), Diagnostic> {
        match node {
            Value::Bottom => Ok(()),
            Value::Aggregate { pointer, .. } => {
                self.emit_pointer(field);
                self.emit_pointer(*pointer);
                self.output.extend([0x28, 0x02, 0x00, 0x36, 0x02, 0x00]);
                Ok(())
            }
            _ => Err(error("recursive variant field has a scalar value")),
        }
    }

    /// A binding of a node reads it where it is, since nothing writes to a node.
    pub(super) fn bind_node(
        &mut self,
        binding: &crate::hir::ResolvedBinding,
        field: Pointer,
    ) -> Result<Value, Diagnostic> {
        let local = self
            .plan
            .scalar_bindings
            .get(&binding.id)
            .copied()
            .ok_or_else(|| error(format!("missing match binding `{}`", binding.id)))?;
        self.emit_pointer(field);
        self.output.extend([0x28, 0x02, 0x00, 0x21]); // i32.load, local.set
        write_u32(self.output, local);
        Ok(Value::Aggregate {
            pointer: Pointer { local, offset: 0 },
            ty: binding.ty.clone(),
        })
    }
}
