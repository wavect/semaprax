#!/usr/bin/env bash
# Consume a trusted local AAR without access to the generator or the .spx module.
set -euo pipefail
archive=$1 work=$2
mkdir "$work"
lib=${KOTLIN_LIB:?path to Kotlin 2.0.21 compiler jars}
stdlib="$lib/kotlin-stdlib-2.0.21.jar"
java=("$JAVA_HOME/bin/java" -Xmx512m "-Djava.io.tmpdir=$work" "-Duser.home=$work")
unzip -p "$archive" classes.jar > "$work/classes.jar"
unzip -p "$archive" proguard.txt > "$work/consumer.pro"
unzip -p "$archive" jni/arm64-v8a/libsemaprax.so > "$work/libsemaprax.so"
"${java[@]}" -cp "$lib/*" org.jetbrains.kotlin.cli.jvm.K2JVMCompiler \
  -no-stdlib -no-reflect -jvm-target 1.8 -classpath "$stdlib:$work/classes.jar" \
  "$(dirname "$0")/Caller.kt" -d "$work/client.jar"
echo '-keep class dev.semaprax.CallerKt { public static void main(java.lang.String[]); }' > "$work/entry.pro"
"${java[@]}" -cp "$ANDROID_HOME/build-tools/35.0.0/lib/d8.jar" com.android.tools.r8.R8 \
  --release --thread-count 1 --min-api 34 --lib "$ANDROID_HOME/platforms/android-35/android.jar" \
  --lib "$lib/annotations-24.0.1.jar" --pg-conf "$work/consumer.pro" --pg-conf "$work/entry.pro" \
  --pg-map-output "$work/mapping.txt" --output "$work" "$work/client.jar" "$work/classes.jar" "$stdlib"
test -s "$work/classes.dex"
grep -F 'dev.semaprax.Semaprax -> dev.semaprax.Semaprax:' "$work/mapping.txt"
