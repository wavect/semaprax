#!/usr/bin/env bash
# Install only in a newly created simulator addressed by its own UDID.
set -euo pipefail

[[ $# -eq 1 && -d "$1" ]] || { echo "expected Simulator app bundle" >&2; exit 2; }
app=$(cd "$1" && pwd -P)
bundle=dev.semaprax.RequestDemo
[[ $(plutil -extract CFBundleIdentifier raw "$app/Info.plist") == "$bundle" ]] || exit 1
[[ $(plutil -extract CFBundleSupportedPlatforms.0 raw "$app/Info.plist") == iPhoneSimulator ]] || exit 1
[[ $(plutil -extract CFBundleExecutable raw "$app/Info.plist") == RequestDemo ]] || exit 1
[[ $(xcrun lipo -archs "$app/RequestDemo") == arm64 ]] || exit 1
xcrun vtool -show-build "$app/RequestDemo" | grep -Eq '^ *platform IOSSIMULATOR$'

work=$(mktemp -d "${TMPDIR:?}/spx-demo.XXXXXXXX")
export TMPDIR="$work/" CLANG_MODULE_CACHE_PATH="$work/clang"
sim() { xcrun simctl "$@"; }
id=
cleanup() {
  if [[ -n "$id" ]]; then
    sim shutdown "$id" >/dev/null 2>&1 || true
    sim delete "$id" || { echo "could not delete private simulator $id" >&2; exit 1; }
  fi
  rm -rf -- "$work"
}
trap cleanup EXIT
xcrun swiftc -module-cache-path "$work/Modules" "$(dirname "$0")/Screen.swift" -o "$work/check"
created=$(sim create RequestDemo com.apple.CoreSimulator.SimDeviceType.iPhone-16 \
  com.apple.CoreSimulator.SimRuntime.iOS-26-5)
[[ "$created" =~ ^[0-9A-Fa-f]{8}-([0-9A-Fa-f]{4}-){3}[0-9A-Fa-f]{12}$ ]] || exit 1
id=$created
sim bootstatus "$id" -b
sim install "$id" "$app"
# CoreSimulator can only write the capture to some volumes. Start in
# this fresh simulator's own sandbox and move each frame to the test.
container=$(sim get_app_container "$id" "$bundle" data)
[[ "$container" == /*/"$id"/data/* && -d "$container/tmp" ]] || exit 1
screen() {
  local frame
  frame=$(mktemp -d "$container/tmp/screen.XXXXXXXX")
  sim io "$id" screenshot --type=png --display=internal "$frame/app.png"
  [[ -s "$frame/app.png" ]] || exit 1
  mv "$frame/app.png" "$work/frame.png"
}
previous_pid=
launch() {
  local result pid
  sim launch "$id" "$bundle" > "$work/launch.txt"
  result=$(cat "$work/launch.txt")
  [[ "$result" =~ ^dev\.semaprax\.RequestDemo:\ ([0-9]+)$ ]] || return 1
  pid=${BASH_REMATCH[1]}
  [[ "$pid" =~ ^[1-9][0-9]{0,9}$ && "$pid" != "$previous_pid" ]] || return 1
  (( pid <= 2147483647 )) || return 1
  printf '%s: %s\n' "$bundle" "$pid" | cmp -s - "$work/launch.txt" || return 1
  echo "$result"
  previous_pid=$pid
  for ((attempt=0; attempt<12; attempt++)); do
    sleep 1
    screen
    if "$work/check" "$work/frame.png"; then
      echo "iOS demo displayed Ticket 2 complete"
      return 0
    fi
  done
  echo "expected demo label was not observed" >&2
  return 1
}
launch
sim terminate "$id" "$bundle"
sleep 2
screen
status=0
"$work/check" "$work/frame.png" || status=$?
if [[ "$status" != 1 ]]; then
  echo "termination screen was not recognized as a non-demo screen" >&2
  exit 1
fi
launch
