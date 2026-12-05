//! Complete Windows Change receipts from CI job 136483939068.
//! The evidence body also matches the digest held by both published receipts.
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
        windows: "sha256:0780af5690e2abeb3d8be736a3cc76c32657a4f6c481783e85afa885111e4762",
        predecessor: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/change/portable/semaprax.workspace-semantic-change-preview.v1.json")),
        captured: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-windows-20261205/change/preview.json")),
    },
    Wire {
        portable: "sha256:0b26819baad36c2df5b437906fd5221c77bdcb902bdda434800d13e322574a7b",
        windows: "sha256:471fe7dd9c7ddd470483e66ae7b365da7d40ce13a7e3b24794969e7a9750b61d",
        predecessor: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/change/portable/semaprax.workspace-semantic-change-evidence.v1.json")),
        captured: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-windows-20261205/change/evidence.json")),
    },
    Wire {
        portable: "sha256:d0c18e42c83027d031e4c92903ac27430b5aeb114814e21800b005e4982e616c",
        windows: "sha256:07dd1b7dc4f60bd9bc96e7ef0c28111053385900deb010e045fc30456e638c97",
        predecessor: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/change/portable/semaprax.workspace-semantic-change-evidence-verification.v1.json")),
        captured: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-windows-20261205/change/verification.json")),
    },
    Wire {
        portable: "sha256:89fcd7d1c868cd3e5f07fb3e7486c9ee17247ef03ac7a2004a29bb4491d5e544",
        windows: "sha256:e1be6a5fb76e39c5a3b35c51a19c87bff09208274d79436863a505babb9802f0",
        predecessor: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/change/portable/semaprax.workspace-semantic-change-evidence-application.v1.json")),
        captured: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-windows-20261205/change/application.json")),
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
