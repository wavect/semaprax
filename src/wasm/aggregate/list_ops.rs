//! Self-contained Core Wasm carrier for the narrow immutable `List<i64>` lane.
//!
//! Zero is Nil. Every Cons occupies one 16-byte cell above the private shadow
//! stack: head:i64, length:u32, tail:i32. A root entry resets the bump cursor
//! to its start, page one of a Web module; memory grows as needed, and cells are never modified after
//! construction. Thus a copied list and an exposed tail safely share nodes.
//!
//! That heap needs the memory for itself. In a Web package whose program has
//! anything beside its lists, the cells live in blocks of the module memory that
//! `list_memory.txt` describes.

use super::*;
use crate::list_ops::{self, ListOp};

/// Where the heap of a Web module starts, unless its frames need more room. A test
/// module has its own data there.
pub(super) const HEAP_START: u32 = 65_536;
const CELL_BYTES: i64 = 16;

/// Whether `program` has nothing beside its lists and scalars.
pub(in crate::wasm) fn is_closed(program: &ResolvedProgram) -> bool {
    outside_closed_profile(program, false).is_none()
}

pub(in crate::wasm) fn emit_closed_list(
    program: &ResolvedProgram,
    has_public_adapter: bool,
) -> Result<Vec<u8>, Diagnostic> {
    crate::hir::validate(program)?;
    require_closed(program, has_public_adapter)?;
    super::emit_profile(program, false, false)
}

/// Refuse a list where its heap would share the memory with other values.
pub(super) fn require_closed(
    program: &ResolvedProgram,
    has_public_adapter: bool,
) -> Result<(), Diagnostic> {
    if let Some(other) = outside_closed_profile(program, has_public_adapter) {
        return Err(Diagnostic::io(
            "SPX-W130",
            "immutable List requires the closed pure Core Wasm profile",
        )
        .with_help(format!(
            "this module has {other}, and a `List` beside that builds only for `--target web` without `--export`; use that target, keep the items in a `Vec<i64>`, which builds beside it, or run the program with `semaprax run` or build a native target"
        )));
    }
    Ok(())
}

/// Where the emitter finds the function of `list_memory.txt` that makes a cell.
pub(super) fn cell_id() -> DeclarationId {
    DeclarationId::new("core.list.wasm.cell.v1")
}

/// The function that frees the cells of the call before.
pub(super) fn reset_id() -> DeclarationId {
    DeclarationId::new("core.list.wasm.reset.v1")
}

/// Whether the module makes its cells in [`cell_id`].
pub(super) fn has_cells(indexes: &HashMap<FunctionExecutionId, u32>) -> bool {
    indexes.contains_key(&FunctionExecutionId::Monomorphic(cell_id()))
}

/// What `program` has that the closed `List` profile lacks, if anything.
fn outside_closed_profile(program: &ResolvedProgram, has_public_adapter: bool) -> Option<String> {
    let authored = program.types.iter().find(|item| {
        !program
            .declarations
            .declaration(&item.id)
            .is_some_and(|indexed| {
                indexed.identity_origin == crate::hir::IdentityOrigin::CompilerOwned
            })
    });
    let fixed = [
        (has_public_adapter, "an `--export` profile"),
        (!program.permits.is_empty(), "a permit"),
        (!program.agents.is_empty(), "an agent"),
        (!program.interfaces.is_empty(), "an interface"),
        (
            !program.function_templates.is_empty() || !program.function_instances.is_empty(),
            "a generic function",
        ),
        (
            program
                .functions
                .iter()
                .any(|function| !function.effects.is_empty()),
            "a function with effects",
        ),
    ];
    if let Some((_, other)) = fixed.iter().find(|(present, _)| *present) {
        return Some((*other).to_owned());
    }
    if let Some(item) = authored {
        return Some(format!("the type `{}`", item.name));
    }
    let values = [
        (
            crate::wasm::program_uses_byte_data(program),
            "`Bytes` or byte slices",
        ),
        (crate::wasm::program_uses_vec(program), "a `Vec`"),
        (crate::wasm::program_uses_box(program), "a `Box`"),
        (map_collections::uses(program), "a `Map` or `Set`"),
        (crate::wasm::program_uses_strings(program), "text values"),
        (
            crate::hir::closure::requires_runtime_closures(program),
            "a closure",
        ),
    ];
    values
        .iter()
        .find(|(present, _)| *present)
        .map(|(_, other)| (*other).to_owned())
}

