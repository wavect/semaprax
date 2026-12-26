//! One lookup per loop for a vector of scalars that the loop only reads.
//!
//! Every element read looked its vector up twice, for the length and for the
//! element. Before a loop the module function `vec_view` gives the block and the
//! length of each such vector, and a read inside takes the element from there if
//! its index is below that length. For a vector of the host the length is 0, so
//! every read goes the old way, as does one with a wrong index.
//!
//! A vector qualifies if the loop names it only as the vector that `vec_get`,
//! `vec_len` and `vec_capacity` read. Every other operation on a vector takes the
//! owner, which needs its name, so for an owned one the loop's own names prove
//! that nothing changes it. For a borrowed parameter the source verifier proves
//! it: a call cannot give away a vector that it also lends (SPX-T265,
//! `source_verify::loans`), and nothing can give away a borrowed parameter
//! (SPX-O102, `source_verify::arguments`). If that were wrong, a read would give
//! an old element of the module's memory instead of a trap. It cannot leave the
//! block, whose capacity never changes.
use super::*;
use crate::hir::OwnershipMode;
use crate::vec_ops::VecOp;

/// Condition of a loop -> the vectors that it looks up.
pub(super) type Plan = HashMap<ExpressionId, Vec<View>>;

#[derive(Clone)]
pub(super) struct View {
    vector: ValueId,
    element: ResolvedType,
    /// i32 local, the address of the block.
    block: u32,
    /// i64 local.
    length: u32,
}

/// The vector that `expression` only reads, and the other arguments.
fn read(expression: &ResolvedExpr) -> Option<(&ValueId, VecOp, &ResolvedType, &[ResolvedExpr])> {
    let ResolvedExprKind::Call {
        callee,
        type_arguments,
        instance: None,
        args,
    } = &expression.kind
    else {
        return None;
    };
    let operation = crate::vec_ops::by_id(callee.as_str())?;
    if !matches!(operation, VecOp::Get | VecOp::Len | VecOp::Capacity) {
        return None;
    }
    let ([element], [vector, others @ ..]) = (type_arguments.as_slice(), args.as_slice()) else {
        return None;
    };
    let ResolvedExprKind::Place(place) = &vector.kind else {
        return None;
    };
    place
        .projections
        .is_empty()
        .then_some((&place.root, operation, element, others))
}

pub(super) fn statements(expression: &ResolvedExpr) -> &[ResolvedStatement] {
    match &expression.kind {
        ResolvedExprKind::Block { statements, .. }
        | ResolvedExprKind::VecConstructor { statements, .. } => statements,
        _ => &[],
    }
}

pub(super) fn loop_parts(statement: &ResolvedStatement) -> Option<(&ResolvedExpr, &ResolvedExpr)> {
    match statement {
        ResolvedStatement::While {
            condition, body, ..
        }
        | ResolvedStatement::LexicalWhile {
            condition, body, ..
        } => Some((condition, body)),
        _ => None,
    }
}

/// Whether the scalar path of `Emitter::emit_vec_op` reads this element.
fn is_scalar(ty: &ResolvedType) -> bool {
    matches!(
        ty,
        ResolvedType::I64
            | ResolvedType::Usize
            | ResolvedType::F64
            | ResolvedType::F32
            | ResolvedType::I32
            | ResolvedType::U8
            | ResolvedType::Char
            | ResolvedType::Bool
    )
}

/// The vectors that a loop only reads, in the order of their first `vec_get`,
/// and the conditions of the loops inside it.
fn unchanged<'a>(
    condition: &'a ResolvedExpr,
    body: &'a ResolvedExpr,
) -> (Vec<(&'a ValueId, &'a ResolvedType)>, Vec<&'a ExpressionId>) {
    let mut found = Vec::<(&ValueId, &ResolvedType)>::new();
    let mut inner = Vec::new();
    let mut other = std::collections::HashSet::new();
    let mut pending = vec![body, condition];
    while let Some(expression) = pending.pop() {
        if let Some((vector, operation, element, others)) = read(expression) {
            if operation == VecOp::Get
                && is_scalar(element)
                && !found.iter().any(|(known, _)| *known == vector)
            {
                found.push((vector, element));
            }
            pending.extend(others);
            continue;
        }
        match &expression.kind {
            ResolvedExprKind::Place(place) | ResolvedExprKind::BorrowPlace { place, .. } => {
                other.insert(&place.root);
            }
            _ => {}
        }
        for statement in statements(expression) {
            if let ResolvedStatement::Let { binding, .. }
            | ResolvedStatement::Assign { binding, .. } = statement
            {
                other.insert(&binding.id);
            }
            if let Some((condition, _)) = loop_parts(statement) {
                inner.push(&condition.id);
            }
        }
        crate::hir::push_resolved_expression_children_in_authored_order(expression, &mut pending);
    }
    found.retain(|(vector, _)| !other.contains(vector));
    (found, inner)
}

