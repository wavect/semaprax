use std::fs;
use std::path::Path;

#[path = "support/ci_workflow.rs"]
mod ci_workflow;

fn read(root: &Path, path: &str) -> String {
    fs::read_to_string(root.join(path)).unwrap_or_else(|error| panic!("read {path}: {error}"))
}

#[test]
fn private_ios_swift_project_is_offline_closed_and_source_locked() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let project = root.join("platform-tests/ios-swift");
    let ignore = read(root, "platform-tests/ios-swift/.gitignore");
    let lock = read(root, "platform-tests/ios-swift/toolchain.lock");
    let header = read(
        root,
        "platform-tests/ios-swift/include/SemapraxPrivateSwift.h",
    );
    let module = read(root, "platform-tests/ios-swift/include/module.modulemap");
    let plist = read(root, "platform-tests/ios-swift/Info.plist.in");
    let package = read(root, "platform-tests/ios-swift/package.sh");
    let generator = read(
        root,
        "crates/semaprax-native-host/src/bin/private_apple_swift_v1_fixture.rs",
    );
    let types = read(root, "platform-tests/ios-swift/Sources/ContractTypes.swift");
    let fifo = read(
        root,
        "platform-tests/ios-swift/Sources/StableFifoThread.swift",
    );
    let runtime = read(root, "platform-tests/ios-swift/Sources/NativeRuntime.swift");
    let session = read(root, "platform-tests/ios-swift/Sources/OwnedSession.swift");
    let app = read(root, "platform-tests/ios-swift/Sources/ContractApp.swift");

    assert!(ignore.contains("/build/"));
    for required in [
        "schema=semaprax.ios-swift-toolchain.v1",
        "xcode.major=26",
        "swift.major=6",
        "rust.version=1.97.1",
        "ios.minimum=15.0",
        "ios.device.arch=arm64",
        "ios.simulator.archs=arm64,x86_64",
        "ios.app.arch=arm64",
    ] {
        assert!(lock.contains(required), "toolchain lock lost `{required}`");
    }
    for forbidden in [
        "http://",
        "https://",
        "Package.swift",
        "swift package",
        "pod install",
        "CocoaPods",
        "brew install",
        "curl ",
        "wget ",
    ] {
        for (name, source) in [
            ("toolchain lock", lock.as_str()),
            ("header", header.as_str()),
            ("module map", module.as_str()),
            ("plist", plist.as_str()),
            ("packager", package.as_str()),
        ] {
            assert!(!source.contains(forbidden), "{name} gained `{forbidden}`");
        }
    }

    for required in [
        "uint64_t words[8]",
        "spx_private_apple_swift_fixture_v1_open(void)",
        "spx_private_apple_swift_fixture_rf_v1_open(void)",
        "spx_private_apple_swift_fixture_id_v1_open(void)",
        "spx_private_apple_swift_fixture_ca_v1_open(void)",
        "spx_private_apple_swift_fixture_ef_v1_open(void)",
        "spx_private_apple_swift_v1_adopt_pair",
        "spx_private_apple_swift_v1_adopt_single",
        "spx_private_apple_swift_v1_adopt_checked_add_overflow",
        "spx_private_apple_swift_v1_adopt_ensures_false",
        "spx_private_apple_swift_v1_adopt_owned",
        "spx_private_apple_swift_v1_consume",
        "uint32_t evidence_len",
        "spx_private_apple_swift_v1_execute_requires_false",
        "spx_private_apple_swift_v1_execute_checked_add_overflow",
        "spx_private_apple_swift_v1_execute_ensures_false",
        "spx_private_apple_swift_v1_execute_identity_max",
        "spx_private_apple_swift_v1_close_runtime(void)",
    ] {
        assert!(header.contains(required), "C bridge lost `{required}`");
    }
    assert!(module.contains("module SemapraxPrivateSwift"));
    assert!(module.contains("header \"SemapraxPrivateSwift.h\""));
    assert!(!header.contains("spx_private_apple_swift_v1_open("));
    for required in [
        "spx_private_apple_swift_fixture_register_v1",
        "visibility(\"hidden\")",
        "spx_private_apple_swift_fixture_reset_v1",
        "spx_private_apple_swift_fixture_snapshot_v1",
        "emit_private_native_callable_v3_ios_corpus_fixture",
        "scenario_id == \"requires-false\"",
        "scenario_id == \"identity-max\"",
        "scenario_id == \"checked-add-overflow\"",
        "scenario_id == \"ensures-false\"",
        "identity_max.expected_owned_result_ordinal != Some(0)",
        "spx_private_apple_swift_fixture_rf_v1_open",
        "spx_private_apple_swift_fixture_id_v1_open",
        "spx_private_apple_swift_fixture_ca_v1_open",
        "spx_private_apple_swift_fixture_ef_v1_open",
        "extern void spx_v3_generated_finalize(uint32_t,uint64_t);",
    ] {
        assert!(
            generator.contains(required),
            "generated hook binding lost `{required}`"
        );
    }

    for required in [
        "adapterKAT: UInt64 = 0x0000002d00000001",
        "wrongThreadKAT: UInt64 = 0x0000002d00000002",
        "invalidHandleKAT: UInt64 = 0x0000002d00000007",
        "staleHandleKAT: UInt64 = 0x0000002d00000008",
        "crossRuntimeKAT: UInt64 = 0x0000002d00000009",
        "uncertaintyKAT: UInt64 = 0x0000002d80000001",
        "raw >> 53 == 0",
        "code != 0",
        "zero-code hostile status was accepted",
        "(1...5).contains(statusClass)",
        "(0...2).contains(retryability)",
        "isPrecommitAppleRejection",
        "knownAnswer: UInt64 = 0x0001000001000001",
        "byteCount: UInt32 = 64",
        "0x000000010000000d",
        "0x000000000000000b",
        "selectedOrdinalKAT: UInt64 = 1",
        "finalizerPayloadKAT: UInt64 = UInt64.max",
        "witness evidence width changed",
        "witness finalizer count is not exactly one",
        "witness mutated a second owner slot",
        "CheckedAddOverflowEvidence",
        "selectedOrdinalKAT: UInt64 = 2",
        "checked-add-overflow evidence width changed",
        "checked-add-overflow finalizer count is not exactly one",
        "EnsuresFalseEvidence",
        "selectedOrdinalKAT: UInt64 = 3",
        "ensures-false evidence width changed",
        "ensures-false finalizer count is not exactly one",
        "publicationsKAT: UInt64 = 2",
        "ownedPayloadKAT: UInt64 = UInt64.max",
        "identity-max evidence width changed",
        "outward publication word is not the canonical identity-max count",
        "published identity was physically finalized",
        "publication mutated a finalizer slot",
    ] {
        assert!(
            types.contains(required),
            "Swift KAT projection lost `{required}`"
        );
    }
    for required in [
        "final class StableFifoThread",
        "@unchecked Sendable",
        "private let thread: Thread",
        "commands.removeFirst()",
        "state.owner === Thread.current",
        "stable FIFO cannot join itself",
    ] {
        assert!(fifo.contains(required), "stable FIFO lost `{required}`");
    }
    assert!(!fifo.contains("DispatchQueue"));
    for required in [
        "spx_private_apple_swift_fixture_v1_open()",
        "spx_private_apple_swift_v1_adopt_pair(11, 13, &output)",
        "spx_private_apple_swift_v1_consume",
        "spx_private_apple_swift_fixture_rf_v1_open()",
        "spx_private_apple_swift_v1_adopt_single(",
        "RequiresFalseEvidence.finalizerPayloadKAT, &output)",
        "spx_private_apple_swift_v1_adopt_checked_add_overflow(",
        "CheckedAddOverflowEvidence.finalizerPayloadKAT, &output)",
        "spx_private_apple_swift_v1_execute_checked_add_overflow",
        "spx_private_apple_swift_v1_adopt_ensures_false(",
        "EnsuresFalseEvidence.finalizerPayloadKAT, &output)",
        "spx_private_apple_swift_v1_execute_ensures_false",
        "spx_private_apple_swift_v1_execute_requires_false",
        "executeRequiresFalseOnOwner",
        "witness adoption rejection modified output handle",
        "spx_private_apple_swift_fixture_id_v1_open()",
        "spx_private_apple_swift_fixture_ca_v1_open()",
        "spx_private_apple_swift_fixture_ef_v1_open()",
        "spx_private_apple_swift_v1_adopt_owned(",
        "spx_private_apple_swift_v1_adopt_checked_add_overflow",
        "spx_private_apple_swift_v1_adopt_ensures_false",
        "IdentityMaxEvidence.ownedPayloadKAT, &output)",
        "CheckedAddOverflowEvidence.finalizerPayloadKAT",
        "EnsuresFalseEvidence.finalizerPayloadKAT",
        "spx_private_apple_swift_v1_execute_identity_max",
        "spx_private_apple_swift_v1_execute_checked_add_overflow",
        "spx_private_apple_swift_v1_execute_ensures_false",
        "executeIdentityMaxOnOwner",
        "owned-result adoption rejection modified output handle",
        "spx_private_apple_swift_v1_close_runtime()",
        "enqueueCleanup",
        "cleanupResults.append(result)",
        "ARC fallback is deliberately nonthrowing and never retries",
    ] {
        assert!(
            runtime.contains(required),
            "native runtime lost `{required}`"
        );
    }
    for required in [
        "cleanupRequested = true",
        "status.isPrecommitAppleRejection",
        "An unclassified host-side failure is terminal",
        "Exercises the identical action used by deinit",
        "deinit",
        "cell.requestCleanup()",
    ] {
        assert!(
            session.contains(required),
            "owned wrapper lost `{required}`"
        );
    }

    for required in [
        "#if SEMAPRAX_EXPLICIT",
        "#elseif SEMAPRAX_DEINIT",
        "mode=explicit optimization=O0",
        "mode=deinit optimization=O2",
        "adversarialPrecommit",
        "consumeRawWrongThread",
        "assertStale",
        "consumed handle became retryable",
        "runConsumeDeinitRace",
        "ARC deinit cleanup was not deterministic",
        "assertLiveClose",
        "runRequiresFalseWitness",
        "openRequiresFalse",
        "adoptSingleWitness",
        "witness already-open KAT changed",
        "witness-shape consume was not rejected",
        "forged witness handle KAT changed",
        "stale witness handle KAT changed",
        "runCheckedAddOverflowWitness",
        "openCheckedAddOverflow",
        "adoptCheckedAddOverflow",
        "checked-add-overflow already-open KAT changed",
        "checked-add-overflow-shape consume was not rejected",
        "forged checked-add-overflow handle KAT changed",
        "stale checked-add-overflow handle KAT changed",
        "runEnsuresFalseWitness",
        "openEnsuresFalse",
        "adoptEnsuresFalse",
        "ensures-false already-open KAT changed",
        "ensures-false-shape consume was not rejected",
        "forged ensures-false handle KAT changed",
        "stale ensures-false handle KAT changed",
        "runIdentityMaxWitness",
        "openIdentityMax",
        "adoptOwnedWitness",
        "owned-result already-open KAT changed",
        "owned-result-shape consume was not rejected",
        "forged owned-result handle KAT changed",
        "stale owned-result handle KAT changed",
        "handles=0 rf=1 om=1 ca=1 ef=1\\n",
        "SEMAPRAX_IOS_SWIFT_V1_FAIL",
        "semaprax-ios-swift-v1.txt",
        ".documentDirectory",
        ".atomic",
    ] {
        assert!(
            app.contains(required),
            "application contract lost `{required}`"
        );
    }
    assert!(!app.contains("crossRuntime("));
    assert!(plist.contains("__SEMAPRAX_BUNDLE_IDENTIFIER__"));
    assert!(plist.contains("<string>APPL</string>"));
    assert!(plist.contains("<string>15.0</string>"));
    assert!(!plist.contains("UIBackgroundModes"));

    let swift_files = fs::read_dir(project.join("Sources"))
        .expect("read private Swift sources")
        .filter_map(Result::ok)
        .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "swift"))
        .count();
    assert!(swift_files >= 5);
}

