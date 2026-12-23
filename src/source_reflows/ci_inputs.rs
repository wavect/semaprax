//! Complete current source authentication before immutable legacy CI audits.
//! This test-only view owns no compiler, budget or profiling authority.
use sha2::{Digest, Sha256};
use std::borrow::Cow;
#[path = "ci_inputs_current_epoch.rs"]
pub(crate) mod current_source_epoch;
#[path = "../source_front_pool.rs"]
pub(crate) mod front_pool;
#[path = "../workspace_graph/identity_resolution/base/cache_billing/main7f8_reader.rs"]
mod reader;
fn digest(text: &str) -> String {
    format!(
        "{:x}",
        crate::digest_hex::LowerHex(Sha256::digest(text.as_bytes()))
    )
}
fn compiled(source: &str) -> Option<(usize, &'static str)> {
    Some(match source {
        "src/cleanup_plan/replay.rs" => (
            0,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/cleanup_plan/replay.rs"
            )),
        ),
        "src/cleanup_plan/replay/allocation.rs" => (
            1,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/cleanup_plan/replay/allocation.rs"
            )),
        ),
        "src/cleanup_plan/replay/factored.rs" => (
            2,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/cleanup_plan/replay/factored.rs"
            )),
        ),
        "src/cleanup_plan/replay/factored/continuation_receiver.rs" => (
            3,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/cleanup_plan/replay/factored/continuation_receiver.rs"
            )),
        ),
        "src/cleanup_plan/replay/factored/oracle_hook.rs" => (
            4,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/cleanup_plan/replay/factored/oracle_hook.rs"
            )),
        ),
        "src/cleanup_plan/replay/ordinary_plan_history/comparison_owner.rs" => (
            5,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/cleanup_plan/replay/ordinary_plan_history/comparison_owner.rs"
            )),
        ),
        "src/cleanup_plan/replay/ordinary_plan_history/producer.rs" => (
            6,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/cleanup_plan/replay/ordinary_plan_history/producer.rs"
            )),
        ),
        "src/cleanup_plan/validate.rs" => (
            7,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/cleanup_plan/validate.rs"
            )),
        ),
        "src/hir.rs" => (
            8,
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/hir.rs")),
        ),
        "src/loop_calls/byte_writer/source_index.rs" => (
            9,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/loop_calls/byte_writer/source_index.rs"
            )),
        ),
        "src/source_verify/declaration/functions.rs" => (
            10,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/source_verify/declaration/functions.rs"
            )),
        ),
        "src/source_verify/declaration/functions/public_signature_before.rs" => (
            11,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/source_verify/declaration/functions/public_signature_before.rs"
            )),
        ),
        "src/source_verify/iterative/enter.rs" => (
            12,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/source_verify/iterative/enter.rs"
            )),
        ),
        "src/source_verify/iterative/enter/enter_before_components.rs" => (
            13,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/source_verify/iterative/enter/enter_before_components.rs"
            )),
        ),
        "src/cleanup_plan/replay/expression_facts.rs" => (
            14,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/cleanup_plan/replay/expression_facts.rs"
            )),
        ),
        "src/prelude.rs" => (
            15,
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/prelude.rs")),
        ),
        "src/hir/validation/function_scope/lifecycle.rs" => (
            16,
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/hir/validation/function_scope/lifecycle.rs"
            )),
        ),
        _ => return None,
    })
}
#[rustfmt::skip]
fn historical_entry<'a>(source: &str, expected: &str, current: &'a str) -> Cow<'a, str> {
    if let Some(before) =
        crate::source_reflows_merge::main_e177_final_inputs::declared_history_inputs::expected_value(
            source, expected, current,
        )
    {
        return Cow::Owned(before);
    }
    match (source, expected) {
        // The current entry adds the coupled replay call introduced in 1be38beec.
        // Authenticate the whole input and reconstruct the exact prior HIR module.
        ("src/hir.rs", "c1c11229c9dc431aea3939653a7ff611ed0207584ee26520c8a06506389f7797") => {
            assert_eq!(digest(current), "879eb4e63e48a03bda4f73bf1862a2ad98f0551779ca76f488838ae6998d0e4b");
            let coupled = "    crate::cleanup_plan::with_coupled(|| validate_with_static_text(program)).map(|_| ())\n";
            assert_eq!(current.matches(coupled).count(), 1);
            let prior = current.replacen(coupled, "    validate_with_static_text(program).map(|_| ())\n", 1);
            assert_eq!(digest(&prior), expected);
            Cow::Owned(prior)
        }
        // 988637094 leaves `i64_min` and `i64_max` to functions without parameters.
        ("src/source_verify/declaration/functions.rs", "418aa8225de804374e76094940255fdef652fbdfb767e31b09dc8bdb539d464e") => {
            assert_eq!(digest(current), "94291414ddce088add9597eb3a5b1ab76e7f13839ab7c57e229ea1a9cab6b112");
            let prior = current.replacen("string_ops::reserves(function.payload())", "string_ops::by_name(function.name()).is_some()", 1);
            assert_eq!(digest(&prior), expected);
            Cow::Owned(prior)
        }

        ("src/cleanup_plan/replay/factored/oracle_hook.rs", "a0cf6a6604b1909859e78ecfe95f780ba1600072ae6ca9e259d2943c7dbebfa7") => { assert_eq!((current.len(), digest(current)), (13225, "926a833bbcf34fd7c826dfb91498565b683d6d9c1118a1c23e94c8f446f099d4".to_owned())); let before = reader::read(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("e/a0cf6a6604b1909859e78ecfe95f780ba1600072ae6ca9e259d2943c7dbebfa7"), 12521, expected, 2_097_152).unwrap(); assert_eq!(digest(&before), expected); Cow::Owned(before) },
        (
            "src/cleanup_plan/replay.rs",
            "cc999fb9034687101cb5d34db54ed4ea58289ac6d9f9f7fae9f53e693231f74a",
        )
        | (
            "src/cleanup_plan/replay/factored.rs",
            "d3808da9519009c1a7b223a91a635bc94cdeb80a2c8bc40b22bcfc8b1f2f918c",
        )
        // Complete pinned CI stages retained before the current replay fixes.
        | (
            "src/cleanup_plan/replay/allocation.rs",
            "d3f844655708972aa9e089c39923ddced6891b6b776f483d4f0be07e43cceb59",
        )
        | (
            "src/cleanup_plan/validate.rs",
            "794785605a074c9c2b80f48e665e6e0a03723a9ace4802c88561ca084bb7632e",
        )
        | (
            "src/cleanup_plan/replay/expression_facts.rs",
            "8728d164bd61e2a7a8e8165bc5d0e1a1b6a652aafd56302406cc2db0a386864f",
        )
 => Cow::Owned(
            crate::source_reflows_merge::main_e177_final_inputs::value_direct(
                source, expected, current,
            ),
        ),
        ("src/cleanup_plan/replay/ordinary_plan_history/producer.rs", "1626a4bd28426cc1e798e59346ccd6f6ce1b919f71b4685d5b477ec737f0ec2e") => { assert_eq!((current.len(), digest(current)), (18378, "a4f39343e1351a5245e09800de30377f7048606f9948da5a7bbdf5db720f0f98".to_owned())); let before = reader::read(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("e/1626a4bd28426cc1e798e59346ccd6f6ce1b919f71b4685d5b477ec737f0ec2e"), 18220, expected, 2_097_152).unwrap(); assert_eq!(digest(&before), expected); Cow::Owned(before) }, _ => Cow::Borrowed(current),
    }
}
fn sealed_rows() -> serde_json::Value {
    const DATA: &str = include_str!("../../docs/evidence/ci-inputs-20261021/inputs.json");
    assert_eq!(DATA.len(), 79496);
    assert_eq!(
        digest(DATA),
        "e9d79f36b84d073716d0fecd680661d37f3effdf58f42d5e413174b37183f080"
    );
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("docs/evidence/ci-inputs-20261021/inputs.json");
    assert_eq!(
        reader::read(&path, DATA.len(), &digest(DATA), 2_097_152).unwrap(),
        DATA
    );
    let rows: serde_json::Value = serde_json::from_str(DATA).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 14);
    const EXTRA: &str = include_str!("../../docs/evidence/legacy-live-inputs-20261021/inputs.json");
    assert_eq!(EXTRA.len(), 1370);
    assert_eq!(
        digest(EXTRA),
        "c4afab464d3d50afa676c506750cb3a5977fd362e55c6228a57d333a9d30c771"
    );
    assert_eq!(
        reader::read(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("docs/evidence/legacy-live-inputs-20261021/inputs.json"),
            EXTRA.len(),
            &digest(EXTRA),
            2_097_152
        )
        .unwrap(),
        EXTRA
    );
    let extra: serde_json::Value = serde_json::from_str(EXTRA).unwrap();
    assert_eq!(extra.as_array().unwrap().len(), 3);
    let mut rows = rows;
    rows.as_array_mut()
        .unwrap()
        .extend(extra.as_array().unwrap().iter().cloned());
    rows
}

fn rows() -> serde_json::Value {
    compose_rows(sealed_rows())
}

