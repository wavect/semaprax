//! Explicit standalone internal-String compilation and opt-in source Web
//! packaging. Legacy targets never select this profile implicitly. Returned
//! artifacts confer no execution authority.

mod admission;
mod runtime;
mod web;
pub use web::{build_toolkit_web_from_source, build_web_from_source};
#[cfg(test)]
mod tests;

use std::collections::BTreeSet;
use std::fmt::Write as _;

use crate::ast::Program;
use crate::diagnostic::{quote_json, Diagnostic};
use crate::hir::{DeclarationId, ResolvedType};
use sha2::{Digest as _, Sha256};

/// Identity of the standalone compiler descriptor.
pub const SCHEMA: &str = "semaprax.wasm-internal-strings.v1";
/// Identity of the bound trusted JavaScript runtime.
pub const RUNTIME_SCHEMA: &str = "semaprax.wasm-internal-strings.runtime.v1";
pub const TOOLKIT_SCHEMA: &str = "semaprax.wasm-text-toolkit.v1";
pub const TOOLKIT_RUNTIME_SCHEMA: &str = "semaprax.wasm-text-toolkit.runtime.v1";
pub const LITERAL_FORMAT_SCHEMA: &str = "semaprax.wasm-literal-format.v1";
pub const LITERAL_FORMAT_RUNTIME_SCHEMA: &str = "semaprax.wasm-literal-format.runtime.v1";

/// Generation-time String arena policy. Limits cannot be widened by JavaScript.
/// Every `Some` value is in force exactly as given; `None` selects the default
/// of the module: a larger one when it writes to stdout or stderr.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct InternalStringOptions {
    /// Default 65,536, or the live limit in a module that writes.
    pub max_string_bytes: Option<u32>,
    /// Default 1,048,576, or 16,777,216 in a module that writes.
    pub max_live_bytes: Option<u32>,
    /// Default 16,777,216, or 67,108,864 in a module that writes.
    pub max_cumulative_bytes: Option<u32>,
    /// `None` uses the compiler-derived simultaneous owner bound.
    pub max_live_owners: Option<u32>,
}

const MAX_STRING_BYTES: u32 = 65_536;
const MAX_LIVE_BYTES: u32 = 16_777_216;
const MAX_CUMULATIVE_BYTES: u32 = 67_108_864;

/// The byte limits in force for one module.
struct ByteLimits {
    string: u32,
    live: u32,
    cumulative: u32,
}

impl InternalStringOptions {
    fn within_bounds(&self) -> bool {
        self.max_string_bytes.unwrap_or(0) <= MAX_STRING_BYTES
            && self.max_live_bytes.unwrap_or(0) <= MAX_LIVE_BYTES
            && self.max_cumulative_bytes.unwrap_or(0) <= MAX_CUMULATIVE_BYTES
    }

    /// A text over the output budget must reach the write that refuses it, so
    /// the defaults of a module that writes are the hard bounds.
    fn byte_limits(&self, writes: bool) -> ByteLimits {
        let (live, cumulative) = if writes {
            (MAX_LIVE_BYTES, MAX_CUMULATIVE_BYTES)
        } else {
            (1_048_576, 16_777_216)
        };
        let live = self.max_live_bytes.unwrap_or(live);
        let string = if writes {
            live.max(MAX_STRING_BYTES)
        } else {
            MAX_STRING_BYTES
        };
        ByteLimits {
            string: self.max_string_bytes.unwrap_or(string),
            live,
            cumulative: self.max_cumulative_bytes.unwrap_or(cumulative),
        }
    }
}

/// Immutable compiler output, not an independently replayed authority receipt.
#[derive(Debug)]
pub struct InternalStringModule {
    wasm: Vec<u8>,
    descriptor: String,
    runtime: String,
}

impl InternalStringModule {
    pub fn wasm_bytes(&self) -> &[u8] {
        &self.wasm
    }
    pub fn descriptor(&self) -> &str {
        &self.descriptor
    }
    pub fn runtime_source(&self) -> &str {
        &self.runtime
    }
}

pub(super) struct Export {
    pub(super) id: DeclarationId,
    pub(super) parameters: Vec<ResolvedType>,
    pub(super) result: ResolvedType,
}

