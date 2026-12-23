//! The loop refusal that depends on the class of a receiver.

use super::resolve_verified;
use crate::ast::Program;
use crate::diagnostic::Diagnostic;

/// The `SPX-T252` refusal of a class method called in a loop that the source
/// verifier leaves open, because it does not know the class of the receiver.
/// `program` has no source error, or only lacks `main` (`library`): then an
/// empty one stands in, as only a program with an entry resolves alone.
pub(crate) fn refusal(program: &Program, library: bool) -> Option<Diagnostic> {
    if !crate::loop_calls::methods_undecided(program) {
        return None;
    }
    let refused = if library {
        const ENTRY: &str = "module spx.entry;\n@id(\"spx.entry.main\")\nfn main() -> i64 { 0 }\n";
        let mut entered = program.clone();
        let mut entry = crate::parse(ENTRY, "entry.spx").ok()?;
        entered.functions.append(&mut entry.functions);
        resolve_verified(&entered, None).err()
    } else {
        resolve_verified(program, None).err()
    };
    refused.filter(|refusal| refusal.code == "SPX-T252")
}
