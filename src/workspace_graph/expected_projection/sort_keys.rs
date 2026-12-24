//! Independent source-derived synthetic callee replay at exact source paths.
use crate::ast::{Expr, ExprKind, ModuleUseKind, Program, Type};
use crate::bounded_output::budgeted_format;
use crate::diagnostic::Diagnostic;
use crate::hir;
use crate::workspace_graph::{graph_error, reserve_builder_structure, AuthoredDeclaration};
use std::collections::BTreeMap;
/// The authored spelling selects the owner even when replaying stale HIR. An
/// exact retained identity can supply its backing, but no other retained fact
/// participates in constructing the expected expression identity.
pub(super) fn source_owner(
    resolved: &hir::ResolvedProgram,
    source_id: &str,
) -> Result<hir::DeclarationId, Vec<Diagnostic>> {
    if let Some(declaration) = resolved.declarations.declaration_by_text(source_id) {
        if declaration.id.as_str() == source_id {
            return Ok(declaration.id.clone());
        }
    }
    hir::DeclarationId::paid_borrowed(source_id, |bytes| {
        if crate::bounded_output::reserve_active_required(bytes) {
            Ok(())
        } else {
            Err(vec![crate::workspace_graph::limit_error(
                "builder_bytes",
                crate::workspace_graph::active_builder_limit(),
            )])
        }
    })
}

pub(super) fn verify(
    program: &Program,
    resolved: &hir::ResolvedProgram,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
) -> Result<(), Vec<Diagnostic>> {
    verify_descriptor(
        program,
        resolved,
        authored,
        Descriptor {
            name: crate::vec_ops::sort_keys::NAME,
            prefix: crate::vec_ops::sort_keys::PREFIX,
            mismatch: "explicit record sort source descriptor disagrees with retained HIR",
            derive: |declaration, args| {
                let [_, literal] = args else { return None };
                let ExprKind::String(keys) = &literal.kind else {
                    return None;
                };
                crate::vec_ops::sort_keys::source(declaration, keys)?.identity()
            },
        },
    )
}

/// A descriptor binds the source operation, its retained identity family and
/// the independent reconstruction of the literal from the authored call.
pub(super) struct Descriptor {
    pub(super) name: &'static str,
    pub(super) prefix: &'static str,
    pub(super) mismatch: &'static str,
    pub(super) derive: fn(&crate::ast::TypeDeclaration, &[Expr]) -> Option<String>,
}

