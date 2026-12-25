use std::fmt::Write as _;

pub(super) use crate::digest_hex::payload_digest as digest;
use serde_json::{json, Value};

use super::{
    capacity, invalid, stale, ProjectRevision, MAX_PROJECT_CANDIDATE_BYTES,
    MAX_SEMANTIC_CHANGE_BYTES,
};
use crate::diagnostic::Diagnostic;

pub(super) fn validate_digest(value: &str) -> Result<(), Vec<Diagnostic>> {
    if !crate::digest_hex::is_sha256_wire_form(value) {
        return Err(invalid(
            "candidate revision must be a canonical SHA-256 digest",
        ));
    }
    Ok(())
}

/// Check caller-owned typed data before cloning or recursive serialization.
pub(super) fn validate_value(value: &Value) -> Result<(), Vec<Diagnostic>> {
    let mut stack = vec![(value, 0usize)];
    let mut nodes = 0usize;
    let mut bytes = 0usize;
    while let Some((value, depth)) = stack.pop() {
        nodes += 1;
        if nodes > 8192 || depth > 64 {
            return Err(capacity(
                "semantic intention exceeds its node or depth limit",
            ));
        }
        match value {
            Value::Array(items) => {
                if items.len() > 8192usize.saturating_sub(nodes + stack.len()) {
                    return Err(capacity("semantic intention array exceeds its node limit"));
                }
                stack.extend(items.iter().map(|item| (item, depth + 1)));
            }
            Value::Object(items) => {
                if items.len() > 8192usize.saturating_sub(nodes + stack.len()) {
                    return Err(capacity("semantic intention object exceeds its node limit"));
                }
                for (key, item) in items {
                    bytes = bytes
                        .checked_add(key.len())
                        .ok_or_else(|| capacity("semantic intention size overflow"))?;
                    stack.push((item, depth + 1));
                }
            }
            Value::String(text) => {
                bytes = bytes
                    .checked_add(text.len())
                    .ok_or_else(|| capacity("semantic intention size overflow"))?
            }
            _ => {}
        }
        if bytes > MAX_SEMANTIC_CHANGE_BYTES {
            return Err(capacity(
                "semantic intention strings exceed the input limit",
            ));
        }
    }
    Ok(())
}

/// Byte limit and failure diagnostic of a canonical candidate document.
pub(super) struct DocumentLimit {
    pub(super) bytes: usize,
    pub(super) exceeded: fn() -> Vec<Diagnostic>,
}

impl DocumentLimit {
    pub(super) fn render(&self, value: &mut Value) -> Result<String, Vec<Diagnostic>> {
        crate::project::bounded_json::render_mut(value, self.bytes, true).ok_or_else(self.exceeded)
    }

    pub(super) fn matches(&self, value: &mut Value, bytes: &[u8]) -> Result<bool, Vec<Diagnostic>> {
        crate::project::bounded_json::matches(value, bytes, self.bytes, true)
            .ok_or_else(self.exceeded)
    }
}

fn output_limit() -> Vec<Diagnostic> {
    capacity("candidate JSON exceeds its output limit")
}

fn candidate_limit(bytes: usize) -> DocumentLimit {
    DocumentLimit {
        bytes,
        exceeded: output_limit,
    }
}

pub(super) fn render(mut value: Value, limit: usize) -> Result<String, Vec<Diagnostic>> {
    candidate_limit(limit).render(&mut value)
}

pub(super) fn render_mut(value: &mut Value, limit: usize) -> Result<String, Vec<Diagnostic>> {
    candidate_limit(limit).render(value)
}

pub(super) fn matches_canonical(
    value: &mut Value,
    bytes: &[u8],
    limit: usize,
) -> Result<bool, Vec<Diagnostic>> {
    candidate_limit(limit).matches(value, bytes)
}

pub(super) fn rendered_len(value: &Value, limit: usize) -> Result<usize, Vec<Diagnostic>> {
    crate::project::bounded_json::serialized_len(value, limit, true).ok_or_else(output_limit)
}

