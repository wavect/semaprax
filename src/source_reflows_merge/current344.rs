// Exact direct-reader bridges discovered by the current344 owning run.
// No compiler, budget, source authority, or executable qualification is granted.
use sha2::{Digest, Sha256};

const DATA: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/docs/evidence/current344-input-composition-20261016/bridges.json"
));
const DATA_LENGTH: usize = 230623;
const DATA_SHA256: [u8; 32] = [
    82, 230, 195, 37, 70, 229, 47, 60, 175, 27, 76, 223, 170, 76, 12, 252, 162, 136, 44, 204, 57,
    205, 121, 60, 185, 202, 42, 194, 202, 52, 247, 141,
];

fn assert_digest(source: &str, expected: &serde_json::Value) {
    let expected = expected.as_str().expect("fixed whole-source SHA256");
    assert_eq!(expected.len(), 64);
    let bytes: Vec<u8> = (0..64)
        .step_by(2)
        .map(|index| u8::from_str_radix(&expected[index..index + 2], 16).unwrap())
        .collect();
    assert_eq!(Sha256::digest(source.as_bytes()).as_slice(), bytes);
}

// Restore the whole identity owner from before the warm as_str accounting
// constant was appended. Both pieces are independently bound, and the
// compiled input must still equal the physical source.
pub(crate) fn ids_before_warm_as_str(current: &str) -> &str {
    const BEFORE: &str =
        include_str!("../../e/1eceacba63ce7ce7cbeb99ebe1ecfa05b3bdc25b679c6f74fadaa0b5b3a0284e");
    assert_eq!(current, include_str!("../hir/ids.rs"));
    let physical = std::fs::read_to_string(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/hir/ids.rs"),
    )
    .unwrap();
    assert_eq!(physical, current);
    let warm_source = super::main_e177_final_inputs::declared_history_inputs::expected_value(
        "src/hir/ids.rs",
        "d120d95fdd465df30b0a47f5b6556d6c6cd4604893dd0c2ba9030dd24b107e1d",
        current,
    )
    .expect("authenticate the complete identity source before restoring the warm invoice");
    let (prior, appended) = warm_source.split_at(BEFORE.len());
    assert_eq!(
        format!(
            "{:x}",
            crate::digest_hex::LowerHex(Sha256::digest(appended.as_bytes()))
        ),
        "21ad61b58e1ffe670fe243b4f298a3b44af21b9f59f5d3705bc93cdd2f94a4da"
    );
    assert_eq!(prior, BEFORE);
    BEFORE
}

