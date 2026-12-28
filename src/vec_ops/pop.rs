//! `vec_pop<T>(v)`: the vector without its last element (`docs/VEC-POP-V1.md`).
//!
//! The element is dropped, not returned: every operation has one result, and a
//! vector and an owned element together have no carrier. Reading it first is
//! the ordinary read at `vec_len<T>(v) - 1usize`. An empty vector fails with
//! `semaprax.vec.v1` code 2, as an index outside the length does, and is not
//! taken.
use crate::ast::program_source::ProgramSource;

pub(crate) const NAME: &str = "vec_pop";
pub(crate) const ID: &str = "core.vec.pop";

/// Source selection for the additive prelude contract.
pub(crate) fn source_uses(program: &dyn ProgramSource) -> bool {
    super::source_calls(program, NAME)
}

pub(crate) fn resolved_uses(program: &crate::hir::ResolvedProgram) -> bool {
    super::uses_descriptor(program, ID)
}