pub(super) fn error(message: impl Into<String>) -> Diagnostic {
    Diagnostic::io("SPX-W111", message)
}

/// Resolve and validate source, admit a closed selected profile, then emit its
/// module, canonical descriptor and digest-bound trusted runtime. No execution,
/// files, process, network or publication operations occur here.
pub fn emit_module(
    program: &Program,
    export_ids: &[String],
    options: InternalStringOptions,
) -> Result<InternalStringModule, Diagnostic> {
    emit_selected(program, export_ids, options, false, false, false, false)
}

/// Explicit additive Copy Variant String Settlement v1. Public signatures
/// remain i64/bool; the older `emit_module` retains its nominal-free profile.
pub fn emit_copy_variant_module(
    program: &Program,
    export_ids: &[String],
    options: InternalStringOptions,
) -> Result<InternalStringModule, Diagnostic> {
    emit_selected(program, export_ids, options, true, false, false, false)
}

/// Explicit additive String Replacement v1, including the admitted Copy variant internals.
/// Earlier standalone selectors retain their exact replacement refusals.
pub fn emit_string_replacement_module(
    program: &Program,
    export_ids: &[String],
    options: InternalStringOptions,
) -> Result<InternalStringModule, Diagnostic> {
    emit_selected(program, export_ids, options, true, true, false, false)
}

/// Explicit additive general Loop Match v1: ordinary Boolean Copy-variant
/// guards, private Copy helper boundaries and checked String replacement.
pub fn emit_general_loop_match_module(
    program: &Program,
    export_ids: &[String],
    options: InternalStringOptions,
) -> Result<InternalStringModule, Diagnostic> {
    emit_selected(program, export_ids, options, true, true, true, false)
}

/// Explicit additive checked Text Toolkit and owned String variant profile.
/// The digest-bound runtime accepts only a caller-supplied file provider.
pub fn emit_text_toolkit_module(
    program: &Program,
    export_ids: &[String],
    options: InternalStringOptions,
) -> Result<InternalStringModule, Diagnostic> {
    emit_selected(program, export_ids, options, true, true, true, true)
}

