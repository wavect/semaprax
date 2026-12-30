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
echo "iOS bundle, platform and simulator ID mismatches refused"