/// The bump cursor of a program with lists, whose heap starts at `start`.
pub(super) fn append_heap_global(
    globals: &mut Vec<u8>,
    start: Option<u32>,
    base: u32,
) -> Option<u32> {
    let start = start?;
    globals.extend([I32, 0x01, 0x41]);
    write_i64(globals, i64::from(start));
    globals.push(0x0b);
    Some(base + call_admission::global_count())
}

pub(in crate::wasm) fn emit_heap_reset(body: &mut Vec<u8>, global: Option<u32>, start: u32) {
    let Some(global) = global else { return };
    body.push(0x41);
    write_i64(body, i64::from(start));
    body.push(0x24);
    write_u32(body, global);
}

impl Emitter<'_> {
    pub(super) fn emit_list_op(
        &mut self,
        expr: &ResolvedExpr,
        op: ListOp,
        type_arguments: &[ResolvedType],
        args: &[ResolvedExpr],
    ) -> Result<Value, Diagnostic> {
        if let (ListOp::Node, [ty], [value]) = (op, type_arguments, args) {
            require_type(&expr.ty, ty, "recursive variant node")?;
            return self.emit_node(expr, value);
        }
        if let (ListOp::Text, [], [value]) = (op, type_arguments, args) {
            require_type(&expr.ty, &ResolvedType::Str, "recursive variant text")?;
            return self.emit_node_text(expr, value);
        }
        if !type_arguments.is_empty() || args.len() != op.argument_count() {
            return Err(error("immutable List operation has invalid resolved shape"));
        }
        require_type(
            &expr.ty,
            &op.resolved_return_type(),
            "immutable List result",
        )?;
        match op {
            ListOp::Node | ListOp::Text => {
                Err(error("recursive variant node has invalid resolved shape"))
            }
            ListOp::Nil => {
                let local = self.plan.expr_scalar(expr)?;
                self.output.extend([0x41, 0x00, 0x21]);
                write_u32(self.output, local);
                Ok(Value::Scalar {
                    local,
                    ty: expr.ty.clone(),
                })
            }
            ListOp::Cons if has_cells(self.function_indexes) => self.emit_list_cell(expr, args),
            ListOp::Cons => {
                let heap = self.list_heap_global.ok_or_else(|| {
                    Diagnostic::io("SPX-W130", "immutable List heap is unavailable")
                })?;
                self.emit_list_cons(expr, args, heap)
            }
            ListOp::Uncons => self.emit_list_uncons(expr, args),
        }
    }

    fn emit_list_cell(
        &mut self,
        expr: &ResolvedExpr,
        args: &[ResolvedExpr],
    ) -> Result<Value, Diagnostic> {
        let cell = *self
            .function_indexes
            .get(&FunctionExecutionId::Monomorphic(cell_id()))
            .ok_or_else(|| error("immutable List cell function is missing"))?;
        let head = self.emit_expr(&args[0])?;
        self.require_scalar(&head, &ResolvedType::I64, "immutable List head")?;
        let tail = self.emit_expr(&args[1])?;
        self.require_scalar(&tail, &list_ops::resolved_list(), "immutable List tail")?;
        let local = self.plan.expr_scalar(expr)?;
        self.get_scalar(&head);
        self.get_scalar(&tail);
        self.output.push(0x10);
        write_u32(self.output, cell);
        self.output.push(0x22); // local.tee
        write_u32(self.output, local);
        self.output.extend([0x41, 0x7f, 0x46]); // i32.const -1, i32.eq
        self.emit_vec_failure_if(expr, STATUS_LIST_LENGTH_LIMIT)?;
        self.output.push(0x20);
        write_u32(self.output, local);
        self.output.push(0x45); // i32.eqz
        self.emit_vec_failure_if(expr, STATUS_LIST_MEMORY_LIMIT)?;
        Ok(Value::Scalar {
            local,
            ty: expr.ty.clone(),
        })
    }

    fn emit_list_cons(
        &mut self,
        expr: &ResolvedExpr,
        args: &[ResolvedExpr],
        heap: u32,
    ) -> Result<Value, Diagnostic> {
        let head = self.emit_expr(&args[0])?;
        self.require_scalar(&head, &ResolvedType::I64, "immutable List head")?;
        let tail = self.emit_expr(&args[1])?;
        self.require_scalar(&tail, &list_ops::resolved_list(), "immutable List tail")?;
        let local = self.plan.expr_scalar(expr)?;

        // Address zero is valid linear memory. Its load is discarded for Nil,
        // while a nonzero tail always points at a previously initialized cell.
        self.output.extend([0x41, 0x00]);
        self.get_scalar(&tail);
        self.output.extend([0x28, 0x02, 0x08]);
        self.get_scalar(&tail);
        self.output.extend([0x45, 0x1b, 0x41]);
        write_i64(self.output, crate::immutable_list::MAX_LENGTH as i64);
        self.output.push(0x4f); // i32.ge_u
        self.emit_vec_failure_if(expr, STATUS_LIST_LENGTH_LIMIT)?;

        // The final 16-byte address is reserved so cursor arithmetic never
        // wraps u32, even on an engine whose maximum is the full 4 GiB.
        self.output.push(0x23);
        write_u32(self.output, heap);
        self.output.push(0x41);
        write_i64(self.output, -16);
        self.output.push(0x4f); // i32.ge_u
        self.emit_vec_failure_if(expr, STATUS_LIST_MEMORY_LIMIT)?;

        // The heap starts on a page boundary and advances by 16 bytes.
        // Each cell fits in its starting page. Compare page numbers because
        // converting 65,536 pages to an i32 byte count would wrap to zero.
        self.output.push(0x23);
        write_u32(self.output, heap);
        self.output.extend([0x41, 0x10, 0x76]); // i32.const 16, i32.shr_u
        self.output.extend([0x3f, 0x00, 0x4f]); // memory.size 0, i32.ge_u
        self.output
            .extend([0x04, I32, 0x41, 0x01, 0x40, 0x00, 0x41]);
        write_i64(self.output, -1);
        self.output.extend([0x46, 0x05, 0x41, 0x00, 0x0b]);
        self.emit_vec_failure_if(expr, STATUS_LIST_MEMORY_LIMIT)?;

        self.output.push(0x23);
        write_u32(self.output, heap);
        self.get_scalar(&head);
        self.output.extend([0x37, 0x03, 0x00]); // head at +0

        self.output.push(0x23);
        write_u32(self.output, heap);
        self.output.extend([0x41, 0x00]);
        self.get_scalar(&tail);
        self.output.extend([0x28, 0x02, 0x08]);
        self.get_scalar(&tail);
        self.output
            .extend([0x45, 0x1b, 0x41, 0x01, 0x6a, 0x36, 0x02, 0x08]);

        self.output.push(0x23);
        write_u32(self.output, heap);
        self.get_scalar(&tail);
        self.output.extend([0x36, 0x02, 0x0c]); // tail at +12

        self.output.push(0x23);
        write_u32(self.output, heap);
        self.output.push(0x21);
        write_u32(self.output, local);
        self.output.push(0x23);
        write_u32(self.output, heap);
        self.output.push(0x41);
        write_i64(self.output, CELL_BYTES);
        self.output.push(0x6a);
        self.output.push(0x24);
        write_u32(self.output, heap);
        Ok(Value::Scalar {
            local,
            ty: expr.ty.clone(),
        })
    }

    fn emit_list_uncons(
        &mut self,
        expr: &ResolvedExpr,
        args: &[ResolvedExpr],
    ) -> Result<Value, Diagnostic> {
        let list = self.emit_expr(&args[0])?;
        self.require_scalar(&list, &list_ops::resolved_list(), "immutable List operand")?;
        let layout = variant_layout(self.variant_layouts, &expr.ty)?;
        if layout.variant.as_str() != list_ops::STEP_ID
            || layout.cases.len() != 2
            || layout.cases[0].case.as_str() != list_ops::NIL_CASE_ID
            || layout.cases[1].case.as_str() != list_ops::CONS_CASE_ID
        {
            return Err(error("immutable ListStep layout is not canonical"));
        }
        let fields = &layout.cases[1].fields;
        if fields.len() != 2
            || fields[0].field.as_str() != list_ops::HEAD_ID
            || fields[1].field.as_str() != list_ops::TAIL_ID
        {
            return Err(error("immutable ListStep payload is not canonical"));
        }
        let pointer = self.plan.expr_pointer(expr)?;
        self.fill(pointer, 0, layout.size);
        self.get_scalar(&list);
        self.output.extend([0x04, 0x40]);
        self.emit_pointer(pointer);
        self.output.extend([0x41, 0x01, 0x36, 0x02, 0x00]);
        self.emit_pointer(pointer);
        self.get_scalar(&list);
        self.output.extend([0x29, 0x03, 0x00, 0x37, 0x03]);
        write_u32(self.output, layout.payload_offset + fields[0].offset);
        self.emit_pointer(pointer);
        self.get_scalar(&list);
        self.output.extend([0x28, 0x02, 0x0c, 0x36, 0x02]);
        write_u32(self.output, layout.payload_offset + fields[1].offset);
        self.output.push(0x0b);
        Ok(Value::Aggregate {
            pointer,
            ty: expr.ty.clone(),
        })
    }
}