fn compose_rows(mut rows: serde_json::Value) -> serde_json::Value {
    let successor = reader::read(
        &std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("docs/evidence/compact-byte-errors-20261021/replay-successor.json"),
        5646,
        "2788ad869b721f06ff00d2b7cb36b8e23dd9d86bd4f500ef7ee9dd4c33f1314c",
        2_097_152,
    )
    .unwrap();
    let successor: serde_json::Value = serde_json::from_str(&successor).unwrap();
    let row = &mut rows[0];
    assert_eq!(row["source"], successor["source"]);
    assert_eq!(row["current_length"], successor["checkpoint_length"]);
    assert_eq!(row["current_sha256"], successor["checkpoint_sha256"]);
    let actual = compiled(row["source"].as_str().unwrap()).unwrap().1;
    let probe_before =
        crate::source_reflows_merge::before_phase_probes(row["source"].as_str().unwrap(), actual);
    let current = probe_before.as_ref();
    // Restore the exact pre-Main44 adapter input before its immutable inverses.
    assert_eq!(current.len(), 326351);
    assert_eq!(
        digest(current),
        "c4eb6d914f71ea5ea5ec3cee2710b4c18fee4c45b2c9019e8b48b5fb46653bbb"
    );
    let main44: serde_json::Value = serde_json::from_str("[[366,\"#[cfg(test)]\\npub(crate) use path_array_main44::current_source as main44_current_source;\\n\",\"\"],[2719,\"\",\"\\n\"]]").unwrap();
    let mut checkpoint = current.to_owned();
    for edit in main44.as_array().unwrap().iter().rev() {
        let at = usize::try_from(edit[0].as_u64().unwrap()).unwrap();
        let after = edit[1].as_str().unwrap();
        assert_eq!(&checkpoint[at..at + after.len()], after);
        checkpoint.replace_range(at..at + after.len(), edit[2].as_str().unwrap());
    }
    assert_eq!(checkpoint.len() as u64, successor["length"]);
    assert_eq!(digest(&checkpoint), successor["sha256"]);
    // The new main admission independently selects this same complete predecessor.
    let entered = historical_entry(
        row["source"].as_str().unwrap(),
        successor["sha256"].as_str().unwrap(),
        actual,
    );
    assert_eq!(entered.as_ref(), checkpoint);
    for edit in successor["indexed_inverse"]
        .as_array()
        .unwrap()
        .iter()
        .rev()
    {
        let at = usize::try_from(edit[0].as_u64().unwrap()).unwrap();
        let after = edit[1].as_str().unwrap();
        assert_eq!(&checkpoint[at..at + after.len()], after);
        checkpoint.replace_range(at..at + after.len(), edit[2].as_str().unwrap());
    }
    assert_eq!(checkpoint.len() as u64, row["current_length"]);
    assert_eq!(digest(&checkpoint), row["current_sha256"]);
    row["inverse"].as_array_mut().unwrap().extend(
        successor["indexed_inverse"]
            .as_array()
            .unwrap()
            .iter()
            .cloned(),
    );
    row["inverse"]
        .as_array_mut()
        .unwrap()
        .extend(main44.as_array().unwrap().iter().cloned());
    row["current_length"] = serde_json::json!(current.len());
    row["current_sha256"] = serde_json::json!(digest(current));
    // Authenticate subsequent complete source inputs before replaying the same
    // immutable CI bodies; each inverse binds every changed literal and offset.
    {
        let row = &mut rows[5];
        let actual_current = compiled(row["source"].as_str().unwrap()).unwrap().1;
        let (closure_epoch, acquisition) =
            crate::source_reflows_merge::Main44Fixture::closure_epoch(
                row["source"].as_str().unwrap(),
                "9dffc2821b02990bea08f9434b911c9dca98e52af5be26013bc1702916118742",
                actual_current,
            );
        let current = closure_epoch.as_ref();
        assert_eq!(current.len(), 29371);
        assert_eq!(
            digest(current),
            "9dffc2821b02990bea08f9434b911c9dca98e52af5be26013bc1702916118742"
        );
        let edits: serde_json::Value = serde_json::from_str("[[1911,\"\\n#[cfg(test)]\\n#[rustfmt::skip]\\nmod before_loaded_segments;\\n#[cfg(test)]\\n#[rustfmt::skip]\\nmod main_loaded_segments;\\n#[cfg(test)]\\n#[rustfmt::skip]\\nmod paired_segments_before;\\n\",\"\"],[13567,\"        _ => lexical_cursor::PRIMITIVE_FRAMES + paired_value::INDEPENDENT_PRIMITIVES,\\n\",\"        _ => lexical_cursor::PRIMITIVE_FRAMES,\\n\"],[13798,\"    #[cfg(test)]\\n    if owner.len >= 2 { census.independent_frames(); }\\n\",\"\"],[21245,\"                            certified_boundary!(owner, left_links, right_links, function, budget, census, 'certificate, 'paired);\\n\",\"                            certified_boundary!(owner, left_links, right_links, function, budget, census, 'certificate);\\n\"]]").unwrap();
        let mut checkpoint = current.to_owned();
        for edit in edits.as_array().unwrap().iter().rev() {
            let at = usize::try_from(edit[0].as_u64().unwrap()).unwrap();
            let after = edit[1].as_str().unwrap();
            assert_eq!(&checkpoint[at..at + after.len()], after);
            checkpoint.replace_range(at..at + after.len(), edit[2].as_str().unwrap());
        }
        assert_eq!(checkpoint.len() as u64, row["current_length"]);
        assert_eq!(digest(&checkpoint), row["current_sha256"]);
        row["inverse"]
            .as_array_mut()
            .unwrap()
            .extend(edits.as_array().unwrap().iter().cloned());
        row["inverse"].as_array_mut().unwrap().extend(
            acquisition
                .iter()
                .map(|&(at, after, before)| serde_json::json!([at, after, before])),
        );
        row["current_length"] = serde_json::json!(actual_current.len());
        row["current_sha256"] = serde_json::json!(digest(actual_current));
    }
    {
        let row = &mut rows[8];
        let current = compiled(row["source"].as_str().unwrap()).unwrap().1;
        let current = constructor903_before(row["source"].as_str().unwrap(), current)
            .unwrap_or_else(|| current.to_owned());
        let current = current.as_str();
        assert_eq!(current.len(), 59526);
        assert_eq!(
            digest(current),
            "96f77aa63800b15888434dde208ea6ed3f9bf3294297bcc371b8dfacfc9c7cf3"
        );
        let edits: serde_json::Value =
            serde_json::from_str("[[5156,\"mod selected_function;\\n\",\"\"]]").unwrap();
        let mut checkpoint = current.to_owned();
        for edit in edits.as_array().unwrap().iter().rev() {
            let at = usize::try_from(edit[0].as_u64().unwrap()).unwrap();
            let after = edit[1].as_str().unwrap();
            assert_eq!(&checkpoint[at..at + after.len()], after);
            checkpoint.replace_range(at..at + after.len(), edit[2].as_str().unwrap());
        }
        assert_eq!(checkpoint.len() as u64, row["current_length"]);
        assert_eq!(digest(&checkpoint), row["current_sha256"]);
        row["inverse"]
            .as_array_mut()
            .unwrap()
            .extend(edits.as_array().unwrap().iter().cloned());
        row["current_length"] = serde_json::json!(current.len());
        row["current_sha256"] = serde_json::json!(digest(current));
    }
    // Compose diagnostic-only inverses last, so they execute first on the
    // complete compiled/fresh current bytes before every existing CI inverse.
    let probes: serde_json::Value = serde_json::from_str("[{\"source\":\"src/cleanup_plan/validate.rs\",\"length\":4475,\"sha256\":\"75ac0859815d3a47a94b81493c04a8ae89516f4939fe79a8da7f94d141e41c1b\",\"inverse\":[[530,\"    #[cfg(test)]\\n    let _allocation_phase = crate::test_allocation_observer::function_phase_guard(\\n        \\\"cleanup_plan::validate::canonical_rebuild\\\",\\n    );\\n\",\"\"],[2065,\"    #[cfg(test)]\\n    drop(_allocation_phase);\\n\",\"\"]]},{\"source\":\"src/cleanup_plan/replay.rs\",\"length\":326426,\"sha256\":\"5b40d53c43ccf6335bd2fbaf33c3c57d75b5bcfab2a7d6ebbd03851d77ee6e9d\",\"inverse\":[[2773,\"\",\"\\n\"],[2865,\"\",\"\\n\"],[4765,\"\",\"\\n\"],[6116,\"\",\"\\n\"],[6445,\"\",\"\\n\"],[6511,\"\",\"\\n\"],[113510,\"    #[cfg(test)]\\n    let _allocation_phase =\\n        crate::test_allocation_observer::function_phase_guard(\\\"cleanup_plan::replay::hir_paths\\\");\\n\",\"\"],[278824,\"    #[cfg(test)]\\n    let _allocation_phase =\\n        crate::test_allocation_observer::function_phase_guard(\\\"cleanup_plan::replay::plan_paths\\\");\\n\",\"\"],[576,\"use final_output::compact as compact_path;\\n\",\"\"],[122062,\"    let minimum = compact_path::count!(\\n\",\"    let minimum = path_array::count!(\\n\"],[122331,\"    final_output::compact::hir_selection!(work);\\n\",\"    work.budget.reserve_bytes(\\n        work.function,\\n        final_output::HIR_SELECTION_CONTROLS,\\n        \\\"HIR single-suffix selection controls\\\",\\n    )?;\\n\"],[122852,\"            compact_path::push!(\\n\",\"            path_array::push!(\\n\"],[123324,\"                final_output::compact::hir_move!(work);\\n                final_output::compact::hir_work!(work);\\n\",\"                work.budget.reserve_bytes(\\n                    work.function,\\n                    final_output::HIR_MOVE_CONTROLS,\\n                    \\\"HIR single-suffix move controls\\\",\\n                )?;\\n                work.charge(1, \\\"skeleton prefix clone\\\")?;\\n\"],[123938,\"            compact_path::push!(\\n\",\"            path_array::push!(\\n\"],[127075,\"            compact_path::push!(\\n\",\"            path_array::push!(\\n\"],[129471,\"        compact_path::push!(\\n\",\"        path_array::push!(\\n\"]]},{\"source\":\"src/cleanup_plan/replay/factored.rs\",\"length\":49022,\"sha256\":\"3e3835bc69e3029d4fbfb03639dab27573e3bdd3d8c02ea286a0cc53ea94ea02\",\"inverse\":[[41290,\"    let enumeration_phase = crate::test_allocation_observer::function_phase_guard(\\n        \\\"cleanup_plan::crosscheck::enumerated_hir_plan\\\",\\n    );\\n\",\"\"],[41845,\"    drop(enumeration_phase);\\n\",\"\"],[42067,\"        let _allocation_phase = crate::test_allocation_observer::function_phase_guard(\\n            \\\"cleanup_plan::crosscheck::factored_compare\\\",\\n        );\\n\",\"\"],[14022,\"    let Some(hir) = canonical.id_with_compact_receiving(\\n        function,\\n        vec![(hir_root, 1)],\\n        budget,\\n        &mut receiving,\\n    )?\\n\",\"    let Some(hir) =\\n        canonical.id_with_receiving(function, vec![(hir_root, 1)], budget, &mut receiving)?\\n\"],[14504,\"    let Some(plan) = canonical.id_with_compact_receiving(\\n        function,\\n        vec![(plan_root, 1)],\\n        budget,\\n        &mut receiving,\\n    )?\\n\",\"    let Some(plan) =\\n        canonical.id_with_receiving(function, vec![(plan_root, 1)], budget, &mut receiving)?\\n\"]]},{\"source\":\"src/cleanup_plan/replay/factored/continuation_receiver.rs\",\"length\":2919,\"sha256\":\"f8720b0acb29fe38df16c4c0c2f9baf69c220f99db81b8637b766c9f02529b4a\",\"inverse\":[[803,\"    let enumeration_phase = crate::test_allocation_observer::function_phase_guard(\\n        \\\"cleanup_plan::crosscheck::enumerated_hir_plan\\\",\\n    );\\n\",\"\"],[1358,\"    drop(enumeration_phase);\\n\",\"\"],[1580,\"        let _allocation_phase = crate::test_allocation_observer::function_phase_guard(\\n            \\\"cleanup_plan::crosscheck::factored_compare\\\",\\n        );\\n\",\"\"]]}]").unwrap();
    let mut probes = probes;
    // Acquire the complete current replay image before the unchanged old probe.
    {
        let probe = &mut probes[1];
        assert_eq!(probe["source"], "src/cleanup_plan/replay.rs");
        assert_eq!(probe["length"], 326426);
        assert_eq!(
            probe["sha256"],
            "5b40d53c43ccf6335bd2fbaf33c3c57d75b5bcfab2a7d6ebbd03851d77ee6e9d"
        );
        let original_probe = probe.clone();
        let actual_current = compiled("src/cleanup_plan/replay.rs").unwrap().1;
        let (prior_actual, current_prefix) = current_source_epoch::before_probe(actual_current);
        let actual = prior_actual.as_str();
        assert_eq!(actual.len(), 327551);
        assert_eq!(
            digest(actual),
            "751c95561915a9b99ebec0bdf702dc9c7448d411f0f80ac58d244bc7df20dde5"
        );
        assert_eq!(
            std::fs::read(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("e/751c95561915a9b99ebec0bdf702dc9c7448d411f0f80ac58d244bc7df20dde5")
            )
            .unwrap(),
            actual.as_bytes()
        );
        let extra: serde_json::Value = serde_json::from_str("[[1097,\"mod plan_prefix;\\n\",\"\"],[108404,\"#[rustfmt::skip]\\n\",\"\"],[109364,\"    ordinary_plan_history::completed_fork::shipping::finish!(function, budget, expected);\\n\",\"\"],[112083,\"        ReplayBudget { payer: AllocationPayer::LegacyUnobserved, .. } if { #[cfg(test)] { !ordinary_plan_history::completed_fork::emission::before_selected() } #[cfg(not(test))] { true } } => !plan_prefix::equal_paths(function, budget, &mut expected, &mut actual)?,\\n\",\"\"],[116424,\"        budget.reserve_bytes(function, skeleton_work::query_proof::HEADER, \\\"skeleton query neutral slot receivers\\\")?;\\n        SkeletonWork { queries: skeleton_work::query_proof::Slot::new(function, budget),\\n\",\"        SkeletonWork {\\n\"],[122436,\"    let prefixes = ordinary_plan_history::completed_fork::emission::dispatch!(\\n        prefixes, suffixes, work\\n    );\\n\",\"\"],[122660,\"    let share_prefix = work.prefix_tail_sharing(&suffixes)?;\\n\",\"    let share_prefix = work.shares_prefix_tail(&suffixes)?;\\n\"],[123169,\"        sequence_vector::reuse!(prefixes, suffixes, work, token share_prefix, minimum, precharged);\\n\",\"        sequence_vector::reuse!(prefixes, suffixes, work, share_prefix, minimum, precharged);\\n\"],[123805,\"        if !precharged {\\n            skeleton_work::dag_storage::share_prefix!(work, share_prefix, prefix.observations);\\n\",\"        if !precharged && share_prefix {\\n            work.share_prefix_tail(&mut prefix.observations)?;\\n\"],[269073,\"    let share_prefix = work.prefix_tail_sharing(&suffixes)?;\\n\",\"    let share_prefix = work.shares_prefix_tail(&suffixes)?;\\n\"],[269543,\"        skeleton_work::dag_storage::share_prefix!(work, share_prefix, prefix.observations);\\n\\n\",\"        if share_prefix {\\n            work.share_prefix_tail(&mut prefix.observations)?;\\n        }\\n\"],[269792,\"            let observations = ordinary_plan_history::completed_fork::emission::extend_call!(\\n                observations, suffix, work\\n\",\"            let observations = work.extend_owned_observations(\\n                observations,\\n                &suffix.observations,\\n                \\\"call suffix clone\\\",\\n\"],[279166,\"#[rustfmt::skip]\\n\",\"\"],[279316,\"    budget.reserve_bytes(function, plan_prefix::QUERY_CONTROLS, \\\"PLAN prefix eligibility receivers\\\")?;\\n    if matches!(budget.payer, AllocationPayer::LegacyUnobserved) && { #[cfg(test)] { !ordinary_plan_history::completed_fork::emission::before_selected() } #[cfg(not(test))] { true } } { return plan_prefix::build(function, budget); }\\n\",\"\"],[289554,\"                compact_path::plan_selection!(budget, function);\\n\",\"                budget.reserve_bytes(\\n                    function,\\n                    branch_clone::direct::PLAN_SMALL_SELECTION_CONTROLS,\\n                    \\\"plan final-output selection controls\\\",\\n                )?;\\n\"],[289948,\"                        physical_budget::compact_try!(budget.reserve_compact_bytes(\\n\",\"                        budget.reserve_bytes(\\n\"],[290070,\"                            branch_clone::direct::plan_compact_roles::<\\n\",\"                            branch_clone::direct::compact_roles::<\\n\"],[290357,\"                        ));\\n\",\"                        )?;\\n\"],[291020,\"                        physical_budget::compact_try!(budget.reserve_compact_bytes(\\n\",\"                        budget.reserve_bytes(\\n\"],[291142,\"                            branch_clone::plan_compact_roles::<std::rc::Rc<SkeletonObservation>>(),\\n\",\"                            branch_clone::compact_roles::<std::rc::Rc<SkeletonObservation>>(),\\n\"],[291305,\"                        ));\\n\",\"                        )?;\\n\"],[291645,\"                        physical_budget::compact_try!(budget.reserve_compact_bytes(\\n\",\"                        budget.reserve_bytes(\\n\"],[291767,\"                            branch_clone::direct::plan_compact_roles::<\\n\",\"                            branch_clone::direct::compact_roles::<\\n\"],[292054,\"                        ));\\n\",\"                        )?;\\n\"],[292911,\"                    compact_path::plan_move!(budget, function);\\n                    compact_path::plan_work!(\\n                        budget,\\n\",\"                    budget.reserve_bytes(\\n\"],[293087,\"                        \\\"cleanup-plan skeleton branch clone\\\"\\n                    );\\n\",\"                        final_output::PLAN_MOVE_CONTROLS,\\n                        \\\"plan final-output move controls\\\",\\n                    )?;\\n                    budget.charge_skeleton(function, 1, \\\"cleanup-plan skeleton branch clone\\\")?;\\n\"],[293480,\"                    compact_path::plan_work!(budget, function, \\\"plan branch observation push\\\");\\n\",\"                    budget.charge_skeleton(function, 1, \\\"plan branch observation push\\\")?;\\n\"],[293629,\"                    compact_path::plan_auth!(budget, function);\\n                    compact_path::plan_conversion!(budget, function, observation);\\n\",\"                    budget.reserve_bytes(function, 0, \\\"plan branch observation push\\\")?;\\n                    budget.reserve_bytes(\\n                        function,\\n                        physical_clone::conversion_bytes::<std::rc::Rc<SkeletonObservation>, _>(\\n                            &observation,\\n                        ),\\n                        \\\"plan branch observation push\\\",\\n                    )?;\\n\"],[297849,\"                        branch_clone::short_plan::produce!(\\n                            budget,\\n                            function,\\n                            observations,\\n                            observation,\\n                            edge,\\n                            queue\\n                        );\\n\",\"\"],[324946,\"#[cfg(test)]\\nmod workspace_oracle;\\n\",\"\\n\"],[325059,\"#[cfg(test)]\\npub(crate) use workspace_oracle::with_financed_workspace_test_oracles;\\n\",\"\\n\"],[325167,\"\",\"\\n\"]]").unwrap();
        let mut prior = actual.to_owned();
        for edit in extra.as_array().unwrap().iter().rev() {
            let at = edit[0].as_u64().unwrap() as usize;
            let after = edit[1].as_str().unwrap();
            assert_eq!(prior.get(at..at + after.len()), Some(after));
            prior.replace_range(at..at + after.len(), edit[2].as_str().unwrap());
        }
        let fixture = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/e/5b40d53c43ccf6335bd2fbaf33c3c57d75b5bcfab2a7d6ebbd03851d77ee6e9d"
        ));
        assert_eq!(prior.as_bytes(), fixture.as_slice());
        assert_eq!(prior.len(), 326426);
        assert_eq!(
            digest(&prior),
            "5b40d53c43ccf6335bd2fbaf33c3c57d75b5bcfab2a7d6ebbd03851d77ee6e9d"
        );
        probe["inverse"]
            .as_array_mut()
            .unwrap()
            .extend(extra.as_array().unwrap().iter().cloned());
        probe["length"] = serde_json::json!(actual.len());
        probe["sha256"] = serde_json::json!(digest(actual));
        probe["retained_prior_record"] = original_probe;
        current_source_epoch::finish_probe(probe, actual_current, current_prefix);
    }
    // Preserve the complete original probe entry, then compose the two exact
    // current early-release splices ahead of every immutable indexed inverse.
    {
        let probe = &mut probes[2];
        assert_eq!(probe["source"], "src/cleanup_plan/replay/factored.rs");
        assert_eq!(probe["length"], 49022);
        assert_eq!(
            probe["sha256"],
            "3e3835bc69e3029d4fbfb03639dab27573e3bdd3d8c02ea286a0cc53ea94ea02"
        );
        let actual_current = compiled(probe["source"].as_str().unwrap()).unwrap().1;
        let (closure_epoch, acquisition) =
            crate::source_reflows_merge::Main44Fixture::closure_epoch(
                probe["source"].as_str().unwrap(),
                "ffca82dfababa42ad8f21b57a51c42d313a769c17dc14115e1a2ac60a103e5c8",
                actual_current,
            );
        let current = closure_epoch.as_ref();
        assert_eq!(current.len(), 49837);
        assert_eq!(
            digest(current),
            "ffca82dfababa42ad8f21b57a51c42d313a769c17dc14115e1a2ac60a103e5c8"
        );
        let extra: serde_json::Value = serde_json::from_str("[[2039,\"#[cfg(test)]\\nmod early_release;\\n\",\"\"],[18392,\"        // Automaton labels now own every retained observation. Each explicit\\n        // release pays its argument/formal and reservation-result transport.\\n        #[cfg(test)]\\n        early_release::frontier(0, budget);\\n        budget.reserve_array::<(dag_memo::Memo, dag_memo::Memo, Result<(), Diagnostic>)>(\\n            function,\\n            1,\\n            \\\"factored DAG memo release transport\\\",\\n        )?;\\n        drop(memo);\\n        #[cfg(test)]\\n        early_release::frontier(1, budget);\\n        budget.reserve_array::<(Vec<SkeletonPath>, Vec<SkeletonPath>, Result<(), Diagnostic>)>(\\n            function,\\n            1,\\n            \\\"factored HIR paths release transport\\\",\\n        )?;\\n        drop(hir_paths);\\n        #[cfg(test)]\\n        early_release::frontier(2, budget);\\n\",\"\"]]").unwrap();
        let mut restored = current.to_owned();
        for edit in extra.as_array().unwrap().iter().rev() {
            let at = usize::try_from(edit[0].as_u64().unwrap()).unwrap();
            let after = edit[1].as_str().unwrap();
            assert_eq!(&restored[at..at + after.len()], after);
            restored.replace_range(at..at + after.len(), edit[2].as_str().unwrap());
        }
        assert_eq!(restored.len() as u64, probe["length"]);
        assert_eq!(digest(&restored), probe["sha256"]);
        probe["inverse"]
            .as_array_mut()
            .unwrap()
            .extend(extra.as_array().unwrap().iter().cloned());
        probe["inverse"].as_array_mut().unwrap().extend(
            acquisition
                .iter()
                .map(|&(at, after, before)| serde_json::json!([at, after, before])),
        );
        probe["length"] = serde_json::json!(actual_current.len());
        probe["sha256"] = serde_json::json!(digest(actual_current));
    }
    {
        let probe = &mut probes[3];
        let prior_record = probe.clone();
        assert_eq!(
            probe["source"],
            "src/cleanup_plan/replay/factored/continuation_receiver.rs"
        );
        assert_eq!(probe["length"], 2919);
        assert_eq!(
            probe["sha256"],
            "f8720b0acb29fe38df16c4c0c2f9baf69c220f99db81b8637b766c9f02529b4a"
        );
        let actual = compiled(probe["source"].as_str().unwrap()).unwrap().1;
        assert_eq!(actual.len(), 3211);
        assert_eq!(
            digest(actual),
            "57fb8fa2a03008f6088a2891972a8c3ff17d4eea9eec508809e898eb85a5e60b"
        );
        let extra: serde_json::Value = serde_json::from_str("[[1293,\"if matches!(enumerating.payer, AllocationPayer::LegacyUnobserved)\\n            && !ordinary_plan_history::completed_fork::emission::before_selected()\\n        {\\n            plan_prefix::equal_paths(function, &mut enumerating, &mut hir, &mut plan)\\n        } else {\\n            \",\"\"],[1579,\"    \",\"\"],[1612,\"    \",\"\"],[1631,\"\\n        }\",\"\"]]").unwrap();
        let mut prior = actual.to_owned();
        for edit in extra.as_array().unwrap().iter().rev() {
            let at = edit[0].as_u64().unwrap() as usize;
            let after = edit[1].as_str().unwrap();
            assert_eq!(prior.get(at..at + after.len()), Some(after));
            prior.replace_range(at..at + after.len(), edit[2].as_str().unwrap());
        }
        let fixture = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/e/f8720b0acb29fe38df16c4c0c2f9baf69c220f99db81b8637b766c9f02529b4a"
        ));
        assert_eq!(prior.as_bytes(), fixture.as_slice());
        assert_eq!(prior.len(), 2919);
        assert_eq!(
            digest(&prior),
            "f8720b0acb29fe38df16c4c0c2f9baf69c220f99db81b8637b766c9f02529b4a"
        );
        probe["inverse"]
            .as_array_mut()
            .unwrap()
            .extend(extra.as_array().unwrap().iter().cloned());
        probe["length"] = serde_json::json!(actual.len());
        probe["sha256"] = serde_json::json!(digest(actual));
        probe["retained_prior_record"] = prior_record;
    }
    {
        use crate::source_reflows_merge::main_e177_final_inputs::declared_history_inputs as history;

        let probe = &mut probes[0];
        let prior_record = probe.clone();
        let source = "src/cleanup_plan/validate.rs";
        let expected = "75ac0859815d3a47a94b81493c04a8ae89516f4939fe79a8da7f94d141e41c1b";
        assert_eq!(probe["source"], source);
        assert_eq!(probe["length"], 4475);
        assert_eq!(probe["sha256"], expected);
        let actual = compiled(source).unwrap().1;
        let (part, index) = history::slot(source, expected).unwrap();
        let record = &history::records(part)[index];
        assert_eq!(record["before_bytes"], probe["length"]);
        let predecessor = history::expected_value(source, expected, actual).unwrap();
        assert_eq!(digest(&predecessor), expected);
        probe["inverse"]
            .as_array_mut()
            .unwrap()
            .extend(record["inverse"].as_array().unwrap().iter().cloned());
        probe["length"] = serde_json::json!(actual.len());
        probe["sha256"] = serde_json::json!(digest(actual));
        probe["retained_prior_record"] = prior_record;
    }
    for probe in probes.as_array().unwrap() {
        let row = rows
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .find(|row| row["source"] == probe["source"])
            .unwrap();
        let actual = compiled(row["source"].as_str().unwrap()).unwrap().1;
        assert_eq!(actual.len() as u64, probe["length"]);
        assert_eq!(digest(actual), probe["sha256"]);
        let prior = crate::source_reflows_merge::before_phase_probes(
            row["source"].as_str().unwrap(),
            actual,
        );
        assert_eq!(prior.len() as u64, row["current_length"]);
        assert_eq!(digest(&prior), row["current_sha256"]);
        row["inverse"]
            .as_array_mut()
            .unwrap()
            .extend(probe["inverse"].as_array().unwrap().iter().cloned());
        row["current_length"] = probe["length"].clone();
        row["current_sha256"] = probe["sha256"].clone();
    }
    // Acquire the complete lifecycle checkpoint through its owning inverse.
    // The original row remains at that checkpoint for both input routes.
    {
        let row = &rows[16];
        assert_eq!(
            row["source"],
            "src/hir/validation/function_scope/lifecycle.rs"
        );
        let current = compiled(row["source"].as_str().unwrap()).unwrap().1;
        let before = lifecycle_visibility_entry(row["source"].as_str().unwrap(), current).unwrap();
        assert_eq!(before.len() as u64, row["current_length"]);
        assert_eq!(digest(&before), row["current_sha256"]);
    }
    rows
}
fn ci_checkpoint(source: &str, expected: &str, current: &str) -> String {
    let allocation = current_source_epoch::allocation_input(source, current);
    let constructor = constructor903_before(source, allocation.as_ref());
    let lifecycle = if source == "src/hir/validation/function_scope/lifecycle.rs" {
        lifecycle_visibility_entry(source, current)
    } else {
        None
    };
    let projected = lifecycle
        .as_deref()
        .or(constructor.as_deref())
        .unwrap_or(allocation.as_ref());
    if digest(projected) == expected {
        return projected.to_owned();
    }
    historical_entry(source, expected, projected).into_owned()
}
pub(super) fn prior<'a>(source: &str, supplied: &'a str) -> Cow<'a, str> {
    let Some((index, current)) = compiled(source) else {
        return Cow::Borrowed(supplied);
    };
    assert!(
        supplied == current,
        "complete compiled current CI history input required for {source}"
    );
    Cow::Owned(replay(source, current, &rows()[index], Stage::Before))
}