pub(crate) fn project(source: &str, current: &str) -> String {
    let outer = super::final_ready_inputs::current344_input(source, current);
    let current = outer.as_str();
    // Authenticate the full live profiling fixture before its unchanged old reader.
    let restored;
    let current = if source == "tests/native/string_settlement/codec_allocation/string_vectors.rs" {
        assert_eq!(
            current,
            include_str!("../../tests/native/string_settlement/codec_allocation/string_vectors.rs")
        );
        assert_eq!(
            current,
            std::fs::read_to_string(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(source))
                .unwrap()
        );
        // The authored length comparison now uses the actual i64 result.
        // Keep the complete pre-fix input for the unchanged historical reader.
        let checkpoint = super::main_e177_final_inputs::declared_history_inputs::expected_value(
            source,
            "d9bc839d8ac046551361cde60039525ff9bbc0e70080769dd5f7f3403e809fed",
            current,
        )
        .expect("authenticate the complete String-vector fixture before profiling reports changed");
        let current = checkpoint.as_str();
        assert_digest(
            current,
            &serde_json::Value::String(
                "d9bc839d8ac046551361cde60039525ff9bbc0e70080769dd5f7f3403e809fed".into(),
            ),
        );
        let typed_before = current.replacen(
            "str_len_bytes(first)==4 && str_len_bytes(last)==2",
            "str_len_bytes(first)==4usize && str_len_bytes(last)==2usize",
            1,
        );
        assert_eq!(
            typed_before,
            include_str!(
                "../../e/660fffb5b73ff401f8d4b96ae735653c05a8623a5d6df1a28452bf09b673ac01"
            )
        );
        let current = typed_before.as_str();
        assert_eq!(
            format!(
                "{:x}",
                crate::digest_hex::LowerHex(Sha256::digest(current.as_bytes()))
            ),
            "660fffb5b73ff401f8d4b96ae735653c05a8623a5d6df1a28452bf09b673ac01"
        );
        let edits: Vec<(usize, String, String)> = serde_json::from_str(include_str!(
            "../../docs/evidence/current344-ci-20261021/string-vectors-inverse.json"
        ))
        .unwrap();
        let mut original = current.to_owned();
        for (at, after, before) in edits.into_iter().rev() {
            assert_eq!(&original[at..at + after.len()], after);
            original.replace_range(at..at + after.len(), &before);
        }
        restored = original;
        restored.as_str()
    } else {
        current
    };
    // Bind every complete raw input before the original historical bridge.
    let stage = match source {
        "src/cleanup_plan.rs" => Some(("144f255bb216245a2ef49c197b60659e2b725c45c0ca05209ebe16feb3e34920", include_str!("../../docs/evidence/ci-d6f-followups-20261019/whole/0e19e80ed9cc80eafe015ff4e11688d6aa24b80755e6afbe1ed727f5d2a63621.txt"))),
        "src/hir/ids.rs" => Some(("5e56cda454fa3f14f61e2db5f410eea13ac7795d0887e680348eefdc64e80e64", include_str!("../../docs/evidence/ci-d6f-followups-20261019/whole/186e98de002cd77f1e546a34423a6ca4792d8fbedc8ff7decc8d8a6a3e03b306.txt"))),
        "tests/native/string_settlement/codec_allocation/string_vectors.rs" => Some(("8fc18b5920eb5f4a5c5d43c886f327b32e6f0ead6570d1640e43db0e5f0cfddb", include_str!("../../docs/evidence/ci-d6f-followups-20261019/whole/8fc18b5920eb5f4a5c5d43c886f327b32e6f0ead6570d1640e43db0e5f0cfddb.txt"))),
        "src/cleanup_plan/replay/factored/borrowed_canonical/dictionary/keys.rs" => Some(("01b3e408874930f2aad015d20cf8317fc1507183f92aae740d11985b99d223e1", include_str!("../../docs/evidence/ci-d6f-followups-20261019/whole/01b3e408874930f2aad015d20cf8317fc1507183f92aae740d11985b99d223e1.txt"))),
        "src/hir/function_value/funded.rs" => Some(("633299f2369b23030fddc8feaae09a97da2622bc831f9f766d52b618baea2019", include_str!("../../docs/evidence/ci-d6f-followups-20261019/whole/633299f2369b23030fddc8feaae09a97da2622bc831f9f766d52b618baea2019.txt"))),
        "tests/native/string_settlement/codec_allocation.rs" => Some(("82b7368428178f592d1de52dd17b175b75b5dfd7ca1543dca9bacbdcb5dc7200", include_str!("../../docs/evidence/ci-d6f-followups-20261019/whole/82b7368428178f592d1de52dd17b175b75b5dfd7ca1543dca9bacbdcb5dc7200.txt"))),
        "src/cleanup_plan/replay/sequence_prefix/main24/before_wrapper_tests.rs" => Some(("dbe4a9b878c0fa842f803b4ed8d2bc6e3849c72def30608fa1dd6c76a111b4f8", include_str!("../../docs/evidence/ci-d6f-followups-20261019/whole/dbe4a9b878c0fa842f803b4ed8d2bc6e3849c72def30608fa1dd6c76a111b4f8.txt"))),
        "src/cleanup_plan/replay/sequence_prefix/main_c11/before_wrapper_tests.rs" => Some(("dbe4a9b878c0fa842f803b4ed8d2bc6e3849c72def30608fa1dd6c76a111b4f8", include_str!("../../docs/evidence/ci-d6f-followups-20261019/whole/dbe4a9b878c0fa842f803b4ed8d2bc6e3849c72def30608fa1dd6c76a111b4f8.txt"))),
        _ => None,
    };
    let current = if let Some((sha256, before)) = stage {
        let current = if source == "src/hir/ids.rs" {
            ids_before_warm_as_str(current)
                .strip_suffix("\n#[cfg(test)]\nmod lowering_identity_tests;\n")
                .unwrap()
        } else {
            current
        };
        let current = if source == "tests/native/string_settlement/codec_allocation.rs" {
            // The native fault-probe additions are outside the closed overlay.
            // Authenticate this complete physical owner and restore its predecessor.
            super::main_e177_final_inputs::declared_history_inputs::expected_value(
                source, sha256, current,
            )
            .expect("authenticate the complete codec allocation fixture before the fault-probe additions")
        } else {
            crate::source_reflows_merge::main_e177_final_inputs::value_direct(
                source, sha256, current,
            )
        };
        assert_eq!(
            format!(
                "{:x}",
                crate::digest_hex::LowerHex(Sha256::digest(current.as_bytes()))
            ),
            sha256,
            "complete current344 raw input: {source}"
        );
        before
    } else {
        current
    };
    assert_eq!(DATA.len(), DATA_LENGTH, "fixed bridge metadata length");
    assert_eq!(
        <[u8; 32]>::from(Sha256::digest(DATA.as_bytes())),
        DATA_SHA256
    );
    let rows: serde_json::Value = serde_json::from_str(DATA).unwrap();
    let rows = rows.as_array().unwrap();
    let matching: Vec<_> = rows.iter().filter(|row| row["source"] == source).collect();
    assert!(matching.len() <= 1, "unique direct-reader bridge");
    let Some(row) = matching.first() else {
        return current.to_owned();
    };
    assert_digest(current, &row["current_sha256"]);
    let mut previous = current.to_owned();
    for edit in row["edits"].as_array().unwrap() {
        let new = edit["new"].as_str().unwrap();
        assert!(!new.is_empty(), "nonempty exact preimage");
        assert_eq!(
            previous.matches(new).count(),
            1,
            "complete unique bridge preimage"
        );
        previous = previous.replacen(new, edit["old"].as_str().unwrap(), 1);
    }
    assert_digest(&previous, &row["original_sha256"]);
    previous
}

