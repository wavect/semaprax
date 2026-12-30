#!/usr/bin/env bash
# No Xcode or Simulator access. Every mismatch must prevent the next action.
set -euo pipefail
export MOCK_ROOT
MOCK_ROOT=$(mktemp -d "${TMPDIR:?}/spx-identity.XXXXXXXX")
trap 'rm -rf -- "$MOCK_ROOT"' EXIT
mkdir "$MOCK_ROOT/RequestDemo.app"
cat > "$MOCK_ROOT/plutil" <<'MOCK'
#!/usr/bin/env bash
case "$2" in
  CFBundleIdentifier) echo "${MOCK_ID:-dev.semaprax.RequestDemo}" ;;
  CFBundleSupportedPlatforms.0) echo "${MOCK_PLATFORM:-iPhoneSimulator}" ;;
  CFBundleExecutable) echo RequestDemo ;;
  *) exit 1 ;;
esac
MOCK
cat > "$MOCK_ROOT/xcrun" <<'MOCK'
#!/usr/bin/env bash
case "$1" in
  lipo) touch "$MOCK_ROOT/inspected"; echo arm64 ;;
  vtool) echo " platform IOSSIMULATOR" ;;
  swiftc) exit 0 ;;
  simctl)
    if [[ "$2" == create ]]; then
      touch "$MOCK_ROOT/created"
      echo booted
    else
      touch "$MOCK_ROOT/acted"
      exit 1
    fi ;;
  *) exit 1 ;;
esac
MOCK
chmod +x "$MOCK_ROOT/plutil" "$MOCK_ROOT/xcrun"
export PATH="$MOCK_ROOT:$PATH"
refuse() {
  if env "$@" bash "$(dirname "$0")/ios-app.sh" "$MOCK_ROOT/RequestDemo.app"; then
    echo "expected identity refusal" >&2
    exit 1
  fi
}
refuse MOCK_ID=other.demo
refuse MOCK_PLATFORM=iPhoneOS
[[ ! -e "$MOCK_ROOT/inspected" ]] || exit 1
refuse
[[ -f "$MOCK_ROOT/created" && ! -e "$MOCK_ROOT/acted" ]] || exit 1
# Exercise launch and termination evidence without a Simulator or OCR.
cat > "$MOCK_ROOT/xcrun" <<'MOCK'
#!/usr/bin/env bash
set -euo pipefail
id=AAAAAAAA-BBBB-CCCC-DDDD-EEEEEEEEEEEE
case "$1" in
  lipo) echo arm64 ;;
  vtool) echo " platform IOSSIMULATOR" ;;
  swiftc)
    out=${@: -1}
    cat > "$out" <<'CHECK'
#!/usr/bin/env bash
n=0; [[ ! -f "$MOCK_ROOT/screens" ]] || n=$(cat "$MOCK_ROOT/screens")
n=$((n + 1)); echo "$n" > "$MOCK_ROOT/screens"
if [[ "$n" == 1 || "$n" == 3 ]]; then exit 0; fi
if [[ "$MOCK_CASE" == badscreen ]]; then exit 2; fi
if [[ "$MOCK_CASE" == stillvisible ]]; then exit 0; fi
exit 1
CHECK
    chmod +x "$out" ;;
  simctl)
    shift
    case "$1" in
      create) echo "$id" ;;
      bootstatus|install|terminate|shutdown|delete) : ;;
      get_app_container) mkdir -p "$MOCK_ROOT/$id/data/app/tmp"; echo "$MOCK_ROOT/$id/data/app" ;;
      launch)
        n=0; [[ ! -f "$MOCK_ROOT/launches" ]] || n=$(cat "$MOCK_ROOT/launches")
        n=$((n + 1)); echo "$n" > "$MOCK_ROOT/launches"
        case "$MOCK_CASE" in
          badlaunch) echo "other.bundle: 123" ;;
          missing) : ;;
          zero) echo "dev.semaprax.RequestDemo: 0" ;;
          overflow) echo "dev.semaprax.RequestDemo: 2147483648" ;;
          extra) printf 'dev.semaprax.RequestDemo: 123\n\n' ;;
          samepid) echo "dev.semaprax.RequestDemo: 123" ;;
          *) echo "dev.semaprax.RequestDemo: $((122 + n))" ;;
        esac ;;
      io) printf x > "${@: -1}" ;;
      *) exit 1 ;;
    esac ;;
  *) exit 1 ;;
esac
MOCK
cat > "$MOCK_ROOT/sleep" <<'MOCK'
#!/usr/bin/env bash
exit 0
MOCK
chmod +x "$MOCK_ROOT/xcrun" "$MOCK_ROOT/sleep"
for scenario in badlaunch missing zero overflow extra badscreen stillvisible samepid; do
  rm -f "$MOCK_ROOT/launches" "$MOCK_ROOT/screens"
  refuse MOCK_CASE="$scenario"
  case "$scenario" in
    samepid) [[ $(cat "$MOCK_ROOT/launches") == 2 && $(cat "$MOCK_ROOT/screens") == 2 ]] || exit 1 ;;
    badscreen|stillvisible) [[ $(cat "$MOCK_ROOT/launches") == 1 && $(cat "$MOCK_ROOT/screens") == 2 ]] || exit 1 ;;
    *) [[ $(cat "$MOCK_ROOT/launches") == 1 && ! -e "$MOCK_ROOT/screens" ]] || exit 1 ;;
  esac
done
rm -f "$MOCK_ROOT/launches" "$MOCK_ROOT/screens"
MOCK_CASE=valid bash "$(dirname "$0")/ios-app.sh" "$MOCK_ROOT/RequestDemo.app"
[[ $(cat "$MOCK_ROOT/launches") == 2 && $(cat "$MOCK_ROOT/screens") == 3 ]] || exit 1
echo "iOS bundle, simulator, launch and termination mismatches refused"
