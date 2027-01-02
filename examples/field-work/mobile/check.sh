#!/usr/bin/env bash
# Link and run the Swift and Kotlin/JNI callers as macOS host processes.
# This is not an iOS, Android, simulator, emulator or device result.
#
#   bash check.sh GENERATED_BINDINGS FRESH_WORK_DIRECTORY
#
# Needs Xcode command-line tools, JAVA_HOME and KOTLIN_LIB (a directory with
# the Kotlin 2.0.21 compiler, stdlib and dependency jars). Downloads nothing.
set -euo pipefail

[[ $# -eq 2 ]] || { echo 'usage: check.sh GENERATED_BINDINGS FRESH_WORK_DIRECTORY' >&2; exit 2; }
[[ "$(uname -s)" == Darwin ]] || { echo 'macOS host only' >&2; exit 2; }
here=$(cd "$(dirname "$0")" && pwd -P)
out=$(cd "$1" && pwd -P)
for file in semaprax.c semaprax.h jni.c Semaprax.swift Semaprax.kt; do
  [[ -f "$out/$file" && ! -L "$out/$file" ]] || { echo "missing generated $file" >&2; exit 1; }
done

if [[ -e "$2" || -L "$2" ]]; then
  [[ -d "$2" && ! -L "$2" ]] || { echo 'work path is not a directory' >&2; exit 1; }
  [[ -z "$(ls -A "$2")" ]] || { echo 'work directory is not empty' >&2; exit 1; }
else
  mkdir "$2"
fi
work=$(cd "$2" && pwd -P)
mkdir "$work/tmp" "$work/swift" "$work/jvm" "$work/jvm/home"
export TMPDIR="$work/tmp/" CLANG_MODULE_CACHE_PATH="$work/swift/clang"

java_home=${JAVA_HOME:?set JAVA_HOME to a JDK}
lib=${KOTLIN_LIB:?path to Kotlin 2.0.21 compiler jars}
stdlib="$lib/kotlin-stdlib-2.0.21.jar"
[[ -x "$java_home/bin/java" ]] || { echo 'JAVA_HOME has no bin/java' >&2; exit 1; }
[[ -f "$java_home/include/jni.h" ]] || { echo 'JAVA_HOME has no include/jni.h' >&2; exit 1; }
[[ -f "$stdlib" ]] || { echo 'KOTLIN_LIB has no kotlin-stdlib-2.0.21.jar' >&2; exit 1; }
java=("$java_home/bin/java" -Xmx512m "-Djava.io.tmpdir=$work/tmp" "-Duser.home=$work/jvm/home")
sdk=$(xcrun --sdk macosx --show-sdk-path)

echo "host: macOS $(sw_vers -productVersion) ($(sw_vers -buildVersion)) $(uname -m)"
echo "sdk: $sdk"
echo "clang: $(xcrun clang --version | head -n 1)"
echo "swiftc: $(xcrun swiftc --version 2>&1 | head -n 1)"
echo "java: $("${java[@]}" -version 2>&1 | head -n 1)"
echo "kotlinc: $("${java[@]}" -cp "$lib/*" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler -version 2>&1 | head -n 1)"

# Swift caller linked against the generated C.
xcrun clang -std=c11 -O2 -Wall -Wextra -Werror -fPIC -fvisibility=hidden -isysroot "$sdk" \
  -c "$out/semaprax.c" -o "$work/swift/core.o"
xcrun swiftc -sdk "$sdk" -module-cache-path "$work/swift/Modules" \
  -import-objc-header "$out/semaprax.h" \
  "$out/Semaprax.swift" "$here/main.swift" "$work/swift/core.o" -o "$work/swift/caller"
swift_line=$("$work/swift/caller")
[[ "$swift_line" == 'field snapshot Swift ok' ]] || { echo 'Swift caller failed' >&2; exit 1; }
echo "$swift_line"

# Kotlin caller on the host JVM, calling the generated C over JNI.
xcrun clang -std=c11 -O2 -Wall -Wextra -Werror -fPIC -dynamiclib -fvisibility=hidden \
  -isysroot "$sdk" -isystem "$java_home/include" -isystem "$java_home/include/darwin" \
  "$work/swift/core.o" "$out/jni.c" -o "$work/jvm/libsemaprax.dylib"
"${java[@]}" -cp "$lib/*" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler \
  -no-stdlib -no-reflect -jvm-target 1.8 -classpath "$stdlib" \
  "$out/Semaprax.kt" "$here/Caller.kt" -d "$work/jvm/caller.jar"
kotlin_line=$("${java[@]}" -cp "$work/jvm/caller.jar:$stdlib" dev.semaprax.CallerKt \
  "$work/jvm/libsemaprax.dylib")
[[ "$kotlin_line" == 'field snapshot Kotlin ok' ]] || { echo 'Kotlin caller failed' >&2; exit 1; }
echo "$kotlin_line"

echo 'field-work host bindings ok (macOS)'
