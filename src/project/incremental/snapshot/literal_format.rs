//! A cached format template and every child are authenticated against a new
//! resolution of the cached synthetic AST. The ordinary Project replay then
//! proves that AST was reconstructed from the canonical source inventory.
use super::*;

pub(super) fn replay_source(
    source: &str,
    synthetic: &Program,
    retained: &crate::hir::ResolvedProgram,
) -> Result<()> {
    let retained_uses = crate::literal_format::functions_use(&retained.functions);
    if !retained_uses && !source.contains(crate::literal_format::NAME) {
        return Ok(());
    }
    let fresh = crate::hir::resolve(synthetic).map_err(|_| {
        invalid("semantic snapshot literal-format source cannot be independently resolved")
    })?;
    if fresh.functions.len() != retained.functions.len() {
        return Err(invalid(
            "semantic snapshot literal-format function inventory disagrees",
        ));
    }
    for function in &fresh.functions {
        let expected = retained
            .functions
            .iter()
            .find(|item| item.id == function.id)
            .ok_or_else(|| invalid("semantic snapshot literal-format function is absent"))?;
        let uses = crate::literal_format::functions_use([function, expected]);
        if uses
            && (function.body != expected.body
                || function.requires != expected.requires
                || function.ensures != expected.ensures)
        {
            return Err(invalid(
                "semantic snapshot literal-format HIR disagrees with canonical source",
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
