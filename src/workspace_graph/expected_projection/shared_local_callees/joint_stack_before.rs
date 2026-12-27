pub(super) fn count_before_stack<'p, 'a, L: Lookup<'p>>(
    context: Context<'p, 'a>,
    imports: bool,
    mut proof: Proof,
    lookup: &mut L,
) -> Result<(Proof, Costs), Error> {
    #[cfg(test)]
    if crate::workspace_graph::expected_projection::call_carriers::closed_roots::before_selected() {
        return before_joint_closed_roots_body!(context, imports, proof, lookup);
    }

    #[cfg(test)]
    if crate::workspace_graph::expected_projection::call_carriers::before_scratch_selected() {
        return before_scratch_body!(context, imports, proof, lookup);
    }
    #[cfg(test)]
    if super::tests::before_names_selected() || EAGER_NAMES.with(std::cell::Cell::get) {
        return count_with_eager_names(context, imports, proof, lookup);
    }
    let program = context.program;
    proof.charge(&(program, context.authored, imports));
    proof.bytes = proof.bytes.saturating_add(size_of::<Proof>());
    proof.charge(&(context, &mut *lookup, Option::<Session<'_, '_>>::None));
    let mut session = None;
    // The complete array/aggregate is constructed once in this invocation.
    // Its immutable Program loans can outlive a function iteration; only the
    // packed active prefix is read, so stale tail slots grant no name authority.
    proof.bytes = proof.bytes.saturating_add(
        std::mem::size_of::<LazyNames<'_>>()
            + std::mem::size_of::<&mut Proof>()
            + std::mem::size_of::<&LazyNames<'_>>(),
    );
    proof.bytes = proof.bytes.saturating_add(LazyNames::CELL_INITIALIZER);
    let mut names = LazyNames {
        entries: [None; 128],
        len: 0,
        filter: std::cell::Cell::new(0),
    };
    for function in &program.functions {
        proof.charge(&function);
        if !function.type_parameters.is_empty() {
            continue;
        }
        // Reset scalar/actual-formal mutable and shared scope loans are paid
        // before the first write. All existing per-node visit/insert/contains
        // invoices remain complete; no old aggregate credit survives here.
        proof.bytes = proof.bytes.saturating_add(std::mem::size_of::<(
            [usize; 4],
            [&mut LazyNames<'_>; 2],
            [&LazyNames<'_>; 2],
            [bool; 2],
        )>());
        names.len = 0;
        proof.bytes = proof.bytes.saturating_add(LazyNames::CELL_RESET);
        *names.filter.get_mut() = 0;
        proof.current_retained = 0;
        proof.retention_closed = match function.yields {
            Some(_) => false,
            None => match function.follows {
                Some(_) => false,
                None => matches!(
                    function.return_type,
                    Type::I64
                        | Type::I32
                        | Type::U8
                        | Type::Usize
                        | Type::Char
                        | Type::F32
                        | Type::F64
                        | Type::Bool
                ),
            },
        };
        proof.charge(&(proof.current_retained, proof.retention_closed));
        let mut complete = function.params.iter().all(|p| {
            proof.charge(&p);
            let scalar = matches!(p.mode, crate::ast::ParamMode::Value)
                && matches!(
                    p.ty,
                    Type::I64
                        | Type::I32
                        | Type::U8
                        | Type::Usize
                        | Type::Char
                        | Type::F32
                        | Type::F64
                        | Type::Bool
                );
            proof.charge(&scalar);
            proof.retention_closed &= scalar;
            names.insert(&p.name, &mut proof)
        });
        for root in call_identity::roots(function) {
            // New selector actual/formal/return and every bounded branch role
            // are paid before the helper arguments or predicates are formed.
            proof.bytes = proof.bytes.saturating_add(
                crate::workspace_graph::expected_projection::call_carriers::closed_roots::SELECTOR,
            );
            if crate::workspace_graph::expected_projection::call_carriers::closed_roots::accounted(
                root, &mut proof,
            ) {
                continue;
            }
            proof.bytes = proof
                .bytes
                .saturating_add(size_of::<[Option<(&Expr, usize)>; 129]>());
            complete &= call_identity::walk(root, &mut |expression| {
                proof.charge(&expression);
                match &expression.kind {
                    ExprKind::Block { statements, .. } => statements.iter().all(|s| match s {
                        Statement::Let { name, .. } | Statement::Assign { name, .. } => {
                            names.insert(name, &mut proof)
                        }
                        Statement::For { item, .. } | Statement::ForOwn { item, .. } => {
                            names.insert(item, &mut proof)
                        }
                        Statement::ForBorrow { item, index, .. } => {
                            names.insert(item, &mut proof)
                                && index
                                    .as_ref()
                                    .is_none_or(|i| names.insert(&i.name, &mut proof))
                        }
                        _ => true,
                    }),
                    ExprKind::Closure { params, .. } => params.iter().all(|p| {
                        proof.charge(&p);
                        names.insert(&p.name, &mut proof)
                    }),
                    ExprKind::Match { arms, .. } => arms
                        .iter()
                        .all(|a| names.pattern(&a.pattern, 0, &mut proof)),
                    _ => true,
                }
            });
        }
        proof.charge(&complete);
        if !complete {
            continue;
        }
        let before = proof.roots;
        let callee_before = Session::checkpoint(&session);
        let body_allowed =
            Session::eligible(program) && ordinary_data_for::<false>(function, &mut proof);
        let mut body_complete = true;
        proof.charge(&(before, callee_before, body_allowed, body_complete));
        for root in call_identity::roots(function) {
            if !visit(
                root,
                false,
                true,
                0,
                &names,
                lookup,
                context,
                function,
                body_allowed && std::ptr::eq(root, &function.body),
                &mut body_complete,
                &mut session,
                &mut proof,
            )? {
                proof.roots = before;
                body_complete = false;
                proof.retention_closed = false;
                break;
            }
        }
        // No partial function can authorize an exclusion. Generic functions
        // were rejected before this existing traversal; runtime trees never enter.
        if proof.retention_closed {
            // Prepay the physical u16 source plus widening result/local before
            // forming them. Aggregate Counts and MAX remain full usize values.
            proof.bytes = proof.bytes.saturating_add(size_of::<(u16, usize, usize)>());
            let completed = proof.current_retained as usize;
            proof.charge(&(proof.current_retained, proof.retained));
            // Two checked aggregate additions (actual/formal operands and
            // returned/receiving Options), plus the MAX operand/result bank.
            proof.bytes =
                proof
                    .bytes
                    .saturating_add(size_of::<([usize; 12], [Option<usize>; 4], [bool; 4])>());
            proof.retained.expressions = proof
                .retained
                .expressions
                .checked_add(completed)
                .ok_or(Error::Arithmetic)?;
            proof.retained.maximum_function = proof.retained.maximum_function.max(completed);
            proof.retained.functions = proof
                .retained
                .functions
                .checked_add(1)
                .ok_or(Error::Arithmetic)?;
        }
        if !body_complete {
            Session::rollback(&mut session, callee_before)?;
        }
    }
    let costs = Session::finish(session, context)?;
    Ok((proof, costs))
}
