use std::fs;
use std::path::Path;

#[path = "support/ci_workflow.rs"]
mod ci_workflow;

const PROVIDER_ID: &str = "@rpath/SemapraxPrivateProvider.dylib";

#[test]
fn private_desktop_packages_are_feature_gated_native_and_source_locked() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let cargo = read(root, "crates/semaprax-native-host/Cargo.toml");
    let macos = read(root, "platform-tests/desktop-native/package-macos.sh");
    let windows = read(root, "platform-tests/desktop-native/package-windows.ps1");
    let windows_inspector = read(
        root,
        "platform-tests/desktop-native/inspect-windows-package.ps1",
    );
    let windows_contract_source = format!("{windows}\n{windows_inspector}");
    let plist = read(root, "platform-tests/desktop-native/Info.plist");
    let manifest = read(
        root,
        "platform-tests/desktop-native/private-desktop-v3-app.exe.manifest",
    );
    let lock = read(root, "platform-tests/desktop-native/toolchain.lock");
    let generator = read(
        root,
        "crates/semaprax-native-host/src/bin/private_desktop_v3_fixture.rs",
    );
    let runner = read(
        root,
        "crates/semaprax-native-host/src/desktop_app_harness.rs",
    );
    let uuid_tool = read(
        root,
        "crates/semaprax-native-host/src/bin/private_desktop_macho_uuid.rs",
    );
    let workflow = read(root, ".github/workflows/ci.yml");

    assert_contains_all(
        "Cargo",
        &cargo,
        &[
            "unstable-desktop-app-harness = []",
            "name = \"private-desktop-v3-fixture\"",
            "name = \"private-desktop-v3-app\"",
            "name = \"private-desktop-macho-uuid\"",
            "required-features = [\"unstable-desktop-app-harness\"]",
        ],
    );
    macos_contract(&macos).unwrap_or_else(|error| panic!("{error}"));
    windows_contract(&windows_contract_source).unwrap_or_else(|error| panic!("{error}"));

    assert!(plist.contains("<key>CFBundlePackageType</key><string>APPL</string>"));
    assert!(plist.contains("<key>LSBackgroundOnly</key><true/>"));
    assert!(manifest.contains("requestedExecutionLevel level=\"asInvoker\""));
    assert_contains_all(
        "desktop toolchain lock",
        &lock,
        &[
            "schema=semaprax.private-desktop-toolchain.v1",
            "rust.version=1.97.1",
            "rust.commit=8bab26f4f-2026-07-14",
            "rust.llvm=22.1.6",
            "macos.clang.version=17.0.0",
            "macos.clang.build=1700.0.13.5",
            "macos.ld.project=ld-1167.5",
            "macos.ld.build-version=1167.5",
            "macos.sdk.version=15.5",
            "macos.sdk.build=24F74",
            "macos.deployment-target=11.0",
            "macos.uuid=sha256-zeroed-lc-uuid-prefix16",
            "macos.signature=adhoc-fixed-id-semaprax.private.desktop.v1",
            "macos.signed-bundle-reproducibility=two-independent-signed-app-bundles-byte-equal",
            "windows.clang.version=20.1.8",
            "windows.vswhere.version=3.1.7.39155",
            "windows.visual-studio.major=18",
            "windows.msvc.tools.version=14.51.36231",
            "windows.msvc.tools.v1452-version=14.52.37025",
            "windows.link.version=14.51.36256.0",
            "windows.link.alternate-version=14.51.36257.0",
            "windows.link.additional-version=14.51.36260.0",
            "windows.link.v1452-version=14.52.37029.0",
            "windows.link.v1452-alternate-version=14.52.37032.0",
            "windows.sdk.version=10.0.26100.0",
            "windows.provider.libraries=libcmt.lib,libvcruntime.lib,libucrt.lib,oldnames.lib,ucrt.lib,kernel32.lib",
            "network=forbidden-cargo-offline",
            "reproducibility=two-independent-target-directories-byte-equal",
        ],
    );
    assert!(generator.contains("DeclarationId::new(\"token.identity\")"));
    assert!(generator.contains("PrivateNativeCallableV3Fixture::OwnedIdentity"));
    assert!(runner.contains("pub unsafe fn private_desktop_v3_app_main"));
    assert!(runner.contains("execute_owned_success(&[original], &[41])"));
    assert!(runner.contains("execute_owned_success(&[refreshed], &[43])"));
    assert_contains_all(
        "Mach-O UUID canonicalizer",
        &uuid_tool,
        &[
            "const LC_UUID: u32 = 0x1b",
            "const CPU_TYPE_ARM64: u32 = 0x0100_000c",
            "Sha256::digest(&output)",
            "expected exactly one canonical LC_UUID command",
            "LC_UUID is structurally zero",
            "create_new(true)",
        ],
    );

    let desktop_job = ci_workflow::job(&workflow, "desktop-native-product");
    assert!(desktop_job.contains("toolchain: 1.97.1"));
    let macos_step = ci_workflow::named_step(
        desktop_job,
        "Package and execute private macOS desktop and native UI applications",
    );
    assert_contains_all(
        "macOS desktop packaging step",
        macos_step,
        &[
            "if: runner.os == 'macOS'",
            "DEVELOPER_DIR: /Applications/Xcode_16.4.app/Contents/Developer",
            "platform-tests/desktop-native/package-macos.sh",
        ],
    );
    let windows_step = ci_workflow::named_step(
        desktop_job,
        "Package and execute private Windows desktop and native UI applications",
    );
    assert_contains_all(
        "Windows desktop packaging step",
        windows_step,
        &[
            "if: runner.os == 'Windows'",
            "platform-tests/desktop-native/package-windows.ps1",
        ],
    );
    assert_eq!(desktop_job.matches("package-macos.sh").count(), 1);
    assert_eq!(desktop_job.matches("package-windows.ps1").count(), 1);
}

