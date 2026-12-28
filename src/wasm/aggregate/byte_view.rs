//! Byte reads without a call: one lookup per loop, and a match on the byte itself.
//!
//! Every read of one byte checked its view, called the module function `byte`, which
//! looked the text up, and stored an `Option<u8>` in the frame for a match to load
//! again. Before a loop the module function `byte_span` gives the address and the
//! length of each view that the loop reads. A read inside takes the byte from there if
//! its index is below that length. For bytes of the host the length is 0, so every read
//! goes the old way, as does one past the end.
//!
//! A view is borrowed, so its text or its bytes stay where they are while it can be
//! named, and a loop that names it in a read but does not bind or assign it reads the
//! same one in every pass.
use super::*;
use crate::byte_ops::ByteOp;
use crate::hir::{ResolvedMatchArm, ResolvedMatchMode, ResolvedMatchPattern};
use crate::str_ops::StrOp;
use std::collections::HashSet;

/// Condition of a loop -> the views that it looks up.
pub(super) type Plan = HashMap<ExpressionId, Vec<View>>;

#[derive(Clone)]
pub(super) struct View {
    root: ValueId,
    /// i32 local.
    address: u32,
    /// i64 local.
    length: u32,
}

/// The view that `expression` reads one byte or one scalar value of.
fn read(expression: &ResolvedExpr) -> Option<&ValueId> {
    let ResolvedExprKind::Call { callee, args, .. } = &expression.kind else {
        return None;
    };
    let id = callee.as_str();
    if !matches!(crate::byte_ops::by_id(id), Some(ByteOp::Get))
        && !matches!(
            crate::str_ops::by_id(id),
            Some(StrOp::ByteAt | StrOp::CharAt)
        )
    {
        return None;
    }
    match &args.first()?.kind {
        ResolvedExprKind::Place(place) if place.projections.is_empty() => Some(&place.root),
        _ => None,
    }
}

