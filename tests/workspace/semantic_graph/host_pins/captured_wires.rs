// Ubuntu x86_64 GNU and Windows x86_64 produced identical public graph wires.
pub(super) const X86_64_CAPTURE_ACTIVE: bool = cfg!(all(
    target_arch = "x86_64",
    any(
        all(target_os = "linux", target_env = "gnu"),
        target_os = "windows"
    )
));
pub(super) const MACOS_ACTIVE: bool = cfg!(all(target_os = "macos", target_arch = "aarch64"));

struct Wire {
    name: &'static str,
    current: &'static str,
    previous: &'static str,
    sha256: &'static str,
}

const LINUX_GNU_WIRES: [Wire; 9] = [
    Wire {
        name: "public-graph.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-x86-20261228/graph/public-graph.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261104/public-graph-portable.json"),
        sha256: "sha256:e5a0c9d0258c27ffc1958510822c93ae1b976431a21778203e208cf35822a12a",
    },
    Wire {
        name: "context.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-x86-20261228/graph/context.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261104/context-portable.json"),
        sha256: "sha256:f0619d5c765b1616668e189ac9c7064a077d7b034c286415314ffd1489b2d1ed",
    },
    Wire {
        name: "forward.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-x86-20261228/graph/forward.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261104/forward-portable.json"),
        sha256: "sha256:6262b0b63cacdc8580c4ff828001801e32cc705684cdfd706b3d2e55afda69a2",
    },
    Wire {
        name: "capability-context.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-x86-20261228/graph/capability-context.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261104/capability-context-portable.json"),
        sha256: "sha256:ce23a1a4aa1c146399d9a554d4cc61d39a00d2bb28da868eb30aa8b269fae79f",
    },
    Wire {
        name: "type-context.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-x86-20261228/graph/type-context.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261104/type-context-portable.json"),
        sha256: "sha256:05405349da5e1836f25e3043f75d74bef4b82f00913c2d5059c00e507a749f84",
    },
    Wire {
        name: "impact.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-x86-20261228/graph/impact.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261104/impact-portable.json"),
        sha256: "sha256:bd0ba7ebd540c69eb46d0798c646cf13f1379ef0558b90baed419cb4fb5389ae",
    },
    Wire {
        name: "custom-impact.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-x86-20261228/graph/custom-impact.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261104/custom-impact-portable.json"),
        sha256: "sha256:32a042bcb3edb45c63f3d4c377daf42b9776c689e2509e95b5fffd63f4e47051",
    },
    Wire {
        name: "review.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-x86-20261228/graph/review.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261104/review-portable.json"),
        sha256: "sha256:af25ca3f7bcc0714f462943dcfcfa79ba5746748a9f1bafe96f054570a3b9443",
    },
    Wire {
        name: "capability-review.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-x86-20261228/graph/capability-review.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261104/capability-review-portable.json"),
        sha256: "sha256:82849ef3e72c4737c0c3eab92b89309032ab6780862b3acedbb1b5d9daef8a48",
    },
];