pub(super) fn verify_descriptor(
    program: &Program,
    resolved: &hir::ResolvedProgram,
    authored: &BTreeMap<&str, AuthoredDeclaration<'_>>,
    descriptor: Descriptor,
) -> Result<(), Vec<Diagnostic>> {
    let fail = || vec![graph_error("SPX-G173", descriptor.mismatch)];
    let contains_source = |expression: &Expr| {
        may_contain(
            expression,
            Expr::child,
            |node| matches!(&node.kind, ExprKind::Call { name, .. } if name == descriptor.name),
        )
    };
    let contains_resolved = |expression: &hir::ResolvedExpr| {
        may_contain(expression, hir::lexical_exit::child, |node| {
            matches!(&node.kind,
                hir::ResolvedExprKind::Call { callee: target, .. }
                    | hir::ResolvedExprKind::FunctionReference { target }
                    if target.as_str().starts_with(descriptor.prefix))
        })
    };
    // A retained descriptor requires independent source replay, including the case
    // where HIR has an extra call. Otherwise a path-free source census can
    // prove the whole module needs no replay.
    let resolved_uses = resolved.functions.iter().any(|function| {
        function
            .requires
            .iter()
            .chain(std::iter::once(&function.body))
            .chain(&function.ensures)
            .any(contains_resolved)
    }) || resolved.function_templates.iter().any(|function| {
        function
            .requires
            .iter()
            .chain(std::iter::once(&function.body))
            .chain(&function.ensures)
            .any(contains_resolved)
    });
    if !resolved_uses
        && !program.functions.iter().any(|function| {
            function
                .requires
                .iter()
                .chain(std::iter::once(&function.body))
                .chain(&function.ensures)
                .any(contains_source)
        })
    {
        return Ok(());
    }
    // Keep the existing logical three-string charge on both sides. The source
    // owns the stable ID and HIR owns the expression and target. Closure owner
    // text, however, may only live for the duration of a visitor callback.
    let mut expected = Vec::new();
    for function in &program.functions {
        let owner = source_owner(resolved, &function.stable_id)?;
        for (root, expression) in function
            .requires
            .iter()
            .enumerate()
            .filter(|(_, expression)| contains_source(expression))
            .map(|(i, e)| (budgeted_format(format_args!("requires.{i}")), e))
            .chain(contains_source(&function.body).then(|| (String::from("body"), &function.body)))
            .chain(
                function
                    .ensures
                    .iter()
                    .enumerate()
                    .filter(|(_, expression)| contains_source(expression))
                    .map(|(i, e)| (budgeted_format(format_args!("ensures.{i}")), e)),
            )
        {
            super::super::source_callables::visit_ast_call_expressions(
                expression,
                &root,
                &mut |expr, path| {
                    let ExprKind::Call {
                        name,
                        type_arguments,
                        args,
                    } = &expr.kind
                    else {
                        unreachable!()
                    };
                    if name != descriptor.name {
                        return Ok(());
                    }
                    let [Type::Named { name, arguments }] = type_arguments.as_slice() else {
                        return Err(fail());
                    };
                    if !arguments.is_empty() {
                        return Err(fail());
                    }
                    let local = program.types.iter().find(|ty| ty.name == *name);
                    let declaration = local
                        .or_else(|| {
                            program
                                .module_uses
                                .iter()
                                .find(|item| {
                                    item.kind == ModuleUseKind::Type && item.alias == *name
                                })
                                .and_then(|item| authored.get(item.persistent_id.as_str()))
                                .and_then(|item| item.ty)
                        })
                        .ok_or_else(fail)?;
                    let identity = (descriptor.derive)(declaration, args).ok_or_else(fail)?;
                    reserve_builder_structure(
                        std::mem::size_of::<(String, String, String)>()
                            + function.stable_id.len()
                            + identity.len(),
                    )?;
                    expected.push((
                        function.stable_id.as_str(),
                        hir::workspace_expression_identity(&owner, path),
                        identity,
                    ));
                    Ok(())
                },
            )?;
        }
    }
    let sites = crate::workspace_graph::invariant_functions::Sites::of(program, resolved)?;
    let mut actual = Vec::new();
    hir::visit_workspace_call_sites(resolved, &mut |owner, expression, target| {
        if target.as_str().starts_with(descriptor.prefix) {
            reserve_builder_structure(
                std::mem::size_of::<(String, String, String)>()
                    + owner.as_str().len()
                    + expression.len()
                    + target.as_str().len(),
            )?;
            actual.push((
                owner.projected_text(),
                sites.source(expression),
                target.as_str(),
            ));
        }
        Ok::<(), Vec<Diagnostic>>(())
    })?;
    expected.sort();
    actual.sort();
    let source_rows = expected
        .iter()
        .map(|(owner, expr, target)| (*owner, expr.as_str(), target.as_str()));
    let resolved_rows = actual
        .iter()
        .map(|(owner, expr, target)| (owner.as_ref(), expr.as_ref(), *target));
    if !source_rows.eq(resolved_rows) {
        return Err(fail());
    }
    Ok(())
}