#[test]
fn macos_source_lock_rejects_hostile_gate_removal() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let source = read(root, "platform-tests/desktop-native/package-macos.sh");
    macos_contract(&source).expect("checked-in macOS packaging contract");
    let signing_block = "  codesign --force --sign - --timestamp=none \\\n    --identifier \"$readonly_app_signature_id\" \"$app\"\n  codesign --verify --strict \"$app\"\n";
    let signing_after_comparison = source.replacen(signing_block, "", 1).replacen(
        "done\n\nmkdir -p \"$output\"",
        &format!("done\n{signing_block}\nmkdir -p \"$output\""),
        1,
    );

    for (index, hostile) in [
        source.replace(" --offline", ""),
        source.replace(PROVIDER_ID, "/tmp/provider.dylib"),
        source.replace("@(#)PROGRAM:ld PROJECT:ld-1167.5", "ambient-ld"),
        source.replace("--show-sdk-build-version", "--show-sdk-version"),
        source.replace("CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER", "REMOVED_LINKER"),
        source.replace("--ld-path=$ld_tool", "-fuse-ld=lld"),
        source.replace(
            "--remap-path-prefix=$target=/semaprax-private-desktop-target",
            "",
        ),
        source.replace("-C codegen-units=4", ""),
        source.replace("-C link-arg=-Wl,-reproducible", ""),
        source.replace("-Wl,-reproducible", "-Wl,-fatal_warnings"),
        source.replace("-C link-arg=-Wl,-x", ""),
        source.replace("-C link-arg=-Wl,-no_adhoc_codesign", ""),
        source.replace("codesign --force --sign - --timestamp=none", "codesign -v"),
        source.replace(
            "--identifier \"$readonly_app_signature_id\"",
            "--identifier removed.identifier",
        ),
        source.replace("codesign --verify --strict", "codesign -v"),
        signing_after_comparison,
        source.replace("cmd LC_UUID", "cmd LC_SOURCE_VERSION"),
        source.replace("cmd LC_BUILD_VERSION", "cmd LC_SOURCE_VERSION"),
        source.replace("otool -hv", "otool -l"),
        source.replace("otool -D", "otool -L"),
        source.replace("otool -L", "otool -l"),
        source.replace(
            "expected_executable_images='/usr/lib/libSystem.B.dylib\n/System/Library/Frameworks/Security.framework/Versions/A/Security\n/System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation\n/usr/lib/libiconv.2.dylib'",
            "expected_executable_images='/usr/lib/foreign.dylib'",
        ),
        source.replace(
            "sorted_images() { printf '%s\\n' \"$1\" | LC_ALL=C sort -u; }",
            "sorted_images() { printf 'any\\n'; }",
        ),
        source.replace("load_commands=$(otool -l \"$binary\")", "load_commands=''"),
        source.replace(
            "$(printf '%s\\n' \"$load_commands\" | sed -n '1p')",
            "$binary:",
        ),
        source.replace("\"$load_commands\" | sed '1d'", "\"$load_commands\""),
        source.replace("nm -gjU", "nm"),
        source.replace(
            "_spx_8bf5c6f35e6d3d9de4960be48d51de61f572376449412e37_settle_v3",
            "_spx_forged_settle_v3",
        ),
        source.replace("build_once second", ": second build removed"),
        source.replace("package_once second", ": second signed package removed"),
        source.replace("first_inventory=", "inventory_one="),
        source.replace(
            "if [ \"$first_inventory\" != \"$second_inventory\" ]; then",
            "if false; then",
        ),
        source.replace("private-desktop-macho-uuid", "removed-uuid-canonicalizer"),
        source.replace("cmp -s", "test -s"),
        source.replace("expected_inventory=", "removed_inventory="),
    ]
    .into_iter()
    .enumerate()
    {
        assert!(
            macos_contract(&hostile).is_err(),
            "hostile macOS gate removal escaped the source lock at index {index}"
        );
    }
}

