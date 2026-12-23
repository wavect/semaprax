//! Program authority for authored lexical exits that no closed receiver owns.
//!
//! A retained module keeps its functions, not its program, and the Graph
//! selectors refuse a lexical exit they cannot replay against a program. While
//! retention still holds the complete checked program of a module, this module
//! runs the full-program Graph selection on it, which replays HIR, exits and
//! cleanup, and seals the answer with a digest of everything the module
//! retains. Reception computes the digest again: a module that differs in any
//! retained fact has no authority and keeps the refusal.
use std::fmt::{self, Write};

use super::{hir, reserve_builder_structure, Diagnostic, LinkFact, WorkspaceResolvedModule};
use sha2::{Digest, Sha256};

const DOMAIN: &[u8] = b"semaprax.retained-lexical-authority.v1\0";

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct Seal {
    schema: &'static str,
    digest: [u8; 32],
}

struct Hashed(Sha256);
impl Write for Hashed {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0.update(text.as_bytes());
        Ok(())
    }
}

/// Every retained semantic fact, in its exact order. The link facts are left
/// out because the seal is one of them; the workspace validators derive those
/// again from the source.
fn digest(module: &WorkspaceResolvedModule) -> [u8; 32] {
    let mut hashed = Hashed(Sha256::new());
    hashed.0.update(DOMAIN);
    let mut part = |value: &dyn fmt::Debug| {
        // Writing to a hash cannot fail.
        let _ = write!(hashed, "{value:?}\0");
    };
    part(&module.path);
    part(&module.module);
    part(&module.permits);
    part(&module.signature_types);
    for item in &module.types {
        part(item);
    }
    for item in &module.interfaces {
        part(item);
    }
    for item in &module.functions {
        part(item);
    }
    for item in &module.function_templates {
        part(item);
    }
    for item in &module.function_instances {
        part(item);
    }
    hashed.0.finalize().into()
}

/// The full-program Graph schema of a checked program with lexical exits. A
/// program without exits, one whose Copy discards already select their own
/// Graph, and one that the full selection refuses keep their existing route.
pub(super) fn select(
    program: &hir::ResolvedProgram,
) -> Result<Option<&'static str>, Vec<Diagnostic>> {
    let mut lexical = false;
    for function in program
        .functions
        .iter()
        .chain(program.function_instances.iter().map(|i| &i.function))
    {
        lexical |= hir::lexical_exit::requires(function).map_err(|error| vec![error])?;
    }
    if !lexical || hir::copy_discard_program_uses(program) {
        return Ok(None);
    }
    Ok(crate::graph::graph_schema(program).ok())
}

/// Bind a selected schema to the module that retention just completed.
pub(super) fn seal(
    module: &mut WorkspaceResolvedModule,
    schema: Option<&'static str>,
) -> Result<(), Vec<Diagnostic>> {
    let Some(schema) = schema else {
        return Ok(());
    };
    reserve_builder_structure(std::mem::size_of::<LinkFact>())?;
    let digest = digest(module);
    module
        .link_facts
        .push(LinkFact::Lexical(Seal { schema, digest }));
    Ok(())
}

/// The sealed schema, only while the module is exactly what was sealed.
pub(super) fn receive(module: &WorkspaceResolvedModule) -> Option<&'static str> {
    let mut seals = module.link_facts.iter().filter_map(|fact| match fact {
        LinkFact::Lexical(seal) => Some(seal),
        _ => None,
    });
    let seal = seals.next()?;
    (seals.next().is_none() && seal.digest == digest(module)).then_some(seal.schema)
}
