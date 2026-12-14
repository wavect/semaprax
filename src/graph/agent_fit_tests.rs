//! REF-10 owner tests: exact byte-budget fitting of agent-context responses.
//!
//! The sweep digests below were captured from the pre-REF-10 renderer, which
//! re-materialized the complete response for every discarded fact. They pin
//! complete v1/v2 response bytes, selected IDs, frontier entries, omission
//! counts, `required_bytes`, `used_bytes` and diagnostics across budgets.

use std::fmt::Write as _;
use std::path::Path;

use sha2::{Digest, Sha256};

use super::work_counter::{count, measure, Work};
use super::{
    agent_context_json, agent_context_v2_json, prepare_agent_context_hir,
    prepare_agent_context_v2_hir, AgentContextDirection, AgentContextFilter, AgentContextOptions,
    AgentContextV2Options, MAX_AGENT_CONTEXT_BYTES, MIN_AGENT_CONTEXT_BYTES,
};

const CORE_FILTERS: [AgentContextFilter; 4] = [
    AgentContextFilter::Contracts,
    AgentContextFilter::Ownership,
    AgentContextFilter::Effects,
    AgentContextFilter::Types,
];

// Keep the full transcript hash, including whitespace and result tags, while
// holding at most one response at a time across the byte and node sweeps.
#[derive(Default)]
struct Transcript {
    hash: Sha256,
    saw_budget: bool,
    saw_truncation: bool,
}

impl Transcript {
    fn record<T: std::fmt::Debug>(&mut self, prefix: String, result: Result<Option<String>, T>) {
        self.hash.update(prefix.as_bytes());
        let payload = match result {
            Ok(Some(text)) => {
                self.hash.update(b"ok\t");
                text
            }
            Ok(None) => "none".to_owned(),
            Err(error) => format!("err\t{error:?}"),
        };
        self.saw_budget |= payload.contains("\"max_bytes\"");
        self.saw_truncation |= payload.contains("\"reasons\":[\"max_bytes\"]");
        self.hash.update(payload.as_bytes());
        self.hash.update(b"\n");
    }

    fn finish(self) -> String {
        assert!(self.saw_budget);
        assert!(self.saw_truncation);
        format!("{:x}", crate::digest_hex::LowerHex(self.hash.finalize()))
    }
}

/// A root calling forty functions whose stable IDs grow by uneven widths, so
/// discarding facts crosses decimal-width boundaries of every count, plus a
/// call ring among them and unrelated declarations.
fn wide_source() -> String {
    let mut source = String::from(
        "module test.agent_fit_wide;\n@id(\"app.main\") fn main() -> i64 { root(1) }\n@id(\"w.root\") fn root(v: i64) -> i64 { 0",
    );
    for index in 0..40 {
        write!(source, " + f{index}(v)").unwrap();
    }
    source.push_str(" }\n");
    for index in 0..40 {
        let padding = "x".repeat(3 + (index * 7) % 60);
        writeln!(
            source,
            "@id(\"w.f{index}.{padding}\") fn f{index}(v: i64) -> i64 requires v >= {index} {{ if v > 0 {{ f{}(v - 1) }} else {{ {index} }} }}",
            (index + 1) % 40
        )
        .unwrap();
    }
    for index in 0..20 {
        writeln!(
            source,
            "@id(\"w.unrelated{index}\") fn unrelated{index}() -> i64 {{ {index} }}"
        )
        .unwrap();
    }
    source
}

fn cyclic_source() -> String {
    let mut source = String::from(
        "module test.agent_fit_cyclic;\n@id(\"app.main\") fn main() -> i64 { c0(1) }\n",
    );
    for index in 0..12 {
        writeln!(
            source,
            "@id(\"c.n{index}\") fn c{index}(v: i64) -> i64 {{ if v > 0 {{ c{}(v - 1) + c{}(v - 2) }} else {{ 0 }} }}",
            (index + 1) % 12,
            (index + 5) % 12
        )
        .unwrap();
    }
    source
}

const STRINGS_SOURCE: &str = "module test.agent_fit_strings;\n@id(\"app.main\") fn main() -> i64 { a(1) }\n@id(\"s.a\") fn a(v: i64) -> i64 { string_len(\"quote \\\" back \\\\ caf\u{e9} \u{1F600}\") + b(v) + c(v) }\n@id(\"s.b\") fn b(v: i64) -> i64 { string_len(\"tab\\t nl\\n \u{4E2D}\u{6587}\") + a(v - 1) }\n@id(\"s.c\") fn c(v: i64) -> i64 { v }\n";