#[test]
fn windows_source_lock_rejects_hostile_gate_removal() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let package = read(root, "platform-tests/desktop-native/package-windows.ps1");
    let inspector = read(
        root,
        "platform-tests/desktop-native/inspect-windows-package.ps1",
    );
    let source = format!("{package}\n{inspector}");
    windows_contract(&source).expect("checked-in Windows packaging contract");

    for hostile in [
        source.replace("--offline", ""),
        source.replace("0x50", "0x4d"),
        source.replace("0x8664", "0x014c"),
        source.replace("VC/Tools/MSVC/$vcToolsVersion", "ambient-msvc"),
        source.replace(
            "'^(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)$'",
            "'.*'",
        ),
        source.replace("$Matches[1] -ne $visualStudioMajor", "$false"),
        source.replace("Windows Kits\\Installed Roots", "Ambient Windows Kits"),
        source.replace("Assert-ExactLibrary", "Removed-ExactLibrary"),
        source.replace(
            "Resolve-CanonicalNonReparsePath",
            "Removed-NonReparseValidation",
        ),
        source.replace(
            "Resolve-CanonicalNonReparsePath (Join-Path $vcToolsRoot 'bin/Hostx64/x64/link.exe') 'link.exe'",
            "Resolve-Path (Join-Path $vcToolsRoot 'bin/Hostx64/x64/link.exe')",
        ),
        source.replace(
            "Resolve-CanonicalNonReparsePath (Join-Path $sdkLibRoot 'ucrt/x64') 'Windows SDK UCRT x64 root'",
            "Resolve-Path (Join-Path $sdkLibRoot 'ucrt/x64')",
        ),
        source.replace(
            "Assert-ExactLibrary (Join-Path $vcLibRoot 'libcmt.lib') $vcLibRoot",
            "Assert-ExactLibrary (Join-Path $sdkUcrtLibRoot 'libcmt.lib') $sdkUcrtLibRoot",
        ),
        source.replace(
            "Assert-ExactLibrary (Join-Path $vcLibRoot 'libvcruntime.lib') $vcLibRoot",
            "Assert-ExactLibrary (Join-Path $sdkUcrtLibRoot 'libvcruntime.lib') $sdkUcrtLibRoot",
        ),
        source.replace(
            "Assert-ExactLibrary (Join-Path $sdkUcrtLibRoot 'libucrt.lib') $sdkUcrtLibRoot",
            "Assert-ExactLibrary (Join-Path $vcLibRoot 'libucrt.lib') $vcLibRoot",
        ),
        source.replace(
            "Assert-ExactLibrary (Join-Path $vcLibRoot 'oldnames.lib') $vcLibRoot",
            "Assert-ExactLibrary (Join-Path $sdkUcrtLibRoot 'oldnames.lib') $sdkUcrtLibRoot",
        ),
        source.replace(
            "Assert-ExactLibrary (Join-Path $sdkUcrtLibRoot 'ucrt.lib') $sdkUcrtLibRoot",
            "Assert-ExactLibrary (Join-Path $vcLibRoot 'ucrt.lib') $vcLibRoot",
        ),
        source.replace(
            "Assert-ExactLibrary (Join-Path $sdkUmLibRoot 'kernel32.lib') $sdkUmLibRoot",
            "Assert-ExactLibrary (Join-Path $vcLibRoot 'kernel32.lib') $vcLibRoot",
        ),
        source.replace(
            "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER",
            "REMOVED_TARGET_LINKER",
        ),
        source.replace("$linkLines = @(& $linkExe '/?' 2>&1)", "$linkLines = @()"),
        source.replace(
            "$linkVersion = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($linkExe).FileVersion",
            "$linkVersion = Lock 'windows.link.version'",
        ),
        source.replace(
            "$linkVersion -notin $linkVersions",
            "$linkVersion -in $linkVersions",
        ),
        source.replace(".TrimStart([char]0xFEFF)", ".Trim()"),
        source.replace(
            "$linkBanner -ne $expectedLinkBanner",
            "$linkBanner -eq $expectedLinkBanner",
        ),
        source.replace(
            "usage: LINK \\[options\\] \\[files\\] \\[@commandfile\\]",
            "usage: ANY",
        ),
        source.replace("$linkOutput -match '(?i)fatal error'", "$false"),
        source.replace("$exactLibraryPath", "$ambientLibraryPath"),
        source.replace("CARGO_ENCODED_RUSTFLAGS", "REMOVED_ENCODED_RUSTFLAGS"),
        source.replace(
            "--remap-path-prefix=$targetDirectory=/semaprax-private-desktop-target",
            "",
        ),
        source.replace("-C codegen-units=1", ""),
        source.replace("-C link-arg=/Brepro", ""),
        source.replace(
            "[System.Environment]::SetEnvironmentVariable('SOURCE_DATE_EPOCH', '1', 'Process')",
            "",
        ),
        source.replace(
            "[System.Environment]::SetEnvironmentVariable('RUSTFLAGS', $previousRustFlags, 'Process')",
            "",
        ),
        source.replace(
            "[System.Environment]::SetEnvironmentVariable('SOURCE_DATE_EPOCH', $previousSourceDateEpoch, 'Process')",
            "",
        ),
        source.replace("& $clangPath -std=c11", "clang -std=c11"),
        source.replace("-c $sourceFile -o $providerObject", "$sourceFile"),
        source.replace(
            "\"/out:$providerFile\", $providerObject) + $providerLibraries",
            "\"/out:$providerFile\", $sourceFile) + $providerLibraries",
        ),
        source.replace(
            "& $lldLinkPath @providerLinkArguments",
            "lld-link @providerLinkArguments",
        ),
        source.replace("'/WX'", "'/WX:NO'"),
        source.replace("'/subsystem:console'", ""),
        source.replace("Get-PeImports", "Removed-PeImports"),
        source.replace("'bcryptprimitives.dll'", "'ambient-crypto.dll'"),
        source.replace("Get-PeExports", "Removed-PeExports"),
        source.replace(
            "--coff-exports --coff-resources $Path",
            "--coff-exports --coff-resources -- $Path",
        ),
        source.replace(
            "$inspectedExeExports = Get-PeExports $exeContract.Image",
            "$inspectedExeExports = @(Get-PeExports $exeContract.Image)",
        ),
        source.replace(
            "$inspectedProviderExports = Get-PeExports $providerContract.Image",
            "$inspectedProviderExports = @(Get-PeExports $providerContract.Image)",
        ),
        source.replace(
            "Assert-ExternalManifestIsEffective",
            "Removed-EffectiveManifest",
        ),
        source.replace(
            "Build-Once -Label 'second'",
            "Removed-Build -Label 'second'",
        ),
        source.replace("Assert-ByteEqual", "Removed-ByteEqual"),
        source.replace("Assert-ExactInventory", "Removed-Inventory"),
    ] {
        assert!(
            windows_contract(&hostile).is_err(),
            "hostile Windows gate removal escaped the source lock"
        );
    }
}