const MACOS_WIRES: [Wire; 9] = [
    Wire {
        name: "public-graph.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-macos-20261229/graph/public-graph.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261117/macos/previous/public-graph.json"),
        sha256: "sha256:a36bf8739222afa459ee18baaf28f420a7931d85327ac1ae2f7ef57e575f4faf",
    },
    Wire {
        name: "context.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-macos-20261229/graph/context.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261117/macos/previous/context.json"),
        sha256: "sha256:e94ec61878d9dd0a59c2e62e8e685a3194e3ff288ef8b738b30aac39e5d4d009",
    },
    Wire {
        name: "forward.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-macos-20261229/graph/forward.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261117/macos/previous/forward.json"),
        sha256: "sha256:e66d3dd143f8cd4bee4017f5461b28d98b5384b685fa7fc56b0e9af792143108",
    },
    Wire {
        name: "capability-context.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-macos-20261229/graph/capability-context.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261117/macos/previous/capability-context.json"),
        sha256: "sha256:db028509a8b77503638e93a3e5c4cba6a53ea414e1f2a61f0d0c02bc8f9b0f1e",
    },
    Wire {
        name: "type-context.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-macos-20261229/graph/type-context.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261117/macos/previous/type-context.json"),
        sha256: "sha256:21cfb87219aade2072a434284412ef51de439f11863551c95a89b9fa48de23c8",
    },
    Wire {
        name: "impact.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-macos-20261229/graph/impact.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261117/macos/previous/impact.json"),
        sha256: "sha256:8fca8fec29a065010d138f260c7be5c40365be6f97d29c2ab36ec01edacc36ca",
    },
    Wire {
        name: "custom-impact.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-macos-20261229/graph/custom-impact.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261117/macos/previous/custom-impact.json"),
        sha256: "sha256:2e8820c642eef90a142c3d95f6f8de683b1924eace0c8f5e0f06a75efa5da020",
    },
    Wire {
        name: "review.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-macos-20261229/graph/review.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261117/macos/previous/review.json"),
        sha256: "sha256:824b5efd59731a9352177c4d989203c7aa806ba27255998287caaa2b8ad7e372",
    },
    Wire {
        name: "capability-review.json",
        current: include_str!("../../../../docs/evidence/reporting-wire-macos-20261229/graph/capability-review.json"),
        previous: include_str!("../../../../docs/evidence/public-wire-accounting-20261117/macos/previous/capability-review.json"),
        sha256: "sha256:995d63c844daacf3cd7067fb53f369cfc5daae503f5508e78020a47b74314100",
    },
];

pub(super) struct WireBank {
    wires: &'static [Wire; 9],
    proof: &'static str,
    schema: &'static str,
    pub(super) builder_bytes: usize,
    previous_builder_bytes: u64,
}

pub(super) const LINUX_GNU: WireBank = WireBank {
    wires: &LINUX_GNU_WIRES,
    proof: include_str!("../../../../docs/evidence/reporting-wire-x86-20261228/graph/proof.json"),
    schema: "semaprax.github-workspace-graph-wire-capture.v1",
    builder_bytes: 768_135,
    previous_builder_bytes: 732_542,
};

pub(super) const MACOS: WireBank = WireBank {
    wires: &MACOS_WIRES,
    proof: include_str!("../../../../docs/evidence/reporting-wire-macos-20261229/graph/proof.json"),
    schema: "semaprax.local-workspace-graph-wire-capture.v1",
    builder_bytes: 768_279,
    previous_builder_bytes: 1_466_420,
};

impl WireBank {
    pub(super) fn current_pin(&self, index: usize, previous_pin: &str) -> &'static str {
        let wire = &self.wires[index];
        assert_eq!(
            super::document_digest(wire.previous.as_bytes()),
            previous_pin
        );
        wire.sha256
    }

    pub(super) fn assert_history(&self, name: &str, bytes: &[u8]) -> &'static str {
        let (index, wire) = self
            .wires
            .iter()
            .enumerate()
            .find(|(_, wire)| wire.name == name)
            .expect("closed set of nine captured workspace fixtures");
        let proof: serde_json::Value = serde_json::from_str(self.proof).unwrap();
        assert_eq!(proof["schema"], self.schema);
        let rows = proof["rows"].as_array().unwrap();
        assert_eq!(rows.len(), self.wires.len());
        let row = &rows[index];
        assert_eq!(row["name"], name);
        assert_eq!(
            usize::try_from(row["bytes"].as_u64().unwrap()).unwrap(),
            bytes.len()
        );
        assert_eq!(row["current_sha256"], wire.sha256);
        assert_eq!(super::document_digest(bytes), wire.sha256);
        assert!(bytes.len() <= 64 * 1024);
        assert!(
            bytes == wire.current.as_bytes(),
            "complete current host wire for {name}"
        );

        let restored = replay_edits(
            std::str::from_utf8(bytes).unwrap().to_owned(),
            row["inverse"].as_array().unwrap(),
        );
        assert_eq!(
            restored, wire.previous,
            "complete historical host wire for {name}"
        );
        assert_eq!(
            super::document_digest(restored.as_bytes()),
            row["previous_sha256"].as_str().unwrap()
        );
        wire.previous
    }
}

