//! `fmt` of a single file leaves out a `uses` that the parser derives.
//!
//! ```text
//! permit { process.args.read, process.stdout.write }    permit { process.args.read, process.stdout.write }
//!
//! fn main() -> i64                                      fn main() -> i64
//!     uses { process.args.read, process.stdout.write }  {
//! {
//! ```
//!
//! A single file states its authority once, in its `permit`; a function
//! without a `uses` gains the permitted effects that its calls need
//! (`implied_output`). This is a kind of `small_forms`: it names every `uses`
//! line of a function and decides nothing, and a line is left out only when a
//! parse of the result prints the text it was made from. A `uses` that is
//! narrower than what the calls need, one in another order, and the `uses` of
//! a test that a declared input answers stay written. The `permit` stays, so
//! every authority of the file is named in what `fmt` prints.

use super::small_forms::{edit, Edit};

/// The `uses` line under the signature of each function.
pub(super) fn derived_uses(text: &str) -> Vec<Edit> {
    let mut found = Vec::new();
    let mut at = 0;
    for line in text.split('\n') {
        let uses = line
            .strip_prefix("    uses { ")
            .is_some_and(|effects| effects.ends_with(" }"));
        if uses && at > 0 {
            // With the line break before it.
            found.push(edit(at - 1, at + line.len(), String::new()));
        }
        at += line.len() + 1;
    }
    found
}
