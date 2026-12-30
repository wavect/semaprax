#!/usr/bin/env bash
# From the repository root, generate a fresh fixture and check its failure cases.
set -euo pipefail
tool=${1:?pass the mobile-bindings executable}
work=${2:?pass a fresh directory name}
mkdir "$work"
source_file="$work/checks.spx"
out="$work/bindings"
cat examples/request-web/requests.spx "$(dirname "$0")/extra.spx.inc" > "$source_file"
ids=(requests.step checks.positive checks.increment checks.answer)
"$tool" generate "$source_file" "$out" "${ids[@]}"
"$tool" verify "$source_file" "$out" checks.answer checks.increment requests.step checks.positive

refuse() {
  local error=$1
  shift
  if "$tool" "$@" > "$work/stdout" 2> "$work/stderr"; then
    echo "unexpected acceptance: $*" >&2
    exit 1
  fi
  grep -F "$error" "$work/stderr"
  test ! -s "$work/stdout"
  test ! -e "$work/rejected"
}
refuse "no function has the identity" generate "$source_file" "$work/rejected" step
refuse "more than once" generate "$source_file" "$work/rejected" requests.step requests.step
refuse "entry point" generate "$source_file" "$work/rejected" requests.main
refuse "require i64 or bool" generate examples/integers_i32.spx "$work/rejected" sum.pair
refuse "permit" generate examples/calculator-rust/functions/math.spx "$work/rejected" calculator.apply
sed 's/    42$/    43/' "$source_file" > "$work/changed.spx"
"$tool" generate "$work/changed.spx" "$work/changed" "${ids[@]}"
refuse "stale mobile binding" verify "$work/changed.spx" "$out" "${ids[@]}"
refuse "stale mobile binding" verify "$source_file" "$out" checks.answer
if cmp -s "$out/semaprax.h" "$work/changed/semaprax.h"; then
  echo 'changed body retained stale symbols' >&2
  exit 1
fi
printf '\n' >> "$work/changed/jni.c"
refuse "stale mobile binding jni.c" verify "$work/changed.spx" "$work/changed" "${ids[@]}"
if "$tool" generate "$source_file" "$out" requests.step 2> "$work/exists"; then
  echo 'overwrote an existing directory' >&2
  exit 1
fi
"$tool" verify "$source_file" "$out" "${ids[@]}"

# Check both packaging entry points before any platform toolchain is needed.
for platform in swift android; do
  pack="$(dirname "$0")/../$platform-package.sh"
  if bash "$pack" "$tool" "$work/changed.spx" "$work/changed" "$work/rejected" "${ids[@]}" 2>"$work/stderr"; then
    echo "$platform accepted altered JNI code" >&2
    exit 1
  fi
  grep -F 'stale mobile binding jni.c' "$work/stderr"
  test ! -e "$work/rejected"
done
echo 'mobile projection checks passed'
