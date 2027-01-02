//! Lower an admitted `tasks { ... }` block to one typed frame and one call
//! thunk. The runtime chooses the schedule; this file fixes the calls, their
//! argument snapshots and the dependencies between them.
//!
//! The thunk and the call site derive the same graph from the same HIR, so a
//! site can only name a thunk that `emit_graphs` has already written. A block
//! that is refused here keeps its ordinary left-to-right lowering.
//!
//! When a row moves an owned `Bytes`, the graph ends before the first such row.
//! The caller joins that prefix, then emits the move and every later row once
//! in source order.
use super::super::{CFunction, NativeEmissionContext};
use super::*;
use crate::hir::{ResolvedBinding, ResolvedFunction, ResolvedProgram};
use std::collections::HashMap;

const MAX_TASKS: usize = 32;
const MAX_ARGUMENTS: usize = 8;

enum Argument<'x> {
    /// Copied into the frame before any task starts.
    Snapshot(&'x ResolvedExpr),
    /// Read from the result field of this earlier task.
    Result(usize),
}

struct Node<'x> {
    binding: &'x ResolvedBinding,
    target: &'x CFunction,
    arguments: Vec<Argument<'x>>,
    /// Bit `n` is set when this call reads the result of task `n`.
    dependencies: u32,
}

fn scalar(ty: &ResolvedType) -> bool {
    hir::is_scalar_resolved_type(ty)
}

/// Only the bounded-fold checker can admit the actual reader body. This
/// signature match also keeps stream views out of worker argument frames.
fn reader_signature(target: &CFunction) -> bool {
    use hir::OwnershipMode::{Borrow, Value};
    use ResolvedType::{SliceU8, I64};
    target.return_type == I64
        && matches!(
            (target.params.as_slice(), target.param_ownerships.as_slice()),
            ([SliceU8], [Borrow])
                | ([SliceU8, I64], [Borrow, Value])
                | ([I64, SliceU8], [Value, Borrow])
        )
}

/// Whether `value` calls a function that takes one owned `Bytes`.
fn moves_bytes(functions: &HashMap<FunctionExecutionId, CFunction>, value: &ResolvedExpr) -> bool {
    let ResolvedExprKind::Call {
        callee,
        instance: None,
        ..
    } = &value.kind
    else {
        return false;
    };
    functions
        .get(&FunctionExecutionId::Monomorphic(callee.clone()))
        .is_some_and(|target| {
            target.params.as_slice() == [ResolvedType::Bytes]
                && target.param_ownerships.as_slice() == [hir::OwnershipMode::Own]
        })
}

