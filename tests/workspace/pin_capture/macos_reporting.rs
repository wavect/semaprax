use sha2::{Digest, Sha256};

struct WirePin {
    previous_pin: &'static str,
    current_pin: &'static str,
    previous_wire: &'static str,
    current_wire: &'static str,
    derivation: bool,
}

const PINS: [WirePin; 16] = [
    WirePin {
        previous_pin: "sha256:55c93db0af71880fb640b7684aa21d43dc3f5d9a2dbf393b3391e9d6467536ba",
        current_pin: "sha256:9bf47cd02d04554266792e8979206abe09c5ea39ff1b4c4b4132b820f2637617",
        previous_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/change/macos/semaprax.workspace-semantic-change-preview.v1.json")),
        current_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-macos-20261229/change/preview.json")),
        derivation: false,
    },
    WirePin {
        previous_pin: "sha256:c17632b3b6c8def49caef0150dfd2621455abc2be9baf8e84acb9f5b3dc87f14",
        current_pin: "sha256:0eeef253e4426d4d015a041ebbbed500ec172c1067bb3981be5849c543ea77d6",
        previous_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/change/macos/semaprax.workspace-semantic-change-evidence.v1.json")),
        current_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-macos-20261229/change/evidence.json")),
        derivation: false,
    },
    WirePin {
        previous_pin: "sha256:29cc4fdc7542cbbecae80432d6a75aca3ccf5bf838c21ff421b7ee208f65b548",
        current_pin: "sha256:7d98d1b78fecd21930631a99d3684d22ff49b953337d80e5a784858899a4d085",
        previous_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/change/macos/semaprax.workspace-semantic-change-evidence-verification.v1.json")),
        current_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-macos-20261229/change/verification.json")),
        derivation: false,
    },
    WirePin {
        previous_pin: "sha256:701af5dc988316d5250661f382af3a50f984c1f87684f4842a5de83695cd3340",
        current_pin: "sha256:f6fe64beb1ae1f0dc646b2eb87ff56c0f0d8cf6b149fff149a8bb91848f49c2e",
        previous_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/change/macos/semaprax.workspace-semantic-change-evidence-application.v1.json")),
        current_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-macos-20261229/change/application.json")),
        derivation: false,
    },
    WirePin {
        previous_pin: "sha256:b684001e6c8045b42fb69bfa7f4d62c0154eaadffae92fd0139340f461b2dca6",
        current_pin: "sha256:9b4e755bc04faee91d8ed56fae218c88a9fb3886f7f56d6c08772c4dda1385fc",
        previous_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/structural/macos/semaprax.workspace-semantic-structural-change-preview.v1.json")),
        current_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-macos-20261229/structural/preview.json")),
        derivation: false,
    },
    WirePin {
        previous_pin: "sha256:c707884d3b79beb4387362355f53aaf599ee01f5e13b06bd15b430ac8b1c226e",
        current_pin: "sha256:83d6055f1f6459a00d739a9020a41d3c78351a7b61aad041b567ea5d4c4aa66e",
        previous_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/structural/macos/semaprax.workspace-semantic-structural-change-context.v1.json")),
        current_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-macos-20261229/structural/context.json")),
        derivation: false,
    },
    WirePin {
        previous_pin: "sha256:b21f1b4b39ae21e4ac9e87bbc98d50b7185629c387efb8f0d7628d86b0fe6821",
        current_pin: "sha256:bbe90b3007e60727ce352ee5880e9b03068642a26b7ed674f2d1441900531874",
        previous_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/structural/macos/semaprax.workspace-semantic-structural-change-impact.v1.json")),
        current_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-macos-20261229/structural/impact.json")),
        derivation: false,
    },
    WirePin {
        previous_pin: "sha256:9716979215b19e3614dc7f0dfb8689035b94f930e3ad99d78fa077cb7eda09db",
        current_pin: "sha256:fab6d18aab509281fdbab4d6503c06b30a0315e4efe7d77d6a93d03352813159",
        previous_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/structural/macos/semaprax.workspace-semantic-structural-change-review.v1.json")),
        current_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-macos-20261229/structural/review.json")),
        derivation: false,
    },
    WirePin {
        previous_pin: "sha256:6c5a19ca476a7dc7d9ac46d024d7df594cadb579a7a78b83ea75d6acab932308",
        current_pin: "sha256:fb94aa8dc011010d3bc296b3dd843d55403ae7a9ad99eae3671c7aae669ba100",
        previous_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/structural/macos/semaprax.workspace-semantic-structural-change-evidence.v1.json")),
        current_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-macos-20261229/structural/evidence.json")),
        derivation: false,
    },
    WirePin {
        previous_pin: "sha256:31f2cd70570922e175ba571d9a5539e5c44ca0e5f3c1018639a63bc7ae79081f",
        current_pin: "sha256:31531b888b395563099a3425ec280dd1082b29cbbde57e95e135aa63d9c280bf",
        previous_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/structural/macos/semaprax.workspace-semantic-structural-change-evidence-verification.v1.json")),
        current_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-macos-20261229/structural/verification.json")),
        derivation: false,
    },
    WirePin {
        previous_pin: "sha256:d9750ce45b783ff17902e2251acb5e3cbb9a2b8e6e6ef1ee12be39ad5b1ecec5",
        current_pin: "sha256:820986de24b68095ca075d3615e2c479b1956fffe9c1cb78fddb196d0fe86e47",
        previous_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/change-wire-bindings-20261104/structural/macos/semaprax.workspace-semantic-structural-change-evidence-application.v1.json")),
        current_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-macos-20261229/structural/application.json")),
        derivation: false,
    },
    WirePin {
        previous_pin: "sha256:0db2a5420fe0e0ebaa4db06a16142504df48bcf0c9990f7fda9d8b55ef433dd7",
        current_pin: "sha256:5bb66a78c6dc3b8054d9c99ddd963d48492bb9192624c03f9352af1de2ae0a67",
        previous_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/operations-wire-bindings-20261105/macos/derivation.json")),
        current_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-macos-20261229/operations/derivation.json")),
        derivation: true,
    },
    WirePin {
        previous_pin: "sha256:b6ef2b450daa6c9a09e730e28a3079976f00fa9b37b2a6abe26e17fa91f81138",
        current_pin: "sha256:40071c515edd00646dcac1b6c208c2b24d7ff5e64e32837ef83b56535e5a6d05",
        previous_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/operations-wire-bindings-20261105/macos/child-evidence.json")),
        current_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-macos-20261229/operations/child-evidence.json")),
        derivation: false,
    },
    WirePin {
        previous_pin: "sha256:d675be31765bba093f04c3b0a89216a4ad9e1472bfffa63574b003d2e94f78bb",
        current_pin: "sha256:b46a70f9ea4279bfcfe1dea89c11f3b85078d43feef3bb810ac4cae29e926506",
        previous_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/operations-wire-bindings-20261105/macos/evidence.json")),
        current_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-macos-20261229/operations/evidence.json")),
        derivation: false,
    },
    WirePin {
        previous_pin: "sha256:6d2fa7c230113135205b36e9fa1bf873e0020ff061b22795d21dad70060d65c7",
        current_pin: "sha256:48eb7532d5f805bf935fc2a416e947f7ff38956ed2b7c450b04ccfb9f4712ccf",
        previous_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/operations-wire-bindings-20261105/macos/verification.json")),
        current_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-macos-20261229/operations/verification.json")),
        derivation: false,
    },
    WirePin {
        previous_pin: "sha256:2b21276016d0af2f15503b82d42a8ec9e462590597fed808d2273f7131ccc049",
        current_pin: "sha256:42bec006b07b03bd59c53ff60ed3ddcb5b96c7bfc2e4b127caba19b566811cb0",
        previous_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/operations-wire-bindings-20261105/macos/application.json")),
        current_wire: include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/evidence/reporting-wire-macos-20261229/operations/application.json")),
        derivation: false,
    },
];

pub(super) fn current_pin(previous: &'static str) -> &'static str {
    let pin = PINS
        .iter()
        .find(|pin| pin.previous_pin == previous)
        .expect("the original public fixture pin has a captured successor");
    let digest = |body: &str| {
        let mut hasher = Sha256::new();
        if pin.derivation {
            hasher
                .update(b"semaprax.semantic-workspace-operations-derivation.artifact-digest.v1\0");
        }
        hasher.update(body);
        format!(
            "sha256:{:x}",
            semaprax::digest_hex::LowerHex(hasher.finalize())
        )
    };
    assert_eq!(digest(pin.previous_wire), pin.previous_pin);
    assert_eq!(digest(pin.current_wire), pin.current_pin);
    pin.current_pin
}

#[test]
fn current_macos_reporting_pins_bind_both_complete_wires() {
    for pin in PINS {
        assert_eq!(current_pin(pin.previous_pin), pin.current_pin);
    }
}