/// The views that a loop reads and does not bind, and the conditions of the loops
/// inside it.
fn unchanged<'a>(
    condition: &'a ResolvedExpr,
    body: &'a ResolvedExpr,
) -> (Vec<&'a ValueId>, Vec<&'a ExpressionId>) {
    let mut found = Vec::new();
    let mut inner = Vec::new();
    let mut bound = HashSet::new();
    let mut pending = vec![body, condition];
    while let Some(expression) = pending.pop() {
        if let Some(root) = read(expression) {
            if !found.contains(&root) {
                found.push(root);
            }
        }
        for statement in vec_view::statements(expression) {
            if let ResolvedStatement::Let { binding, .. }
            | ResolvedStatement::Assign { binding, .. } = statement
            {
                bound.insert(&binding.id);
            }
            if let Some((condition, _)) = vec_view::loop_parts(statement) {
                inner.push(&condition.id);
            }
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    found.retain(|root| !bound.contains(root));
    (found, inner)
}

/// The arm for a byte, with the binding it gets, and the arm for none.
fn arms_of_byte(
    arms: &[ResolvedMatchArm],
) -> Option<(Option<&ValueId>, &ResolvedExpr, &ResolvedExpr)> {
    let [first, second] = arms else {
        return None;
    };
    if first.guard.is_some() || second.guard.is_some() {
        return None;
    }
    // Whether the arm is that for a byte.
    let case = |arm: &ResolvedMatchArm| match &arm.pattern {
        ResolvedMatchPattern::Variant { case, .. } => {
            let some = *case == DeclarationId::compiler(CompilerDeclaration::OptionSome);
            let none = *case == DeclarationId::compiler(CompilerDeclaration::OptionNone);
            (some || none).then_some(some)
        }
        _ => None,
    };
    let some = case(first)?;
    if !matches!(second.pattern, ResolvedMatchPattern::Wildcard) && case(second)? == some {
        return None;
    }
    let (byte, none) = if some {
        (first, second)
    } else {
        (second, first)
    };
    let binding = match &byte.pattern {
        ResolvedMatchPattern::Variant { fields, .. } => match fields.as_slice() {
            [] => None,
            [field] => Some(&field.binding.id),
            _ => return None,
        },
        _ => None,
    };
    Some((binding, &byte.value, &none.value))
}

impl FunctionPlan {
    /// Plans the lookups of every loop. A loop inside uses those around it.
    pub(super) fn collect_byte_views(
        &mut self,
        program: &ResolvedProgram,
        function: &ResolvedFunction,
    ) -> Result<(), Diagnostic> {
        let parameter_count = u32::try_from(function.params.len())
            .map_err(|_| error("aggregate function has too many parameters"))?;
        let mut loops = Vec::new();
        crate::hir::function_value::walk(function, |expression| {
            loops.extend(
                vec_view::statements(expression)
                    .iter()
                    .filter_map(vec_view::loop_parts),
            );
        });
        let mut covered = HashSet::new();
        // The answer reads the whole program, so only a function with such a loop asks.
        let mut held = None;
        // The walk gives an outer loop before those inside it.
        for (condition, body) in loops {
            let (roots, inner) = unchanged(condition, body);
            let mut views = Vec::new();
            for root in roots {
                if !*held.get_or_insert_with(|| text_memory::holds_byte_views(program)) {
                    return Ok(());
                }
                covered.extend(inner.iter().map(|id| (*id, root)));
                if covered.contains(&(&condition.id, root)) {
                    continue;
                }
                views.push(View {
                    root: root.clone(),
                    address: self.add_local(parameter_count, I32)?,
                    length: self.add_local(parameter_count, I64)?,
                });
            }
            if !views.is_empty() {
                self.byte_views.insert(condition.id.clone(), views);
            }
        }
        Ok(())
    }
}

impl Emitter<'_> {
    /// Looks up the views of the loop with this condition, before the loop. Gives what
    /// [`Self::close_byte_views`] takes after it.
    pub(super) fn open_byte_views(&mut self, condition: &ResolvedExpr) -> usize {
        let open = self.byte_views.len();
        let Some(function) = self.byte_span_function() else {
            return open;
        };
        let plan = self.plan;
        for view in plan.byte_views.get(&condition.id).into_iter().flatten() {
            // A pattern in the loop binds what has no value yet.
            let Some(carrier @ Value::Scalar { .. }) = self.bindings.get(&view.root).cloned()
            else {
                continue;
            };
            self.get_scalar(&carrier);
            self.output.push(0x10);
            write_u32(self.output, function);
            self.split_view(view.address, view.length);
            self.byte_views.push(view.clone());
        }
        open
    }

    pub(super) fn close_byte_views(&mut self, open: usize) {
        self.byte_views.truncate(open);
    }

    fn byte_view_of(&self, expression: &ResolvedExpr) -> Option<View> {
        let root = read(expression)?;
        self.byte_views
            .iter()
            .find(|view| view.root == *root)
            .cloned()
    }

    /// Leaves the byte `offset` places after the index operand of the read
    /// `expression`, or -1 past the end. A carrier is checked where it is looked up;
    /// `offset` is 0 in the first read of an expression.
    pub(super) fn emit_byte_read(
        &mut self,
        expression: &ResolvedExpr,
        values: &[Value],
        offset: i64,
    ) {
        let index = |emitter: &mut Self| {
            emitter.get_scalar(&values[1]);
            if offset > 0 {
                emitter.output.push(0x42);
                write_i64(emitter.output, offset);
                emitter.output.push(0x7c);
            }
        };
        let view = self.byte_view_of(expression);
        if let Some(view) = &view {
            index(self);
            self.output.push(0x20);
            write_u32(self.output, view.length);
            self.output.extend([0x54, 0x04, I32, 0x20]); // i64.lt_u, if i32, local.get
            write_u32(self.output, view.address);
            index(self);
            self.output.extend([0xa7, 0x6a, 0x2d, 0x00, 0x00, 0x05]);
            self.control_depth += 1;
        }
        // A standalone String view is an arena token that its import checks.
        if offset == 0 && !self.standalone_strings {
            self.validate_byte_slice(&values[0]);
        }
        self.get_scalar(&values[0]);
        index(self);
        self.output.push(0x10);
        let function = self.byte_get_function();
        write_u32(self.output, function);
        if view.is_some() {
            self.control_depth -= 1;
            self.output.push(0x0b);
        }
    }

    /// A match on a byte read whose arms give a scalar. The byte stays in a local; no
    /// `Option<u8>` is stored. None for every other match.
    pub(super) fn emit_byte_match(
        &mut self,
        expr: &ResolvedExpr,
        mode: ResolvedMatchMode,
        scrutinee: &ResolvedExpr,
        arms: &[ResolvedMatchArm],
    ) -> Result<Option<Value>, Diagnostic> {
        let ResolvedExprKind::Call { callee, .. } = &scrutinee.kind else {
            return Ok(None);
        };
        let id = callee.as_str();
        if mode != ResolvedMatchMode::Value
            || !(matches!(crate::byte_ops::by_id(id), Some(ByteOp::Get))
                || matches!(crate::str_ops::by_id(id), Some(StrOp::ByteAt)))
        {
            return Ok(None);
        }
        // A standalone fixed-array read writes an ordinary Option into the
        // frame. Only arena reads use the scalar matched-byte convention.
        if self.standalone_strings
            && read(scrutinee)
                .and_then(|root| self.program.declarations.byte_slice_provenance(root))
                .is_some_and(|view| {
                    matches!(view.root_kind, crate::hir::ByteSliceRootKind::FixedArray)
                })
        {
            return Ok(None);
        }
        let (binding, byte, none) = match arms {
            // HIR validates this single Some arm only inside a frozen traversal.
            // Restrict it to a loop with an open span and the usual checked fallback.
            [arm]
                if !self.standalone_strings
                    && crate::hir::is_partial_byte_receiver(expr)
                    && self.byte_view_of(scrutinee).is_some() =>
            {
                let ResolvedMatchPattern::Variant { fields, .. } = &arm.pattern else {
                    return Ok(None);
                };
                let [field] = fields.as_slice() else {
                    return Ok(None);
                };
                (Some(&field.binding.id), &arm.value, None)
            }
            _ => {
                let Some((binding, byte, none)) = arms_of_byte(arms) else {
                    return Ok(None);
                };
                (binding, byte, Some(none))
            }
        };
        let destination = if expr.ty == ResolvedType::Never {
            Value::Bottom
        } else {
            Value::Scalar {
                local: self.plan.expr_scalar(expr)?,
                ty: expr.ty.clone(),
            }
        };
        let status = self.plan.status;
        // This match may be in the index of another one's read.
        let outer = self.matched_byte.replace(scrutinee.id.clone());
        self.emit_expr(scrutinee)?;
        if self.matched_byte.is_some() {
            return Err(error("a matched byte was not read"));
        }
        self.matched_byte = outer;
        self.output.push(0x20);
        write_u32(self.output, status);
        self.output.extend([0x41, 0x00, 0x4e, 0x04, 0x40]); // i32.ge_s 0; if
        self.control_depth += 1;
        let saved = self.bindings.clone();
        if let Some(binding) = binding {
            let local = self
                .plan
                .scalar_bindings
                .get(binding)
                .copied()
                .ok_or_else(|| error(format!("missing match binding `{binding}`")))?;
            self.output.push(0x20);
            write_u32(self.output, status);
            if none.is_none() {
                // Preserve the traversal's store8/load8_u even for a host result.
                self.output.push(0x41);
                write_i64(self.output, 255);
                self.output.push(0x71); // i32.and
            }
            self.output.push(0x21);
            write_u32(self.output, local);
            self.bindings.insert(
                binding.clone(),
                Value::Scalar {
                    local,
                    ty: ResolvedType::U8,
                },
            );
        }
        for (arm, last) in [(Some(byte), false), (none, true)] {
            let Some(arm) = arm else {
                // Same impossible None as the generic match with no arms left.
                self.output.extend([0x00, 0x0b]); // unreachable; end
                break;
            };
            self.output.extend([0x41, 0x00, 0x21]);
            write_u32(self.output, status);
            let value = self.emit_expr(arm)?;
            self.copy_value(&destination, &value, "match arm result")?;
            self.bindings = saved.clone();
            self.output.push(if last { 0x0b } else { 0x05 });
        }
        self.control_depth -= 1;
        Ok(Some(destination))
    }
}
