#!/usr/bin/env bash
# Run only against an isolated, newly created simulator profile.
set -euo pipefail
out=${1:?pass the verified bindings directory}
work=$(mktemp -d "${TMPDIR:?}/spx-swift.XXXXXXXX")
export TMPDIR="$work/" CLANG_MODULE_CACHE_PATH="$work/clang"
target=arm64-apple-ios15.0-simulator
sdk=$(xcrun --sdk iphonesimulator --show-sdk-path)
xcrun --sdk iphonesimulator clang -std=c11 -O2 -Wall -Wextra -Werror \
  -target "$target" -isysroot "$sdk" -c "$out/semaprax.c" -o "$work/core.o"
xcrun --sdk iphonesimulator swiftc -sdk "$sdk" -target "$target" \
  -module-cache-path "$work/Modules" -import-objc-header "$out/semaprax.h" \
  "$out/Semaprax.swift" "$(dirname "$0")/main.swift" "$work/core.o" -o "$work/caller"
codesign --force --sign - --timestamp=none "$work/caller"
id=$(xcrun simctl create SemapraxBindings com.apple.CoreSimulator.SimDeviceType.iPhone-16 \
  com.apple.CoreSimulator.SimRuntime.iOS-26-5)
trap 'xcrun simctl delete "$id"' EXIT
xcrun simctl spawn --standalone -a arm64 "$id" "$work/caller" | grep -Fx 'mobile Swift bindings ok'
