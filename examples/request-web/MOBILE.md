# The request reducer on Android and iOS

To call the reducer from an app, see [Swift and Kotlin bindings](../mobile-bindings/README.md).

The same compiler-generated C11 ran on two arm64 mobile runtimes. The
[SEMAPRAX entry point](requests.spx) starts ticket 2 after ticket 1 is
retired, ignores ticket 1 finishing late, and finishes ticket 2. That
yields `(2 << 2) | 2`, or **10**. A second program changes the start
ticket to zero. It must fail the ticket precondition before publishing a
result.

| Local target | Valid program | Ticket zero |
| --- | --- | --- |
| Android API 35 Emulator, primary ABI `arm64-v8a` | stdout `10`, exit 0 | empty stdout, exit 70 |
| iOS 26.5 Simulator, arm64 standalone process | stdout `10`, exit 0 | empty stdout, exit 70 |

Both failures reported `requires ticket > 0 && ticket <= 2305843009213693951 in requests.step`
with `state = 4, event = 0, ticket = 0`. The December 30, 2026 run used
the request example from `5f3674a6a` and an existing focused C emitter
built on `4c9c82a98` with local countdown changes later committed
in `e0f162d60`. The compiler emitted 53,223 bytes for each program.
The SHA-256 digests of the C files, in valid then invalid order, were

```text
bf38fd61d6e10914bdec9984fcd70b5a710b939e44adb2a38a85610b60b8bc22
f8267abe53b9ead1d5773f241ea97f9ea0cd98c8c28432982d69961f970be3bb
```

This checks generated scalar code and its native contract failure path.
The Android APK and iOS app, lifecycle, signing for distribution, user
interface and physical hardware are outside this run. The separate
[private Kotlin/JNI](../../docs/ANDROID-JNI-OWNERSHIP-V1.md) and
[private Swift](../../docs/APPLE-SWIFT-OWNERSHIP-V1.md) profiles have
their own toolchain pins and ownership checks. Neither profile is
required for the scalar programs below.

## Emit the two programs once

Use Bash in the repository root, an absolute private scratch directory
in `TMPDIR` and a trusted compiler build. Set `DEPS` to that build's
dependency directory and `RLIB` to its matching SEMAPRAX library.
The [small Rust helper](../../benchmarks/bend2-law-v1/emit_fold.rs)
uses `parse` and `codegen::emit_c`. Keep the same C files for both targets.

```bash
set -eu
work=$(mktemp -d "$TMPDIR/requests-mobile.XXXXXXXX")
rustc --edition 2021 -L "dependency=$DEPS" --extern "semaprax=$RLIB" \
  benchmarks/bend2-law-v1/emit_fold.rs -o "$work/emit"
cp examples/request-web/requests.spx "$work/good.spx"
sed 's/let second = step(4, 0, 2);/let second = step(4, 0, 0);/' \
  "$work/good.spx" > "$work/bad.spx"
grep -F 'let second = step(4, 0, 0);' "$work/bad.spx"
for v in good bad; do
  "$work/emit" "$work/$v.spx" > "$work/$v.c"
done
shasum -a 256 "$work/good.c" "$work/bad.c"

check_pair() {
  "$1" good > "$work/result"
  printf '10\n' | cmp - "$work/result"
  code=0
  "$1" bad > "$work/result" 2> "$work/error" || code=$?
  test "$code" = 70
  test ! -s "$work/result"
  grep -F 'requires ticket > 0 && ticket <= 2305843009213693951 in requests.step' "$work/error"
  grep -F 'state = 4, event = 0, ticket = 0' "$work/error"
}
```

## Android Emulator

Use an isolated, running API 35 arm64 virtual device. Set `ANDROID_SERIAL`
to its explicit `emulator-<port>` serial and `AVD_NAME` to its name.
The local run used the Google Play API 35 arm64 image revision 9,
NDK 26.1.10909125 and an API 34 minimum for this executable.

```bash
(
  [[ "$ANDROID_SERIAL" =~ ^emulator-[0-9]+$ ]]
  device() { adb -s "$ANDROID_SERIAL" "$@"; }
  device emu avd name | tr -d '\r' | grep -Fx -- "$AVD_NAME"
  device shell getprop ro.product.cpu.abi | grep -Fx arm64-v8a
  device shell getprop ro.build.version.sdk | grep -Fx 35
  clang="$ANDROID_HOME/ndk/26.1.10909125/toolchains/llvm/prebuilt/darwin-x86_64/bin/aarch64-linux-android34-clang"
  remote=$(device shell mktemp -d /data/local/tmp/semaprax.XXXXXX)
  [[ "$remote" =~ ^/data/local/tmp/semaprax\.[A-Za-z0-9]+$ ]]
  trap 'device shell rm -f "$remote/good" "$remote/bad"; device shell rmdir "$remote"' EXIT
  for v in good bad; do
    "$clang" -std=c11 -O2 "$work/$v.c" -o "$work/$v-android"
    device push "$work/$v-android" "$remote/$v"
    device shell chmod 700 "$remote/$v"
  done
  run_android() { device shell "$remote/$1"; }
  check_pair run_android
)
```

## iOS Simulator

Use Xcode with the 26.5 Simulator runtime installed. This creates a fresh
profile and deletes it on exit. Xcode marks standalone spawn deprecated.
It runs without booting the simulator or connecting to simulator services.
The executable targets iOS 15 or later.

```bash
(
  for v in good bad; do
    xcrun --sdk iphonesimulator clang -std=c11 -O2 -target arm64-apple-ios15.0-simulator \
      "$work/$v.c" -o "$work/$v-ios"
    codesign --force --sign - --timestamp=none "$work/$v-ios"
  done
  id=$(xcrun simctl create SPXChecks com.apple.CoreSimulator.SimDeviceType.iPhone-16 \
    com.apple.CoreSimulator.SimRuntime.iOS-26-5)
  trap 'xcrun simctl delete "$id"' EXIT
  run_ios() { xcrun simctl spawn --standalone -a arm64 "$id" "$work/$1-ios"; }
  check_pair run_ios
)
```