/// The graph of `block`, or `None` when it must run as an ordinary block. Its
/// nodes are the leading rows of the block: all of them, or those before the
/// first row that moves an owned `Bytes`.
fn graph<'x>(
    program: &ResolvedProgram,
    functions: &'x HashMap<FunctionExecutionId, CFunction>,
    profile: NativeOutputProfile,
    block: &'x ResolvedExpr,
    statements: &'x [ResolvedStatement],
) -> Option<(Vec<Node<'x>>, bool)> {
    if !matches!(block.kind, ResolvedExprKind::Block { .. })
        || statements.is_empty()
        || statements.len() > MAX_TASKS
    {
        return None;
    }
    let mut tasks = Vec::with_capacity(statements.len());
    for statement in statements {
        let ResolvedStatement::Let {
            binding,
            mutable: false,
            task: true,
            value,
            ..
        } = statement
        else {
            return None;
        };
        tasks.push((binding, value));
    }
    let scheduled = tasks
        .iter()
        .position(|(_, value)| moves_bytes(functions, value))
        .unwrap_or(tasks.len());
    let mut nodes = Vec::with_capacity(scheduled);
    for (index, (binding, value)) in tasks.iter().copied().take(scheduled).enumerate() {
        let ResolvedExprKind::Call {
            callee,
            instance: None,
            type_arguments,
            args,
        } = &value.kind
        else {
            return None;
        };
        let target = functions.get(&FunctionExecutionId::Monomorphic(callee.clone()))?;
        let reader = reader_signature(target);
        // A stream view can carry a pointer to a mutable host epoch.
        if (reader && profile != NativeOutputProfile::Legacy)
            || !type_arguments.is_empty()
            || args.len() > MAX_ARGUMENTS
            || args.len() != target.params.len()
            || target.lent.contains(&true)
            || (!reader
                && target
                    .param_ownerships
                    .iter()
                    .any(|mode| *mode != hir::OwnershipMode::Value))
            || !scalar(&target.return_type)
            || value.ty != target.return_type
            || binding.ty != target.return_type
        {
            return None;
        }
        let mut arguments = Vec::with_capacity(args.len());
        let mut dependencies = 0u32;
        for (argument, expected) in args.iter().zip(&target.params) {
            if argument.ty != *expected || (!reader && !scalar(expected)) {
                return None;
            }
            let source = match &argument.kind {
                ResolvedExprKind::Place(place) => {
                    if !place.projections.is_empty() {
                        return None;
                    }
                    tasks.iter().position(|(task, _)| task.id == place.root)
                }
                _ => None,
            };
            arguments.push(match source {
                Some(source) if source < index => {
                    dependencies |= 1u32 << source;
                    Argument::Result(source)
                }
                // A call cannot read its own result or a later one.
                Some(_) => return None,
                None => Argument::Snapshot(argument),
            });
        }
        nodes.push(Node {
            binding,
            target,
            arguments,
            dependencies,
        });
    }
    // The costlier transitive check of the callees runs on a fitting shape only.
    if scoped_pair::task_admission::admit(program, block, scheduled) {
        // Every row waiting for its immediate predecessor leaves at most one
        // ready row. Keep the ordinary checked calls and their cleanup rather
        // than constructing a frame and queue that cannot overlap work.
        let chain = nodes
            .iter()
            .enumerate()
            .skip(1)
            .all(|(index, node)| node.dependencies & (1u32 << (index - 1)) != 0);
        (!chain).then_some((nodes, false))
    } else {
        (scheduled == tasks.len() && scoped_pair::task_admission::split::admit(program, block))
            .then_some((nodes, true))
    }
}

/// A caller slot whose only droppable leaves are `Bytes`: one buffer, or a
/// flat or nested record that the declaration index certifies as a byte owner.
fn retained_byte_owner(program: &ResolvedProgram, ty: &ResolvedType) -> bool {
    *ty == ResolvedType::Bytes
        || hir::is_flat_owned_byte_record(&program.declarations, ty)
        || hir::is_admitted_nested_owned_byte_record(&program.declarations, ty)
}

