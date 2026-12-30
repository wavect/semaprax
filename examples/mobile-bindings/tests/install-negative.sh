#!/usr/bin/env bash
# Keep the installer and device guards under test without a real device.
set -euo pipefail
: "${TMPDIR:?set TMPDIR to a disposable directory}"
scratch=$(mktemp -d "${TMPDIR%/}/semaprax-install-negative.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
mkdir -p "$scratch/bin" "$scratch/sdk/build-tools/35.0.0"
: > "$scratch/demo.apk"
cat > "$scratch/sdk/build-tools/35.0.0/aapt2" <<'MOCK'
#!/usr/bin/env bash
printf "package: name='%s' versionCode='1'\n" "${MOCK_PACKAGE:-dev.semaprax.demo}"
MOCK
cat > "$scratch/bin/sleep" <<'MOCK'
#!/usr/bin/env bash
exit 0
MOCK
cat > "$scratch/bin/adb" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
touch "$MOCK_STATE/adb"
[[ "$1" == -s && "$2" == emulator-5554 ]] || exit 1
shift 2
case "$*" in
  'emu avd name') printf 'disposable-test\n' ;;
  'shell getprop ro.product.cpu.abi') printf '%s\n' "${MOCK_ABI:-arm64-v8a}" ;;
  'shell getprop ro.build.version.sdk') printf '35\n' ;;
  'shell pm list packages -u') printf 'package:android\n' ;;
  'shell mktemp -d /data/local/tmp/semaprax.XXXXXX')
    printf '%s\n' "${MOCK_REMOTE:-/data/local/tmp/semaprax.mock123}" ;;
  'push '*) touch "$MOCK_STATE/write"; exit 1 ;;
  'install '*) touch "$MOCK_STATE/write"; printf 'Success\n' ;;
  'shell am start '*)
    if [[ -f "$MOCK_STATE/stopped" ]]; then
      touch "$MOCK_STATE/restarted"
    else
      touch "$MOCK_STATE/started"
    fi ;;
  'shell am force-stop dev.semaprax.demo') touch "$MOCK_STATE/stopped" ;;
  'shell ps -A -o NAME')
    printf 'NAME\ninit\n'
    if [[ ! -f "$MOCK_STATE/stopped" || -f "$MOCK_STATE/restarted" ]]; then
      printf 'dev.semaprax.demo\n'
    fi ;;
  'shell uiautomator dump '*)
    good='<node index="0" text="Ticket 2 complete" class="android.widget.TextView" package="dev.semaprax.demo"/>'
    if [[ ! -f "$MOCK_STATE/restarted" ]]; then
      printf '<hierarchy>%s</hierarchy>\n' "$good" > "$MOCK_STATE/screen"
    else
      touch "$MOCK_STATE/retried"
      case "$MOCK_MODE" in
        stale) exit 1 ;;
        failed) xml='<node text="Binding check failed"/>' ;;
        duplicate) xml="$good$good" ;;
        mixed) xml="$good<node text=\"Binding check failed\"/>" ;;
        wrong_package) xml='<node text="Ticket 2 complete" class="android.widget.TextView" package="other.demo"/>' ;;
        wrong_class) xml='<node text="Ticket 2 complete" class="android.view.View" package="dev.semaprax.demo"/>' ;;
        malformed) printf '<hierarchy>%s' "$good" > "$MOCK_STATE/screen"; exit 0 ;;
        valid) xml="$good" ;;
        *) exit 1 ;;
      esac
      printf '<hierarchy>%s</hierarchy>\n' "$xml" > "$MOCK_STATE/screen"
    fi ;;
  'shell cat '*) cat "$MOCK_STATE/screen" ;;
  'shell rm -f '*) : ;; # Preserve the old hierarchy deliberately.
  'shell rmdir '*) printf 'cleanup\n' >> "$MOCK_STATE/cleanup" ;;
  'uninstall dev.semaprax.demo') printf 'uninstall\n' >> "$MOCK_STATE/cleanup"; printf 'Success\n' ;;
  *) printf 'unexpected mocked adb command\n' >&2; exit 1 ;;
esac
MOCK
chmod +x "$scratch/bin/adb" "$scratch/bin/sleep" "$scratch/sdk/build-tools/35.0.0/aapt2"
export PATH="$scratch/bin:$PATH" ANDROID_HOME="$scratch/sdk" ANDROID_SERIAL=emulator-5554 AVD_NAME=disposable-test
installer="$(dirname "$0")/install.sh"
export MOCK_STATE="$scratch/identities"
mkdir "$MOCK_STATE"
refuse() {
  if "$@" > "$scratch/output" 2>&1; then
    echo "expected an identity refusal" >&2
    exit 1
  fi
  [[ ! -e "$MOCK_STATE/write" && ! -e "$MOCK_STATE/cleanup" ]] || exit 1
}
dex="$(dirname "$0")/android.sh"
refuse env ANDROID_SERIAL=usb-serial bash "$installer" "$scratch/demo.apk"
refuse env ANDROID_SERIAL=usb-serial bash "$dex" run "$scratch"
[[ ! -e "$MOCK_STATE/adb" ]] || exit 1
refuse env MOCK_PACKAGE=other.demo bash "$installer" "$scratch/demo.apk"
refuse env MOCK_ABI=x86_64 bash "$installer" "$scratch/demo.apk"
refuse env MOCK_REMOTE=/bad bash "$installer" "$scratch/demo.apk"
refuse env MOCK_REMOTE=/bad bash "$dex" run "$scratch"
echo "Android device, package, ABI and scratch mismatches refused"
for mode in stale failed duplicate mixed wrong_package wrong_class malformed; do
  export MOCK_MODE="$mode" MOCK_STATE="$scratch/$mode"
  mkdir "$MOCK_STATE"
  if bash "$installer" "$scratch/demo.apk" > "$scratch/output" 2>&1; then
    echo "relaunch accepted a $mode hierarchy" >&2
    exit 1
  fi
  grep -Fxq "expected running demo and TextView were not observed" "$scratch/output" || { cat "$scratch/output" >&2; exit 1; }
  for step in started stopped restarted retried; do
    test -f "$MOCK_STATE/$step" || { echo "missing $step" >&2; exit 1; }
  done
  grep -Fxq cleanup "$MOCK_STATE/cleanup"
  grep -Fxq uninstall "$MOCK_STATE/cleanup"
  if [[ "$mode" == stale ]]; then
    grep -Fq 'Ticket 2 complete' "$MOCK_STATE/screen"
  elif [[ "$mode" == failed || "$mode" == mixed ]]; then
    grep -Fq 'Binding check failed' "$MOCK_STATE/screen"
  fi
  echo "relaunch rejected $mode hierarchy and cleaned up"
done

export MOCK_MODE=valid MOCK_STATE="$scratch/valid"
mkdir "$MOCK_STATE"
bash "$installer" "$scratch/demo.apk" > "$scratch/output" 2>&1
[[ $(grep -c 'Android demo displayed Ticket 2 complete' "$scratch/output") == 2 ]] || exit 1
for step in started stopped restarted retried; do test -f "$MOCK_STATE/$step"; done
grep -Fxq cleanup "$MOCK_STATE/cleanup"
grep -Fxq uninstall "$MOCK_STATE/cleanup"
echo "relaunch accepted two fresh valid hierarchies and cleaned up"
