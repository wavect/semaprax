#!/usr/bin/env bash
# Install only on the explicitly named disposable Android emulator.
set -euo pipefail

[[ $# -eq 1 && -f "$1" ]] || { echo "expected one APK path" >&2; exit 2; }
[[ "${ANDROID_SERIAL:?set the disposable emulator serial}" =~ ^emulator-[0-9]+$ ]] || exit 1
: "${AVD_NAME:?set the expected AVD name}"
device() { adb -s "$ANDROID_SERIAL" "$@"; }
device emu avd name | tr -d '\r' | grep -Fx -- "$AVD_NAME"
[[ "$(device shell getprop ro.product.cpu.abi | tr -d '\r')" == arm64-v8a ]] || exit 1
[[ "$(device shell getprop ro.build.version.sdk | tr -d '\r')" == 35 ]] || exit 1
package=dev.semaprax.demo
manifest=$("${ANDROID_HOME:?}/build-tools/35.0.0/aapt2" dump badging "$1")
[[ "$manifest" == "package: name='$package' "* ]] || exit 1
packages=$(device shell pm list packages -u | tr -d '\r')
[[ "$packages" == *"package:android"* ]] || exit 1
if grep -Fxq "package:$package" <<< "$packages"; then
  echo "refusing to replace an installed demo package" >&2
  exit 1
fi
remote=$(device shell mktemp -d /data/local/tmp/semaprax.XXXXXX)
[[ "$remote" =~ ^/data/local/tmp/semaprax\.[A-Za-z0-9]+$ ]] || exit 1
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
read_processes() {
  # Require a complete command and the expected header even when checking absence.
  processes=$(device shell ps -A -o NAME | tr -d '\r')
  grep -Eq '^NAME[[:space:]]*$' <<< "$processes"
}
observe_screen() {
  device shell am start -W -n "$package/.MainActivity" >/dev/null
  for ((attempt=0; attempt<20; attempt++)); do
    # Remove the old dump before every attempt; a failed dump cannot reuse it.
    device shell rm -f "$remote/screen.xml"
    read_processes
    if grep -Fxq "$package" <<< "$processes" &&
       device shell uiautomator dump "$remote/screen.xml" >/dev/null 2>&1; then
      hierarchy=$(device shell cat "$remote/screen.xml")
      if grep -Eq '<node [^>]* text="Ticket 2 complete"[^>]* class="android[.]widget[.]TextView"[^>]* package="dev[.]semaprax[.]demo"' <<< "$hierarchy"; then
        echo "Android demo displayed Ticket 2 complete"
        return 0
      fi
    fi
    sleep 1
  done
  echo "expected running demo and TextView were not observed" >&2
  return 1
}

observe_screen
device shell am force-stop "$package"
for ((attempt=0; attempt<20; attempt++)); do
  read_processes
  if ! grep -Fxq "$package" <<< "$processes"; then
    observe_screen
    exit 0
  fi
  sleep 1
done
echo "demo process remained running after force-stop" >&2
exit 1
