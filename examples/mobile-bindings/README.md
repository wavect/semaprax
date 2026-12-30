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

This example addresses the client use case in
[Bend issue 2230](https://github.com/bendlang/bend/issues/2230).
Its scope is native scalar calls. Physical devices, app lifecycle,
distribution signing, APK installation, Android Gradle Plugin integration
and Xcode app builds remain untested. The private ownership adapters have separate
[Swift](../../docs/APPLE-SWIFT-OWNERSHIP-V1.md) and
[Kotlin](../../docs/ANDROID-JNI-OWNERSHIP-V1.md) contracts.