fn replay_edits(mut wire: String, edits: &[serde_json::Value]) -> String {
    let mut end = wire.len();
    assert!(!edits.is_empty() && edits.len() <= 512);
    for edit in edits.iter().rev() {
        let start = usize::try_from(edit[0].as_u64().unwrap()).unwrap();
        let stop = usize::try_from(edit[1].as_u64().unwrap()).unwrap();
        let after = edit[2].as_str().unwrap();
        let before = edit[3].as_str().unwrap();
        assert!(start <= stop && stop <= end);
        assert_eq!(wire.get(start..stop), Some(after));
        wire.replace_range(start..stop, before);
        assert!(wire.len() <= 64 * 1024);
        end = start;
    }
    wire
}

// The original byte inverse ends before the independently verified November
// accounting update. Execute that complete transition as a separate step.
pub(super) fn join_macos_accounting(index: usize, name: &str, previous: String) -> String {
    const JOIN: &str = include_str!(
        "../../../../docs/evidence/public-wire-accounting-20261117/macos/historical-accounting-join.json"
    );
    const MEASURED: [&str; 9] = [
        include_str!("../../../../docs/evidence/public-wire-accounting-20261104/public-graph-macos.json"),
        include_str!("../../../../docs/evidence/public-wire-accounting-20261104/context-macos.json"),
        include_str!("../../../../docs/evidence/public-wire-accounting-20261104/forward-macos.json"),
        include_str!("../../../../docs/evidence/public-wire-accounting-20261104/capability-context-macos.json"),
        include_str!("../../../../docs/evidence/public-wire-accounting-20261104/type-context-macos.json"),
        include_str!("../../../../docs/evidence/public-wire-accounting-20261104/impact-macos.json"),
        include_str!("../../../../docs/evidence/public-wire-accounting-20261104/custom-impact-macos.json"),
        include_str!("../../../../docs/evidence/public-wire-accounting-20261104/review-macos.json"),
        include_str!("../../../../docs/evidence/public-wire-accounting-20261104/capability-review-macos.json"),
    ];
    let proof: serde_json::Value = serde_json::from_str(JOIN).unwrap();
    let rows = proof.as_array().unwrap();
    assert_eq!(rows.len(), MEASURED.len());
    let row = &rows[index];
    assert_eq!(row["name"], name);
    assert_eq!(
        super::document_digest(previous.as_bytes()),
        row["restored_sha256"].as_str().unwrap()
    );
    let measured = replay_edits(previous, row["inverse"].as_array().unwrap());
    assert_eq!(measured, MEASURED[index]);
    assert_eq!(
        super::document_digest(measured.as_bytes()),
        row["target_sha256"].as_str().unwrap()
    );
    measured
}

#[test]
fn all_captured_host_wires_restore_their_independent_predecessors() {
    for bank in [LINUX_GNU, MACOS] {
        for wire in bank.wires {
            assert_eq!(
                bank.assert_history(wire.name, wire.current.as_bytes()),
                wire.previous
            );
        }
        let graph: serde_json::Value = serde_json::from_str(bank.wires[0].current).unwrap();
        assert_eq!(
            graph["budget"]["used_builder_bytes"].as_u64().unwrap(),
            bank.builder_bytes as u64
        );
        let previous: serde_json::Value = serde_json::from_str(bank.wires[0].previous).unwrap();
        assert_eq!(
            previous["budget"]["used_builder_bytes"].as_u64().unwrap(),
            bank.previous_builder_bytes
        );
    }
}
