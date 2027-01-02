//! Opt-in identity of the call refused at the call-depth limit, for native C
//! and Core Wasm. See `docs/CALL-DEPTH-SITES-V1.md`.
//!
//! An artifact carries only compile-time declaration metadata: no argument, no
//! caller and no other input data. Every other emitter entry point leaves
//! recording off and keeps its exact bytes.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;

use crate::diagnostic::Diagnostic;
use crate::hir::{ResolvedFunction, ResolvedProgram};

/// Exported mutable `i32` global of an opted-in Wasm module: zero, or the
/// one-based ordinal in [`DepthSites`] of the refused declaration.
pub const WASM_EXPORT: &str = "spx_call_depth_site";

/// One declaration whose entry the call-depth limit can refuse.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DepthSite {
    pub id: String,
    pub name: String,
    /// One-based declaration position, or zero when the program has none.
    pub line: usize,
    pub column: usize,
}

/// The interpreter's wording, with the same escapes and field limit.
impl fmt::Display for DepthSite {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str(&crate::interpreter::declaration_site(&self.name, &self.id))?;
        if self.line != 0 && self.column != 0 {
            write!(out, " at {}:{}", self.line, self.column)?;
        }
        Ok(())
    }
}

/// The closed site table of exactly one emitted artifact.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DepthSites(Vec<DepthSite>);

impl DepthSites {
    /// The declaration behind a recorded ordinal. Zero and values outside the
    /// table name nothing.
    pub fn get(&self, ordinal: u32) -> Option<&DepthSite> {
        self.0.get(usize::try_from(ordinal.checked_sub(1)?).ok()?)
    }

    pub fn iter(&self) -> impl Iterator<Item = &DepthSite> {
        self.0.iter()
    }
}

#[derive(Default)]
struct Recorder {
    refused: bool,
    sites: Vec<DepthSite>,
    ordinals: HashMap<String, u32>,
}

thread_local! {
    static RECORDER: RefCell<Option<Recorder>> = const { RefCell::new(None) };
}

/// Ends recording, including on an emitter refusal or unwind.
struct Scope;

impl Drop for Scope {
    fn drop(&mut self) {
        RECORDER.set(None);
    }
}

fn record<T>(emit: impl FnOnce() -> Result<T, Diagnostic>) -> Result<(T, DepthSites), Diagnostic> {
    if RECORDER.with_borrow(Option::is_some) {
        return Err(Diagnostic::io(
            "SPX-W115",
            "call-depth site recording is already active",
        ));
    }
    RECORDER.set(Some(Recorder::default()));
    let _scope = Scope;
    let artifact = emit()?;
    let recorder = RECORDER.take().expect("site recorder is active");
    if recorder.refused {
        return Err(Diagnostic::io(
            "SPX-W115",
            "call-depth site inventory exceeds its bounds",
        ));
    }
    Ok((artifact, DepthSites(recorder.sites)))
}

pub(crate) fn active() -> bool {
    RECORDER.with_borrow(Option::is_some)
}

/// The ordinal of `function` in the artifact being emitted, or `None` while
/// recording is off. Instances of one generic declaration share its identity.
pub(crate) fn ordinal(function: &ResolvedFunction) -> Option<u32> {
    RECORDER.with_borrow_mut(|slot| {
        let recorder = slot.as_mut()?;
        let id = function.id.as_str();
        if let Some(known) = recorder.ordinals.get(id) {
            return Some(*known);
        }
        if recorder.sites.len() >= 4096 || id.len() > 512 || function.name.len() > 512 {
            recorder.refused = true;
            return Some(0);
        }
        recorder.sites.push(DepthSite {
            id: id.to_owned(),
            name: function.name.clone(),
            line: function.span.line,
            column: function.span.column,
        });
        // A Wasm function index is a u32, and there is one site per function.
        let ordinal = recorder.sites.len() as u32;
        recorder.ordinals.insert(id.to_owned(), ordinal);
        Some(ordinal)
    })
}

/// The identity and the rendered line of `function`, which native C carries
/// itself, or `None` while recording is off.
pub(crate) fn native_site(function: &ResolvedFunction) -> Option<(String, String)> {
    let at = usize::try_from(ordinal(function)?.checked_sub(1)?).ok()?;
    RECORDER.with_borrow(|slot| {
        let site = slot.as_ref()?.sites.get(at)?;
        Some((site.id.clone(), site.to_string()))
    })
}

/// [`crate::codegen::emit_hir_c`] with the refused declaration in the status
/// detail of a call-depth failure, and on standard error of the entry wrapper.
pub fn emit_hir_c(program: &ResolvedProgram) -> Result<(String, DepthSites), Diagnostic> {
    record(|| crate::codegen::emit_hir_c(program))
}

/// [`crate::wasm::emit_resolved_module`] with the [`WASM_EXPORT`] global.
pub fn emit_resolved_module(
    program: &ResolvedProgram,
) -> Result<(Vec<u8>, DepthSites), Diagnostic> {
    record(|| crate::wasm::emit_resolved_module(program))
}

/// [`crate::wasm::emit_resolved_module_with_scalar_exports`] with the
/// [`WASM_EXPORT`] global.
pub fn emit_resolved_module_with_scalar_exports(
    program: &ResolvedProgram,
    export_ids: &[String],
) -> Result<(Vec<u8>, DepthSites), Diagnostic> {
    record(|| crate::wasm::emit_resolved_module_with_scalar_exports(program, export_ids))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refused_inventory_never_returns_an_artifact() {
        let result = record(|| {
            RECORDER.with_borrow_mut(|slot| slot.as_mut().unwrap().refused = true);
            Ok("artifact")
        });
        assert!(result.is_err());
        assert!(!active());
    }

    #[test]
    fn nested_recording_is_refused_without_losing_outer_state() {
        let (_, sites) = record(|| {
            assert!(record(|| Ok(())).is_err());
            assert!(active());
            Ok(())
        })
        .unwrap();
        assert_eq!(sites.iter().count(), 0);
        assert!(!active());
    }
}