#[cfg(test)]
pub(crate) fn refuses_drift(source: &str, current: &str) {
    let mut changed = current.to_owned();
    changed.push(' ');
    assert!(std::panic::catch_unwind(|| project(source, &changed)).is_err());
    assert!(std::panic::catch_unwind(|| project(source, "")).is_err());
    let previous = project(source, current);
    assert_ne!(previous, current);
    assert!(std::panic::catch_unwind(|| project(source, &previous)).is_err());
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn complete_direct_reader_preimages_refuse_stale_truncated_and_historical_inputs() {
        super::super::final_ready_inputs::controls();
        let sources = [
            (
                "src/cleanup_plan.rs",
                include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/cleanup_plan.rs")),
            ),
            (
                "src/hir/ids.rs",
                include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/hir/ids.rs")),
            ),
            (
                "tests/native/string_settlement/codec_allocation/string_vectors.rs",
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/native/string_settlement/codec_allocation/string_vectors.rs"
                )),
            ),
            (
                "src/cleanup_plan/replay/factored/borrowed_canonical/dictionary/keys.rs",
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/src/cleanup_plan/replay/factored/borrowed_canonical/dictionary/keys.rs"
                )),
            ),
            (
                "src/hir/function_value/funded.rs",
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/src/hir/function_value/funded.rs"
                )),
            ),
            (
                "tests/native/string_settlement/codec_allocation.rs",
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/tests/native/string_settlement/codec_allocation.rs"
                )),
            ),
            (
                "src/cleanup_plan/replay/sequence_prefix/main24/before_wrapper_tests.rs",
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/src/cleanup_plan/replay/sequence_prefix/main24/before_wrapper_tests.rs"
                )),
            ),
            (
                "src/cleanup_plan/replay/factored/canonical_shared.rs",
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/src/cleanup_plan/replay/factored/canonical_shared.rs"
                )),
            ),
            (
                "src/cleanup_plan/replay/sequence_prefix/main_c11/before_wrapper_tests.rs",
                include_str!(concat!(
                    env!("CARGO_MANIFEST_DIR"),
                    "/src/cleanup_plan/replay/sequence_prefix/main_c11/before_wrapper_tests.rs"
                )),
            ),
        ];
        for (source, current) in sources {
            refuses_drift(source, current);
        }
        assert_eq!(project("unlisted", "unchanged"), "unchanged");
    }
}

