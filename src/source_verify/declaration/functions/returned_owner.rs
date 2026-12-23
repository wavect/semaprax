//! A postcondition runs after the body has handed over its result. An owned
//! parameter that the body returns by name is gone by then, as one that the
//! body passes on is: reading it in `ensures` is the same use after a move.

use crate::ast::{ExprKind, Function, LexicalExitKind, Type};
use crate::diagnostic::Diagnostic;
use crate::source_verify::binding::{Availability, Binding};
use crate::source_verify::type_table::TypeTable;
use std::collections::{BTreeMap, HashMap};

/// The parameters that the body returns, whole or in part, and whether every
/// path returns the same place.
#[derive(Default)]
pub(super) struct Returned(BTreeMap<String, bool>);

/// Mark every owned parameter, or field of one, that some path returns. A
/// returned `string` is a copy, so it stays readable.
pub(super) fn mark(
    function: &Function,
    variables: &mut HashMap<String, Binding>,
    types: &TypeTable,
) -> Returned {
    let mut returned = Returned::default();
    if function.ensures.is_empty()
        || function.return_type == Type::String
        || !types.needs_drop(&function.return_type)
    {
        return returned;
    }
    let mut results = vec![&function.body];
    let mut nodes = vec![&function.body];
    while let Some(node) = nodes.pop() {
        if let ExprKind::LexicalExit {
            kind: LexicalExitKind::Return,
            value: Some(value),
        } = &node.kind
        {
            results.push(value);
        }
        node.for_each_child(|child| nodes.push(child));
    }
    let mut paths = 0usize;
    let mut places = BTreeMap::<(&str, Vec<String>), usize>::new();
    while let Some(result) = results.pop() {
        match &result.kind {
            ExprKind::Block { tail, .. } => results.push(tail),
            ExprKind::If {
                then_branch,
                else_branch,
                ..
            } => results.extend([&**then_branch, &**else_branch]),
            ExprKind::Match { arms, .. } => results.extend(arms.iter().map(|arm| &arm.value)),
            // Its value is a result of its own.
            ExprKind::LexicalExit { .. } => {}
            _ => {
                paths += 1;
                let mut fields = Vec::new();
                let mut root = result;
                while let ExprKind::Project { base, field, .. } = &root.kind {
                    fields.push(field.clone());
                    root = base;
                }
                if let ExprKind::Var(name) = &root.kind {
                    fields.reverse();
                    *places.entry((name.as_str(), fields)).or_default() += 1;
                }
            }
        }
    }
    for ((name, fields), count) in places {
        // Locals are out of scope here, so only a parameter is found.
        let Some(binding) = variables.get_mut(name) else {
            continue;
        };
        if !types.needs_drop(&binding.ty) {
            continue;
        }
        let always = count == paths;
        returned.0.insert(name.to_owned(), always);
        let state = if always {
            Availability::Moved
        } else {
            Availability::MaybeMoved
        };
        let place = if fields.is_empty() {
            &mut binding.availability
        } else {
            binding
                .moved_places
                .entry(fields)
                .or_insert(Availability::Available)
        };
        if *place != Availability::Moved {
            *place = state;
        }
    }
    returned
}

/// The general help, to borrow, does not fit a value that is returned.
pub(super) fn explain(refusals: &mut [Diagnostic], returned: &Returned) {
    for refusal in refusals {
        if !matches!(
            refusal.code,
            "SPX-O101" | "SPX-O107" | "SPX-O109" | "SPX-O110"
        ) {
            continue;
        }
        let named = |name: &str| {
            let mut quoted = refusal.message.split('`').skip(1).step_by(2);
            quoted.any(|place| place.split('.').next() == Some(name))
        };
        let Some((_, always)) = returned.0.iter().find(|(name, _)| named(name)) else {
            continue;
        };
        let reason = if *always {
            "the body returns this value before `ensures` runs"
        } else {
            "one path of the body returns this value before `ensures` runs, and `ensures` is checked for every path"
        };
        refusal.help = Some(format!(
            "{reason}; pass what the postcondition needs as its own parameter, for example `size: usize` with `requires vec_len<i64>(items) == size`, and read `size` in `ensures`"
        ));
    }
}