fn emit_selected(
    program: &Program,
    export_ids: &[String],
    options: InternalStringOptions,
    copy_variants: bool,
    replacements: bool,
    general_guards: bool,
    toolkit: bool,
) -> Result<InternalStringModule, Diagnostic> {
    let resolved = crate::hir::resolve(program).map_err(|diagnostics| {
        diagnostics
            .into_iter()
            .find(|diagnostic| diagnostic.severity.is_error())
            .unwrap_or_else(|| error("standalone String HIR resolution failed"))
    })?;
    crate::hir::validate(&resolved)?;
    if toolkit {
        super::aggregate::string_runtime::refuse_unimplemented_collections(&resolved)?;
    } else {
        crate::string_ops::refuse_collections_for_wasm(&resolved)?;
    }
    if !options.within_bounds() {
        return Err(error(
            "standalone String byte policy exceeds its hard bounds",
        ));
    }
    let PreparedSelection {
        exports,
        closure,
        literal_format,
    } = if toolkit {
        admission::prepare_toolkit(&resolved, export_ids)?
    } else if general_guards {
        admission::prepare_general_loop_matches(&resolved, export_ids)?
    } else if replacements {
        admission::prepare_replacements(&resolved, export_ids)?
    } else if copy_variants {
        admission::prepare_copy_variants(&resolved, export_ids)?
    } else {
        admission::prepare(&resolved, export_ids)?
    };
    let writes = toolkit
        && super::aggregate::text_output::selected(
            (resolved.functions.iter()).filter(|function| closure.contains(&function.id)),
        );
    let limits = options.byte_limits(writes);
    let (wasm, stack_bytes, derived_owner_capacity) = super::aggregate::internal_strings::emit(
        &resolved,
        &exports,
        &closure,
        options.max_live_owners,
        copy_variants,
        toolkit || literal_format,
    )?;
    let owners = options.max_live_owners.unwrap_or(derived_owner_capacity);
    if owners == 0 || owners > derived_owner_capacity {
        return Err(error(
            "standalone String owner policy must be within the derived bound",
        ));
    }
    let wasm_sha256 = format!("{:x}", crate::digest_hex::LowerHex(Sha256::digest(&wasm)));
    let mut descriptor = format!(
        "{{\"schema\":{},\"runtime_schema\":{},\"wasm_sha256\":{},\"wasm_bytes\":{},\"memory_pages\":4,\"result_offset\":65536,\"literal_offset\":196608,\"stack_bytes\":{},\"derived_owner_capacity\":{},\"limits\":{{\"max_string_bytes\":{},\"max_live_bytes\":{},\"max_cumulative_bytes\":{},\"max_live_owners\":{}}},\"exports\":[",
        quote_json(if toolkit { TOOLKIT_SCHEMA } else if literal_format { LITERAL_FORMAT_SCHEMA } else { SCHEMA }), quote_json(if toolkit { TOOLKIT_RUNTIME_SCHEMA } else if literal_format { LITERAL_FORMAT_RUNTIME_SCHEMA } else { RUNTIME_SCHEMA }), quote_json(&wasm_sha256), wasm.len(),
        stack_bytes, derived_owner_capacity, limits.string, limits.live,
        limits.cumulative, owners
    );
    if literal_format {
        descriptor.insert_str(1, "\"literal_format_v1\":true,");
    }
    if toolkit {
        // Admission left only `fs.read` and the two output effects.
        let capabilities = resolved
            .functions
            .iter()
            .filter(|function| closure.contains(&function.id))
            .flat_map(|function| &function.effects)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|effect| quote_json(effect))
            .collect::<Vec<_>>()
            .join(",");
        descriptor.insert_str(
            1,
            &format!("\"profile\":\"text-toolkit-v1\",\"capabilities\":[{capabilities}],"),
        );
    } else if literal_format {
        descriptor.insert_str(1, "\"profile\":\"literal-format-v1\",");
    } else if general_guards {
        descriptor.insert_str(1, "\"profile\":\"general-loop-match-v1\",");
    } else if replacements {
        descriptor.insert_str(1, "\"profile\":\"string-replacement-v1\",");
    } else if copy_variants {
        descriptor.insert_str(1, "\"profile\":\"copy-variants-v1\",");
    }
    for (ordinal, export) in exports.iter().enumerate() {
        if ordinal != 0 {
            descriptor.push(',');
        }
        write!(
            descriptor,
            "{{\"stable_id\":{},\"wasm_export\":{},\"parameters\":[",
            quote_json(export.id.as_str()),
            quote_json(&format!("__spx_call_{ordinal}"))
        )
        .expect("writing to String cannot fail");
        for (index, parameter) in export.parameters.iter().enumerate() {
            if index != 0 {
                descriptor.push(',');
            }
            descriptor.push_str(&quote_json(scalar_name(parameter)));
        }
        write!(
            descriptor,
            "],\"result\":{}}}",
            quote_json(scalar_name(&export.result))
        )
        .expect("writing to String cannot fail");
    }
    descriptor.push_str("]}");
    let uses_integer_conversion = resolved
        .functions
        .iter()
        .filter(|function| closure.contains(&function.id))
        .flat_map(|function| {
            function
                .requires
                .iter()
                .chain(&function.ensures)
                .chain(std::iter::once(&function.body))
        })
        .any(crate::wasm::numeric_conversions::expression_uses_integer_conversion);
    let runtime = if toolkit || literal_format {
        runtime::render_toolkit(
            &descriptor,
            &wasm_sha256,
            wasm.len(),
            &resolved,
            &closure,
            literal_format,
        )
    } else {
        runtime::render(
            &descriptor,
            &wasm_sha256,
            wasm.len(),
            uses_integer_conversion,
        )
    };
    Ok(InternalStringModule {
        wasm,
        descriptor,
        runtime,
    })
}

fn scalar_name(ty: &ResolvedType) -> &'static str {
    match ty {
        ResolvedType::I64 => "i64",
        ResolvedType::Bool => "bool",
        _ => unreachable!("admitted scalar export"),
    }
}

struct PreparedSelection {
    exports: Vec<Export>,
    closure: BTreeSet<DeclarationId>,
    literal_format: bool,
}
