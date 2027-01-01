//! The effects that a single file may leave out (`docs/PRINTLN-V1.md`, "A file
//! that prints needs no declaration" and "A `permit` once").
//!
//! `println(text)` is one `stdout_write`, which needs the effect
//! `process.stdout.write` in the `uses` of its function, in the `uses` of
//! every function that calls that one, and in the `permit` of the module. A
//! file that left them out was refused with `SPX-E102`, so no accepted
//! program changes. The parser now writes them, and canonical text prints
//! them: the authority stays in the text that `fmt` gives.
//!
//! `process.stdout.write` and `process.stderr.write` are implied whole, by a
//! call of `stdout_write`, `stdout_append`, `stderr_write` or `stderr_append`
//! (`println`, `eprintln` and the repeated writes are these calls). Every
//! other effect needs the `permit` that the author writes: the file states its
//! authority once, and a function without a `uses` of its own gains the
//! permitted effects that its calls need. A `uses` written by hand is a
//! narrower promise. It keeps its input effects and is checked against them.
//!
//! A function needs an effect that it declares, that a compiler function
//! called in its contracts or body needs, or that a function of the file which
//! it calls by name needs. The `permit` gains each of the two output effects
//! that a function of the file then declares, also where the `uses` was
//! written by hand: such a file was refused with `SPX-E101`, and a file that
//! was accepted permits what its functions declare, so it keeps its text.
//! Methods of a class and calls through a function value are not followed:
//! they keep `SPX-E102`, and the effects of a method keep `SPX-E101`.

use std::collections::BTreeMap;

use crate::ast::{Program, Type};
use crate::command_io_ops::{
    STDERR_APPEND_NAME, STDERR_WRITE_EFFECT, STDERR_WRITE_NAME, STDOUT_APPEND_NAME,
    STDOUT_WRITE_EFFECT,
};
use crate::host_io_ops::STDOUT_WRITE_NAME;

/// The effects that need no `permit`, in the order of their place in a set of
/// this module. The hand-written permits follow them.
const OUTPUT: [&str; 2] = [STDOUT_WRITE_EFFECT, STDERR_WRITE_EFFECT];

/// The calls that imply their output effect without a `permit`.
const WRITES: [&str; 4] = [
    STDOUT_WRITE_NAME,
    STDOUT_APPEND_NAME,
    STDERR_WRITE_NAME,
    STDERR_APPEND_NAME,
];

/// The effects that a call of the compiler function `name` needs, as
/// `SPX-E102` asks for them.
fn needed(name: &str) -> Vec<&'static str> {
    if let Some(op) = crate::string_ops::by_name(name) {
        return op.effect().into_iter().collect();
    }
    if let Some(op) = crate::host_io_ops::by_name(name) {
        return vec![op.effect()];
    }
    crate::command_io_ops::by_name(name).map_or_else(Vec::new, |op| {
        crate::command_io_ops::required_effects(op).collect()
    })
}

/// Add `effect` to `list`, at its place if the list is in order. Whether it
/// was missing.
fn add(list: &mut Vec<String>, effect: &str) -> bool {
    if list.iter().any(|declared| declared == effect) {
        return false;
    }
    let ordered = list.windows(2).all(|pair| pair[0] <= pair[1]);
    let at = if ordered {
        list.partition_point(|declared| declared.as_str() < effect)
    } else {
        list.len()
    };
    list.insert(at, effect.to_owned());
    true
}

/// Write the effects that the functions of `program` need and do not declare,
/// and permit the output effects that a function then declares.
pub(super) fn declare(program: &mut Program) {
    let mut effects = OUTPUT.map(str::to_owned).to_vec();
    for permit in &program.permits {
        if !effects.contains(permit) {
            effects.push(permit.clone());
        }
    }
    let functions = &program.functions;
    // A `uses` written by hand gains the output effects only.
    let open: Vec<bool> = functions
        .iter()
        .map(|function| function.effects.is_empty())
        .collect();
    let gains = |at: usize, place: usize| place < OUTPUT.len() || open[at];
    let mut index = BTreeMap::new();
    for (at, function) in functions.iter().enumerate() {
        index.entry(function.name.as_str()).or_insert(at);
    }
    let mut needs = vec![vec![false; effects.len()]; functions.len()];
    let mut callers = vec![Vec::new(); functions.len()];
    for (at, function) in functions.iter().enumerate() {
        for (place, effect) in effects.iter().enumerate() {
            needs[at][place] = function.effects.contains(effect);
        }
        let contracts = function.requires.iter().chain(&function.ensures);
        for root in contracts.chain(std::iter::once(&function.body)) {
            root.visit_calls(&mut |name, _| {
                // A callable parameter shadows a same-named global function
                // throughout this function. Its effect is resolved at the
                // callback boundary, not from that global declaration.
                if function
                    .params
                    .iter()
                    .any(|param| param.name == name && matches!(param.ty, Type::Function { .. }))
                {
                    return;
                }
                // A function of the file with one of the names is its own.
                if let Some(callee) = index.get(name) {
                    callers[*callee].push(at);
                    return;
                }
                let writes = WRITES.contains(&name);
                for effect in needed(name) {
                    let permitted = program.permits.iter().any(|permit| permit == effect);
                    if !(writes || open[at] && permitted) {
                        continue;
                    }
                    if let Some(place) = effects.iter().position(|known| known == effect) {
                        needs[at][place] = true;
                    }
                }
            });
        }
    }
    // A callback instance calls its authenticated target directly. Preserve
    // explicit uses on the caller, including a narrower output set.
    for (caller, target) in super::protocol_bounds::inferred_calls(program, &index) {
        callers[target].push(caller);
    }
    let mut pending: Vec<usize> = (0..functions.len()).collect();
    while let Some(callee) = pending.pop() {
        let from = needs[callee].clone();
        for caller in &callers[callee] {
            let mut grew = false;
            for (place, needed) in from.iter().enumerate() {
                if *needed && !needs[*caller][place] && gains(*caller, place) {
                    needs[*caller][place] = true;
                    grew = true;
                }
            }
            if grew {
                pending.push(*caller);
            }
        }
    }
    let mut permitted = [false; 2];
    for (function, needs) in program.functions.iter_mut().zip(needs) {
        for (place, effect) in effects.iter().enumerate() {
            if needs[place] {
                add(&mut function.effects, effect);
                if let Some(output) = permitted.get_mut(place) {
                    *output = true;
                }
            }
        }
    }
    for (place, effect) in OUTPUT.iter().enumerate() {
        if permitted[place] {
            add(&mut program.permits, effect);
        }
    }
}
