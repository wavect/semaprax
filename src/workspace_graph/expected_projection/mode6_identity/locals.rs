use super::super::identity_slots::scalar_expression_identity_discount;
use super::names::Names;
use super::{complete_pattern, primitive, roots, scalar_callee, walk, Declared};
use crate::ast::{Expr, ExprKind, Function, Program, Statement};

mod fields;
use fields::Scope;

const MAX_NAMES: usize = 4096;

// The second result certifies a complete, method-free owner traversal.
// A method receiver may be re-entered, so no direct-root proof on a miss.
pub(super) fn discount(
    function: &Function,
    program: &Program,
    parameters: &Names<'_, ()>,
    declared: &Declared<'_, '_, '_>,
    shadowed: &Names<'_, ()>,
    calls: Option<super::ViewCalls<'_>>,
) -> Option<(usize, bool)> {
    let scratch = declared.scratch;
    let mut counts = Names::<Binding>::default();
    let mut blocked = Names::<()>::default();
    for parameter in &function.params {
        blocked.entry(&parameter.name, scratch)?;
    }
    let mut refused = false;
    let mut projects = false;
    let mut method = false;
    for root in roots(function) {
        if !walk(root, &mut |expression| {
            match &expression.kind {
                ExprKind::Project { .. } => projects = true,
                // Inherited method lowering can re-enter a receiver.
                ExprKind::MethodCall { .. } | ExprKind::SuperMethod { .. } => method = true,
                ExprKind::Block { statements, .. } => {
                    for statement in statements {
                        match statement {
                            Statement::Let { name, .. } => {
                                let Some(count) = counts.entry(name, scratch) else {
                                    refused = true;
                                    return false;
                                };
                                count.declarations = count.declarations.saturating_add(1);
                            }
                            Statement::For { item, .. }
                            | Statement::ForBorrow { item, .. }
                            | Statement::ForOwn { item, .. } => {
                                if blocked.entry(item, scratch).is_none() {
                                    refused = true;
                                    return false;
                                }
                                if let Statement::ForBorrow {
                                    index: Some(index), ..
                                } = statement
                                {
                                    if blocked.entry(&index.name, scratch).is_none() {
                                        refused = true;
                                        return false;
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
                ExprKind::Closure { params, .. } => {
                    for param in params {
                        if blocked.entry(&param.name, scratch).is_none() {
                            refused = true;
                            return false;
                        }
                    }
                }
                ExprKind::Match { arms, .. } => {
                    for arm in arms {
                        match complete_pattern(&arm.pattern, &mut blocked, 0, scratch) {
                            Some(true) => {}
                            Some(false) => return false,
                            None => {
                                refused = true;
                                return false;
                            }
                        }
                    }
                }
                _ => {}
            }
            counts.len() <= MAX_NAMES && blocked.len() <= MAX_NAMES
        }) {
            return if refused { None } else { Some((0, false)) };
        }
    }
    let fields = if projects
        && !method
        && calls.is_some()
        && function.explicit_id
        && std::ptr::eq(program, declared.program)
    {
        Some(Scope::parameter(function, declared)?)
    } else {
        None
    };
    let mut context = Context {
        counts,
        blocked,
        fields,
        view_reads: !method && view_reads(),
        parameters,
        declared,
        shadowed,
        calls,
    };
    let mut total = 0usize;
    for root in roots(function) {
        let Some((count, _)) = visit(root, &mut context, 0, 0, false)? else {
            return Some((0, false));
        };
        total = total.checked_add(count)?;
    }
    Some((total, !method))
}

#[derive(Default)]
struct Binding {
    declarations: u8,
    active: bool,
    scope: Scope,
    // Preserve legacy reads even when an initializer (such as an imported
    // alias) cannot establish a new result proof.
    result_scalar: bool,
}

// Names pays for complete (&str, Binding) rows. The extra flags fit in
// existing padding on all supported targets, including the first inline row.
const _: () = assert!(size_of::<(&str, Binding)>() == size_of::<(&str, (u8, bool))>());

struct Context<'a, 'b, 'program, 'index> {
    counts: Names<'a, Binding>,
    blocked: Names<'a, ()>,
    fields: Option<Scope>,
    view_reads: bool,
    parameters: &'b Names<'b, ()>,
    declared: &'b Declared<'program, 'index, 'b>,
    shadowed: &'b Names<'b, ()>,
    calls: Option<super::ViewCalls<'b>>,
}

// BASE + callee = four slots. BorrowPlace keeps expression, operation and
// root; only the nominal result is absent. Its operand is visited separately.
// This fact never establishes scalar ownership, even for an invalid input.
fn direct_view(expression: &Expr, context: &Context<'_, '_, '_, '_>) -> bool {
    let Some(calls) = &context.calls else {
        return false;
    };
    let ExprKind::Call {
        name,
        type_arguments,
        args,
    } = &expression.kind
    else {
        return false;
    };
    let [argument] = args.as_slice() else {
        return false;
    };
    let ExprKind::Var(root) = &argument.kind else {
        return false;
    };
    type_arguments.is_empty()
        && !root.is_empty()
        && root != "result"
        && super::VIEWS
            .iter()
            .enumerate()
            .any(|(i, op)| calls.available[i] && op.name() == name.as_str())
        && !context.shadowed.contains(name)
        && (calls.parameter == Some(root.as_str())
            || context
                .counts
                .get(root)
                .is_some_and(|binding| binding.scope.visible()))
}

fn initializer(expression: &Expr, context: &Context<'_, '_, '_, '_>) -> Option<bool> {
    match &expression.kind {
        ExprKind::Var(name) => Some(
            context
                .counts
                .get(name.as_str())
                .is_some_and(|binding| binding.active)
                || context.parameters.contains(name.as_str()),
        ),
        ExprKind::Call {
            name,
            args,
            type_arguments,
        } => {
            if !(type_arguments.is_empty()
                && !context.shadowed.contains(name.as_str())
                && !context
                    .declared
                    .program
                    .interfaces
                    .iter()
                    .any(|interface| interface.imports.iter().any(|import| import.name == *name)))
            {
                return Some(false);
            }
            scalar_callee(name, args.len(), context.declared)
        }
        _ => Some(false),
    }
}

// Only a complete walk below the raw 128-level ceiling can contribute.
// Structural reproduces the raw result-only rule, including Match. Extended
// depends on a local name and therefore cannot already have raw credit.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Proof {
    Unknown,
    // Only the call itself may supply a view initializer. This marker
    // never passes through a block, conditional, alias or scalar proof.
    DirectView,
    Structural,
    Extended,
}

impl Proof {
    fn scalar(self) -> bool {
        matches!(self, Self::Structural | Self::Extended)
    }

    fn both(self, other: Self) -> Self {
        match (self, other) {
            (Self::Unknown | Self::DirectView, _) | (_, Self::Unknown | Self::DirectView) => {
                Self::Unknown
            }
            (Self::Structural, Self::Structural) => Self::Structural,
            _ => Self::Extended,
        }
    }
}

// Context.calls witnesses exact program and function membership and the
// absence of generics and closures. Never infer through an import, even
// in the estimate that omits imported signatures. Bound the alias scan.
fn leaf(expression: &Expr, context: &Context<'_, '_, '_, '_>) -> Option<Proof> {
    let proven = match &expression.kind {
        ExprKind::Var(name) if context.calls.is_some() && name != "result" && !name.is_empty() => {
            context.parameters.contains(name)
                || context.counts.get(name).is_some_and(|b| b.result_scalar)
        }
        ExprKind::Call { name, .. }
            if context.calls.is_some()
                && !name.is_empty()
                && name != "result"
                && context.declared.program.interfaces.is_empty()
                && context.declared.program.module_uses.len() <= 64
                && !context
                    .declared
                    .program
                    .module_uses
                    .iter()
                    .any(|u| u.alias == *name)
                && crate::byte_ops::by_name(name).is_none()
                && crate::map_ops::by_name(name).is_none()
                && crate::list_ops::by_name(name).is_none()
                && crate::stdin_stream_ops::pure_by_name(name).is_none()
                && name != crate::literal_format::NAME
                && name != crate::clock_ops::NAME
                && name != crate::vec_field::NAME
                && name != crate::vec_ops::string_slot::NAME
                && !crate::vec_ops::field_unique::literal_call(name)
                && name != crate::vec_ops::field_update::NAME =>
        {
            // The same paid directory excludes nonprimitive results, generic
            // declarations, wrong arities and duplicates. initializer excludes
            // shadowing, explicit type arguments and other compiler operations.
            initializer(expression, context)?
        }
        kind => {
            return Some(if scalar_expression_identity_discount(kind) != 0 {
                Proof::Structural
            } else {
                Proof::Unknown
            });
        }
    };
    Some(if proven {
        Proof::Extended
    } else {
        Proof::Unknown
    })
}

/// Declaration-order traversal, not inferred global name typing. A candidate
/// enters only after its initializer and exits with its declaring Block. Unique
/// names exclude parameter/pattern/loop/closure collisions throughout the
/// function. Checked assignments preserve the binding's established type.
fn visit(
    expression: &Expr,
    context: &mut Context<'_, '_, '_, '_>,
    mut active_count: usize,
    depth: usize,
    need_leaf: bool,
) -> Option<Option<(usize, Proof)>> {
    if depth >= 128 {
        return Some(None);
    }
    let direct = direct_view(expression, context);
    let mut count = usize::from(
        direct
            || (context.fields.is_some()
                && matches!(expression.kind, ExprKind::Project { .. })
                && {
                    context.declared.scratch.reserve(fields::LOOKUP)?;
                    fields::direct(expression, context)
                })
            || matches!(&expression.kind, ExprKind::Var(name) if context.counts.get(name.as_str())
                .is_some_and(|binding| binding.active || binding.scope == Scope::VIEW)),
    );
    let proof;
    if let ExprKind::Block { statements, tail } = &expression.kind {
        for statement in statements {
            let mut value_proof = Proof::Unknown;
            for index in 0..statement.child_count() {
                let Some(child) = statement.child(index) else {
                    return Some(None);
                };
                let Some((child_count, child_proof)) = visit(
                    child,
                    context,
                    active_count,
                    depth + 1,
                    matches!(statement, Statement::Let { .. }),
                )?
                else {
                    return Some(None);
                };
                count = count.checked_add(child_count)?;
                value_proof = child_proof;
            }
            if let Statement::Let {
                name,
                declared,
                mutable,
                syntax,
                value,
                ..
            } = statement
            {
                if context
                    .counts
                    .get(name.as_str())
                    .is_some_and(|binding| binding.declarations == 1)
                    && !context.blocked.contains(name.as_str())
                {
                    // Let has exactly one child. Keep the older direct
                    // initializer rule for reads, including compiler calls.
                    let scalar = if let Some(ty) = declared {
                        primitive(ty)
                    } else if value_proof.scalar() {
                        true
                    } else if matches!(value.kind, ExprKind::Var(_) | ExprKind::Call { .. }) {
                        initializer(value, context)?
                    } else {
                        false
                    };
                    // A direct unshadowed view returns Str or SliceU8.
                    // A later read keeps its expression and Place root.
                    // Only the nominal slot is absent. Reuse this walk's
                    // call verdict and scope byte, with no second lookup.
                    let scope = if value_proof == Proof::DirectView
                        && !scalar
                        && !*mutable
                        && declared.is_none()
                        && matches!(syntax, crate::ast::LetSyntax::Authored)
                        && !name.is_empty()
                        && name != "result"
                    {
                        Scope::VIEW
                    } else if context.fields.is_some() && declared.is_none() {
                        Scope::initializer(value, context.declared)?
                    } else {
                        Scope::VISIBLE
                    };
                    let binding = context.counts.get_mut(name.as_str()).unwrap();
                    binding.scope = scope;
                    binding.result_scalar = scalar && value_proof.scalar();
                    if scalar {
                        if active_count == MAX_NAMES {
                            return Some(None);
                        }
                        binding.active = true;
                        active_count += 1;
                    }
                }
            }
        }
        let Some((tail_count, tail_proof)) =
            visit(tail, context, active_count, depth + 1, depth != 0)?
        else {
            return Some(None);
        };
        count = count.checked_add(tail_count)?;
        proof = if tail_proof.scalar() {
            tail_proof
        } else {
            Proof::Unknown
        };
        for statement in statements {
            if let Statement::Let { name, .. } = statement {
                let binding = context.counts.get_mut(name.as_str()).unwrap();
                binding.active = false;
                binding.scope = Scope::default();
                binding.result_scalar = false;
            }
        }
    } else {
        let mut descend = |child: &Expr, needed: bool| -> Option<Option<Proof>> {
            let Some((child_count, result)) =
                visit(child, context, active_count, depth + 1, needed)?
            else {
                return Some(None);
            };
            count = count.checked_add(child_count)?;
            Some(Some(result))
        };
        proof = match &expression.kind {
            ExprKind::If {
                condition,
                then_branch,
                else_branch,
            } => {
                let Some(_) = descend(condition, false)? else {
                    return Some(None);
                };
                let Some(yes) = descend(then_branch, true)? else {
                    return Some(None);
                };
                let Some(no) = descend(else_branch, true)? else {
                    return Some(None);
                };
                yes.both(no)
            }
            ExprKind::Match {
                scrutinee, arms, ..
            } => {
                let Some(_) = descend(scrutinee, false)? else {
                    return Some(None);
                };
                let mut structural = !arms.is_empty();
                for arm in arms {
                    if let Some(guard) = &arm.guard {
                        if descend(guard, false)?.is_none() {
                            return Some(None);
                        }
                    }
                    let Some(result) = descend(&arm.value, false)? else {
                        return Some(None);
                    };
                    structural &= result == Proof::Structural;
                }
                if structural {
                    Proof::Structural
                } else {
                    Proof::Unknown
                }
            }
            _ => {
                for child in expression.children() {
                    if descend(child, false)?.is_none() {
                        return Some(None);
                    }
                }
                if need_leaf && direct && context.view_reads {
                    Proof::DirectView
                } else if need_leaf {
                    leaf(expression, context)?
                } else if scalar_expression_identity_discount(&expression.kind) != 0 {
                    Proof::Structural
                } else {
                    Proof::Unknown
                }
            }
        };
    }
    // Never narrow the function/contract root. For a nested scalar result
    // retain its expression ID and every child, but no nominal ID or owned
    // temporary. Calls and reads keep their separate, original discounts.
    if depth != 0
        && proof == Proof::Extended
        && matches!(
            expression.kind,
            ExprKind::Block { .. } | ExprKind::If { .. }
        )
    {
        count = count.checked_add(2)?;
    }
    Some(Some((count, proof)))
}

#[cfg(test)]
mod field_tests;
#[cfg(test)]
mod result_tests;

fn view_reads() -> bool {
    #[cfg(test)]
    if BEFORE_VIEW_READS.get() {
        return false;
    }
    true
}

#[cfg(test)]
thread_local! {
    static BEFORE_VIEW_READS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

#[cfg(test)]
pub(super) fn before_view_reads() -> impl Drop {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            BEFORE_VIEW_READS.set(self.0);
        }
    }
    Restore(BEFORE_VIEW_READS.replace(true))
}

#[cfg(test)]
mod view_read_tests;
