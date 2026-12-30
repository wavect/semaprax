# Call SEMAPRAX from Swift and Kotlin

Use a checked scalar function from an existing app. The
[request reducer](../request-web/requests.spx) accepts the current state,
an event and a ticket. Starting ticket 2 and finishing it yields 10.
A late completion for ticket 1 leaves the request waiting.

```swift
let waiting = try Semaprax.step(0, 0, 2)
let unchanged = try Semaprax.step(waiting, 2, 1)
let visible = try Semaprax.step(unchanged, 2, 2)
```

```kotlin
import dev.semaprax.Semaprax

fun showSecond(): Long {
    val waiting = Semaprax.step(0L, 0L, 2L)
    val unchanged = Semaprax.step(waiting, 2L, 1L)
    return Semaprax.step(unchanged, 2L, 2L)
}
```

## Generate once for both platforms

Run from the repository root with a local Rust toolchain, cached
dependencies and a private scratch directory in `TMPDIR`. Keep the output
directory separate from the app build products.

```sh
ROOT="$(mktemp -d "$TMPDIR/mobile.XXXXXXXX")"
cargo build --offline --locked --example mobile-bindings
TOOL="${CARGO_TARGET_DIR:-target}/debug/examples/mobile-bindings"
"$TOOL" generate examples/request-web/requests.spx "$ROOT/generated" requests.step
"$TOOL" verify examples/request-web/requests.spx "$ROOT/generated" requests.step
```

Select one or more explicit `@id` values. The exported methods use their
SEMAPRAX names and positional arguments. Use lower-case initial ASCII
identifiers. The generator reserves its internal `spxCall` prefix, special
Swift names and JVM object methods. It quotes language keywords.
`generate` requires a fresh directory. If writing fails, discard that
directory. `verify` recomputes all six artifacts, checks exact file
contents and refuses missing, extra or symlinked entries.

## Verify a shared Web and mobile export