/// Reader arguments only snapshot descriptors. No task owns a buffer or
/// changes its cleanup flags. In a caller retaining byte owners, require
/// every possible failing call to select the same ordered finalizers. The
/// parent can then use its existing shared epilogue after the queue drains.
/// `statements` are the scheduled rows only. A later move has its own exit.
fn shared_reader_cleanup(
    program: &ResolvedProgram,
    function: &ResolvedFunction,
    statements: &[ResolvedStatement],
    nodes: &[Node<'_>],
) -> bool {
    let plan = &function.cleanup_plan;
    if plan.lexical_control.is_some()
        || function
            .cleanup
            .slots
            .iter()
            .any(|slot| !retained_byte_owner(program, &slot.ty))
        || !nodes.iter().any(|node| reader_signature(node.target))
    {
        return false;
    }
    let mut exits = statements
        .iter()
        .map(|statement| plan.operation_failure_exit(&statement.value().id, None));
    let Some(Some(first)) = exits.next() else {
        return false;
    };
    exits.all(|exit| exit.is_some_and(|exit| exit.finalize_in_order == first.finalize_in_order))
}

/// An expression identity is unique in the program. Hex keeps it so in C.
fn graph_symbol(id: &ExpressionId) -> String {
    let mut symbol = crate::bounded_output::CappedString::new();
    symbol.push_str("spx_task_graph_");
    for byte in id.as_str().bytes() {
        symbol.push_str(&format!("{byte:02x}"));
    }
    symbol.into_string()
}

fn argument_field(node: usize, index: usize) -> String {
    format!("spx_arg_{node}_{index}")
}

fn result_field(node: usize) -> String {
    format!("spx_result_{node}")
}

/// Write the frame and thunk of every admitted graph in the body of
/// `function`. Call this after the prototypes and before the function itself,
/// with the emission context that the function will use.
pub(in crate::codegen::native_emit) fn emit_graphs(
    out: &mut impl COutput,
    function: &ResolvedFunction,
    e: &NativeEmissionContext<'_>,
) -> Result<(), Diagnostic> {
    if !scoped_pair::available(e.output_profile)
        || function.cleanup_plan.lexical_control.is_some()
        // Even an unmetered caller may reach a metered child.
        || e.semantic.is_some()
    {
        return Ok(());
    }
    let mut pending = vec![&function.body];
    while let Some(expression) = pending.pop() {
        if let ResolvedExprKind::Block { statements, .. } = &expression.kind {
            if let Some((nodes, _)) = graph(
                e.program,
                e.functions,
                e.output_profile,
                expression,
                statements,
            ) {
                emit_graph(out, &graph_symbol(&expression.id), &nodes, e)?;
            }
        }
        hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    Ok(())
}

fn emit_graph(
    out: &mut impl COutput,
    symbol: &str,
    nodes: &[Node<'_>],
    e: &NativeEmissionContext<'_>,
) -> Result<(), Diagnostic> {
    out.push_str(&format!("struct {symbol} {{\n"));
    for (index, node) in nodes.iter().enumerate() {
        for (position, argument) in node.arguments.iter().enumerate() {
            if let Argument::Snapshot(value) = argument {
                let ty = c_value_type(e.program, e.resource_abi, &value.ty)?;
                let field = argument_field(index, position);
                out.push_str(&format!("    {ty} {field};\n"));
            }
        }
        let ty = c_value_type(e.program, e.resource_abi, &node.target.return_type)?;
        out.push_str(&format!("    {ty} {};\n", result_field(index)));
    }
    out.push_str("};\n");
    // Each call writes its own result field. A reader starts only after the
    // runtime has observed the success of every task in its mask.
    out.push_str(&format!(
        "static __attribute__((unused)) spx_status_token {symbol}_call(struct spx_context *spx_ctx, uint32_t spx_node, void *spx_raw) {{\n    struct {symbol} *spx_frame = spx_raw;\n    switch (spx_node) {{\n"
    ));
    for (index, node) in nodes.iter().enumerate() {
        out.push_str(&format!(
            "    case UINT32_C({index}): return {}(spx_ctx",
            node.target.symbol
        ));
        for (position, argument) in node.arguments.iter().enumerate() {
            let field = match argument {
                Argument::Snapshot(_) => argument_field(index, position),
                Argument::Result(source) => result_field(*source),
            };
            out.push_str(&format!(", spx_frame->{field}"));
        }
        out.push_str(&format!(", &spx_frame->{});\n", result_field(index)));
    }
    out.push_str(
        "    default: break;\n    }\n    spx_runtime_invariant_failure(\"task graph node\");\n}\n\n",
    );
    Ok(())
}

impl<O: COutput> CEmitter<'_, O> {
    /// Whether `emit_graphs` has visited `block` for the current function.
    /// Generic instances, closures and contract expressions have no thunk.
    fn has_task_thunk(&self, block: &ResolvedExpr) -> bool {
        if !matches!(self.execution, FunctionExecutionId::Monomorphic(_))
            || !self
                .program
                .functions
                .iter()
                .any(|function| std::ptr::eq(function, self.function))
        {
            return false;
        }
        let mut pending = vec![&self.function.body];
        while let Some(expression) = pending.pop() {
            if expression.id == block.id {
                return true;
            }
            hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
        }
        false
    }

    /// Emit the leading statements of a task block as one dispatch and return
    /// their number. Each of them has succeeded and its binding is ready. The
    /// caller must emit exactly the remaining statements. Zero means that
    /// nothing was emitted.
    pub(super) fn emit_task_graph(
        &mut self,
        expr: &ResolvedExpr,
        statements: &[ResolvedStatement],
    ) -> Result<usize, Diagnostic> {
        if !scoped_pair::available(self.output_profile)
            || self.program_metered
            || self.exact_terminal_routes()
        {
            return Ok(0);
        }
        let Some((nodes, split)) = graph(
            self.program,
            self.functions,
            self.output_profile,
            expr,
            statements,
        ) else {
            return Ok(0);
        };
        let scheduled = &statements[..nodes.len()];
        // A later move needs the plan that keeps its owner on the caller.
        let planned = self.bytes_plan.is_some() || scheduled.len() != statements.len();
        if planned
            && (self.bytes_plan.is_none()
                || split
                || !shared_reader_cleanup(self.program, self.function, scheduled, &nodes))
        {
            return Ok(0);
        }
        if !self.has_task_thunk(expr) {
            return Ok(0);
        }
        let symbol = graph_symbol(&expr.id);
        let local = self.next_local;
        self.next_local += 1;
        let frame = format!("spx_task_frame_{local}");
        let masks = format!("spx_task_dependencies_{local}");
        let failed = format!("spx_task_failed_{local}");
        self.line(&format!("struct {symbol} {frame} = {{0}};"));
        let mut reader_limits = Vec::new();
        for (index, node) in nodes.iter().enumerate() {
            for (position, argument) in node.arguments.iter().enumerate() {
                let Argument::Snapshot(argument) = argument else {
                    continue;
                };
                let value = self.emit_expr(argument)?;
                self.require_type(&value.ty, &node.target.params[position], "task argument")?;
                let field = argument_field(index, position);
                self.line(&format!("{frame}.{field} = {};", value.code));
                if value.ty == ResolvedType::SliceU8 {
                    // Internal views can be larger than the public slice
                    // limit. Keep the larger values on the original thread.
                    reader_limits.push(format!("{frame}.{field}.len <= SPX_SLICE_U8_MAX_BYTES"));
                }
            }
        }
        self.line(&format!("uint32_t {failed} = UINT32_C(0);"));
        if split {
            // Admission proves both child depths are the same snapshot of
            // parent depth minus one. The parent depth lies in 1..=12 here.
            let smaller = argument_field(0, 0);
            self.line(&format!(
                "spx_status = spx_split_dispatch(spx_ctx, {frame}.{smaller} + INT64_C(1), {symbol}_call, &{frame}, &{failed});"
            ));
        } else {
            let count = nodes.len();
            let dependencies = nodes
                .iter()
                .map(|node| format!("UINT32_C({})", node.dependencies))
                .collect::<Vec<_>>()
                .budgeted_join(", ");
            self.line(&format!(
                "const uint32_t {masks}[{count}] = {{{dependencies}}};"
            ));
            let dispatch = format!(
                "spx_status = spx_task_dispatch(spx_ctx, UINT32_C({count}), {masks}, {symbol}_call, &{frame}, &{failed});"
            );
            if reader_limits.is_empty() {
                self.line(&dispatch);
            } else {
                let within_limit = reader_limits.budgeted_join(" && ");
                self.line(&format!("if ({within_limit}) {{"));
                self.line(&format!("    {dispatch}"));
                self.line("} else {");
                self.line(&format!(
                    "    spx_status = spx_task_serial(spx_ctx, UINT32_C({count}), {symbol}_call, &{frame}, &{failed});"
                ));
                self.line("}");
            }
        }
        // Exact terminal routes were refused above. Every failed task leaves
        // through the common epilogue, so its index selects no other exit.
        self.line(&format!("(void){failed};"));
        self.emit_operation_failure_check()?;
        for (index, node) in nodes.iter().enumerate() {
            let previous = self.variables.insert(
                node.binding.id.clone(),
                CBinding {
                    name: format!("{frame}.{}", result_field(index)),
                    ty: node.binding.ty.clone(),
                },
            );
            if previous.is_some() {
                return Err(backend_error(format!(
                    "duplicate resolved local identity `{}`",
                    node.binding.id
                )));
            }
        }
        Ok(nodes.len())
    }
}