enum Stage {
    Checkpoint,
    Before,
}

// All routes authenticate the physical input and execute the entire inverse.
// Keep the requested checkpoint only until its predecessor has been verified.
fn replay(source: &str, current: &str, row: &serde_json::Value, stage: Stage) -> String {
    assert_eq!(row["source"], source);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let fresh = reader::read(
        &root.join(source),
        current.len(),
        &digest(current),
        2_097_152,
    )
    .unwrap();
    assert_eq!(fresh, current, "complete fresh physical CI history input");
    let entered = ci_checkpoint(source, row["current_sha256"].as_str().unwrap(), current);
    assert_eq!(entered.len() as u64, row["current_length"]);
    assert_eq!(digest(&entered), row["current_sha256"]);
    let checkpoint = matches!(stage, Stage::Checkpoint).then(|| entered.clone());
    let mut before = entered;
    for edit in row["inverse"].as_array().unwrap().iter().rev() {
        let at = edit[0].as_u64().unwrap() as usize;
        let after = edit[1].as_str().unwrap();
        assert_eq!(&before[at..at + after.len()], after);
        before.replace_range(at..at + after.len(), edit[2].as_str().unwrap());
    }
    assert_eq!(before.len() as u64, row["before_length"]);
    assert_eq!(digest(&before), row["before_sha256"]);
    let _ = current_source_epoch::allocation_input(source, current);
    checkpoint.unwrap_or(before)
}
pub(super) fn file_expected(
    path: &std::path::Path,
    length: usize,
    expected: &str,
) -> Option<String> {
    let source = path.strip_prefix(env!("CARGO_MANIFEST_DIR")).ok()?;
    if !source
        .components()
        .all(|part| matches!(part, std::path::Component::Normal(_)))
    {
        return None;
    }
    let source = source
        .iter()
        .map(|part| part.to_str())
        .collect::<Option<Vec<_>>>()?
        .join("/");
    let source = source.as_str();
    if let Some(before) = unregistered_sources::file(source, length, expected) {
        return Some(before);
    }
    let (index, current) = compiled(source)?;
    let rows = rows();
    let row = &rows[index];
    let stage = if row["current_length"].as_u64() == Some(length as u64)
        && row["current_sha256"] == expected
    {
        Stage::Checkpoint
    } else if row["before_length"].as_u64() == Some(length as u64)
        && row["before_sha256"] == expected
    {
        Stage::Before
    } else {
        return None;
    };
    Some(replay(source, current, row, stage))
}
// Adapt an exact raw current input only when its consumer names this epoch.
// Already-projected inputs keep the original consumer's unchanged guards.
pub(super) fn for_expected<'a>(source: &str, expected: &str, supplied: &'a str) -> Cow<'a, str> {
    if matches!(
        (source, expected),
        (
            "src/cleanup_plan/replay/expression_facts/receiving/retained/edge_tests.rs",
            "96efd3a53927dad900d08c32b5fde9336196eff3f5a29f431e6cc9c76bc059a4"
        ) | (
            "src/cleanup_plan/replay/expression_facts/receiving/retained/exit_tests.rs",
            "e9ca6ec97a1e1497e50ef352d3e78f81abf1f71c5d81eec72c975b18d8888894"
        ) | (
            "src/cleanup_plan/replay/allocation/tests/accounting_scope.rs",
            "d4994ab83b40c8cb37eea27b5505ee37b2256fa1484ae4a9dec15c1ab4259a2d"
        )
    ) {
        return Cow::Owned(
            crate::source_reflows_merge::main_e177_final_inputs::value_direct(
                source, expected, supplied,
            ),
        );
    }
    if let Some(before) = unregistered_sources::value(source, expected, supplied) {
        return Cow::Owned(before);
    }
    let Some((index, current)) = compiled(source) else {
        return Cow::Borrowed(supplied);
    };
    if supplied != current {
        return Cow::Borrowed(supplied);
    }
    // Composition adds transport steps but never changes the sealed target.
    let sealed = sealed_rows();
    if sealed[index]["before_sha256"] != expected {
        return Cow::Borrowed(supplied);
    }
    let rows = compose_rows(sealed);
    Cow::Owned(replay(source, current, &rows[index], Stage::Before))
}
// Registered sources keep their existing complete-view acquisition route.
// These nine raw inputs have no row in that immutable source membership.
#[allow(
    dead_code,
    reason = "This closed reader also compiles in namespaces that only use exact expected-input adapters."
)]
pub(super) fn for_ci<'a>(source: &str, supplied: &'a str) -> Cow<'a, str> {
    match source {
        "src/cleanup_plan/replay/allocation/tests/accounting_scope.rs" => Cow::Owned(
            crate::source_reflows_merge::main_e177_final_inputs::value_direct(
                source,
                "d4994ab83b40c8cb37eea27b5505ee37b2256fa1484ae4a9dec15c1ab4259a2d",
                supplied,
            ),
        ),
        "src/cleanup_plan/replay/expression_facts/receiving/retained/edge_tests.rs" => Cow::Owned(
            crate::source_reflows_merge::main_e177_final_inputs::value_direct(
                source,
                "96efd3a53927dad900d08c32b5fde9336196eff3f5a29f431e6cc9c76bc059a4",
                supplied,
            ),
        ),
        "src/cleanup_plan/replay/expression_facts/receiving/retained/exit_tests.rs" => Cow::Owned(
            crate::source_reflows_merge::main_e177_final_inputs::value_direct(
                source,
                "e9ca6ec97a1e1497e50ef352d3e78f81abf1f71c5d81eec72c975b18d8888894",
                supplied,
            ),
        ),

        "src/cleanup_plan/replay/allocation.rs"
        | "src/cleanup_plan/replay/ordinary_plan_history/producer.rs"
        | "src/cleanup_plan/validate.rs" => prior(source, supplied),
        "src/hir.rs" => prior(source, supplied),
        "src/loop_calls/byte_writer/source_index.rs" => prior(source, supplied),
        "src/source_verify/declaration/functions.rs" => prior(source, supplied),
        "src/source_verify/declaration/functions/public_signature_before.rs" => {
            prior(source, supplied)
        }
        "src/source_verify/iterative/enter.rs" => prior(source, supplied),
        "src/source_verify/iterative/enter/enter_before_components.rs" => prior(source, supplied),
        // 396bdb277 changed this reviewed input after its record was sealed;
        // recover the overlay's retained whole physical view, then run the
        // unchanged record inverse.
        "src/cleanup_plan/replay/expression_facts/receiving/remaining/tests.rs" => Cow::Owned(
            crate::source_reflows_merge::main_e177_final_inputs::value_direct(
                source,
                "e6d9241f9287e8e00d5c8413623383b53b46e5efbe6da50e576dcf6bbd642db4",
                supplied,
            ),
        ),
        _ => Cow::Borrowed(supplied),
    }
}
#[test]
fn fourteen_complete_ci_input_inverses_keep_independent_git_bodies_and_refuse_stale_or_changed_source(
) {
    let cases = [
        ("src/cleanup_plan/replay.rs", include_str!("../../docs/evidence/ci-inputs-20261021/before/e688f57ac691a478b7c751ad69975d3ba447ffdc6ac8f71b018a5d438e8f3d0c.txt")),
        ("src/cleanup_plan/replay/allocation.rs", include_str!("../../docs/evidence/ci-inputs-20261021/before/0ad98be164b6f5f2340e57f769f5dc6b2bdc33eee75df00d77abe5352eed98da.txt")),
        ("src/cleanup_plan/replay/factored.rs", include_str!("../../docs/evidence/ci-inputs-20261021/before/045b2a3e7c1872ead79cfdf897f7337764d555d0c1db9c9ebb280f7e6365ca39.txt")),
        ("src/cleanup_plan/replay/factored/continuation_receiver.rs", include_str!("../../docs/evidence/ci-inputs-20261021/before/c6256e04224731110b5e1906169ec5e55139147f18433700825e18c982007794.txt")),
        ("src/cleanup_plan/replay/factored/oracle_hook.rs", include_str!("../../docs/evidence/ci-inputs-20261021/before/8cb40146286217b0816abb9f576b9d72805b3a38c0e48d5b71e51fedead76800.txt")),
        ("src/cleanup_plan/replay/ordinary_plan_history/comparison_owner.rs", include_str!("../../docs/evidence/ci-inputs-20261021/before/47bbb8f39825c8551a781ea89da0e9bf4a2257a2920ded4b44f3933dc78a8285.txt")),
        ("src/cleanup_plan/replay/ordinary_plan_history/producer.rs", include_str!("../../docs/evidence/ci-inputs-20261021/before/39b563ae65f3cfbb62f944e84ac133435106412a0f6dddd3090a82fcdc00cdc2.txt")),
        ("src/cleanup_plan/validate.rs", include_str!("../../docs/evidence/ci-inputs-20261021/before/ca6b3e750717273c50887a6aa23aa72bc2f0c6a1d93af04228b77b63b2e16545.txt")),
        ("src/hir.rs", include_str!("../../docs/evidence/ci-inputs-20261021/before/e3aaf1c870be500fa794ec24d393f8dc94fcd996990abf388222ce079f4e0b04.txt")),
        ("src/loop_calls/byte_writer/source_index.rs", include_str!("../../docs/evidence/ci-inputs-20261021/before/6b5d4943365b08b9418a95c28e1601e3240d9d43b1c9c686530f4568c515756d.txt")),
        ("src/source_verify/declaration/functions.rs", include_str!("../../docs/evidence/ci-inputs-20261021/before/9813f3255640ce6fd02167491582b4a7b6b141a0b472cf561de6e52abb25a79a.txt")),
        ("src/source_verify/declaration/functions/public_signature_before.rs", include_str!("../../docs/evidence/ci-inputs-20261021/before/05cb069082838883c82b5b638e7acdbedd1a3ffc089894528c3b5105839217f8.txt")),
        ("src/source_verify/iterative/enter.rs", include_str!("../../docs/evidence/ci-inputs-20261021/before/4d6e8b68b9de792aa588a9a6cc4815308dcb318cc1735a527b9b9da5506f7661.txt")),
        ("src/source_verify/iterative/enter/enter_before_components.rs", include_str!("../../docs/evidence/ci-inputs-20261021/before/b2ba677d2dce0ce94b974200ff62e8eb590cf39e65e1a1b1bdca99ff05394f47.txt")),
        ("src/cleanup_plan/replay/expression_facts.rs", include_str!("../../docs/evidence/legacy-live-inputs-20261021/before/053698df5f2f88f5e6fde6c2d3a0c47f7eb683cc34dca0365f4be56682da4ae5.txt")),
        ("src/prelude.rs", include_str!("../../docs/evidence/legacy-live-inputs-20261021/before/32a5461db85f2832bb788ed32efd1df82eb8f48ffe44c51c533ceb20a596b478.txt")),
        ("src/hir/validation/function_scope/lifecycle.rs", include_str!("../../docs/evidence/legacy-live-inputs-20261021/before/4359a3991e559f31cbb1ad650886ed3433270cbf17ce535169b3ff04fe64027a.txt")),
    ];
    for (source, before) in cases {
        let (_, current) = compiled(source).unwrap();
        assert_eq!(prior(source, current), before);
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(source);
        assert_eq!(
            file_expected(&path, before.len(), &digest(before)).as_deref(),
            Some(before)
        );
        assert!(file_expected(&path, before.len() + 1, &digest(before)).is_none());
        assert!(file_expected(&path, before.len(), &"0".repeat(64)).is_none());
        assert_eq!(for_expected(source, &digest(before), current), before);
        assert_eq!(for_expected(source, &"0".repeat(64), current), current);
        assert_eq!(for_expected(source, &digest(before), before), before);
        let mut changed = current.to_owned();
        let at = current.find(|ch: char| ch.is_ascii_alphabetic()).unwrap();
        changed.replace_range(at..at + 1, "!");
        assert_eq!(changed.len(), current.len());
        for hostile in [
            format!("{current}\n"),
            current[..current.len() - 1].to_owned(),
            before.to_owned(),
            changed,
        ] {
            let refusal = std::panic::catch_unwind(|| prior(source, &hostile))
                .expect_err("foreign current input must refuse");
            assert!(refusal.downcast_ref::<String>().unwrap().contains(source));
            assert!(
                matches!(for_expected(source, &digest(before), &hostile), Cow::Borrowed(text) if text == hostile)
            );
        }
    }
    assert_eq!(prior("foreign.rs", "unlisted input"), "unlisted input");
    for (source, current) in [
        (
            "src/hir/validation/function_scope/lifecycle.rs",
            include_str!("../hir/validation/function_scope/lifecycle.rs"),
        ),
        (
            "src/hir/validation/function_scope/lifecycle/completed.rs",
            include_str!("../hir/validation/function_scope/lifecycle/completed.rs"),
        ),
    ] {
        let before = lifecycle_visibility_entry(source, current).unwrap();
        assert_ne!(before, current);
        for bad in [
            format!("{current} "),
            current[..current.len() - 1].to_owned(),
            before,
        ] {
            assert!(std::panic::catch_unwind(|| lifecycle_visibility_entry(source, &bad)).is_err());
        }
    }
    assert!(lifecycle_visibility_entry("foreign.rs", "unlisted input").is_none());
    for (source, current) in [
        (
            "src/hir/validation/scope_checkpoint/marks.rs",
            include_str!("../hir/validation/scope_checkpoint/marks.rs"),
        ),
        (
            "src/cleanup_plan/replay/ordinary_plan_history/frontiers.rs",
            include_str!("../cleanup_plan/replay/ordinary_plan_history/frontiers.rs"),
        ),
        (
            "src/hir/validation/frame_reuse/tests.rs",
            include_str!("../hir/validation/frame_reuse/tests.rs"),
        ),
    ] {
        let before = batch_913_entry(source, current).unwrap();
        assert_ne!(before, current);
        for bad in [
            format!("{current} "),
            current[..current.len() - 1].to_owned(),
            before,
        ] {
            assert!(std::panic::catch_unwind(|| batch_913_entry(source, &bad)).is_err());
        }
    }
    assert!(batch_913_entry("foreign.rs", "unlisted input").is_none());
    for (source, current) in [
        (
            "src/cleanup_plan/replay/path_join/selected.rs",
            include_str!("../cleanup_plan/replay/path_join/selected.rs"),
        ),
        (
            "src/cleanup_plan/replay/path_join/selected/walk.rs",
            include_str!("../cleanup_plan/replay/path_join/selected/walk.rs"),
        ),
        (
            "src/cleanup_plan/replay/path_join/selected/queries.rs",
            include_str!("../cleanup_plan/replay/path_join/selected/queries.rs"),
        ),
        (
            "src/cleanup_plan/replay/path_join/selected/receiving.rs",
            include_str!("../cleanup_plan/replay/path_join/selected/receiving.rs"),
        ),
        (
            "src/cleanup_plan/replay/path_join/selected/tests/mod.rs",
            include_str!("../cleanup_plan/replay/path_join/selected/tests/mod.rs"),
        ),
    ] {
        let before = compact_frontier_entry(source, current).unwrap();
        assert_ne!(before, current);
        for bad in [
            format!("{current} "),
            current[..current.len() - 1].to_owned(),
            before,
        ] {
            assert!(std::panic::catch_unwind(|| compact_frontier_entry(source, &bad)).is_err());
        }
    }
    assert!(compact_frontier_entry("foreign.rs", "unlisted input").is_none());
    reader::controls();
}
// Authenticate the complete physical source before acquiring a historical
// input. Each old receiver still validates its own pinned bytes and inverse.
fn current_source_predecessor<'a>(source: &str, compiled: &'a str) -> std::borrow::Cow<'a, str> {
    const PATH: &str = "docs/evidence/ci-unregistered-inputs-20261105/current-source-inverses.json";
    const DATA: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/docs/evidence/ci-unregistered-inputs-20261105/current-source-inverses.json"
    ));
    const SHA: &str = "2338fcc5f15b32e692c36eddd5c993c2c7f68f881836f998afd8a6b4a5b2958c";
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let read = |path: &std::path::Path, len, sha| reader::read(path, len, sha, 2_097_152).unwrap();
    assert_eq!(read(&root.join(PATH), DATA.len(), SHA), DATA);
    let data: serde_json::Value = serde_json::from_str(DATA).unwrap();
    let Some(row) = data.get(source) else {
        return std::borrow::Cow::Borrowed(compiled);
    };
    use crate::source_reflows_merge::main_e177_final_inputs::declared_history_inputs as history;
    let current_sha = row["sha256"].as_str().unwrap();
    let checkpoint = history::expected_value(source, current_sha, compiled);
    if checkpoint.is_none() {
        assert_eq!(
            read(&root.join(source), compiled.len(), current_sha),
            compiled
        );
    }
    let compiled = checkpoint.as_deref().unwrap_or(compiled);
    assert_eq!(compiled.len() as u64, row["length"]);
    assert_eq!(digest(compiled), current_sha);
    let mut prior = compiled.to_owned();
    for edit in row["inverse"].as_array().unwrap().iter().rev() {
        let at = edit[0].as_u64().unwrap() as usize;
        let after = edit[1].as_str().unwrap();
        assert_eq!(&prior[at..at + after.len()], after);
        prior.replace_range(at..at + after.len(), edit[2].as_str().unwrap());
    }
    assert_eq!(prior.len() as u64, row["prior_length"]);
    let prior_sha = row["prior"].as_str().unwrap();
    assert_eq!(
        read(&root.join(format!("e/{prior_sha}")), prior.len(), prior_sha),
        prior
    );
    std::borrow::Cow::Owned(prior)
}