// One indexed frame per ancestor. Width creates neither paths nor heap
// scratch. Excess depth takes the full verifier instead of proving absence.
pub(super) fn may_contain<T>(
    root: &T,
    child: impl Fn(&T, usize) -> Option<&T>,
    matches: impl Fn(&T) -> bool,
) -> bool {
    let mut stack = [None; 514];
    stack[0] = Some((root, 0usize));
    let mut len = 1usize;
    while len != 0 {
        len -= 1;
        let (node, next) = stack[len].take().expect("descriptor census frame");
        if next == 0 && matches(node) {
            return true;
        }
        if let Some(descendant) = child(node, next) {
            if len + 2 > stack.len() {
                return true;
            }
            stack[len] = Some((node, next + 1));
            stack[len + 1] = Some((descendant, 0));
            len += 2;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::verify;
    use crate::hir;
    use std::collections::BTreeMap;
    #[test]
    fn descriptor_source_owner_preserves_expression_bytes_and_refusal_frontiers() {
        use crate::bounded_output::with_limit_usage_refusal;
        use crate::test_allocation_observer::measure;

        let source_id = "app.main";
        let ast =
            crate::check("module app; @id(\"app.main\") fn main()->i64{0}", "app.spx").unwrap();
        let resolved = hir::resolve(&ast).unwrap();
        let previous = || hir::DeclarationId::new(source_id);
        let current = || super::source_owner(&resolved, source_id).unwrap();
        let (old_id, old) = measure(previous);
        let (new_id, new) = measure(current);
        assert_eq!(old_id, new_id);
        assert_eq!(old.allocations, 2);
        assert_eq!(new, Default::default());

        for path in ["body", "body.λ.🦀", "requires.10.field.2.value"] {
            let expected = || hir::workspace_expression_identity(&previous(), path);
            let actual = || hir::workspace_expression_identity(&current(), path);
            let (_, _, admitted, _) = with_limit_usage_refusal(usize::MAX, expected);
            for limit in 0..=admitted + 1 {
                assert_eq!(
                    with_limit_usage_refusal(limit, actual),
                    with_limit_usage_refusal(limit, expected)
                );
            }
        }
    }

    #[test]
    fn detached_descriptor_owner_pays_exact_backing_and_keeps_first_refusal() {
        use crate::bounded_output::{
            clear_active_floor, reserve_active_required, set_active_floor, with_limit_usage_refusal,
        };
        use crate::test_allocation_observer::measure;

        let ast =
            crate::check("module app; @id(\"app.main\") fn main()->i64{0}", "app.spx").unwrap();
        let resolved = hir::resolve(&ast).unwrap();
        for spelling in ["", "stale.main", "λ.🦀", "id\0suffix"] {
            // Measure the legacy Arc's live backing independently after its
            // temporary String has been dropped.
            let (previous, old) = measure(|| hir::DeclarationId::new(spelling));
            let backing = old.live;
            let ((id, observed), refused, used, receipt) =
                with_limit_usage_refusal(backing, || {
                    measure(|| super::source_owner(&resolved, spelling).unwrap())
                });
            assert_eq!(id, previous);
            assert_eq!((refused, used, receipt), (false, backing, None));
            assert_eq!(
                (observed.allocations, observed.allocated, observed.highwater),
                (1, backing, backing)
            );
            for (limit, floor) in [(0, 0), (backing - 1, 0), (backing, 1)] {
                let (error, refused, _, receipt) = with_limit_usage_refusal(limit, || {
                    assert!(set_active_floor(floor));
                    let error = super::source_owner(&resolved, spelling).unwrap_err();
                    clear_active_floor();
                    assert!(!reserve_active_required(0));
                    error
                });
                assert_eq!(error[0].code, "SPX-G171");
                assert!(refused);
                let receipt = receipt.unwrap();
                assert_eq!(
                    (receipt.requested, receipt.remaining, receipt.floor),
                    (backing, limit, floor)
                );
            }
        }
    }

    #[test]
    fn census_visits_late_siblings_and_falls_back_on_excess_depth() {
        struct Node(Vec<Node>);
        fn child(node: &Node, index: usize) -> Option<&Node> {
            node.0.get(index)
        }
        let wide = Node((0..1024).map(|_| Node(Vec::new())).collect());
        let last = wide.0.last().unwrap();
        assert!(super::may_contain(&wide, child, |n| std::ptr::eq(n, last)));
        assert!(!super::may_contain(&wide, child, |_| false));

        let deep = (0..1024).fold(Node(Vec::new()), |node, _| Node(vec![node]));
        assert!(super::may_contain(&deep, child, |_| false));
    }

    #[test]
    fn absent_sort_census_allocates_no_paths_but_injected_sort_still_refuses() {
        let ast = crate::check(
            "module empty; @id(\"app.main\") fn main()->i64{let value=3;value+4}",
            "empty.spx",
        )
        .unwrap();
        let resolved = hir::resolve(&ast).unwrap();
        let (result, overflow, bytes) = crate::bounded_output::with_limit_usage(0, || {
            verify(&ast, &resolved, &BTreeMap::new())
        });
        result.unwrap();
        assert!(!overflow);
        assert_eq!(bytes, 0);
        let sorted = crate::check(
            include_str!("../../../tests/fixtures/explicit-copy-sort-keys.spx"),
            "rank.spx",
        )
        .unwrap();
        let sorted = hir::resolve(&sorted).unwrap();
        assert_eq!(
            verify(&ast, &sorted, &BTreeMap::new()).unwrap_err()[0].code,
            "SPX-G173"
        );
    }
    #[test]
    fn unrelated_contracts_and_body_cost_no_sort_replay_paths() {
        let source = include_str!("../../../tests/fixtures/explicit-copy-sort-keys.spx");
        let extra = r#"
@id("sort.unrelated")
fn unrelated(x:i64)->i64
    requires x == x
    ensures result == x
{ x }
"#;
        let base = crate::check(source, "rank.spx").unwrap();
        let extended = crate::check(&format!("{source}{extra}"), "rank.spx").unwrap();
        let original_hir = hir::resolve(&base).unwrap();
        let extended_hir = hir::resolve(&extended).unwrap();
        let measure = |limit, ast, hir| {
            crate::bounded_output::with_limit_usage_refusal(limit, || {
                verify(ast, hir, &BTreeMap::new())
            })
        };
        let (result, refused, exact, receipt) = measure(usize::MAX, &base, &original_hir);
        result.unwrap();
        assert!(!refused && receipt.is_none() && exact > 0);
        for limit in [exact, exact - 1] {
            let original = measure(limit, &base, &original_hir);
            let mixed = measure(limit, &extended, &extended_hir);
            assert_eq!(mixed, original);
            assert_eq!(mixed.0.is_ok(), limit == exact);
            assert_eq!(mixed.1, limit < exact);
        }
    }

    #[test]
    fn independent_source_projection_binds_literal_keys_at_exact_call_identity() {
        let source = include_str!("../../../tests/fixtures/explicit-copy-sort-keys.spx");
        let ast = crate::check(source, "rank.spx").unwrap();
        let mut resolved = hir::resolve(&ast).unwrap();
        verify(&ast, &resolved, &BTreeMap::new()).unwrap();
        let function = resolved
            .functions
            .iter_mut()
            .find(|f| f.id.as_str() == "app.main")
            .unwrap();
        let hir::ResolvedExprKind::Block { statements, .. } = &mut function.body.kind else {
            panic!()
        };
        let mut targets = statements.iter_mut().filter_map(|statement| {
            let hir::ResolvedStatement::Assign { value, .. } = statement else {
                return None;
            };
            let hir::ResolvedExprKind::Call { callee, .. } = &mut value.kind else {
                return None;
            };
            let descriptor = crate::vec_ops::sort_keys::decode(callee.as_str())?;
            let first = descriptor.keys.first()?;
            (first.field.as_str() == "sort.priority" && first.descending)
                .then_some((callee, descriptor))
        });
        let (callee, mut descriptor) = targets.next().expect("descending priority sort");
        assert!(targets.next().is_none(), "ambiguous priority sort");
        descriptor.keys[0].descending = false;
        *callee = hir::DeclarationId::new(descriptor.identity().unwrap());
        // It is independently valid HIR for a DIFFERENT policy, but not this source.
        hir::validate(&resolved).unwrap();
        assert_eq!(
            verify(&ast, &resolved, &BTreeMap::new()).unwrap_err()[0].code,
            "SPX-G173"
        );
    }
    #[test]
    fn imported_nominal_authority_reconstructs_same_descriptor_and_rejects_prefix_import() {
        use crate::workspace_graph::{index_authored, synthetic_program};
        let provider=crate::parse("module rows; @id(\"rows.r\") record R { @id(\"rows.key\") key:i64, } @id(\"rows.main\") fn main()->i64{0}","rows.spx").unwrap();
        let caller=crate::parse("module app; use type @id(\"rows.r\") from rows as R; @id(\"app.main\") fn main()->i64{let v=vec_with_capacity<R>(0usize);let w=vec_sort_by<R>(v,\"key:desc\");0}","app.spx").unwrap();
        let programs = vec![provider, caller];
        let authored = index_authored(&programs).unwrap();
        let synthetic = synthetic_program(&programs[1], &authored, &programs).unwrap();
        let resolved =
            crate::vec_ops::with_authenticated_linked_source(|| hir::resolve(&synthetic)).unwrap();
        verify(&programs[1], &resolved, &authored).unwrap();
        let hostile=crate::parse("module bad; use function @id(\"core.vec.sort-by.v1:forged\") from rows as forged; @id(\"bad.main\") fn main()->i64{0}","bad.spx").unwrap();
        let errors = crate::workspace_graph::validate_uses(
            &[hostile],
            &BTreeMap::from([("rows", "rows.spx")]),
            &authored,
        )
        .unwrap_err();
        assert!(errors
            .iter()
            .any(|d| d.message.contains("cannot be imported")));
    }
}
