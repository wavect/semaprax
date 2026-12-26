"""Fixed, effectful edit histories from the 9ae2e95f5 print corpus."""

import hashlib
import json
from pathlib import Path

CASES = Path(__file__).resolve().parents[4] / "proofs/kernel-stack/print/cases"
PINS = {
    "broken": "8e2714085a2f147e703543772b678dcae08835a7d1c39b83ded454cc38e9a6a0",
    "exits": "de9444764b84a2fb9e069f38a3cbbbe68dbab1a4a09368fa7f1c85c3a0321c30",
    "nested": "d932552b2ea7e98d165f7ccbbfe7b870bb12a5c85004c94e6c09e0628a3eeb3d",
    "tail": "4468a6656857ee6a4eb8cc48a1e2e407548ce4da62d0ae10c5700f878420de33",
    "twice": "f16721754bf96e5a0e8b81136815d7552fc6bbdb78adbda9511ea4bd7ff1bd90",
}


def histories() -> dict[str, tuple[list[bytes], bytes]]:
    """Construct expected source states independently of the transport codecs."""
    result = {}
    for name, digest in PINS.items():
        path = CASES / (name + ".spx")
        source = path.read_bytes()
        if path.is_symlink() or hashlib.sha256(source).hexdigest() != digest:
            raise ValueError(f"{name}: source drift")
        if name == "nested":
            # The wrong version must pass static checks with the *same*
            # postcondition. Restore the exact bytes in the following round.
            if source.count(b"n + 1") != 1:
                raise ValueError("ambiguous nested edit")
            start = source.index(b"n + 1")
            states = [source, source.replace(b"n + 1", b"n"), source]
            edits = [[[start, start + 5, "n"]], [[start, start + 1, "n + 1"]]]
        else:
            comment = "// reviewed\n"
            states = [source, source + comment.encode()]
            edits = [[[len(source), len(source), comment]]]
        plan = json.dumps(["sha256:" + digest, *edits], separators=(",", ":"))
        result[name] = states, plan.encode() + b"\n"
    return result
