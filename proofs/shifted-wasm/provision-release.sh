#!/bin/sh
# Provision only the pinned compiler. The offline phase gets no credentials.
set -eu
dir=${1:?supply an empty directory}
test -d "$dir" && test -z "$(ls -A "$dir")" || exit 2
cd "$dir"
case "$(uname -s)-$(uname -m)" in
  Linux-x86_64)
    target=x86_64-unknown-linux-gnu
    hash=a3d9459ef89b6e212b16ef6fdc405f097dde57ac7a88b0da9eee01a0d577d536 ;;
  Darwin-arm64)
    target=aarch64-apple-darwin
    hash=1e6e28ce853952889217e3ac14e8a5440046c5c2ff2d809e8e3987fb96440e21 ;;
  *) echo "Unavailable release lane" >&2; exit 2 ;;
esac
pkg=semaprax-v0.10.1-$target
att=release-attestation-$target.json
root=65ca537f6ed8a47fd0e560c421baa1f6c1efb8b25fc200d8c5c02c0e92eb2b9c
commit=d3fa1dab70a5e900e6b0c8e69c17ae3a0f51c4cd
gh release download v0.10.1 --repo wavect/semaprax -p "$pkg.tar.gz" -p "$att" \
  -p SHA256SUMS -p release-manifest.json -p trusted_root.jsonl
printf '%s  %s\n' "$hash" "$pkg.tar.gz" "$root" trusted_root.jsonl | shasum -a 256 -c -
python3 -I - "$pkg.tar.gz" "$hash" "$commit" "$target" <<'PY'
import json, os, sys
name, digest, commit, target = sys.argv[1:]
def check(ok):
    if not ok:
        raise ValueError("unapproved release inventory")
m = json.load(open("release-manifest.json"))
check((m["schema"], m["tag"], m["commit"]) == ("semaprax.release-manifest.v1", "v0.10.1", commit))
check([e for e in m["artifacts"] if e["name"] == name] == [
    dict(name=name, digest="sha256:" + digest, platform=target, size=os.stat(name).st_size)])
check([s.split() for s in open("SHA256SUMS") if s.split()[-1] == name] == [[digest, name]])
PY
gh attestation verify "$pkg.tar.gz" --bundle "$att" --custom-trusted-root trusted_root.jsonl \
  --repo wavect/semaprax --signer-workflow wavect/semaprax/.github/workflows/ci.yml \
  --source-digest "$commit" --source-ref refs/tags/v0.10.1 --deny-self-hosted-runners \
  --format json >verified.json
tar -xzf "$pkg.tar.gz" "$pkg/semaprax"
mv "$pkg/semaprax" semaprax
