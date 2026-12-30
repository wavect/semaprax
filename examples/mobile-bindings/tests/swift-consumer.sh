#!/usr/bin/env bash
# Build an independent client from a local SwiftPM dependency.
set -euo pipefail
pkg=${1:?pass the generated Swift package}
work=$(mktemp -d "${TMPDIR:?}/spx-client.XXXXXXXX")
export TMPDIR="$work/" CLANG_MODULE_CACHE_PATH="$work/clang" SWIFT_MODULECACHE_PATH="$work/modules"
cp -R "$pkg" "$work/Bindings"
mkdir -p "$work/Client/Sources/Client"
cat > "$work/Client/Package.swift" <<'MANIFEST'
// swift-tools-version: 5.9
import PackageDescription

let package = Package(
    name: "Client",
    platforms: [.iOS(.v15), .macOS(.v12)],
    dependencies: [.package(path: "../Bindings")],
    targets: [
        .executableTarget(name: "Client", dependencies: [
            .product(name: "SemapraxMobile", package: "Bindings")
        ])
    ]
)
MANIFEST
{
  echo 'import SemapraxMobile'
  cat "$(dirname "$0")/main.swift"
} > "$work/Client/Sources/Client/main.swift"

sdk=$(xcrun --sdk iphonesimulator --show-sdk-path)
xcrun swift build --package-path "$work/Client" --jobs 1 --scratch-path "$work/build" \
  --cache-path "$work/cache" --config-path "$work/config" --security-path "$work/security" \
  --triple arm64-apple-ios15.0-simulator --sdk "$sdk" --product Client
caller="$work/build/debug/Client"
codesign --force --sign - --timestamp=none "$caller"
id=$(xcrun simctl create SemapraxConsumer com.apple.CoreSimulator.SimDeviceType.iPhone-16 \
  com.apple.CoreSimulator.SimRuntime.iOS-26-5)
trap 'xcrun simctl delete "$id"' EXIT
xcrun simctl spawn --standalone -a arm64 "$id" "$caller" | grep -Fx 'mobile Swift bindings ok'
