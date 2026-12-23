//! Method names that a loop may call on one class and not on another.

use super::{ast_copy_class, ast_method_admitted};
use crate::ast::{Program, Type, TypeDeclaration, TypeDeclarationKind};
use std::collections::{HashMap, HashSet};

/// Whether some method name qualifies for a loop on one class and not on
/// another one. Only then can [`super::ast_method_call_admitted`] let a call
/// pass that HIR validation refuses.
pub(crate) fn undecided(program: &Program) -> bool {
    let classes = program
        .types
        .iter()
        .filter(|class| matches!(class.kind, TypeDeclarationKind::Class { .. }))
        .map(|class| (class.name.as_str(), class))
        .collect::<HashMap<_, _>>();
    if classes.len() < 2 {
        return false;
    }
    let mut verdicts = HashMap::new();
    classes.values().any(|class| {
        let mut chain: Vec<&TypeDeclaration> = vec![class];
        while let Some(Type::Named { name, .. }) = chain[chain.len() - 1].extends.as_ref() {
            match classes.get(name.as_str()) {
                Some(parent) if chain.len() <= classes.len() => chain.push(parent),
                _ => break,
            }
        }
        let copy = ast_copy_class(&chain);
        let mut nearest = HashSet::new();
        chain.iter().any(|holder| {
            let TypeDeclarationKind::Class { methods, .. } = &holder.kind else {
                return false;
            };
            methods.iter().any(|method| {
                let name = method.name.as_str();
                let admitted = copy && ast_method_admitted(program, method);
                nearest.insert(name) && *verdicts.entry(name).or_insert(admitted) != admitted
            })
        })
    })
}
