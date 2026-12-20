"""Compare the reproducible fields of a fresh Linux replay with the published record."""

from pathlib import Path
import sys

from common import REPO_ROOT, dumps, strict_json

EXAMPLES = REPO_ROOT / "proofs/postfix"


def stable(data, kind):
    record = strict_json(data, kind)
    # Native linkage and the runner's installed tool binaries can vary by image.
    # Preserve these fingerprints in the original records for diagnosis.
    replay = record["replay"] if kind == "linux" else record
    replay.pop("translator")
    if kind == "linux":
        replay.pop("clang")
        replay.pop("node")
        for case in replay["cases"]:
            case.pop("native")
    return dumps(record)


def verify(kind, path):
    expected = stable((EXAMPLES / f"{kind}-observations.json").read_bytes(), kind)
    actual = stable(path.read_bytes(), kind)
    if actual != expected:
        raise SystemExit(f"{kind} response differs from the published observations")


if __name__ == "__main__":
    grammar, linux = sys.argv[1:]
    verify("grammar", Path(grammar))
    verify("linux", Path(linux))
