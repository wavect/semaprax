//! The part of a joined program that its Web exports reach. The bindings of a
//! package offer nothing else, so what only `main` needs, such as its output or
//! a type with a text, is no reason to refuse them.

use std::collections::BTreeSet;

use super::names;
use crate::ast::Program;

/// `program` without the functions, types and permits that the functions
/// `exports` do not need. A program has a `main`; one that no export needs is
/// empty here, and the package does not offer it.
pub(super) fn reached(program: &Program, exports: &[String]) -> Program {
    selected(program, exports, true)
}

pub(super) fn selected(program: &Program, exports: &[String], keep_main: bool) -> Program {
    let mut kept = program.clone();
    // These name functions by other means than their spelling.
    if !program.protocols.is_empty()
        || !program.implementations.is_empty()
        || !program.session_protocols.is_empty()
    {
        return kept;
    }
    let Ok(empty) = crate::parse("module empty;\n\nfn main() -> i64\n{\n    0\n}\n", "") else {
        return kept;
    };
    // One type at a time.
    let mut single = program.clone();
    single.functions.clear();
    let mut names = BTreeSet::new();
    let mut pending: Vec<String> = program
        .functions
        .iter()
        .filter(|function| exports.contains(&function.stable_id))
        .map(|function| function.name.clone())
        .collect();
    while let Some(name) = pending.pop() {
        if !names.insert(name.clone()) {
            continue;
        }
        for function in program.functions.iter().filter(|item| item.name == name) {
            pending.extend(names::mentioned_by(function));
        }
        for declaration in program.types.iter().filter(|item| item.name == name) {
            single.types = vec![declaration.clone()];
            pending.extend(names::mentioned_by_types(&single));
        }
    }
    kept.types
        .retain(|declaration| names.contains(&declaration.name));
    kept.functions.retain(|function| {
        (keep_main && function.name == "main") || names.contains(&function.name)
    });
    if !names.contains("main") {
        for main in kept.functions.iter_mut().filter(|item| item.name == "main") {
            let stable_id = main.stable_id.clone();
            let explicit_id = main.explicit_id;
            main.clone_from(&empty.functions[0]);
            main.stable_id = stable_id;
            main.explicit_id = explicit_id;
        }
    }
    let effects: BTreeSet<String> = kept
        .functions
        .iter()
        .chain(super::methods(&kept))
        .flat_map(|function| function.effects.iter().cloned())
        .collect();
    kept.permits.retain(|effect| {
        effects.contains(effect)
            || super::provider_mode::applies(effect, |base| effects.contains(base))
    });
    kept
}