fn macos_contract(source: &str) -> Result<(), String> {
    if source.contains("otool -l \"$executable\" \"$provider\"") {
        return Err("macOS: otool filename headers must not enter the load-path scan".to_owned());
    }
    require_all(
        "macOS",
        source,
        &[
            "rustc 1.97.1 (8bab26f4f 2026-07-14)",
            "LLVM version: 22.1.6",
            "Apple clang version 17.0.0 (clang-1700.0.13.5)",
            "@(#)PROGRAM:ld PROJECT:ld-1167.5",
            "readonly_sdk_version='15.5'",
            "readonly_sdk_build='24F74'",
            "readonly_deployment_target='11.0'",
            "readonly_ld_build_version='1167.5'",
            "readonly_app_signature_id='semaprax.private.desktop.v1'",
            PROVIDER_ID,
            "output directory must not already exist or be a symbolic link",
            "cargo run --quiet --offline --locked",
            "cargo rustc --quiet --offline --locked --release",
            "--bin private-desktop-macho-uuid",
            "codesign --force --sign - --timestamp=none",
            "codesign --verify --strict",
            "xcrun --sdk macosx --find clang",
            "xcrun --sdk macosx --find ld",
            "xcrun --sdk macosx --show-sdk-path",
            "xcrun --sdk macosx --show-sdk-version",
            "xcrun --sdk macosx --show-sdk-build-version",
            "CARGO_TARGET_AARCH64_APPLE_DARWIN_LINKER",
            "SOURCE_DATE_EPOCH=1 ZERO_AR_DATE=1",
            "RUSTFLAGS=\"--remap-path-prefix=$target=/semaprax-private-desktop-target -C link-arg=--ld-path=$ld_tool\"",
            "RUSTFLAGS=\"--remap-path-prefix=$target=/semaprax-private-desktop-target -C codegen-units=4 -C link-arg=--ld-path=$ld_tool -C link-arg=-Wl,-reproducible -C link-arg=-Wl,-x\"",
            "--bin private-desktop-v3-app -- -C link-arg=-Wl,-no_adhoc_codesign",
            "-isysroot \"$sdk_path\"",
            "-mmacosx-version-min=\"$readonly_deployment_target\"",
            "--ld-path=\"$ld_tool\"",
            "-Wl,-reproducible",
            "-Wl,-install_name",
            "build_once first",
            "build_once second",
            "package_once first",
            "package_once second",
            "first_inventory=",
            "second_inventory=",
            "if [ \"$first_inventory\" != \"$second_inventory\" ]; then",
            "cmp -s",
            "shasum -a 256",
            "Mach-O 64-bit",
            "otool -hv",
            "MH_MAGIC_64",
            "EXECUTE",
            "DYLIB",
            "cmd LC_UUID",
            "cmd LC_BUILD_VERSION",
            "platform 1",
            "tool 3",
            "version $readonly_ld_build_version",
            "otool -D",
            "load_commands=$(otool -l \"$binary\")",
            "[ \"$(printf '%s\\n' \"$load_commands\" | sed -n '1p')\" != \"$binary:\" ]",
            "printf '%s\\n' \"$load_commands\" | sed '1d' | grep -E 'LC_RPATH|@loader_path|@executable_path|/private/|/Users/|/Volumes/|target/'",
            "LC_RPATH|@loader_path|@executable_path|/private/|/Users/|/Volumes/|target/",
            "otool -L",
            "actual_executable_images",
            "expected_executable_images='/usr/lib/libSystem.B.dylib\n/System/Library/Frameworks/Security.framework/Versions/A/Security\n/System/Library/Frameworks/CoreFoundation.framework/Versions/A/CoreFoundation\n/usr/lib/libiconv.2.dylib'",
            "sorted_images() { printf '%s\\n' \"$1\" | LC_ALL=C sort -u; }",
            "if [ \"$(sorted_images \"$actual_executable_images\")\" != \"$(sorted_images \"$expected_executable_images\")\" ]; then",
            "if [ \"$(sorted_images \"$actual_provider_images\")\" != \"$(sorted_images \"$expected_provider_images\")\" ]; then",
            "actual_provider_images",
            "nm -gjU",
            "actual_provider_exports",
            "expected_provider_exports='_spx_5a653213b03a1a7d61b5933a954200f3c0975fcc1e8124f5_execute_v3\n_spx_84dc09e6c06af70917351f0b1c505ce890c18b824a779631_descriptor_v3\n_spx_8bf5c6f35e6d3d9de4960be48d51de61f572376449412e37_settle_v3'",
            "actual_app_exports",
            "expected_inventory=",
            "find \"$app\" -type l",
            "SEMAPRAX_DESKTOP_V3_OK platform=macos",
        ],
    )?;
    let build_once = source
        .split_once("build_once() {")
        .and_then(|(_, suffix)| suffix.split_once("\n}\n\npackage_once() {"))
        .map(|(body, _)| body)
        .ok_or_else(|| "macOS: missing exact build_once function boundary".to_owned())?;
    require_ordered(
        build_once,
        &[
            "--bin private-desktop-v3-app -- -C link-arg=-Wl,-no_adhoc_codesign",
            "--bin private-desktop-macho-uuid -- \\",
        ],
    )?;
    let package_once = source
        .split_once("package_once() {")
        .and_then(|(_, suffix)| suffix.split_once("\n}\n\ncd \"$repo\""))
        .map(|(body, _)| body)
        .ok_or_else(|| "macOS: missing exact package_once function boundary".to_owned())?;
    require_ordered(
        package_once,
        &[
            "cp \"$build/SemapraxPrivate\" \"$app/Contents/MacOS/SemapraxPrivate\"",
            "codesign --force --sign - --timestamp=none \\",
            "--identifier \"$readonly_app_signature_id\" \"$app\"",
            "codesign --verify --strict \"$app\"",
        ],
    )?;
    require_ordered(
        source,
        &[
            "build_once first",
            "build_once second",
            "for artifact in",
            "package_once first",
            "package_once second",
            "first_inventory=",
            "cmp -s \"$first_app/$relative\" \"$second_app/$relative\"",
            "cp -R \"$first_app\" \"$output/SemapraxPrivate.app\"",
            "codesign --verify --strict \"$app\"",
        ],
    )
}

