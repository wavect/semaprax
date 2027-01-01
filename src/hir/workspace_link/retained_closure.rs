//! One validated program out of retained module parts, for a caller that needs
//! typed authority over them and not a backend input.
//!
//! No linker profile narrows the signatures here, because nothing is built from
//! the result. Every loan, cleanup and lexical fact is derived again from the
//! typed bodies, so a caller can compare a retained function with its linked
//! counterpart.
use super::compiler_prelude::workspace_compiler_prelude_for_every_declaration;
use super::*;

/// The program needs an entry of its own, since a library module has none.
const ENTRY: &str =
    "module closure.entry;\n\n@id(\"closure.entry.main\")\nfn main() -> i64\n{\n    0\n}\n";

/// `permits` holds the effects that the members declare, each one already
/// checked against the permits of the module that retains the member. The
/// effects of an interface import add nothing to it: a caller declares them.
pub(crate) fn link_retained_closure(
    functions: Vec<LinkedScalarFunction>,
    mut parts: LinkedScalarProjectParts,
    permits: BTreeSet<String>,
) -> Result<ResolvedProgram, Diagnostic> {
    let first = |mut errors: Vec<Diagnostic>| errors.swap_remove(0);
    let entry = crate::parse(ENTRY, std::path::Path::new("closure-entry.spx"))?;
    let entry = resolve(&entry).map_err(first)?;
    parts.declaration_facts.insert(
        entry.entrypoint.clone(),
        LinkedDeclarationFact {
            kind: DeclarationKind::Function,
            origin: IdentityOrigin::Explicit,
            owner: None,
        },
    );
    let mut functions = functions
        .into_iter()
        .map(|linked| linked.function)
        .chain(entry.functions)
        .collect::<Vec<_>>();
    functions.sort_by(|left, right| left.id.cmp(&right.id));
    let (mut declarations, types) = workspace_compiler_prelude_for_every_declaration()?;
    declarations.link_class_parents(&parts.class_parents, &parts.types)?;
    declarations.extend_linked_scalar_data(
        &parts.types,
        &parts.interfaces,
        &functions,
        &parts.function_templates,
        &parts.declaration_facts,
    )?;
    assemble(
        entry.module,
        entry.entrypoint,
        permits,
        (declarations, types),
        functions,
        Some(parts),
    )
}
