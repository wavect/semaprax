//! x86_64 Change wires. The evidence is reconstructed from the six references
//! in the verification receipt and checked against both receipt digests.
use crate::pin_capture::sha;
use serde_json::Value;

struct Wire {
    portable: &'static str,
    windows: &'static str,
    predecessor: &'static str,
    captured: &'static str,
}

const WIRES: [Wire; 4] = [
    Wire {
        portable: "sha256:11649876fb92a9fbb67bdfe08818c5bb020af8f015efea4b86c1458878f255c0",
        windows: "sha256:553e36649d3174db741ab015acfa821334fd85cef5b8635a5e47bff72e90fb79",
        predecessor: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/change/portable/semaprax.workspace-semantic-change-preview.v1.json")),
        captured: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-x86-20261228/change/preview.json")),
    },
    Wire {
        portable: "sha256:0b26819baad36c2df5b437906fd5221c77bdcb902bdda434800d13e322574a7b",
        windows: "sha256:e5490b161ec686a6e79af29a1d276d3666555a1b4fb888483f1b81c80e21f372",
        predecessor: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/change/portable/semaprax.workspace-semantic-change-evidence.v1.json")),
        captured: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-x86-20261228/change/evidence.json")),
    },
    Wire {
        portable: "sha256:d0c18e42c83027d031e4c92903ac27430b5aeb114814e21800b005e4982e616c",
        windows: "sha256:5cf5eb79d679db9d96f37632b9be523c1945db2324a20e6fcb2bbc3a1c92d8c8",
        predecessor: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/change/portable/semaprax.workspace-semantic-change-evidence-verification.v1.json")),
        captured: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-x86-20261228/change/verification.json")),
    },
    Wire {
        portable: "sha256:89fcd7d1c868cd3e5f07fb3e7486c9ee17247ef03ac7a2004a29bb4491d5e544",
        windows: "sha256:d43725bf1fed8510722512d6eb32f10d171010e749f9c2dc7c755534390abe7c",
        predecessor: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/change/portable/semaprax.workspace-semantic-change-evidence-application.v1.json")),
        captured: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-x86-20261228/change/application.json")),
    },
];

pub(super) fn pin(portable: &str) -> &'static str {
    let wire = WIRES
        .iter()
        .find(|wire| wire.portable == portable)
        .expect("the Windows Change fixture has an exact whole-wire witness");
    assert_eq!(sha(wire.predecessor.as_bytes()), wire.portable);
    assert_eq!(sha(wire.captured.as_bytes()), wire.windows);
    let old: Value = serde_json::from_str(wire.predecessor).unwrap();
    let current: Value = serde_json::from_str(wire.captured).unwrap();
    let mut restored = wire.captured.to_owned();
    for field in [
        "base_workspace_graph",
        "candidate_workspace_graph",
        "change_preview",
        "context",
        "impact",
        "review",
        "workspace_change_evidence",
    ] {
        if let Some(current) = current[field]["digest"].as_str() {
            let old = old[field]["digest"].as_str().unwrap();
            assert_eq!(restored.matches(current).count(), 1);
            restored = restored.replacen(current, old, 1);
        }
    }
    assert_eq!(restored, wire.predecessor, "all non-reference bytes");
    wire.windows
}

#[test]
fn every_windows_change_pin_authenticates_both_complete_wires() {
    for wire in &WIRES {
        assert_eq!(pin(wire.portable), wire.windows);
    }
    let evidence = WIRES[1].captured;
    let digest = sha([
        b"semaprax.workspace-semantic-change-evidence.artifact-digest.v1\0".as_slice(),
        evidence.as_bytes(),
    ]
    .concat()
    .as_slice());
    for wire in &WIRES[2..] {
        let json: Value = serde_json::from_str(wire.captured).unwrap();
        assert_eq!(json["workspace_change_evidence"]["digest"], digest);
    }
}