// This controller alone consumes the pre-profile intrinsic-dispatch source.
// The actual compiler and every other source reader keep the current iterator.
pub(super) fn intrinsic_profile_entry(
    caller: &str,
    source: &str,
    supplied: &str,
) -> Option<String> {
    const PAID: &str = "src/hir/validation/function_lookup/paid_custody.rs";
    if std::path::Path::new(caller).ends_with(PAID) {
        return paid_constructor_entry(source, supplied);
    }
    const CALLER: &str = "src/hir/validation/constructor_seed/intrinsic_tests.rs";
    if !std::path::Path::new(caller).ends_with(CALLER) {
        return None;
    }
    let compiled = match source {
        "src/list_ops.rs" => include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/list_ops.rs")),
        "src/iterator_ops.rs" => {
            include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/iterator_ops.rs"))
        }
        _ => return None,
    };
    const DATA: &str =
        include_str!("../../docs/evidence/intrinsic-profile-entry-20261022/inputs.json");
    assert_eq!(DATA.len(), 1156);
    assert_eq!(
        digest(DATA),
        "f7d25b201e0a48dd3675539096dbe998e92b1fbc0ee611fe7f7f3e73f7679a14"
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    assert_eq!(
        reader::read(
            &root.join("docs/evidence/intrinsic-profile-entry-20261022/inputs.json"),
            DATA.len(),
            &digest(DATA),
            2_097_152
        )
        .unwrap(),
        DATA
    );
    let rows: serde_json::Value = serde_json::from_str(DATA).unwrap();
    assert_eq!(rows.as_array().unwrap().len(), 2);
    let row = rows
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["source"] == source)
        .unwrap();
    assert_eq!(
        supplied, compiled,
        "complete actual intrinsic source channel"
    );
    let acquired = current_source_predecessor(source, compiled);
    let compiled = acquired.as_ref();
    assert_eq!(compiled.len() as u64, row["current_length"]);
    assert_eq!(digest(compiled), row["current_sha256"]);
    assert_eq!(
        reader::read(
            &root.join(format!("e/{}", row["current_sha256"].as_str().unwrap())),
            compiled.len(),
            row["current_sha256"].as_str().unwrap(),
            2_097_152
        )
        .unwrap(),
        compiled
    );
    let after = row["after"].as_str().unwrap();
    assert_eq!(compiled.matches(after).count(), 1);
    let previous = compiled.replacen(after, row["before"].as_str().unwrap(), 1);
    assert_eq!(previous.len() as u64, row["before_length"]);
    assert_eq!(digest(&previous), row["before_sha256"]);
    assert_eq!(
        reader::read(
            &root.join(row["archive"].as_str().unwrap()),
            previous.len(),
            row["before_sha256"].as_str().unwrap(),
            2_097_152
        )
        .unwrap(),
        previous
    );
    Some(previous)
}
#[test]
fn intrinsic_profile_entry_keeps_exact_controller_scope_and_refuses_complete_source_drift() {
    let caller = "src/hir/validation/constructor_seed/intrinsic_tests.rs";
    for (source, current) in [
        ("src/list_ops.rs", include_str!("../list_ops.rs")),
        ("src/iterator_ops.rs", include_str!("../iterator_ops.rs")),
    ] {
        let before = intrinsic_profile_entry(caller, source, current).unwrap();
        assert_ne!(before, current);
        assert!(intrinsic_profile_entry("src/another_controller.rs", source, current).is_none());
        for changed in [
            format!("{current}\n"),
            current[..current.len() - 1].to_owned(),
            before,
        ] {
            assert!(
                std::panic::catch_unwind(|| intrinsic_profile_entry(caller, source, &changed))
                    .is_err()
            );
        }
    }
    assert!(intrinsic_profile_entry(caller, "src/hir.rs", "foreign source").is_none());
}
fn paid_constructor_entry(source: &str, supplied: &str) -> Option<String> {
    if source == "src/stdin_stream_ops.rs" {
        return paid_stdin_entry(supplied);
    }
    if source != "src/hir/function_directory/caller.rs" {
        return None;
    }
    const CURRENT: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/hir/function_directory/caller.rs"
    ));
    assert_eq!(supplied, CURRENT, "complete actual paid-constructor source");
    assert_eq!(CURRENT.len(), 4600);
    assert_eq!(
        digest(CURRENT),
        "63c8121f756943b8be3cfa53a0c4862459c7af14c3ef3124b75468546a42af35"
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    assert_eq!(
        reader::read(
            &root.join(source),
            CURRENT.len(),
            &digest(CURRENT),
            2_097_152
        )
        .unwrap(),
        CURRENT
    );
    const AFTER: &str = "    #[cfg(feature = \"unstable-workflow-profiling\")]\n    let _exclusive_operation = crate::bounded_output::exclusive_debits::operation_guard(\n        crate::bounded_output::exclusive_debits::Operation::FunctionDirectory,\n    );\n";
    assert_eq!(CURRENT.matches(AFTER).count(), 1);
    let before = CURRENT.replacen(AFTER, "", 1);
    assert_eq!(before.len(), 4373);
    assert_eq!(
        digest(&before),
        "217896ad2e11c8bcbdfde236ec29a9cc1c00da142c9c18968a6015b79451127a"
    );
    assert_eq!(reader::read(&root.join("docs/evidence/paid-constructor-entry-20261022/217896ad2e11c8bcbdfde236ec29a9cc1c00da142c9c18968a6015b79451127a.txt"), before.len(), &digest(&before), 2_097_152).unwrap(), before);
    Some(before)
}
fn paid_stdin_entry(supplied: &str) -> Option<String> {
    const CURRENT: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/stdin_stream_ops.rs"
    ));
    assert_eq!(supplied, CURRENT, "complete actual paid stdin source");
    let acquired = current_source_predecessor("src/stdin_stream_ops.rs", CURRENT);
    let current = acquired.as_ref();
    assert_eq!(current.len(), 17324);
    assert_eq!(
        digest(current),
        "5c216d1345d20face39f0e07ac9554c2d659b0a171fcf0cbb33dd60684961836"
    );
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    assert_eq!(
        reader::read(
            &root.join(format!("e/{}", digest(current))),
            current.len(),
            &digest(current),
            2_097_152
        )
        .unwrap(),
        current
    );
    let mut before = current.to_owned();
    assert_eq!(before.matches(".function_refs()\n                .find_named_payload(operation.as_str(), ast_forward_signature)\n                .is_some()").count(), 1);
    before = before.replacen(".function_refs()\n                .find_named_payload(operation.as_str(), ast_forward_signature)\n                .is_some()", ".functions()\n                .iter()\n                .any(|function| function.name == *operation && ast_forward_signature(function))", 1);
    assert_eq!(before.matches("program\n        .functions()\n        .profile_iter()\n        .any(|function| function_uses(function.payload()))").count(), 1);
    before = before.replacen("program\n        .functions()\n        .profile_iter()\n        .any(|function| function_uses(function.payload()))", "program.functions().iter().any(function_uses)", 1);
    assert_eq!(before.len(), 17268);
    assert_eq!(
        digest(&before),
        "bc1e107b8756db7b323000b0d282b731db08b06b29b21ca9a3e86bb6366bef97"
    );
    assert_eq!(reader::read(&root.join("docs/evidence/paid-constructor-entry-20261022/bc1e107b8756db7b323000b0d282b731db08b06b29b21ca9a3e86bb6366bef97.txt"), before.len(), &digest(&before), 2_097_152).unwrap(), before);
    Some(before)
}
#[test]
fn paid_constructor_entries_refuse_foreign_controllers_and_changed_whole_sources() {
    let caller = "src/hir/validation/function_lookup/paid_custody.rs";
    for (source, current) in [
        (
            "src/hir/function_directory/caller.rs",
            include_str!("../hir/function_directory/caller.rs"),
        ),
        (
            "src/stdin_stream_ops.rs",
            include_str!("../stdin_stream_ops.rs"),
        ),
    ] {
        let before = intrinsic_profile_entry(caller, source, current).unwrap();
        assert_ne!(before, current);
        assert!(intrinsic_profile_entry("src/foreign.rs", source, current).is_none());
        for changed in [
            format!("{current}\n"),
            current[..current.len() - 1].to_owned(),
            before,
        ] {
            assert!(
                std::panic::catch_unwind(|| intrinsic_profile_entry(caller, source, &changed))
                    .is_err()
            );
        }
    }
    assert!(intrinsic_profile_entry(caller, "src/hir.rs", "foreign").is_none());
}