fn sweep(source: &str, root: &str, step: usize) -> String {
    let program = crate::parse(source, Path::new("agent-fit.spx")).unwrap();
    // Each renderer validates and borrows this one immutable HIR.
    // Request options and budget fitting are still evaluated independently.
    super::reject_source_native_rust_imports(&program).unwrap();
    let source_revision = super::revision(&program);
    let resolved = crate::hir::resolve(&program).unwrap();
    super::reject_native_rust_imports(&resolved).unwrap();
    let render_v1 = prepare_agent_context_hir(&resolved, &source_revision).unwrap();
    let render_v2 = prepare_agent_context_v2_hir(&resolved, &source_revision).unwrap();
    let prepare_options = |options: &AgentContextOptions| {
        super::session_protocol_decl::context_options(&program, &resolved, options)
            .and_then(|options| {
                super::session_protocol_follows::context_options(&program, &options)
            })
            .map_err(|diagnostic| vec![diagnostic])
    };
    let v1 = |options: &AgentContextOptions| {
        let options = prepare_options(options)?;
        render_v1(root, &options).map_err(|diagnostic| vec![diagnostic])
    };
    let v2 = |mut options: AgentContextV2Options| {
        options.base = prepare_options(&options.base)?;
        render_v2(root, &options).map_err(|diagnostic| vec![diagnostic])
    };
    let mut transcript = Transcript::default();
    let full = AgentContextOptions::new(8, MAX_AGENT_CONTEXT_BYTES, 65_536, CORE_FILTERS).unwrap();
    let full_output = agent_context_json(&program, root, &full).unwrap().unwrap();
    let full_v1 = full_output.len();
    assert_eq!(v1(&full), Ok(Some(full_output)));
    for direction in AgentContextDirection::ALL {
        let options =
            AgentContextV2Options::new(8, MIN_AGENT_CONTEXT_BYTES, 1, CORE_FILTERS, direction)
                .unwrap();
        let expected = agent_context_v2_json(&program, root, &options);
        assert_eq!(v2(options), expected);
    }
    let budgets = (MIN_AGENT_CONTEXT_BYTES..full_v1 + 256)
        .step_by(step)
        .chain([full_v1 - 1, full_v1, full_v1 + 1]);
    for budget in budgets {
        for max_nodes in [1, 3, 256] {
            let options = AgentContextOptions::new(8, budget, max_nodes, CORE_FILTERS).unwrap();
            transcript.record(format!("v1 {budget} {max_nodes} "), v1(&options));
            for direction in AgentContextDirection::ALL {
                let options =
                    AgentContextV2Options::new(8, budget, max_nodes, CORE_FILTERS, direction)
                        .unwrap();
                transcript.record(
                    format!("v2 {budget} {max_nodes} {direction:?} "),
                    v2(options),
                );
            }
        }
    }
    transcript.finish()
}

#[test]
fn ref10_budget_sweeps_keep_exact_known_answers() {
    let digests = [
        sweep(&wide_source(), "w.root", 61),
        sweep(&cyclic_source(), "c.n0", 37),
        sweep(STRINGS_SOURCE, "s.a", 13),
    ];
    assert_eq!(digests, REF10_SWEEP_DIGESTS);
}

#[test]
fn ref10_envelope_budget_refusals_keep_exact_versioned_diagnostics() {
    // These frozen corpora can fit their envelopes at the public minimum.
    // Exercise refusal with an admitted identity that makes the envelope
    // itself too large, retaining every sweep byte and known-answer digest.
    let root = format!("ref10.{}", "x".repeat(MIN_AGENT_CONTEXT_BYTES));
    let source = format!("module test.ref10_envelope;\n@id(\"{root}\") fn main() -> i64 {{ 0 }}\n");
    let program = crate::parse(&source, Path::new("agent-fit-envelope.spx")).unwrap();
    let expected = format!(
        "agent context max_bytes {MIN_AGENT_CONTEXT_BYTES} cannot contain the canonical envelope"
    );
    let expected_v2 = format!(
        "agent context max_bytes {MIN_AGENT_CONTEXT_BYTES} cannot contain the canonical v2 envelope"
    );
    let assert_refusal = |errors: Vec<crate::diagnostic::Diagnostic>, expected: &str| {
        assert_eq!(errors.len(), 1);
        assert_eq!(errors[0].code, "SPX-G004");
        assert_eq!(errors[0].message, expected);
    };
    let small = AgentContextOptions::new(0, MIN_AGENT_CONTEXT_BYTES, 1, CORE_FILTERS).unwrap();
    assert_refusal(
        agent_context_json(&program, &root, &small).unwrap_err(),
        &expected,
    );
    let large = AgentContextOptions::new(0, MAX_AGENT_CONTEXT_BYTES, 1, CORE_FILTERS).unwrap();
    assert!(agent_context_json(&program, &root, &large)
        .unwrap()
        .is_some());
    for direction in AgentContextDirection::ALL {
        let small =
            AgentContextV2Options::new(0, MIN_AGENT_CONTEXT_BYTES, 1, CORE_FILTERS, direction)
                .unwrap();
        assert_refusal(
            agent_context_v2_json(&program, &root, &small).unwrap_err(),
            &expected_v2,
        );
        let large =
            AgentContextV2Options::new(0, MAX_AGENT_CONTEXT_BYTES, 1, CORE_FILTERS, direction)
                .unwrap();
        assert!(agent_context_v2_json(&program, &root, &large)
            .unwrap()
            .is_some());
    }
}

