use super::super::{call_identity, count, count_joint, count_linear, count_modular};
use super::*;
use sha2::{Digest, Sha256};
const ROOT: &str = "src/workspace_graph/expected_projection/call_carriers.rs";
fn parse(text: &str) -> crate::ast::Program {
    crate::parse(text, "closed-roots.spx").unwrap()
}
fn take() -> [usize; 2] {
    COUNTS.with(|n| n.replace([0; 2]))
}
fn fixture(count: usize, complex: bool) -> String {
    let mut text = String::from("module closed_roots;");
    for i in 0..count {
        let body = if complex {
            format!("let n={i}; n")
        } else {
            format!("{i}")
        };
        text.push_str(&format!("@id(\"f{i}\") fn f{i}()->i64{{{body}}}"));
    }
    text
}
fn census_program(count: usize, complex: bool) -> crate::ast::Program {
    let mut program = parse(&fixture(count.max(1), complex));
    if count == 0 {
        // Exercise empty census data after the parser's required function.
        program.functions.clear();
    }
    program
}
#[test]
fn exact_closed_roots_keep_all_original_node_charges_and_binding_shapes_fall_back() {
    for (body, expected) in [
        ("1", true),
        ("f()", true),
        ("let n=1;n", false),
        ("f(1)", false),
        ("if true {1} else {2}", false),
        ("match 0 {_=>1,}", false),
    ] {
        let program = parse(&format!("module root; @id(\"f\") fn f()->i64{{{body}}}"));
        let root = &program.functions[0].body;
        let mut old = Proof::default();
        let mut visited = 0usize;
        assert!(call_identity::walk(root, &mut |expression| {
            visited += 1;
            old.charge(&expression);
            true
        }));
        let mut current = Proof {
            bytes: SELECTOR,
            ..Default::default()
        };
        let selected = accounted(root, &mut current);
        assert_eq!(selected, expected);
        if selected {
            assert!(visited == 1 || visited == 2);
            assert_eq!(current.bytes, SELECTOR + old.bytes);
            assert!(SELECTOR < size_of::<[Option<(&Expr, usize)>; 129]>());
        } else {
            assert_eq!(current.bytes, SELECTOR);
        }
    }
}
#[test]
fn all_four_complete_callers_keep_proofs_and_exact_actual_scratch_delta() {
    let _prior_stack = super::super::joint::walker_tests::Before::hold();
    for (n, complex) in [(0, false), (1, false), (64, false), (64, true)] {
        let programs = vec![census_program(n, complex)];
        let authored = crate::workspace_graph::index_authored(&programs).unwrap();
        let context = crate::workspace_graph::expected_projection::shared_local_callees::Context {
            program: &programs[0],
            authored: &authored,
            programs: &programs,
        };
        for mode in 0..4 {
            let run = |old| {
                let _before = if old { Some(Before::hold()) } else { None };
                take();
                let proof = match mode {
                    0 => count_linear(&programs[0], &authored, true),
                    1 => count(&programs[0], &authored, true),
                    // Keep the immediate closed-root comparison on its eager
                    // name receiver. The lazy successor has its own invoice
                    // and allocation comparisons against that same receiver.
                    2 => super::super::joint::with_eager_names(|| {
                        count_joint(context, true).unwrap().0
                    }),
                    _ => count_modular(context, true).unwrap().0,
                };
                let counts = take();
                (proof, counts)
            };
            let (old, old_counts) = run(true);
            let (current, counts) = run(false);
            assert_eq!(old_counts, [0; 2]);
            assert_eq!(old.roots, current.roots);
            assert_eq!(old.retained, current.retained);
            assert_eq!(
                (old.current_retained, old.retention_closed),
                (current.current_retained, current.retention_closed)
            );
            let with_new = old
                .bytes
                .checked_add(counts[0].checked_mul(SELECTOR).unwrap())
                .unwrap();
            let absent = counts[1]
                .checked_mul(size_of::<[Option<(&Expr, usize)>; 129]>())
                .unwrap();
            assert_eq!(with_new.checked_sub(absent), Some(current.bytes));
            if n > 0 && !complex {
                assert!(counts[1] > 0 && current.bytes < old.bytes);
            }
            if complex {
                assert_eq!(counts[1], 0);
                assert!(current.bytes > old.bytes);
            }
            eprintln!(
                "CLOSED_NAMES mode={mode} functions={n} complex={complex} selector_calls={} omitted_actual_walkers={} old_fee={} current_fee={}; source-only control until executed",
                counts[0], counts[1], old.bytes, current.bytes
            );
        }
    }
}
#[test]
fn full_mode6_forecasts_preserve_all_storage_semantics_and_complete_drop() {
    let _prior_stack = super::super::joint::walker_tests::Before::hold();
    for (n, complex) in [(0, false), (1, false), (64, false), (64, true)] {
        let programs = vec![census_program(n, complex)];
        let authored = crate::workspace_graph::index_authored(&programs).unwrap();
        let maximum = crate::workspace_graph::expected_projection::dependency_identity_max(
            &programs[0],
            &authored,
            &programs,
        )
        .unwrap();
        let run = |old, eager_names| {
            let _before = if old { Some(Before::hold()) } else { None };
            let observe = || {
                crate::bounded_output::with_limit_usage_refusal(usize::MAX, || {
                    crate::test_allocation_observer::measure(|| {
                        let (full,retained)=crate::workspace_graph::expected_projection::shared_local_callees::modular_pair::selected_estimates(&programs[0],&authored,&programs,Some(maximum),6,true,None).unwrap();
                        (
                            [
                                full.retained_hir,
                                retained.retained_hir,
                                full.synthetic_ast,
                                retained.synthetic_ast,
                                full.runtime,
                                retained.runtime,
                            ],
                            retained.retained_scratch,
                        )
                    })
                })
            };
            if eager_names {
                super::super::joint::with_eager_names(observe)
            } else {
                observe()
            }
        };
        // Compare the closed-root selection on the same eager name receiver.
        // Independently keep the shipping deferred-name arm in every heap
        // and storage assertion, so its invoice has a distinct attribution.
        let old = run(true, true);
        let closed = run(false, true);
        let current = run(false, false);
        for row in [&closed, &current] {
            assert_eq!(&old.0 .0 .0[2..], &row.0 .0 .0[2..]);
            assert_eq!(old.0 .0 .1, row.0 .0 .1);
        }
        assert_eq!(closed.0 .1, current.0 .1);
        assert_eq!(closed.2, current.2);
        if n > 0 && !complex {
            assert!(closed.0 .0 .0[0] < old.0 .0 .0[0] && closed.0 .0 .0[1] < old.0 .0 .0[1]);
        }
        if complex {
            assert!(closed.0 .0 .0[0] >= old.0 .0 .0[0] && closed.0 .0 .0[1] >= old.0 .0 .0[1]);
            assert!(
                current.0 .0 .0[0] < closed.0 .0 .0[0] && current.0 .0 .0[1] < closed.0 .0 .0[1]
            );
        }
        for row in [&old, &closed, &current] {
            assert!(!row.1 && row.3.is_none());
            assert!(!row.0 .1.invalid && row.0 .1.live == 0);
            assert_eq!(row.0 .1.allocated, row.0 .1.freed);
            assert!(row.0 .1.allocated <= row.2);
        }
        eprintln!(
            "CLOSED_NAMES_FULL functions={n} fallback={complex} current={current:?} closed={closed:?} old={old:?}"
        );
    }
}
#[test]
fn complete_forecast_exact_short_zero_keep_six_field_diagnostics_and_old_caps() {
    struct Limit(usize);
    impl Drop for Limit {
        fn drop(&mut self) {
            crate::workspace_graph::ACTIVE_BUILDER_LIMIT.with(|n| n.set(self.0));
        }
    }
    let programs = vec![parse(&fixture(64, false))];
    let authored = crate::workspace_graph::index_authored(&programs).unwrap();
    for old in [true, false] {
        let _stage = if old { Some(Before::hold()) } else { None };
        for retention in [
            crate::workspace_graph::expected_projection::cached_exact::Retention::Parsed,
            crate::workspace_graph::expected_projection::cached_exact::Retention::Semantic,
        ] {
            let expected = crate::workspace_graph::expected_projection::cached_exact::summed(
                &programs, &authored, retention,
            )
            .unwrap();
            let _limit =
                Limit(crate::workspace_graph::ACTIVE_BUILDER_LIMIT.with(|n| n.replace(expected.1)));
            assert_eq!(
                crate::workspace_graph::expected_projection::cached_exact::summed(
                    &programs, &authored, retention
                )
                .unwrap(),
                expected
            );
            for bound in [expected.1 - 1, 0] {
                crate::workspace_graph::ACTIVE_BUILDER_LIMIT.with(|n| n.set(bound));
                let first = crate::workspace_graph::expected_projection::cached_exact::summed(
                    &programs, &authored, retention,
                )
                .unwrap_err();
                assert!(first.iter().all(|e| e.code == "SPX-G171"));
                let retry = crate::workspace_graph::expected_projection::cached_exact::summed(
                    &programs, &authored, retention,
                )
                .unwrap_err();
                assert_eq!(first, retry);
            }
        }
    }
}
fn restore_source(
    root: &std::path::Path,
    data: &serde_json::Value,
    source: &str,
    expected: &serde_json::Value,
) -> String {
    let read = |pin: &serde_json::Value| {
        if let Some(prior) = super::super::joint::walker_tests::prior_source(source) {
            assert_eq!(prior.len() as u64, pin["length"]);
            assert_eq!(
                format!(
                    "{:x}",
                    crate::digest_hex::LowerHex(Sha256::digest(prior.as_bytes()))
                ),
                pin["sha256"]
            );
            return prior;
        }
        reader::read(
            &root.join(source),
            pin["length"].as_u64().unwrap().try_into().unwrap(),
            pin["sha256"].as_str().unwrap(),
            2 << 20,
        )
        .unwrap()
    };
    let Some(row) = data["successor_sources"].get(source) else {
        return read(expected);
    };
    // The descriptor forecast and this reader both follow the original
    // successor stage. Authenticate the intermediate bytes before using its
    // offsets. A second entry for the same key in one JSON map loses a stage.
    let current = if let Some(later) = data["descriptor_sources"].get(source) {
        undo_stage(read(&later["current"]), later, &row["current"])
    } else {
        read(&row["current"])
    };
    undo_stage(current, row, expected)
}

