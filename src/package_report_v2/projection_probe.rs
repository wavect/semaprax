//! Diagnostic comparison only. Neither arm can publish a proof or an artifact.
//! The caller times each arm separately after parsing and resolving the source.

use crate::{ast::Program, bounded_output, codegen, diagnostic::Diagnostic, hir};

#[derive(Debug)]
pub struct Observation {
    pub charged: usize,
    pub overflowed: bool,
    pub c_bytes: Option<usize>,
    pub identical: bool,
}

/// The same immutable source and ordinary HIR as the report builder uses.
pub struct Subject<'a> {
    source: &'a Program,
    resolved: hir::ResolvedProgram,
}

impl<'a> Subject<'a> {
    pub fn prepare(source: &'a Program) -> Result<Self, Vec<Diagnostic>> {
        Ok(Self {
            source,
            resolved: hir::resolve(source)?,
        })
    }

    /// Compare against an independently emitted reference. Restrict observations
    /// to the real projection ceiling, including for exact-boundary trials.
    pub fn observe(
        &self,
        reference: &str,
        limit: usize,
        staged: bool,
    ) -> Result<Observation, Diagnostic> {
        let (result, overflowed, charged) =
            bounded_output::with_limit_usage(limit.min(super::TARGET_PROJECTION_MAX_BYTES), || {
                if staged {
                    codegen::CandidateNative::emit_package(self.source, &self.resolved)
                } else {
                    codegen::emit_c(self.source)
                }
            });
        let output = if overflowed { None } else { Some(result?) };
        Ok(Observation {
            charged,
            overflowed,
            c_bytes: output.as_ref().map(String::len),
            identical: output.as_deref() == Some(reference),
        })
    }
}