pub(super) mod formatting_preservation {
    //! Exact formatting-only inverses for ten independently retained source bodies.
    //! Both whole versions remain checked; no compiler or budget authority changes.
    use super::reader;
    use sha2::{Digest, Sha256};

    fn digest(text: &str) -> String {
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(text.as_bytes()))
        )
    }
    fn records() -> serde_json::Value {
        let text =
            include_str!("../../docs/evidence/ci-formatting-preservation-20261105/inverses.json");
        assert_eq!(text.len(), 24655);
        assert_eq!(
            digest(text),
            "eb3e544be99a0019102d48f3ce5790646c89fb3dcb56247d70a95979aa61dc96"
        );
        let rows: serde_json::Value = serde_json::from_str(text).unwrap();
        assert_eq!(rows.as_array().unwrap().len(), 10);
        rows
    }
    fn archive(row: &serde_json::Value, version: &str) -> String {
        let sha = row[format!("{version}_sha256")].as_str().unwrap();
        let length = row[format!("{version}_bytes")].as_u64().unwrap() as usize;
        reader::read(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("e/{sha}")),
            length,
            sha,
            2_097_152,
        )
        .expect("complete independent source body")
    }

    pub(crate) fn formatting_view(name: &str, supplied: &str) -> String {
        let rows = records();
        let matching: Vec<_> = rows
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["name"] == name)
            .collect();
        assert_eq!(matching.len(), 1, "closed formatting source domain");
        let row = matching[0];
        assert_eq!(supplied.len() as u64, row["current_bytes"]);
        assert_eq!(digest(supplied), row["current_sha256"]);
        assert_eq!(supplied, archive(row, "current"));
        let mut restored = supplied.to_owned();
        for edit in row["inverse"].as_array().unwrap().iter().rev() {
            let offset = edit[0].as_u64().unwrap() as usize;
            let current = edit[1].as_str().unwrap();
            assert_eq!(&restored[offset..offset + current.len()], current);
            restored.replace_range(offset..offset + current.len(), edit[2].as_str().unwrap());
        }
        assert_eq!(restored.len() as u64, row["before_bytes"]);
        assert_eq!(digest(&restored), row["before_sha256"]);
        assert_eq!(restored, archive(row, "before"));
        restored
    }

    #[test]
    fn complete_formatting_pairs_preserve_every_byte_and_refuse_foreign_inputs() {
        for row in records().as_array().unwrap() {
            let name = row["name"].as_str().unwrap();
            let current = archive(row, "current");
            assert_eq!(formatting_view(name, &current), archive(row, "before"));
            let mut changed = current.clone().into_bytes();
            changed[0] ^= 1;
            for wrong in [
                String::new(),
                current[..current.len() - 1].to_owned(),
                format!("{current}{current}"),
                String::from_utf8(changed).unwrap(),
            ] {
                assert!(std::panic::catch_unwind(|| formatting_view(name, &wrong)).is_err());
            }
        }
        assert!(std::panic::catch_unwind(|| formatting_view("foreign", "")).is_err());
    }
}