fn windows_contract(source: &str) -> Result<(), String> {
    for forbidden in ["\n    clang -std=c11", "-fuse-ld=lld"] {
        if source.contains(forbidden) {
            return Err(format!(
                "forbidden ambient Windows linker fallback: {forbidden}"
            ));
        }
    }
    require_all(
        "Windows",
        source,
        &[
            "Lock 'rust.version'",
            "Lock 'rust.commit'",
            "Lock 'rust.llvm'",
            "$expectedRustLine",
            "Rust pin mismatch",
            "host: x86_64-pc-windows-msvc",
            "Lock 'windows.clang.version'",
            "$clangPath -dumpmachine",
            "Get-Command clang.exe",
            "Get-Command llvm-readobj.exe",
            "Get-Command lld-link.exe",
            "$llvmReadObjPath --version",
            "$lldLinkPath --version",
            "& $clangPath -std=c11",
            "-c $sourceFile -o $providerObject",
            "$providerLinkArguments = @('/dll', '/Brepro', '/nodefaultlib', '/noimplib', '/subsystem:console', '/machine:x64', '/WX'",
            "\"/out:$providerFile\", $providerObject) + $providerLibraries",
            "& $lldLinkPath @providerLinkArguments",
            "windows.vswhere.version",
            "windows.visual-studio.major",
            "$visualStudioMajor -notmatch '^(0|[1-9][0-9]*)$'",
            "$visualStudioVersion -notmatch '^(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)\\.(0|[1-9][0-9]*)$'",
            "$Matches[1] -ne $visualStudioMajor",
            "windows.msvc.tools.version",
            "windows.link.version",
            "windows.link.alternate-version",
            "windows.link.additional-version",
            "$vcToolsV1452 = Lock 'windows.msvc.tools.v1452-version'",
            "$vcToolsVersion -ne (Lock 'windows.msvc.tools.version') -and $vcToolsVersion -ne $vcToolsV1452",
            "if ($vcToolsVersion -eq $vcToolsV1452) {\n  $linkVersions = @((Lock 'windows.link.v1452-version'), (Lock 'windows.link.v1452-alternate-version'))\n}",
            "Microsoft.VCToolsVersion.default.txt",
            "VC/Tools/MSVC/$vcToolsVersion",
            "bin/Hostx64/x64/link.exe",
            "Incremental Linker Version",
            "$linkVersion = [System.Diagnostics.FileVersionInfo]::GetVersionInfo($linkExe).FileVersion",
            "$linkVersions = @((Lock 'windows.link.version'), (Lock 'windows.link.alternate-version'), (Lock 'windows.link.additional-version'))",
            "$linkVersion -notin $linkVersions",
            "$linkLines = @(& $linkExe '/?' 2>&1)",
            ".TrimStart([char]0xFEFF)",
            "$linkBanner -ne $expectedLinkBanner",
            "usage: LINK \\[options\\] \\[files\\] \\[@commandfile\\]",
            "$linkOutput -match '(?i)fatal error'",
            "Windows Kits\\Installed Roots",
            "windows.sdk.version",
            "Lib/$sdkVersion",
            "Assert-ExactLibrary",
            "import library is not a COFF archive",
            "windows.provider.libraries",
            "libcmt.lib,libvcruntime.lib,libucrt.lib,oldnames.lib,ucrt.lib,kernel32.lib",
            "Assert-ExactLibrary (Join-Path $vcLibRoot 'libcmt.lib') $vcLibRoot",
            "Assert-ExactLibrary (Join-Path $vcLibRoot 'libvcruntime.lib') $vcLibRoot",
            "Assert-ExactLibrary (Join-Path $sdkUcrtLibRoot 'libucrt.lib') $sdkUcrtLibRoot",
            "Assert-ExactLibrary (Join-Path $vcLibRoot 'oldnames.lib') $vcLibRoot",
            "Assert-ExactLibrary (Join-Path $sdkUcrtLibRoot 'ucrt.lib') $sdkUcrtLibRoot",
            "Assert-ExactLibrary (Join-Path $sdkUmLibRoot 'kernel32.lib') $sdkUmLibRoot",
            "function Resolve-CanonicalNonReparsePath",
            "[System.IO.Path]::GetPathRoot($full)",
            "$components = @('') +",
            "foreach ($component in $components)",
            "path contains a reparse point",
            "Resolve-CanonicalNonReparsePath (Join-Path ${env:ProgramFiles} 'LLVM/bin') 'LLVM root'",
            "Resolve-CanonicalNonReparsePath (Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe') 'vswhere.exe'",
            "Resolve-CanonicalNonReparsePath $visualStudioRoot 'Visual Studio root'",
            "Resolve-CanonicalNonReparsePath (Join-Path $visualStudioRoot 'VC/Auxiliary/Build/Microsoft.VCToolsVersion.default.txt') 'MSVC tools version file'",
            "Resolve-CanonicalNonReparsePath (Join-Path $visualStudioRoot \"VC/Tools/MSVC/$vcToolsVersion\") 'MSVC tools root'",
            "Resolve-CanonicalNonReparsePath (Join-Path $vcToolsRoot 'bin/Hostx64/x64/link.exe') 'link.exe'",
            "Resolve-CanonicalNonReparsePath (Get-ItemPropertyValue -LiteralPath $kitsRegistry -Name KitsRoot10) 'Windows Kits root'",
            "Resolve-CanonicalNonReparsePath (Join-Path $kitsRoot \"Lib/$sdkVersion\") 'Windows SDK library root'",
            "Resolve-CanonicalNonReparsePath (Join-Path $vcToolsRoot 'lib/x64') 'MSVC x64 library root'",
            "Resolve-CanonicalNonReparsePath (Join-Path $sdkLibRoot 'ucrt/x64') 'Windows SDK UCRT x64 root'",
            "Resolve-CanonicalNonReparsePath (Join-Path $sdkLibRoot 'um/x64') 'Windows SDK UM x64 root'",
            "Resolve-CanonicalNonReparsePath $Path 'import library'",
            "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER",
            "$exactLibraryPath",
            "Windows desktop packaging rejects ambient CARGO_ENCODED_RUSTFLAGS",
            "[System.Environment]::SetEnvironmentVariable('RUSTFLAGS', \"--remap-path-prefix=$targetDirectory=/semaprax-private-desktop-target -C codegen-units=1 -C link-arg=/Brepro\", 'Process')",
            "[System.Environment]::SetEnvironmentVariable('SOURCE_DATE_EPOCH', '1', 'Process')",
            "[System.Environment]::SetEnvironmentVariable('RUSTFLAGS', $previousRustFlags, 'Process')",
            "[System.Environment]::SetEnvironmentVariable('SOURCE_DATE_EPOCH', $previousSourceDateEpoch, 'Process')",
            "cargo run --quiet --locked --offline",
            "cargo build --quiet --locked --offline --release",
            "'/subsystem:console'",
            "Build-Once -Label 'first'",
            "Build-Once -Label 'second'",
            "Assert-ByteEqual",
            "$peOffset = [long](Read-U32 $bytes 0x3c)",
            "$bytes[[int]$peOffset] -ne 0x50",
            "0x8664",
            "0x20b",
            "IMAGE_SUBSYSTEM_WINDOWS_CUI",
            "Get-PeImports",
            "Get-PeExports",
            "$inspectedExeExports = Get-PeExports $exeContract.Image",
            "$inspectedProviderExports = Get-PeExports $providerContract.Image",
            "@($inspectedExeExports.Names).Count -ne 0",
            "@($inspectedProviderExports.Names).Count -ne 3",
            "Assert-SystemImportAllowlist",
            "'bcryptprimitives.dll'",
            "Assert-ExternalManifestIsEffective",
            "Test-PeHasManifestResource",
            "CreateActCtx",
            "ActivateActCtx",
            "Assert-ExactInventory",
            "Assert-NoEmbeddedPath",
            "$llvmReadObjPath --file-headers --coff-imports --coff-exports --coff-resources $Path",
            "SEMAPRAX_DESKTOP_V3_OK platform=windows",
        ],
    )?;
    require_ordered(
        source,
        &[
            "Build-Once -Label 'first'",
            "Build-Once -Label 'second'",
            "Assert-ByteEqual",
            "Assert-ExternalManifestIsEffective",
        ],
    )
}

fn require_all(label: &str, source: &str, needles: &[&str]) -> Result<(), String> {
    for needle in needles {
        if !source.contains(needle) {
            return Err(format!("missing {label} lock: {needle}"));
        }
    }
    Ok(())
}

fn require_ordered(source: &str, needles: &[&str]) -> Result<(), String> {
    let mut offset = 0;
    for needle in needles {
        let relative = source[offset..]
            .find(needle)
            .ok_or_else(|| format!("missing ordered lock: {needle}"))?;
        offset += relative + needle.len();
    }
    Ok(())
}

fn assert_contains_all(label: &str, source: &str, needles: &[&str]) {
    require_all(label, source, needles).unwrap_or_else(|error| panic!("{error}"));
}

fn read(root: &Path, path: &str) -> String {
    fs::read_to_string(root.join(path)).unwrap_or_else(|error| panic!("read {path}: {error}"))
}