pub(super) fn target_facts(revision: &ProjectRevision) -> Result<Value, Vec<Diagnostic>> {
    let mut targets = Vec::new();
    for (role, program) in [
        ("entry", revision.entry_program()),
        ("test", revision.test_program()),
    ] {
        // Validate the complete immutable HIR on the existing stage-owned
        // scratch ledger before opening the target's emission allowance.
        let (prepared, validation_overflow) =
            crate::bounded_output::with_limit(16 * 1024 * 1024, || {
                crate::codegen::CandidateNative::prepare(program)
            });
        if validation_overflow {
            return Err(capacity(
                "native target validation exceeds candidate admission budget",
            ));
        }
        // One validation answers for both targets of this program. A program
        // that native code refuses has no receipt, so the Wasm target then
        // validates it itself.
        let (wasm, wasm_overflow) =
            crate::bounded_output::with_limit(16 * 1024 * 1024, || match &prepared {
                Ok(native) => crate::wasm::emit_validated_module(native.receipt()),
                Err(_) => crate::wasm::emit_resolved_module(program),
            });
        let (native, overflow) = crate::bounded_output::with_limit(16 * 1024 * 1024, || {
            prepared.and_then(crate::codegen::CandidateNative::emit)
        });
        if overflow {
            return Err(capacity(
                "native target projection exceeds candidate admission budget",
            ));
        }
        targets.push(match native {
            Ok(source) => {
                if source.len() > 16 * 1024 * 1024 { return Err(capacity("native target projection exceeds candidate byte budget")); }
                json!({"role": role, "lane": "native_c11", "admitted": true, "bytes": source.len(), "digest": digest(b"semaprax.candidate.native-c11.v1\0", source.as_bytes()), "validation": "compiler_emission_not_native_execution"})
            }
            Err(error) => json!({"role": role, "lane": "native_c11", "admitted": false, "diagnostic": error.code}),
        });
        if wasm_overflow {
            return Err(capacity(
                "Wasm target projection exceeds candidate admission budget",
            ));
        }
        targets.push(match wasm {
            Ok(bytes) => {
                if bytes.len() > 16 * 1024 * 1024 { return Err(capacity("Wasm target projection exceeds candidate byte budget")); }
                wasmparser::Validator::new_with_features(wasmparser::WasmFeatures::all()).validate_all(&bytes)
                    .map_err(|_| invalid("candidate compiler-emitted Wasm failed structural validation"))?;
                json!({"role": role, "lane": "wasm_core", "admitted": true, "bytes": bytes.len(), "digest": digest(b"semaprax.candidate.wasm-core.v1\0", &bytes), "validation": "wasmparser_structural_not_execution", "validator": "0.261.0"})
            }
            Err(error) => json!({"role": role, "lane": "wasm_core", "admitted": false, "diagnostic": error.code}),
        });
    }
    Ok(json!(targets))
}

pub(super) fn preserve_targets(base: &Value, candidate: &Value) -> Result<(), Vec<Diagnostic>> {
    let base = base
        .as_array()
        .ok_or_else(|| invalid("invalid retained target inventory"))?;
    let candidate = candidate
        .as_array()
        .ok_or_else(|| invalid("invalid candidate target inventory"))?;
    if base.len() != candidate.len() {
        return Err(stale("candidate target inventory changed"));
    }
    for (before, after) in base.iter().zip(candidate) {
        if before["role"] != after["role"]
            || before["lane"] != after["lane"]
            || (before["admitted"] == true && after["admitted"] != true)
        {
            return Err(invalid(
                "candidate invalidated a previously admitted core target",
            ));
        }
    }
    Ok(())
}

/// A deterministic single-hunk unified diff, retaining exact changed lines.
pub(super) fn source_diff(
    path: &str,
    before: &str,
    after: &str,
) -> Result<String, Vec<Diagnostic>> {
    let before = before.lines().collect::<Vec<_>>();
    let after = after.lines().collect::<Vec<_>>();
    let prefix = before
        .iter()
        .zip(&after)
        .take_while(|(a, b)| a == b)
        .count();
    let suffix = before[prefix..]
        .iter()
        .rev()
        .zip(after[prefix..].iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let old_count = before.len() - prefix - suffix;
    let new_count = after.len() - prefix - suffix;
    let (diff, overflow) = crate::bounded_output::with_limit(MAX_PROJECT_CANDIDATE_BYTES, || {
        let mut out = crate::bounded_output::CappedString::new();
        let old_start = prefix + usize::from(old_count != 0);
        let new_start = prefix + usize::from(new_count != 0);
        write!(
            out,
            "--- a/{path}\n+++ b/{path}\n@@ -{old_start},{old_count} +{new_start},{new_count} @@\n"
        )
        .expect("bounded string write");
        for line in &before[prefix..before.len() - suffix] {
            writeln!(out, "-{line}").expect("bounded string write");
        }
        for line in &after[prefix..after.len() - suffix] {
            writeln!(out, "+{line}").expect("bounded string write");
        }
        out.into_string()
    });
    if overflow {
        return Err(capacity("candidate source diff exceeds its bound"));
    }
    Ok(diff)
}
