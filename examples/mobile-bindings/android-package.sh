#!/usr/bin/env bash
# Package the verified Kotlin API only. No application or test caller in classes.jar.
set -euo pipefail
tool=$1 source_file=$2 out=$3 archive=$4
shift 4
"$tool" verify "$source_file" "$out" "$@"
[[ ! -e "$archive" && ! -L "$archive" ]] || { echo "output already exists" >&2; exit 1; }
work=$(mktemp -d "${TMPDIR:?}/spx-aar.XXXXXXXX")
export TMPDIR="$work/"
lib=${KOTLIN_LIB:?path to Kotlin 2.0.21 compiler jars}
clang="$ANDROID_HOME/ndk/26.1.10909125/toolchains/llvm/prebuilt/darwin-x86_64/bin/aarch64-linux-android34-clang"
"$clang" -std=c11 -O2 -Wall -Wextra -Werror -fPIC -shared -fvisibility=hidden \
  -Wl,-z,defs -Wl,-z,max-page-size=16384 -Wl,-soname,libsemaprax.so \
  "$out/semaprax.c" "$out/jni.c" -o "$work/libsemaprax.so"
"$JAVA_HOME/bin/java" -Xmx512m "-Djava.io.tmpdir=$work" "-Duser.home=$work" \
  -cp "$lib/*" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler \
  -no-stdlib -no-reflect -jvm-target 1.8 -classpath "$lib/kotlin-stdlib-2.0.21.jar" \
  "$out/Semaprax.kt" -d "$work/classes"
"$tool" verify "$source_file" "$out" "$@"
python3 -IB "$(dirname "$0")/aar.py" "$work/classes" "$work/libsemaprax.so" \
  "$out/consumer-rules.pro" "$archive"