The [export checker](../../scripts/graph_review/verify_exports.py)
checks one stable ID across the two packages. Use it before passing
the generated files to a packager. It can check existing output.
Here is a fresh run using the `TOOL`, `ROOT`, and `generated` directory
above. Set `SPX` to an absolute path to the trusted compiler and
`PYTHON` to the [local solver environment](../../scripts/graph_review/VERIFY-CONTRACTS.md#a-checked-example).

```sh
SOURCE=examples/request-web/requests.spx
"$SPX" build "$SOURCE" --target web --export requests.step -o "$ROOT/web"
set -- scripts/graph_review/verify_exports.py --compiler "$SPX" \
  --generator "$(realpath "$TOOL")" --scratch "$ROOT" --source "$SOURCE" \
  --export requests.step --web "$ROOT/web" --mobile "$ROOT/generated"
"$PYTHON" -IB "$@" > "$ROOT/exports.json"
"$PYTHON" -IB "$@" --verify "$ROOT/exports.json" --verdict
```

The checker needs trusted tools, stable local inputs and a private
scratch directory. It takes the following steps.

1. Copy the source bytes. Run `mobile-bindings describe FILE DIRECTORY ID`
   to regenerate all six files in memory. The command emits a description
   only after byte comparison. The source digest, revision, scalar types
   and Wasm digest come from the same generation as the native callers.
2. Rebuild the Web package in private scratch space. Compare all seven
   file digests, including the manifest. Rewriting the JavaScript and
   updating its manifest hash still fails. Check the exported name,
   parameter and return types, graph revision, empty capability list
   and the Wasm digest against the mobile generator.
3. [Prove the source and check uniqueness](../../scripts/graph_review/VERIFY-CONTRACTS.md#check-for-a-second-scalar-answer).
   Require the same source digest and revision, then recheck the inputs
   and tools. Changed inputs, inconclusive proof or two permitted results
   refuse the export check with exit 2 and no receipt. Run the module
   checker directly to inspect an ambiguity or a failed obligation.

The full receipt contains the proof, both file inventories and tool
digests. Replay requires the complete original bytes. The verdict is
available only after replay. It carries no authority. The proof covers
the supported scalar graph. Compilation, native wrappers, packaged
binaries, execution limits and the behavior of host code remain outside
the proof. The Wasm comparison checks agreement between the toolchains
on this input. The native apps do not run that Wasm.

On December 30, 2026 the request example passed with the six files used
to build the two demo apps and the seven Web files from the browser
example. The two toolchains agreed on the 1,107-byte Wasm module.
All 16 source obligations proved and the contract determined a unique
answer. The 8,558-byte receipt used 3,645 o200k_base tokens. Its
256-byte verdict used 84 (tiktoken 0.12.0). The [focused checks](../../scripts/graph_review/test_verify_exports.py)
also exercise a Boolean export and altered artifacts.

## Include a Rust host in the export check

Use this route when the [Rust client](../request-web/consumer.rs), browser
and both mobile clients must agree on one export. Use the same environment
and generated files as [the Web and mobile check](#verify-a-shared-web-and-mobile-export).
Set `SEMAPRAX_INLINE` and `SEMAPRAX_INLINE_BUILDER` to absolute paths to the
trusted [helper and SDK builder](../../crates/semaprax-inline/README.md#run-the-example).

```sh
set -- scripts/graph_review/verify_exports.py --compiler "$SPX" \
  --generator "$(realpath "$TOOL")" --scratch "$ROOT" \
  --source examples/request-web/requests.spx --export requests.step \
  --web "$ROOT/web" --mobile "$ROOT/generated" \
  --rust-source examples/request-web/consumer.rs \
  --inline "$SEMAPRAX_INLINE" --builder "$SEMAPRAX_INLINE_BUILDER"
"$PYTHON" -IB "$@" > "$ROOT/clients.json"
"$PYTHON" -IB "$@" --verify "$ROOT/clients.json" --verdict
```

Supply the last three options together, once each. The v2 check uses the
Rust helper's `--expect-export` to require only the selected declaration
and empty import and capability lists. The SDK must accept the file, and
its source projection must match the same bytes used for the Web and
mobile files. The checker records the Rust host digest, the two additional
tool digests and the selected ID. It runs one scalar proof with uniqueness.
A different valid ID in the same source, an extra selection, a host comment
edit or a substituted tool with identical output failed the focused checks.
The original two-package route still emits v1.

The Rust portion checks the file-backed declaration against the supplied
module. It does not evaluate `build.rs`, check which file Cargo selected
or run the Rust caller. Use the [native test](../request-web/README.md#call-the-same-reducer-from-rust)
separately. As with v1, the receipt grants no authority.

On December 30, 2026 the combined and separate runs agreed on the 16
obligations, unique result and 13 generated files. These counts use
tiktoken 0.12.0 with o200k_base on the exact local JSON bytes, including
the final newline. Tool digests affect token counts.

| Request example | Full receipt tokens | Replay verdict tokens |
| --- | ---: | ---: |
| Rust host alone | 2,854 | 115 |
| Web and mobile alone | 3,643 | 83 |
| All four clients together | 3,882 | 88 |

## Use a local package

Run either helper with the same source, bindings and IDs as above. Choose
a fresh output path outside the generated directory. Both helpers verify
the inputs before and after consuming them. Use a private, stable source
tree, discard partial output on failure and rebuild after editing the source.

```sh
MOBILE=examples/mobile-bindings
SOURCE=examples/request-web/requests.spx
bash "$MOBILE/swift-package.sh" "$TOOL" "$SOURCE" "$ROOT/generated" "$ROOT/Bindings" requests.step
bash "$MOBILE/android-package.sh" "$TOOL" "$SOURCE" "$ROOT/generated" "$ROOT/mobile.aar" requests.step
```

For **iOS**, add the local `Bindings` directory as a package dependency
in Xcode and link the `SemapraxMobile` product. Use `import SemapraxMobile`
above the Swift example. The package uses Swift tools 5.9 and targets
iOS 15 or later. Its C module supplies the header internally. See the
[standalone client manifest](tests/swift-consumer.sh) for SwiftPM use.

For **Android**, use the SDK, NDK, JDK and Kotlin settings [below](#reproduce-the-local-checks)
and Python 3. Copy `mobile.aar` into the app module's `libs` directory.
The archive targets `arm64-v8a` with minimum API 34. Include the Kotlin
standard library in the app. A local AAR has no dependency metadata.

```kotlin
// app/build.gradle.kts
dependencies {
    implementation(files("libs/mobile.aar"))
    implementation("org.jetbrains.kotlin:kotlin-stdlib:2.0.21")
}
```

Call `System.loadLibrary("semaprax")` once before the first Kotlin call.
The archive includes the native library and the consumer rules for R8.
Keep the app's supported ABIs consistent with the bundled library.

## Build the demo apps

Use the packages generated for `requests.step` above. Both apps show
**Ticket 2 complete** only if ticket zero produced the expected contract
error, a stale completion left the request waiting and ticket 2 completed.
The UI is native host code. The request logic comes from one SEMAPRAX
module. Build in fresh copies to keep generated files out of the checkout.

### Android

The [Android project](android/build.gradle) uses the Kotlin API from a
Java Activity. Use Gradle 8.14.3 with Android Gradle Plugin 8.13.0,
Kotlin stdlib 2.0.21 and their dependencies cached. Use the Android
environment [below](#reproduce-the-local-checks), including a fully booted,
unlocked disposable emulator. The [installer](tests/install.sh) checks
the emulator and package identities and refuses a preexisting demo.
It requires the running process and uses [Python 3](tests/validate-hierarchy.py)
to parse a fresh XML hierarchy. Exactly one success label must appear in
the demo's TextView and no failure label may appear. The installer
force-stops the app, waits for the process to disappear, repeats the
launch and display checks and uninstalls its demo on exit.

```sh
cp -R "$MOBILE/android" "$ROOT/android-app"
mkdir "$ROOT/android-app/libs"
cp "$ROOT/mobile.aar" "$ROOT/android-app/libs/"
gradle --offline --no-daemon --max-workers=1 -p "$ROOT/android-app" assembleDebug
APK="$ROOT/android-app/build/outputs/apk/debug/RequestDemo-debug.apk"
"$ANDROID_HOME/build-tools/35.0.0/zipalign" -c -P 16 4 "$APK"
bash "$MOBILE/tests/install.sh" "$APK"
```

For a focused local R8 check, build the `shrunk` variant in the same
disposable copy. It uses the default optimize rules, is non-debuggable and
uses the debug signing key for emulator testing only. Distribution signing
remains unconfigured. Check the 16 KiB alignment, class mapping and
merged consumer rule before installing it on the disposable emulator.

```sh
gradle --offline --no-daemon --max-workers=1 -p "$ROOT/android-app" assembleShrunk
APK="$ROOT/android-app/build/outputs/apk/shrunk/RequestDemo-shrunk.apk"
"$ANDROID_HOME/build-tools/35.0.0/zipalign" -c -P 16 4 "$APK"
MAP="$ROOT/android-app/build/outputs/mapping/shrunk"
grep -Fx '# compiler: R8' "$MAP/mapping.txt"
grep -Fx 'dev.semaprax.Semaprax -> dev.semaprax.Semaprax:' "$MAP/mapping.txt"
grep -F -- '-keep class dev.semaprax.Semaprax' "$MAP/configuration.txt"
bash "$MOBILE/tests/install.sh" "$APK"
```

### iOS

The [SwiftUI app](ios/RequestDemo.swift) links the local SwiftPM product
through its Xcode project. With Xcode selected, compile for the device
SDK without a signing identity.

```sh
cp -R "$MOBILE/ios" "$ROOT/ios-app"
cp -R "$ROOT/Bindings" "$ROOT/ios-app/Bindings"
xcodebuild -project "$ROOT/ios-app/RequestDemo.xcodeproj" -scheme RequestDemo \
  -configuration Release -destination 'generic/platform=iOS' -jobs 1 \
  -derivedDataPath "$ROOT/DerivedData" -disableAutomaticPackageResolution \
  -skipPackageUpdates CODE_SIGNING_ALLOWED=NO COMPILER_INDEX_STORE_ENABLE=NO build
APP="$ROOT/DerivedData/Build/Products/Release-iphoneos/RequestDemo.app"
plutil -extract CFBundleIdentifier raw "$APP/Info.plist"
xcrun vtool -show-build "$APP/RequestDemo"
xcrun lipo -archs "$APP/RequestDemo"
```

For a cold launch test, build the same app for arm64 Simulator. Use an
arm64 Mac with Xcode and the iOS 26.5 runtime. The [test](tests/ios-app.sh)
rejects a device bundle, creates a new iPhone 16 simulator and targets
only its UDID. It boots, installs and launches the app, terminates it,
then launches it again. Each launch must report the demo bundle and a
positive process ID on one line. The second ID must differ from the
first. The test deletes that simulator on exit.

```sh
xcodebuild -project "$ROOT/ios-app/RequestDemo.xcodeproj" -scheme RequestDemo \
  -configuration Release -destination 'generic/platform=iOS Simulator' -jobs 1 \
  -derivedDataPath "$ROOT/SimDerivedData" -disableAutomaticPackageResolution \
  -skipPackageUpdates COMPILER_INDEX_STORE_ENABLE=NO ARCHS=arm64 build
APP="$ROOT/SimDerivedData/Build/Products/Release-iphonesimulator/RequestDemo.app"
bash "$MOBILE/tests/ios-app.sh" "$APP"
```

[Apple Vision](tests/Screen.swift) checks the rendered label locally on
each launch. It requires a single centered success with high confidence
and rejects a recognized failure label. The intervening screen must
contain other high-confidence text and lose the success label. A failed
recognition or unreadable image cannot establish that the label
disappeared. Recognition can fail if the simulator displays
an alert or if the installed text recognition model gives a different
reading. Each screenshot moves from the demo's temporary sandbox to the
private test directory. Cleanup removes both.

### Check refusal paths without a device

Run these two tests separately. They put mock tools in a private directory
and check that a mismatched identity stops the script before installation,
file transfer or use of an unexpected simulator. The Android test also
rejects stale, failed, malformed, duplicate and mixed displays as well
as labels from the wrong package or widget class. The iOS test rejects
malformed launch reports, a repeated process ID, an unreadable screen
or a success still visible after termination. The scripts explicitly
exit on failed identity checks because
macOS Bash 3.2 can continue after a false standalone `[[ ... ]]` under
`set -e`.

```sh
/bin/bash "$MOBILE/tests/ios-negative.sh"
/bin/bash "$MOBILE/tests/install-negative.sh"
```

## Integrate the sources directly

- **iOS** — Add `Semaprax.swift` and `semaprax.c` to the target. Import
  `semaprax.h` from the Objective-C bridging header. The generated Swift
  methods throw `SemapraxFailure` on checked errors.
- **Android** — Add `Semaprax.kt` to the Kotlin sources. Build
  `semaprax.c` and `jni.c` together in a library named `semaprax`.
  Load it once from the app with `System.loadLibrary("semaprax")` before
  calling a method. Use `consumer-rules.pro` to preserve the JNI names
  when shrinking. Catch `dev.semaprax.SemapraxFailure` for checked errors.

Both facades expose a single `Semaprax` namespace. Select all methods
for an app in one generation. No Gradle plugin, Xcode project or runtime
library loader is generated. A build must include the matching files.
A digest over the source, compiler-emitted C and ordered IDs changes
the native symbols when a method body changes. Stale Swift calls then
fail at compile or link time. Stale JNI calls can fail on first use.
Verify before building. File checks assume trusted directories and tools
and do not authenticate a downloaded package.

## What crosses the boundary

The generator resolves the module and checks the
[public scalar export profile](../../docs/WASM-SCALAR-EXPORTS-V1.md)
before generating native code from the same resolved program. This
requires an ordinary verified entry point, explicit identities, no
permits or imports, and at most eight parameters per selected function.
Only non-entry functions taking and returning `i64` and `bool` cross
this bridge. There is no Wasm runtime in either caller. Swift uses
`Int64` and `Bool`. Kotlin uses `Long` and `Boolean`.

Each call gets a fresh status context. A successful call returns a scalar.
On failure the wrapper throws and exposes two numeric properties.
`domain` selects the row below and `code` preserves the SEMAPRAX status
code for the first four rows.

| Domain | Meaning | Example |
| --- | --- | --- |
| 1 | Contract | Code 1 for a failed precondition |
| 2 | Arithmetic | Code 1 for addition overflow |
| 3 | Conversion | Code 1 for an invalid shift count |
| 4 | Runtime | A checked runtime limit |
| 5 | Bridge invariant | Missing status, unknown domain or failed initialization |

The C context stays on the calling thread. No pointer to it survives the
call. The private JNI method writes its single output slot only on success.
The native code runs synchronously. A valid program can still take time
or exhaust platform resources. Keep expensive calls off the UI thread.

## Reproduce the local checks

The [preparation script](tests/prepare.sh) appends three scalar probes
to the request example. It checks selector ordering, an unsupported type,
an effectful import, invalid IDs, entry selection, stale source, altered
JNI code and overwrite refusal. The additional test functions change
the module revision. The original source proof does not cover this build.

```sh
TESTS=examples/mobile-bindings/tests
bash "$TESTS/prepare.sh" "$TOOL" "$ROOT/checks"
OUT="$ROOT/checks/bindings"
```

Run the platforms separately. On an arm64 Mac with Xcode and the iOS
26.5 Simulator runtime, the [Swift check](tests/ios.sh) creates and
deletes a fresh simulator profile. It uses the deprecated standalone
spawn mode without booting simulator services.

```sh
bash "$TESTS/ios.sh" "$OUT"
```

For the [Android check](tests/android.sh), set `JAVA_HOME` to JDK 22,
`ANDROID_HOME` to the SDK and `KOTLIN_LIB` to the directory containing
Kotlin 2.0.21 compiler, stdlib and dependency jars, such as Gradle
8.14.3's `lib`. The script uses NDK 26.1.10909125 on macOS, platform 35
and build tools 35.0.0. Put `adb` on PATH. Set `ANDROID_SERIAL` and
`AVD_NAME` explicitly to a disposable, running API 35 arm64 emulator.
The runner checks both before copying files.

```sh
bash "$TESTS/android.sh" build "$OUT" "$ROOT/android"
bash "$TESTS/android.sh" run "$ROOT/android"
```

To check package consumption, use the same test fixture. The Swift
client depends on a copy of the package. The Android client compiles
against the extracted API and runs after R8 release shrinking with the
archive's rules. Run the Android commands with the emulator settings above.

```bash
MOBILE=examples/mobile-bindings
args=("$TOOL" "$ROOT/checks/checks.spx" "$OUT")
ids=(requests.step checks.positive checks.increment checks.answer)
bash "$MOBILE/swift-package.sh" "${args[@]}" "$ROOT/TestBindings" "${ids[@]}"
bash "$TESTS/swift-consumer.sh" "$ROOT/TestBindings"
bash "$MOBILE/android-package.sh" "${args[@]}" "$ROOT/test.aar" "${ids[@]}"
bash "$TESTS/shrink.sh" "$ROOT/test.aar" "$ROOT/shrunk"
bash "$TESTS/android.sh" run "$ROOT/shrunk"
```

On December 30, 2026 both callers passed locally with the generator
linked to a cached compiler library. The [Swift caller](tests/main.swift)
ran in an arm64 Simulator process. The [Kotlin caller](tests/Caller.kt)
ran as DEX on Android Runtime and called the arm64 library over JNI.
Both exercised the maximum ticket, stale events, checked failures,
subsequent successful calls, boolean values and an export with no
arguments. An arm64 iOS link against a changed implementation refused
the stale symbol.

Both separate package clients also passed. Two Swift package trees
compared byte for byte. Despite a host sysroot warning during linking,
`vtool -show-build` identified the client as IOSSIMULATOR, minimum 15.0,
SDK 26.5. Repacking identical compiled Android inputs yielded identical
AAR bytes. R8 warned of a duplicate JAR manifest resource. All four JNI
names survived shrinking and all four methods ran on ART.

The debug APK passed the 16 KiB ZIP alignment check. Gradle left the
native library unstripped and its bytes matched the AAR. The installed
app displayed **Ticket 2 complete** before and after a force-stop on an
API 35 arm64 emulator. The test uninstalled it. The separate R8 DEX
client ran on that emulator. The debug APK itself was unshrunk.

A second run used the complete `shrunk` APK and the same local AAR.
R8 8.13.6 renamed the exception class and kept the native entry in the
DEX. The merged configuration contained the AAR's consumer rule. The
APK passed 16 KiB ZIP alignment and included the original native library
byte for byte. It displayed **Ticket 2 complete** before and after a
force-stop on an API 35 arm64 emulator. The installer removed the app.

The unsigned Xcode Release bundle contained the Swift method and
generated C symbol. Its executable targeted arm64 iOS 15 with SDK 26.5.
A separate arm64 Simulator Release build displayed **Ticket 2 complete**
on iOS 26.5 both before and after termination, with distinct launch PIDs.
A repeat with the stricter launch check observed processes 38418 and
38545. Vision recognized other text on the intervening screen and the
demo label was absent. The checker rejected
a device bundle and separate failure, duplicate, mixed and empty inputs.

This example addresses the client use case in
[Bend issue 2230](https://github.com/bendlang/bend/issues/2230).
Its scope is native scalar calls. Physical devices, background
resumption, saved state restoration and distribution signing remain untested.
The private ownership adapters have separate
[Swift](../../docs/APPLE-SWIFT-OWNERSHIP-V1.md) and
[Kotlin](../../docs/ANDROID-JNI-OWNERSHIP-V1.md) contracts.
