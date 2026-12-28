//! Narrow only the HIR text allowance for literal vector descriptors.
//!
//! The second mode-six identity walk visits each authored function root
//! (requires, body, ensures) once, following the same children, including
//! guards, that declaration_cost::ast_expr_cost_at charges. Each such call
//! added eight MAX_DESCRIPTOR_BYTES to BOTH raw.total and raw.string_bytes.
//! No other tree is visited here. Keep the synthetic AST and all carried
//! bodies, instantiations and defaults at full price. The retained arm still
//! owns the same local expressions with the same imported type identities.
use super::Declared;
use crate::ast::{
    Expr, ExprKind, ModuleUseKind, Program, Type, TypeDeclaration, TypeDeclarationKind,
};
use crate::vec_ops::{field_unique, field_update, sort_keys};
use crate::workspace_graph::AuthoredKind;

#[path = "descriptor_bound.rs"]
mod descriptor_bound;

// At most eight lookups per module per forecast arm. A ninth cancels the
// entire reduction, so source order never decides which calls earn credit.
// Each attempt, even a miss, pays before lookup from the identity walk's
// local or active scratch account. 1024 eight-byte words cover the scalar
// counters, borrowed slices, iterators and call/return slots of the straight
// line proof and selector checks. No extra AST stack, recursion or heap.
// Lookup scans at most MAX_FILES modules, 128 local names/imports and 128
// provider types. Index keys are at most 64 bytes, with at most eight fields.
const SITES: usize = 8;
const SCRATCH: usize = 8192;
const NAMES: usize = 128;

#[derive(Default)]
pub(super) struct Census {
    sites: usize,
    bytes: usize,
}

impl Census {
    pub(super) fn observe(
        &mut self,
        declared: &Declared<'_, '_, '_>,
        programs: &[Program],
        operation: &str,
        types: &[Type],
        args: &[Expr],
        eligible: impl FnOnce() -> bool,
    ) -> Option<()> {
        if self.sites > SITES || programs.is_empty() {
            return Some(());
        }
        self.sites += 1;
        if self.sites > SITES {
            self.bytes = 0;
            return Some(());
        }
        declared.scratch.reserve(SCRATCH)?;
        if compact_enabled() {
            declared.scratch.reserve(COMPACT_SCRATCH)?;
        }
        if eligible() {
            if let Some(bytes) = reduction(declared, programs, operation, types, args) {
                self.bytes = self.bytes.checked_add(bytes)?;
            }
        }
        Some(())
    }

    pub(super) fn bytes(&self) -> usize {
        self.bytes
    }
}

fn reduction(
    declared: &Declared<'_, '_, '_>,
    programs: &[Program],
    operation: &str,
    types: &[Type],
    args: &[Expr],
) -> Option<usize> {
    let [Type::Named { name, arguments }] = types else {
        return None;
    };
    if !arguments.is_empty() || !ordinary_name(name) {
        return None;
    }
    let literal = match (operation, args) {
        (sort_keys::NAME, [_, literal]) => literal,
        (field_unique::NAME, [source, literal]) if matches!(source.kind, ExprKind::Var(_)) => {
            literal
        }
        (field_update::NAME, [_, _, _, literal]) => literal,
        _ => return None,
    };
    let ExprKind::String(selector) = &literal.kind else {
        return None;
    };
    let declaration = layout(declared, programs, name)?;
    let bytes = descriptor_bound::selected_buffer(declaration, operation, selector);
    sort_keys::MAX_DESCRIPTOR_BYTES
        .checked_sub(bytes)?
        .checked_mul(8)
}

fn ordinary_name(name: &str) -> bool {
    field_unique::literal(name) && !crate::prelude::is_reserved_type_name(name) && name != "Box"
}

fn ordinary_id(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id.bytes().all(|b| {
            b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'.' | b'-')
        })
        && !crate::prelude::is_compiler_owned_id(id)
}

fn unique_module<'a>(programs: &'a [Program], name: &str) -> Option<&'a Program> {
    if name.is_empty() || name.len() > 256 {
        return None;
    }
    let mut found = programs.iter().filter(|p| p.module == name);
    let module = found.next()?;
    found.next().is_none().then_some(module)
}

// index_authored checks global uniqueness, including fields. Authenticate
// the exact source row in this invocation as well, never a cached descriptor,
// matching name alone, or a same-sized record in a different module.
fn layout<'a>(
    declared: &Declared<'_, '_, '_>,
    programs: &'a [Program],
    name: &str,
) -> Option<&'a TypeDeclaration> {
    let program = declared.program;
    if programs.len() > crate::workspace_graph::MAX_FILES
        || program.types.len().checked_add(program.module_uses.len())? > NAMES
        || !program.interfaces.is_empty()
        || !std::ptr::eq(unique_module(programs, &program.module)?, program)
    {
        return None;
    }
    let mut local = program.types.iter().filter(|t| t.name == name);
    let mut aliases = program.module_uses.iter().filter(|u| u.alias == name);
    let (module, id) = match (local.next(), aliases.next()) {
        (Some(t), None) => (program.module.as_str(), t.stable_id.as_str()),
        (None, Some(u)) if u.kind == ModuleUseKind::Type && u.target_module != program.module => {
            (u.target_module.as_str(), u.persistent_id.as_str())
        }
        _ => return None,
    };
    if local.next().is_some() || aliases.next().is_some() || !ordinary_id(id) {
        return None;
    }
    let imports = program
        .module_uses
        .iter()
        .filter(|u| u.persistent_id == id)
        .count();
    if imports != usize::from(module != program.module) {
        return None;
    }
    let owner = unique_module(programs, module)?;
    let entry = declared.authored.get(id)?;
    let ty = entry.ty?;
    if owner.types.len() > NAMES
        || entry.kind != AuthoredKind::Type
        || !entry.explicit
        || entry.module != module
        || !std::ptr::eq(entry.path, owner.path.as_str())
        || ty.stable_id != id
        || !ordinary_name(&ty.name)
    {
        return None;
    }
    let mut candidates = owner
        .types
        .iter()
        .filter(|t| t.stable_id == id || t.name == ty.name);
    let row = candidates.next()?;
    if !std::ptr::eq(row, ty) || candidates.next().is_some() {
        return None;
    }
    let TypeDeclarationKind::Record { fields } = &row.kind else {
        return None;
    };
    if fields.len() > 8
        || !fields.iter().all(|field| {
            ordinary_id(&field.stable_id)
                && declared
                    .authored
                    .get(field.stable_id.as_str())
                    .is_some_and(|f| {
                        f.kind == AuthoredKind::Other
                            && f.module == module
                            && std::ptr::eq(f.path, owner.path.as_str())
                    })
        })
    {
        return None;
    }
    Some(row)
}

// Compact descriptor tier (#3357). Prepay even misses before the eligibility
// callback. 256 eight-byte words cover the extra borrowed arguments and
// results, branch/length checks, layout arithmetic and up to five field steps
// (including iterator, item, and terminal receivers). No growing storage.
const COMPACT_SCRATCH: usize = 2048;

fn compact_enabled() -> bool {
    #[cfg(test)]
    if forecast_tests::previous_selected() {
        return false;
    }
    true
}
// End compact descriptor tier.

#[cfg(test)]
#[path = "descriptor_discount/forecast_tests.rs"]
mod forecast_tests;