// Seven raw inputs outside the immutable canonical source membership.
// These exact requested epochs do not alter the original fourteen-entry table.
mod unregistered_sources {
    use super::*;
    const PATH: &str = "docs/evidence/ci-unregistered-inputs-20261105/inverses.json";
    const LENGTH: usize = 18810;
    const SHA: &str = "12e4d04ace3cb951ffafb24662b855bbaf204e03b08ee011ec5d2d7638801416";
    fn slot(source: &str, expected: &str) -> Option<(usize, &'static str)> {
        match (source, expected) {
            (
                "src/byte_ops.rs",
                "22e3f98ab80d320bed149c19de4ab1394f0dca7b55be3b7080f2745a50186ade",
            ) => Some((
                0,
                include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/byte_ops.rs")),
            )),
            (
                "src/hir/declaration_index.rs",
                "adc41f5edf1a8bf7a598e6020ff0f014489bb753a462a7150b4938dd47deb55a",
            ) => Some((
                1,
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/src/hir/declaration_index.rs"
                )),
            )),
            (
                "tests/useful_data/byte_slice_for_runtime/host.mjs",
                "fcd2b6d4bc7364d7d25f69fdd8e3c9598bbd2cb066f6f7c7fcfeb482452b09eb",
            ) => Some((
                2,
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/useful_data/byte_slice_for_runtime/host.mjs"
                )),
            )),
            (
                "tests/workspace/semantic_change.rs",
                "ae187171ec6d88a357fdf76b3193dd1b0ebe1f7fd62f87cb130038d2e3ebbbde",
            ) => Some((
                3,
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/workspace/semantic_change.rs"
                )),
            )),
            (
                "tests/workspace/semantic_operations.rs",
                "8506b3b498ba8dc6926b1a603248a7f714b33d457137e17dc51fc1e133dfb275",
            ) => Some((
                4,
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/workspace/semantic_operations.rs"
                )),
            )),
            (
                "tests/workspace/semantic_structural_change.rs",
                "19072f9362ad1805477e2885628211a4f117e03756f2884115f14329bfc22da1",
            ) => Some((
                5,
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/workspace/semantic_structural_change.rs"
                )),
            )),
            (
                "std/io-lines/src/lines.spx",
                "12be4b613bd80f0aa93ef65b87c3c59a09454918ceea9d3952f48735ad23fd44",
            ) => Some((
                6,
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/std/io-lines/src/lines.spx"
                )),
            )),
            (
                "src/cleanup_plan/replay/factored/canonical_shared/before_ordered.rs",
                "41c245758f90f7b53dc863b8670669c2583f3f249a1eb0242e2c26514c0ded8d",
            ) => Some((
                7,
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/src/cleanup_plan/replay/factored/canonical_shared/before_ordered.rs"
                )),
            )),
            _ => None,
        }
    }
    fn records() -> serde_json::Value {
        let text =
            include_str!("../../docs/evidence/ci-unregistered-inputs-20261105/inverses.json");
        assert_eq!(text.len(), LENGTH);
        assert_eq!(digest(text), SHA);
        let fresh = reader::read(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(PATH),
            LENGTH,
            SHA,
            2_097_152,
        )
        .unwrap();
        assert_eq!(fresh, text);
        let rows: serde_json::Value = serde_json::from_str(text).unwrap();
        assert_eq!(rows.as_array().unwrap().len(), 8);
        rows
    }
    fn restore(source: &str, compiled: &str, row: &serde_json::Value) -> String {
        assert_eq!(row["source"], source);
        let acquired = current_source_predecessor(source, compiled);
        if matches!(&acquired, std::borrow::Cow::Borrowed(_)) {
            assert_eq!(
                reader::read(
                    &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(source),
                    compiled.len(),
                    &digest(compiled),
                    2_097_152
                )
                .unwrap(),
                compiled,
                "whole current physical/compiled input"
            );
        }
        let compiled = acquired.as_ref();
        assert_eq!(compiled.len() as u64, row["current_bytes"]);
        assert_eq!(digest(compiled), row["current_sha256"]);
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let read = |path: &std::path::Path, version: &str| {
            reader::read(
                path,
                row[format!("{version}_bytes")].as_u64().unwrap() as usize,
                row[format!("{version}_sha256")].as_str().unwrap(),
                2_097_152,
            )
            .unwrap()
        };
        assert_eq!(
            read(
                &root.join(format!("e/{}", row["current_sha256"].as_str().unwrap())),
                "current"
            ),
            compiled
        );
        let mut restored = compiled.to_owned();
        for edit in row["inverse"].as_array().unwrap().iter().rev() {
            let at = edit[0].as_u64().unwrap() as usize;
            let after = edit[1].as_str().unwrap();
            assert_eq!(&restored[at..at + after.len()], after);
            restored.replace_range(at..at + after.len(), edit[2].as_str().unwrap());
        }
        assert_eq!(restored.len() as u64, row["before_bytes"]);
        assert_eq!(digest(&restored), row["before_sha256"]);
        assert_eq!(
            restored,
            read(
                &root.join(format!("e/{}", row["before_sha256"].as_str().unwrap())),
                "before"
            )
        );
        restored
    }
    pub(super) fn file(source: &str, length: usize, expected: &str) -> Option<String> {
        let (index, compiled) = slot(source, expected)?;
        let rows = records();
        let row = &rows[index];
        if row["before_bytes"].as_u64() != Some(length as u64) {
            return None;
        }
        Some(restore(source, compiled, row))
    }
    pub(super) fn value(source: &str, expected: &str, supplied: &str) -> Option<String> {
        let (index, compiled) = slot(source, expected)?;
        if supplied != compiled {
            return None;
        }
        Some(restore(source, compiled, &records()[index]))
    }
    #[test]
    fn eight_complete_raw_inputs_keep_both_versions_and_reject_foreign_tuples() {
        for row in records().as_array().unwrap() {
            let source = row["source"].as_str().unwrap();
            let expected = row["before_sha256"].as_str().unwrap();
            let length = row["before_bytes"].as_u64().unwrap() as usize;
            let (_, compiled) = slot(source, expected).unwrap();
            let before = restore(source, compiled, row);
            assert_eq!(
                file(source, length, expected).as_deref(),
                Some(before.as_str())
            );
            assert_eq!(
                value(source, expected, compiled).as_deref(),
                Some(before.as_str())
            );
            assert!(file(source, length + 1, expected).is_none());
            assert!(file(source, length, &"0".repeat(64)).is_none());
            for supplied in [
                String::new(),
                compiled[..compiled.len() - 1].to_owned(),
                format!("{compiled}{compiled}"),
                format!("X{}", &compiled[1..]),
            ] {
                assert!(value(source, expected, &supplied).is_none());
                assert!(std::panic::catch_unwind(|| restore(source, &supplied, row)).is_err());
            }
            assert!(
                value(source, expected, &before).is_none(),
                "historical inner stages retain their existing route"
            );
        }
        assert!(file("foreign.rs", 0, &"0".repeat(64)).is_none());
        reader::controls();
    }
}

