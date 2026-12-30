#!/usr/bin/env bash
# Build the Kotlin caller and shared library before starting the emulator.
set -euo pipefail

build_caller() {
  local out=$1 work=$2
  local lib=${KOTLIN_LIB:?path to Kotlin 2.0.21 compiler jars}
  local stdlib="$lib/kotlin-stdlib-2.0.21.jar"
  local platform="$ANDROID_HOME/platforms/android-35/android.jar"
  local clang="$ANDROID_HOME/ndk/26.1.10909125/toolchains/llvm/prebuilt/darwin-x86_64/bin/aarch64-linux-android34-clang"
  local java=("$JAVA_HOME/bin/java" -Xmx512m "-Djava.io.tmpdir=$work" "-Duser.home=$work")
  mkdir "$work"
  "$clang" -std=c11 -O2 -Wall -Wextra -Werror -fPIC -shared -fvisibility=hidden \
    -Wl,-z,defs -Wl,-z,max-page-size=16384 "$out/semaprax.c" "$out/jni.c" -o "$work/libsemaprax.so"
  "${java[@]}" -cp "$lib/*" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler \
    -no-stdlib -no-reflect -jvm-target 1.8 -classpath "$stdlib" \
    "$out/Semaprax.kt" "$(dirname "$0")/Caller.kt" -d "$work/caller.jar"
  "${java[@]}" -cp "$ANDROID_HOME/build-tools/35.0.0/lib/d8.jar" com.android.tools.r8.D8 \
    --thread-count 1 --min-api 34 --lib "$platform" --output "$work" "$work/caller.jar" "$stdlib"
}

device() { adb -s "$ANDROID_SERIAL" "$@"; }

run_caller() {
  local work=$1
  [[ "${ANDROID_SERIAL:?set the disposable emulator serial}" =~ ^emulator-[0-9]+$ ]] || exit 1
  device emu avd name | tr -d '\r' | grep -Fx -- "${AVD_NAME:?set the expected AVD name}"
  device shell getprop ro.product.cpu.abi | grep -Fx arm64-v8a
  device shell getprop ro.build.version.sdk | grep -Fx 35
  remote=$(device shell mktemp -d /data/local/tmp/semaprax.XXXXXX)
  [[ "$remote" =~ ^/data/local/tmp/semaprax\.[A-Za-z0-9]+$ ]] || exit 1
  trap 'device shell rm -f "$remote/classes.dex" "$remote/libsemaprax.so"; device shell rmdir "$remote"' EXIT
  device push "$work/libsemaprax.so" "$work/classes.dex" "$remote/"
  device shell chmod 500 "$remote/libsemaprax.so"
  device shell chmod 400 "$remote/classes.dex"
  device shell dalvikvm -cp "$remote/classes.dex" dev.semaprax.CallerKt "$remote/libsemaprax.so" \
    | grep -Fx 'mobile Kotlin bindings ok'
}

case "$1" in
  build) build_caller "$2" "$3" ;;
  run) run_caller "$2" ;;
  *) exit 2 ;;
esac
