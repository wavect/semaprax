//! Physical evidence authored for the real v10 length-header provider.
//! Allocation observation is confined to a separately compiled C fixture;
//! ordinary emit_c and a successful opaque-context close are not substitutes.

use crate::physical;
use std::fs;

use semaprax::project::{
    derive_public_api_descriptor, replay_public_api_descriptor, PublicApiSubject,
    PUBLIC_OWNED_UTF8_PROJECT_SCHEMA,
};

const SOURCE: &str = include_str!("../native_owned_utf8_settlement_v1/source.spx");
const FACT: &str = "sha256:1111111111111111111111111111111111111111111111111111111111111111";
const SELECTED: &[&str] = &[
    "s.before",
    "s.body",
    "s.branch",
    "s.callee",
    "s.clone",
    "s.condition",
    "s.empty",
    "s.late",
    "s.local",
    "s.mixed",
    "s.nested",
    "s.pressure",
    "s.text",
];

fn provider() -> String {
    let program =
        semaprax::hir::resolve(&semaprax::check(SOURCE, "native-string-settlement.spx").unwrap())
            .unwrap();
    let selected = SELECTED
        .iter()
        .map(|id| (*id).to_owned())
        .collect::<Vec<_>>();
    let subject = PublicApiSubject {
        project_schema: PUBLIC_OWNED_UTF8_PROJECT_SCHEMA,
        project_revision: FACT,
        workspace_revision: FACT,
        project_graph_digest: FACT,
    };
    let descriptor = derive_public_api_descriptor(&program, &selected, subject).unwrap();
    let bytes = descriptor.canonical_bytes();
    let digest = descriptor.digest();
    assert_eq!(
        replay_public_api_descriptor(&program, &selected, subject, &bytes, &digest).unwrap(),
        descriptor
    );
    for rejected in [
        "private.clone",
        "private.match",
        "private.post",
        "private.intrinsic",
        "private.equality",
        "private.loop-condition",
        "private.loop-body",
    ] {
        assert_eq!(
            derive_public_api_descriptor(&program, &[rejected.to_owned()], subject)
                .unwrap_err()
                .code,
            "SPX-J113"
        );
    }
    let emit = || {
        semaprax::codegen::emit_project_v10_native_owned_utf8_provider(
            &program, &selected, subject, &bytes, &digest,
        )
        .unwrap()
    };
    let artifact = emit();
    assert_eq!(artifact, emit());
    assert_eq!(artifact.descriptor(), bytes);
    assert_eq!(artifact.descriptor_digest(), digest);
    assert!(artifact.source().contains("struct spx_string_v10"));
    assert!(artifact.source().contains("spx_string_length_v10(result)"));
    artifact.source().to_owned()
}

fn run(sanitized: bool) {
    let provider = provider();
    let root = physical::reserve("native-string-settlement");
    let source = root.join("probe.c");
    let mut private_symbols = String::new();
    for (name, id) in [
        ("CLONE", "private.clone"),
        ("MATCH", "private.match"),
        ("POST", "private.post"),
        ("INTRINSIC", "private.intrinsic"),
        ("EQUALITY", "private.equality"),
        ("LOOP_CONDITION", "private.loop-condition"),
        ("LOOP_BODY", "private.loop-body"),
    ] {
        let hex = id
            .bytes()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        private_symbols.push_str(&format!("#define FIXTURE_PRIVATE_{name} spx_decl_{hex}\n"));
    }
    fs::write(
        &source,
        format!(
            "{}\n{}\n{provider}\n{private_symbols}\n{}",
            include_str!("../support/native_fixture_stdio.c"),
            include_str!("../native_owned_utf8_settlement_v1/allocations.c"),
            include_str!("../native_owned_utf8_settlement_v1/probe.c"),
        ),
    )
    .unwrap();
    physical::run(
        &root,
        "probe",
        sanitized,
        &[],
        b"native-owned-utf8-settled\n",
    );
    physical::remove_probes(&root, &["probe"]);
}

#[test]
fn real_v10_provider_settles_every_initialized_string_at_o0_and_o2() {
    run(false);
}

#[test]
#[ignore = "requires explicitly provisioned Clang ASan/UBSan runtime"]
fn provisioned_native_string_provider_asan_ubsan() {
    run(true);
}