#[test]
fn private_ios_swift_hosted_gate_is_mandatory_and_fail_closed() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let workflow = read(root, ".github/workflows/ci.yml");
    let script = read(root, "scripts/ios-swift-app-v3.sh");
    let package = read(root, "platform-tests/ios-swift/package.sh");
    let rust_harness = read(root, "crates/semaprax-native-host/src/ios_swift_harness.rs");
    let settlement_host = read(
        root,
        "crates/semaprax-native-host/src/settlement_host_v3.rs",
    );
    let swift_job = ci_workflow::job(&workflow, "ios-swift-app-cross-check");

    for required in [
        "Private Swift/iOS application + XCFramework runtime",
        "runs-on: macos-26",
        "actions/checkout@3d3c42e5aac5ba805825da76410c181273ba90b1 # v7",
        "dtolnay/rust-toolchain@683b588c487a69d01f6c6ddf40f036ff682cc2c8 # master",
        "toolchain: 1.97.1",
        "targets: aarch64-apple-ios,aarch64-apple-ios-sim,x86_64-apple-ios",
    ] {
        assert!(
            swift_job.contains(required),
            "hosted Swift gate lost `{required}`"
        );
    }
    let swift_step = ci_workflow::named_step(
        swift_job,
        "Build and inspect the private device + Simulator XCFramework, then run the arm64 Swift application",
    );
    assert!(
        swift_step.contains("run: scripts/ios-swift-app-v3.sh"),
        "hosted Swift step lost its gate command"
    );
    for required in [
        "set -euo pipefail",
        "uname -s",
        "uname -m",
        "Xcode 26",
        "Swift version 6",
        "--features unstable-apple-swift-harness",
        "--bin private-apple-swift-v1-fixture",
        "device-arm64.c",
        "simulator-arm64.c",
        "simulator-x86_64.c",
        "device-arm64-requires-false.c",
        "simulator-arm64-requires-false.c",
        "simulator-x86_64-requires-false.c",
        "device-arm64-identity-max.c",
        "simulator-arm64-identity-max.c",
        "simulator-x86_64-identity-max.c",
        "device-arm64-checked-add-overflow.c",
        "simulator-arm64-checked-add-overflow.c",
        "simulator-x86_64-checked-add-overflow.c",
        "device-arm64-ensures-false.c",
        "simulator-arm64-ensures-false.c",
        "simulator-x86_64-ensures-false.c",
        "aarch64-apple-ios",
        "aarch64-apple-ios-sim",
        "x86_64-apple-ios",
        "--lib --crate-type staticlib",
        "xcrun simctl bootstatus",
        "xcrun simctl install",
        "xcrun simctl launch",
        "xcrun simctl get_app_container",
        "xcrun simctl uninstall",
        "SEMAPRAX_IOS_SWIFT_V1_OK mode=explicit optimization=O0",
        "SEMAPRAX_IOS_SWIFT_V1_OK mode=deinit optimization=O2",
        "handles=0 rf=1 om=1 ca=1 ef=1",
    ] {
        assert!(script.contains(required), "hosted script lost `{required}`");
    }
    for required in [
        "compile_fixture iphoneos",
        "compile_fixture iphonesimulator",
        "arm64-apple-ios${minimum_ios_version}",
        "arm64-apple-ios${minimum_ios_version}-simulator",
        "x86_64-apple-ios${minimum_ios_version}-simulator",
        "-Wall -Wextra -Werror -pedantic",
        "device-requires-false-o2.o",
        "simulator-arm64-requires-false-o0.o",
        "simulator-arm64-requires-false-o2.o",
        "simulator-x86_64-requires-false-o2.o",
        "device-identity-max-o2.o",
        "simulator-arm64-identity-max-o0.o",
        "simulator-arm64-identity-max-o2.o",
        "simulator-x86_64-identity-max-o2.o",
        "device-checked-add-overflow-o2.o",
        "simulator-arm64-checked-add-overflow-o0.o",
        "simulator-arm64-checked-add-overflow-o2.o",
        "simulator-x86_64-checked-add-overflow-o2.o",
        "device-ensures-false-o2.o",
        "simulator-arm64-ensures-false-o0.o",
        "simulator-arm64-ensures-false-o2.o",
        "simulator-x86_64-ensures-false-o2.o",
        "xcrun lipo -create",
        "lib-simulator-universal.a",
        "xcodebuild -create-xcframework",
        "SemapraxPrivateSwift.xcframework",
        "SupportedPlatform",
        "simulator",
        "xcrun --sdk \"$sdk\" swiftc",
        "-module-name SemapraxPrivateSwiftContractApp",
        "-swift-version 6 -strict-concurrency=complete -warnings-as-errors",
        "Mach-O 64-bit executable arm64",
        "platform IOSSIMULATOR",
        "platform IOS",
        "otool -L",
        "nm -gjU",
        "private Swift app has an unexpected dependency",
        "codesign --verify --strict",
    ] {
        assert!(
            package.contains(required),
            "packaging gate lost `{required}`"
        );
    }
    for required in [
        "const CODE_WRONG_THREAD: u32 = 2",
        "const CODE_CROSS_RUNTIME: u32 = 9",
        "const CODE_UNCERTAIN: u32 = 0x8000_0001",
        "const REQUIRES_FALSE_PAYLOAD: u64 = u64::MAX",
        "const REQUIRES_FALSE_SELECTED_ORDINAL: u32 = 1",
        "const CHECKED_ADD_OVERFLOW_PAYLOAD: u64 = u64::MAX",
        "const CHECKED_ADD_OVERFLOW_SELECTED_ORDINAL: u32 = 2",
        "const ENSURES_FALSE_PAYLOAD: u64 = u64::MAX",
        "const ENSURES_FALSE_SELECTED_ORDINAL: u32 = 3",
        "const IDENTITY_MAX_PAYLOAD: u64 = u64::MAX",
        "const IDENTITY_MAX_OWNER_ORDINAL: u32 = 0",
        "const IDENTITY_MAX_PUBLICATIONS: u64 = 2",
        "words: [u64; 8]",
        "mem::size_of::<PrivateAppleSwiftEvidenceV1>() == 64",
        "spx_private_apple_swift_fixture_register_v1",
        "reset: spx_private_apple_swift_fixture_reset_v1",
        "snapshot: spx_private_apple_swift_fixture_snapshot_v1",
        "fn requires_false_witness(",
        "fn checked_add_overflow_witness(",
        "fn ensures_false_witness(",
        "fn identity_max_witness(",
        "SessionShape::SingleOwnedResult",
        "SessionShape::CheckedAddOverflow",
        "SessionShape::EnsuresFalse",
        "spx_private_apple_swift_v1_adopt_single",
        "spx_private_apple_swift_v1_adopt_checked_add_overflow",
        "spx_private_apple_swift_v1_adopt_ensures_false",
        "spx_private_apple_swift_v1_adopt_owned",
        "spx_private_apple_swift_v1_execute_requires_false",
        "spx_private_apple_swift_v1_execute_checked_add_overflow",
        "spx_private_apple_swift_v1_execute_ensures_false",
        "spx_private_apple_swift_v1_execute_identity_max",
        "ExecuteOutcome::SemanticFailure",
        "REQUIRES_FALSE_SELECTED_ORDINAL",
        "ExecuteOutcome::Owned",
        "owner_ordinal: IDENTITY_MAX_OWNER_ORDINAL",
        "Publication::Owned(IDENTITY_MAX_OWNER_ORDINAL)",
        "SettlementLedgerError::StaleOwner",
        "replay_committed(committed.identity, &committed.candidate_bytes)",
    ] {
        assert!(
            rust_harness.contains(required),
            "Rust-side proof boundary lost `{required}`"
        );
    }
    assert!(!rust_harness.contains("fn spx_private_apple_swift_v1_open("));
    assert_eq!(
        settlement_host
            .matches("all(feature = \"unstable-apple-swift-harness\", target_os = \"ios\")")
            .count(),
        4,
        "Swift execution and pre-execute unwind must both start and finish the allocation probe",
    );
    for required in [
        "expected_app_exports",
        "_spx_private_apple_swift_fixture_v1_open",
        "_spx_private_apple_swift_fixture_rf_v1_open",
        "_spx_private_apple_swift_fixture_id_v1_open",
        "_spx_private_apple_swift_v1_adopt_pair",
        "_spx_private_apple_swift_v1_adopt_single",
        "_spx_private_apple_swift_v1_adopt_checked_add_overflow",
        "_spx_private_apple_swift_v1_adopt_ensures_false",
        "_spx_private_apple_swift_v1_adopt_owned",
        "_spx_private_apple_swift_v1_consume",
        "_spx_private_apple_swift_v1_execute_requires_false",
        "_spx_private_apple_swift_v1_execute_identity_max",
        "_spx_private_apple_swift_v1_close_runtime",
        "-exported_symbols_list",
    ] {
        assert!(
            package.contains(required),
            "app export gate lost `{required}`"
        );
    }
}