fn undo_stage(
    mut restored: String,
    row: &serde_json::Value,
    expected: &serde_json::Value,
) -> String {
    for edit in row["edits"].as_array().unwrap().iter().rev() {
        let start = edit["start"].as_u64().unwrap().try_into().unwrap();
        let end = edit["end"].as_u64().unwrap().try_into().unwrap();
        assert_eq!(&restored[start..end], edit["after"].as_str().unwrap());
        restored.replace_range(start..end, edit["before"].as_str().unwrap());
    }
    assert_eq!(restored.len() as u64, expected["length"]);
    assert_eq!(
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(restored.as_bytes()))
        ),
        expected["sha256"]
    );
    restored
}
#[test]
fn complete_sources_old_fields_and_new_child_remain_physically_bound() {
    let metadata = include_str!("closed_roots_inverse.json");
    let hash = |b: &[u8]| format!("{:x}", crate::digest_hex::LowerHex(Sha256::digest(b)));
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let path = root
        .join("src/workspace_graph/expected_projection/call_carriers/closed_roots_inverse.json");
    assert_eq!(
        reader::read(&path, metadata.len(), &hash(metadata.as_bytes()), 2 << 20).unwrap(),
        metadata
    );
    let data: serde_json::Value = serde_json::from_str(metadata).unwrap();
    for row in data["owners"].as_array().unwrap() {
        let source = row["source"].as_str().unwrap();
        let current = restore_source(root, &data, source, &row["current"]);
        let mut restored = current.clone();
        for edit in row["edits"].as_array().unwrap().iter().rev() {
            let start: usize = edit["start"].as_u64().unwrap().try_into().unwrap();
            let end: usize = edit["end"].as_u64().unwrap().try_into().unwrap();
            assert_eq!(&restored[start..end], edit["after"].as_str().unwrap());
            restored.replace_range(start..end, edit["before"].as_str().unwrap());
        }
        assert_eq!(
            restored.len() as u64,
            row["before"]["length"].as_u64().unwrap()
        );
        assert_eq!(
            hash(restored.as_bytes()),
            row["before"]["sha256"].as_str().unwrap()
        );
        assert_eq!(
            restore_source(root, &data, source, &row["current"]),
            current
        );
    }
    let extraction = &data["boundary_extraction"];
    let mut acquired = String::new();
    for (source, compiled) in [
        (
            "src/workspace_graph/expected_projection/call_carriers/closed_roots.rs",
            include_str!("closed_roots.rs"),
        ),
        (
            "src/workspace_graph/expected_projection/call_carriers/closed_roots_tests.rs",
            include_str!("closed_roots_tests.rs"),
        ),
    ] {
        let physical = reader::read(
            &root.join(source),
            compiled.len(),
            &hash(compiled.as_bytes()),
            2 << 20,
        )
        .unwrap();
        assert_eq!(physical, compiled);
        acquired.push_str(&restore_source(
            root,
            &data,
            source,
            &extraction["current_components"][source],
        ));
    }
    assert_eq!(acquired.len() as u64, data["new_child"]["length"]);
    assert_eq!(hash(acquired.as_bytes()), data["new_child"]["sha256"]);
    let mut original = acquired;
    for edit in extraction["edits"].as_array().unwrap().iter().rev() {
        let start = edit["start"].as_u64().unwrap() as usize;
        let end = edit["end"].as_u64().unwrap() as usize;
        assert_eq!(&original[start..end], edit["after"].as_str().unwrap());
        original.replace_range(start..end, edit["before"].as_str().unwrap());
    }
    assert_eq!(
        original,
        extraction["whole_before_source"].as_str().unwrap()
    );
    assert_eq!(
        hash(original.as_bytes()),
        extraction["before"]["sha256"].as_str().unwrap()
    );
    let prior = reader::read(
        &root.join(extraction["metadata_before_archive"].as_str().unwrap()),
        extraction["metadata_before"]["length"].as_u64().unwrap() as usize,
        extraction["metadata_before"]["sha256"].as_str().unwrap(),
        2 << 20,
    )
    .unwrap();
    assert_eq!(
        prior.len() as u64,
        extraction["metadata_before"]["length"].as_u64().unwrap()
    );
    assert_eq!(
        hash(prior.as_bytes()),
        extraction["metadata_before"]["sha256"].as_str().unwrap()
    );
    let prior: serde_json::Value = serde_json::from_str(&prior).unwrap();
    assert_eq!(prior["owners"], data["owners"]);
    assert_eq!(prior["new_child"], extraction["before"]);
    assert_eq!(data["owners"][0]["source"], ROOT);
}

#[test]
fn parameter_read_in_a_contract_and_empty_block_keeps_each_node_charge() {
    let program = parse("module root; @id(\"f\") fn f(x:bool)->bool requires x {x}");
    let function = &program.functions[0];
    assert_eq!(function.requires.len(), 1);
    for root in [&function.requires[0], &function.body] {
        let mut walked = Proof::default();
        assert!(call_identity::walk(root, &mut |node| {
            walked.charge(&node);
            true
        }));
        let mut closed = Proof::default();
        assert!(accounted(root, &mut closed));
        assert_eq!(closed.bytes, walked.bytes);
    }
}