#[test]
fn declared_intermediate_epochs_keep_current_authentication_and_the_complete_original_inverse() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    for row in rows().as_array().unwrap() {
        let source = row["source"].as_str().unwrap();
        let length = row["current_length"].as_u64().unwrap() as usize;
        let expected = row["current_sha256"].as_str().unwrap();
        let (_, current) = compiled(source).unwrap();
        let checkpoint = ci_checkpoint(source, expected, current);
        assert_eq!(
            file_expected(&root.join(source), length, expected).as_deref(),
            Some(checkpoint.as_str())
        );
        assert!(file_expected(&root.join(source), length + 1, expected).is_none());
        assert!(file_expected(&root.join(source), length, &"0".repeat(64)).is_none());
    }
}

#[path = "ci_inputs/successor_fronts.rs"]
mod successor_fronts;
use successor_fronts::constructor903_before;
#[allow(
    unused_imports,
    reason = "the other source-reflow fixture also compiles this reader"
)]
pub(super) use successor_fronts::{
    batch_913_entry, compact_frontier_entry, lifecycle_visibility_entry, next_custody_before,
};

#[allow(
    dead_code,
    reason = "the historical Wasm fixture compiles this reader without the current composer test"
)]
pub(crate) fn base_v2_composer_source() -> String {
    next_custody_before(
        "v12-root",
        "src/source_reflows_merge/main_e177_overlay_v2.rs",
        include_str!("../source_reflows_merge/main_e177_overlay_v2.rs"),
    )
}
