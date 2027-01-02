//! Pinned at compile time. Never import verifier code from the project.
macro_rules! modules {
    ($($name:literal),+ $(,)?) => {
        &[$(($name, include_str!(concat!("../../../scripts/graph_review/", $name)))),+]
    };
}

/// Passed to Python directly. It checks the archive digest before any import.
pub(super) const LOADER: &str = include_str!("../../../scripts/graph_review/bundle_loader.py");

/// Encode each module as its name, byte length, LF and exact source bytes.
pub(super) fn archive() -> Vec<u8> {
    let size: usize = MODULES.iter().map(|(_, text)| text.len() + 80).sum();
    let mut bytes = Vec::with_capacity(size);
    for (name, text) in MODULES {
        bytes.extend_from_slice(format!("{name} {}\n", text.len()).as_bytes());
        bytes.extend_from_slice(text.as_bytes());
    }
    bytes
}

const MODULES: &[(&str, &str)] = modules![
    "action_records.py",
    "against.py",
    "api_diff.py",
    "body_proof.py",
    "body_replay.py",
    "body_terms.py",
    "bundle_loader.py",
    "call_eval.py",
    "call_inventory.py",
    "call_proof.py",
    "call_replay.py",
    "call_terms.py",
    "clauses.py",
    "compiler_batch.py",
    "compiler_reads.py",
    "compiler_session.py",
    "compiler_verify.py",
    "contract_exercise.py",
    "contract_faults.py",
    "contract_explain.py",
    "contract_order.py",
    "divisors.py",
    "exercise_induction.py",
    "exercise_inputs.py",
    "exercise_record_result.py",
    "exercise_record_run.py",
    "exercise_record_scalar.py",
    "exercise_record_values.py",
    "exercise_records.py",
    "exercise_sampling.py",
    "exercise_tuple.py",
    "exercise_variants.py",
    "fault_difference.py",
    "fault_manifest.py",
    "float_contracts.py",
    "float_replay.py",
    "float_terms.py",
    "fold_contracts.py",
    "fold_math.py",
    "fold_replay.py",
    "fold_shape.py",
    "graph_batch.py",
    "impact.py",
    "induct_variants.py",
    "induction.py",
    "induction_replay.py",
    "induction_terms.py",
    "list_clone.py",
    "list_contracts.py",
    "list_law_induction.py",
    "list_law_replay.py",
    "list_law_shape.py",
    "list_laws.py",
    "list_lookup.py",
    "list_replay.py",
    "map_contracts.py",
    "map_replay.py",
    "map_terms.py",
    "policy.py",
    "preview_worker.py",
    "prove_body.py",
    "prove_calls.py",
    "prove_induction.py",
    "range_contracts.py",
    "range_shape.py",
    "record_contracts.py",
    "record_induction.py",
    "record_replay.py",
    "record_results.py",
    "record_suffix.py",
    "record_utf8.py",
    "record_unique.py",
    "regression.py",
    "review.py",
    "scalar_matches.py",
    "scalar_unique.py",
    "strength.py",
    "text_list_contracts.py",
    "text_list_elements.py",
    "tuple_float.py",
    "variant_calls.py",
    "variant_terms.py",
    "variant_unique.py",
    "variant_unique_replay.py",
    "verify_contracts.py",
];