const REF10_SWEEP_DIGESTS: [&str; 3] = [
    "3b7a48f61aeae9e4310efa16ed879051a390588123653cb560e8775c43156c12",
    "fae97a0ed62ad57e5ac5a11a297bd72d4cb74cb886fc65b0687ceb4d0de0148a",
    "0181871b743758808e4be01cc6dd3aded73fe803e687d394b04d22264a756539",
];

/// Deterministic instrumentation: complete-response materializations no
/// longer grow once per discarded fact.
#[test]
fn ref10_materializations_do_not_grow_per_discarded_fact() {
    let program = crate::parse(&wide_source(), Path::new("agent-fit.spx")).unwrap();
    let mut report = String::new();
    for budget in [4096, 8192, 16_384, 32_768, MAX_AGENT_CONTEXT_BYTES] {
        let options = AgentContextOptions::new(8, budget, 256, CORE_FILTERS).unwrap();
        let (output, v1_counts) = measure(|| agent_context_json(&program, "w.root", &options));
        let output = output.unwrap().unwrap();
        let options =
            AgentContextV2Options::new(8, budget, 256, CORE_FILTERS, AgentContextDirection::Both)
                .unwrap();
        let (v2_output, v2_counts) =
            measure(|| agent_context_v2_json(&program, "w.root", &options));
        let v2_output = v2_output.unwrap().unwrap();
        for (text, counts) in [(&output, &v1_counts), (&v2_output, &v2_counts)] {
            assert_eq!(count(counts, Work::FullResponseMaterialization), 1);
            assert_eq!(count(counts, Work::MaterializedResponseBytes), text.len());
            if budget == 4096 {
                assert!(count(counts, Work::ResponseSizeEvaluation) > 1);
            }
        }
        writeln!(
            report,
            "budget={budget} v1_len={} v1[materialized={}, bytes={}, sized={}, fragment_bytes={}] v2_len={} v2[materialized={}, bytes={}, sized={}, fragment_bytes={}]",
            output.len(),
            count(&v1_counts, Work::FullResponseMaterialization),
            count(&v1_counts, Work::MaterializedResponseBytes),
            count(&v1_counts, Work::ResponseSizeEvaluation),
            count(&v1_counts, Work::EnvelopeFragmentBytes),
            v2_output.len(),
            count(&v2_counts, Work::FullResponseMaterialization),
            count(&v2_counts, Work::MaterializedResponseBytes),
            count(&v2_counts, Work::ResponseSizeEvaluation),
            count(&v2_counts, Work::EnvelopeFragmentBytes),
        )
        .unwrap();
    }
    eprintln!("REF-10 work counts\n{report}");
}

#[test]
fn active_builder_keeps_exact_and_one_short_response_boundaries() {
    use crate::bounded_output::with_limit_usage_refusal;

    let source = crate::parse(STRINGS_SOURCE, Path::new("agent-fit.spx")).unwrap();
    let revision = super::revision(&source);
    let program = crate::hir::resolve(&source).unwrap();
    let v1 = prepare_agent_context_hir(&program, &revision).unwrap();
    let v2 = prepare_agent_context_v2_hir(&program, &revision).unwrap();
    let options = AgentContextV2Options::new(
        2,
        MAX_AGENT_CONTEXT_BYTES,
        64,
        CORE_FILTERS,
        AgentContextDirection::Both,
    )
    .unwrap();
    for second in [false, true] {
        let render = || {
            if second {
                v2("s.a", &options)
            } else {
                v1("s.a", &options.base)
            }
        };
        let expected = render().unwrap().unwrap();
        let (output, failed, used, refusal) = with_limit_usage_refusal(usize::MAX, render);
        assert_eq!(output.unwrap().unwrap(), expected);
        assert!(!failed && refusal.is_none());
        assert_eq!(
            with_limit_usage_refusal(used, render),
            (Ok(Some(expected)), false, used, None)
        );
        let (_, failed, spent, refusal) = with_limit_usage_refusal(used - 1, render);
        assert!(failed);
        let refusal = refusal.unwrap();
        assert_eq!(spent + refusal.remaining, used - 1);
        assert!(refusal.requested > refusal.remaining);
    }
}

#[test]
fn byte_omissions_keep_the_original_fact_and_its_own_resume_budget() {
    let facts = ["root", "short", "café", "node-limited"].map(|name| super::AgentFunctionFact {
        id: super::DeclarationId::new_unfunded_borrowed(name),
        depth: 0,
        calls: Default::default(),
        json: format!("{{\"id\":\"{name}\"}}"),
    });
    let mut selection = super::Selection::new(&facts, 3);
    selection.omit_last(5000);
    selection.omit_last(4000);
    assert_eq!(selection.selected_bytes, facts[0].json.len());
    assert_eq!(
        selection.omitted_bytes,
        facts[1..].iter().map(|fact| fact.json.len()).sum::<usize>()
    );
    for (fact, budget) in facts.iter().zip([None, Some(4000), Some(5000), None]) {
        assert_eq!(selection.required_bytes(&fact.id), budget);
        let omitted = selection.omitted_fact(&fact.id);
        assert_eq!(omitted.is_some(), budget.is_some());
        if let Some(original) = omitted {
            assert!(std::ptr::eq(original, fact));
        }
    }
}