// Historical sequence-minimum ownership checks predate Clippy's equivalent
// collapsed condition. Authenticate the entire actual function before undoing
// the reviewed finite shapes; no other code or assertion is normalized.
pub(crate) fn sequence_minimum_input(current: &str) -> String {
    let bound = super::opt858_sequence_input::sequence(current);
    let current = bound.as_str();
    const DATA: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/docs/evidence/sequence-minimum-clippy-input-20261016/input.json"
    ));
    assert_eq!(DATA.len(), 1435);
    assert_eq!(
        <[u8; 32]>::from(Sha256::digest(DATA.as_bytes())),
        [
            184, 172, 143, 215, 75, 49, 164, 137, 21, 16, 110, 92, 235, 212, 12, 153, 16, 216, 108,
            147, 30, 30, 205, 242, 148, 65, 59, 136, 247, 217, 13, 112
        ]
    );
    let row: serde_json::Value = serde_json::from_str(DATA).unwrap();
    assert_digest(current, &row["current_sha256"]);
    let mut historical = current.to_owned();
    for edit in row["edits"].as_array().unwrap() {
        let new = edit["new"].as_str().unwrap();
        assert_eq!(historical.matches(new).count(), 1);
        historical = historical.replacen(new, edit["old"].as_str().unwrap(), 1);
    }
    assert_digest(&historical, &row["original_sha256"]);
    historical
}

#[cfg(test)]
mod sequence_minimum_input_tests {
    use super::*;
    #[test]
    fn exact_complete_sequence_input_refuses_drift_and_historical_bytes() {
        let root = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/cleanup_plan/replay.rs"
        ));
        let current = format!(
            "fn sequence_skeleton_paths({}",
            root.split_once("fn sequence_skeleton_paths(")
                .unwrap()
                .1
                .split_once("\nuse path_summary::has_active_paths;")
                .unwrap()
                .0
        );
        let historical = sequence_minimum_input(&current);
        assert_ne!(historical, current);
        for wrong in [String::new(), format!("{current} "), historical] {
            assert!(std::panic::catch_unwind(|| sequence_minimum_input(&wrong)).is_err());
        }
    }
}

// Keep the original push-order source predicate on the real current owner as
// well as the independent historical Main44 namespace fixture.
#[cfg(test)]
mod live_push_source_tests {
    #[test]
    fn actual_skeleton_pushes_keep_work_before_materialization_and_growth() {
        let work = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/cleanup_plan/replay/skeleton_work.rs"
        ));
        let original_push = "        self.charge(1, phase)?;\n        note_skeleton_materialization();\n        self.budget.reserve_vec(self.function, paths, 1, phase)?;\n        paths.push(path);";
        assert_eq!(work.matches(original_push).count(), 2);
    }
}
