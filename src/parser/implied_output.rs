//! The output effects of a file that prints (`docs/PRINTLN-V1.md`, "A file
//! that prints needs no declaration").
//!
//! `println(text)` is one `stdout_write`, which needs the effect
//! `process.stdout.write` in the `uses` of its function, in the `uses` of
//! every function that calls that one, and in the `permit` of the module. A
//! file that left them out was refused with `SPX-E102`, so no accepted
//! program changes. The parser now writes them, and canonical text prints
//! them: the authority stays in the text that `fmt` gives.
//!
//! Only `process.stdout.write` and `process.stderr.write` are implied, by a
//! call of `stdout_write`, `stdout_append`, `stderr_write` or `stderr_append`
//! (`println`, `eprintln` and the repeated writes are these calls). Arguments,
//! the environment, files, the network and the clock stay declared by hand.
//!
//! A function needs an effect that it declares, that one of the four calls
//! in its contracts or body brings, or that a function of the file which it
//! calls by name needs. The `permit` gains each of the two effects that a
//! function of the file then declares, also where the `uses` was written by
//! hand: such a file was refused with `SPX-E101`, and a file that was
//! accepted permits what its functions declare, so it keeps its text.
//! Methods of a class and calls through a function value are not followed:
//! they keep `SPX-E102`, and the effects of a method keep `SPX-E101`.

use std::collections::BTreeMap;

use crate::ast::Program;
use crate::command_io_ops::{
    STDERR_APPEND_NAME, STDERR_WRITE_EFFECT, STDERR_WRITE_NAME, STDOUT_APPEND_NAME,
    STDOUT_WRITE_EFFECT,
};
use crate::host_io_ops::STDOUT_WRITE_NAME;

/// The implied effects, in the order of their place in a set of this module.
const OUTPUT: [&str; 2] = [STDOUT_WRITE_EFFECT, STDERR_WRITE_EFFECT];

/// The place in `OUTPUT` of the effect that a call of `name` needs.
fn written(name: &str) -> Option<usize> {
    match name {
        STDOUT_WRITE_NAME | STDOUT_APPEND_NAME => Some(0),
        STDERR_WRITE_NAME | STDERR_APPEND_NAME => Some(1),
        _ => None,
    }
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

/// Write the output effects that the functions of `program` need and do not
/// declare, and permit the ones that a function then declares.
pub(super) fn declare(program: &mut Program) {
    let functions = &program.functions;
    let mut index = BTreeMap::new();
    for (at, function) in functions.iter().enumerate() {
        index.entry(function.name.as_str()).or_insert(at);
    }
    let mut needs = vec![[false; 2]; functions.len()];
    let mut callers = vec![Vec::new(); functions.len()];
    for (at, function) in functions.iter().enumerate() {
        for (place, effect) in OUTPUT.iter().enumerate() {
            needs[at][place] = function.effects.iter().any(|declared| declared == effect);
        }
        let contracts = function.requires.iter().chain(&function.ensures);
        for root in contracts.chain(std::iter::once(&function.body)) {
            root.visit_calls(&mut |name, _| {
                // A function of the file with one of the names is its own.
                if let Some(callee) = index.get(name) {
                    callers[*callee].push(at);
                } else if let Some(place) = written(name) {
                    needs[at][place] = true;
                }
            });
        }
    }
    let mut open: Vec<usize> = (0..functions.len()).collect();
    while let Some(callee) = open.pop() {
        let from = needs[callee];
        for caller in &callers[callee] {
            let mut grew = false;
            for place in 0..OUTPUT.len() {
                if from[place] && !needs[*caller][place] {
                    needs[*caller][place] = true;
                    grew = true;
                }
            }
            if grew {
                open.push(*caller);
            }
        }
    }
    let mut permitted = [false; 2];
    for (function, needs) in program.functions.iter_mut().zip(needs) {
        for (place, effect) in OUTPUT.iter().enumerate() {
            if needs[place] {
                add(&mut function.effects, effect);
                permitted[place] = true;
            }
        }
    }
    for (place, effect) in OUTPUT.iter().enumerate() {
        if permitted[place] {
            add(&mut program.permits, effect);
        }
    }
}