impl FunctionPlan {
    /// Plans the lookups of every loop. A loop inside uses those around it.
    pub(super) fn collect_vec_views(
        &mut self,
        program: &ResolvedProgram,
        function: &ResolvedFunction,
    ) -> Result<(), Diagnostic> {
        let parameter_count = u32::try_from(function.params.len())
            .map_err(|_| error("aggregate function has too many parameters"))?;
        // Other bindings of a vector, as of a pattern, are left alone.
        let mut admitted = function
            .params
            .iter()
            .filter(|param| matches!(param.ownership, OwnershipMode::Own | OwnershipMode::Borrow))
            .map(|param| &param.id)
            .collect::<std::collections::HashSet<_>>();
        let mut loops = Vec::new();
        crate::hir::function_value::walk(function, |expression| {
            for statement in statements(expression) {
                if let ResolvedStatement::Let { binding, .. } = statement {
                    if binding.ownership == OwnershipMode::Own {
                        admitted.insert(&binding.id);
                    }
                }
                loops.extend(loop_parts(statement));
            }
        });
        let mut covered = std::collections::HashSet::new();
        // The answer reads the whole program, so only a function that has a
        // vector to look up asks for it.
        let mut held = None;
        // The walk gives an outer loop before those inside it.
        for (condition, body) in loops {
            let (vectors, inner) = unchanged(condition, body);
            let mut views = Vec::new();
            for (vector, element) in vectors {
                if !admitted.contains(vector) {
                    continue;
                }
                if !*held.get_or_insert_with(|| text_memory::holds_vectors(program)) {
                    return Ok(());
                }
                for id in &inner {
                    covered.insert((*id, vector));
                }
                if covered.contains(&(&condition.id, vector)) {
                    continue;
                }
                views.push(View {
                    vector: vector.clone(),
                    element: element.clone(),
                    block: self.add_local(parameter_count, I32)?,
                    length: self.add_local(parameter_count, I64)?,
                });
            }
            if !views.is_empty() {
                self.vec_views.insert(condition.id.clone(), views);
            }
        }
        Ok(())
    }
}

impl Emitter<'_> {
    /// Looks up the vectors of the loop with this condition, before the loop.
    /// Gives what [`Self::close_vec_views`] takes after it.
    pub(super) fn open_vec_views(&mut self, condition: &ResolvedExpr) -> Result<usize, Diagnostic> {
        let open = self.vec_views.len();
        // A module whose vectors are all with the host has no such function.
        let Some(function) = self.vec_view_function() else {
            return Ok(open);
        };
        let plan = self.plan;
        for view in plan.vec_views.get(&condition.id).into_iter().flatten() {
            let Some(vector @ Value::Scalar { .. }) = self.bindings.get(&view.vector).cloned()
            else {
                return Err(error("a loop reads a vector that has no carrier"));
            };
            self.get_scalar(&vector);
            self.output.push(0x41);
            write_i64(self.output, i64::from(vec_element_tag(&view.element)?));
            self.output.push(0x10);
            write_u32(self.output, function);
            self.split_view(view.block, view.length);
            self.vec_views.push(view.clone());
        }
        Ok(open)
    }

    /// Stores the word that a lookup leaves: the low half is the place in memory, the
    /// high one the length.
    pub(super) fn split_view(&mut self, place: u32, length: u32) {
        self.output.push(0x22);
        write_u32(self.output, length);
        self.output.extend([0xa7, 0x21]);
        write_u32(self.output, place);
        self.output.push(0x20);
        write_u32(self.output, length);
        self.output.extend([0x42, 0x20, 0x88, 0x21]); // >> 32
        write_u32(self.output, length);
    }

    pub(super) fn close_vec_views(&mut self, open: usize) {
        self.vec_views.truncate(open);
    }

    /// Starts the read of an element that a loop has looked up: leaves its word if
    /// the index is right and opens the other case. The caller emits that one,
    /// which leaves the word too, and ends it with [`Self::end_viewed_read`].
    pub(super) fn begin_viewed_read(&mut self, vector: &ResolvedExpr, index: &Value) -> bool {
        let ResolvedExprKind::Place(place) = &vector.kind else {
            return false;
        };
        let view = self
            .vec_views
            .iter()
            .find(|view| place.projections.is_empty() && view.vector == place.root)
            .cloned();
        let Some(view) = view else {
            return false;
        };
        self.get_scalar(index);
        self.output.push(0x20);
        write_u32(self.output, view.length);
        self.output.extend([0x54, 0x04, I64, 0x20]); // i64.lt_u, if i64, local.get
        write_u32(self.output, view.block);
        self.get_scalar(index);
        // The place of the word is 16 + 8 * index.
        self.output
            .extend([0xa7, 0x41, 0x03, 0x74, 0x6a, 0x29, 0x03, 0x10, 0x05]);
        self.control_depth += 1;
        true
    }

    pub(super) fn end_viewed_read(&mut self) {
        self.control_depth -= 1;
        self.output.push(0x0b);
    }
}
