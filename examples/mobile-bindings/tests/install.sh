#!/usr/bin/env bash
# Install only on the explicitly named disposable Android emulator.
set -euo pipefail

[[ $# -eq 1 && -f "$1" ]] || { echo "expected one APK path" >&2; exit 2; }
[[ "${ANDROID_SERIAL:?set the disposable emulator serial}" =~ ^emulator-[0-9]+$ ]]
: "${AVD_NAME:?set the expected AVD name}"
device() { adb -s "$ANDROID_SERIAL" "$@"; }
device emu avd name | tr -d '\r' | grep -Fx -- "$AVD_NAME"
[[ "$(device shell getprop ro.product.cpu.abi | tr -d '\r')" == arm64-v8a ]]
[[ "$(device shell getprop ro.build.version.sdk | tr -d '\r')" == 35 ]]
package=dev.semaprax.demo
manifest=$("${ANDROID_HOME:?}/build-tools/35.0.0/aapt2" dump badging "$1")
[[ "$manifest" == "package: name='$package' "* ]]
packages=$(device shell pm list packages -u | tr -d '\r')
[[ "$packages" == *"package:android"* ]]
if grep -Fxq "package:$package" <<< "$packages"; then
  echo "refusing to replace an installed demo package" >&2
  exit 1
fi
remote=$(device shell mktemp -d /data/local/tmp/semaprax.XXXXXX)
[[ "$remote" =~ ^/data/local/tmp/semaprax\.[A-Za-z0-9]+$ ]]
installed=false
cleanup() {
  device shell rm -f "$remote/screen.xml" || echo "failed to remove hierarchy" >&2
  device shell rmdir "$remote" || echo "failed to remove scratch directory" >&2
  if [[ "$installed" == true ]]; then
    device uninstall "$package" | grep -Fx Success || { echo "failed to uninstall demo package" >&2; exit 1; }
  fi
}
trap cleanup EXIT
# A failed or partial installation must never trigger deletion of a preexisting app.
device install "$1" | grep -Fx Success
installed=true
device shell am start -W -n "$package/.MainActivity" >/dev/null
for ((attempt=0; attempt<20; attempt++)); do
  # The hierarchy can contain unrelated UI text; keep it out of logs.
  if ! device shell uiautomator dump "$remote/screen.xml" >/dev/null 2>&1; then
    sleep 1
    continue
  fi
  hierarchy=$(device shell cat "$remote/screen.xml")
  if grep -Eq '<node [^>]* text="Ticket 2 complete"[^>]* class="android[.]widget[.]TextView"[^>]* package="dev[.]semaprax[.]demo"' <<< "$hierarchy"; then
    echo "Android demo displayed Ticket 2 complete"
    exit 0
  fi
  sleep 1
done
echo "expected demo TextView was not observed" >&2
exit 1
