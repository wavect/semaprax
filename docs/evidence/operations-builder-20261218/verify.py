"""Reproduce the exact Operations wire changes from the previous complete fixtures."""
from hashlib import sha256
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
EVIDENCE = HERE.parent
UNIT = (ROOT / "src/source_reflows/unit_wire_pins.rs").read_text()
PUBLIC = (ROOT / "tests/workspace/semantic_operations.rs").read_text()
MACOS = (ROOT / "tests/workspace/pin_capture/macos_reporting.rs").read_text()


def digest(body, kind=None):
    domain = f"semaprax.semantic-workspace-operations-{kind}.artifact-digest.v1\0" if kind else ""
    return "sha256:" + sha256(domain.encode() + body).hexdigest()


def verify(previous, pins, capture=None):
    refs = {}
    for kind in ("derivation", "evidence", "verification", "application"):
        name = f"{kind}.json"
        old = (previous / name).read_bytes()
        new = old
        if kind == "derivation":
            used = json.loads(old)["budget"]["used_operations_builder_bytes"]
            field = b'"used_operations_builder_bytes":'
            refs[field + str(used).encode()] = field + str(used - 284).encode()
        for before, after in refs.items():
            assert new.count(before) == 1, (previous, kind, before)
            new = new.replace(before, after)
        if kind == "derivation":
            refs.clear()
        if kind in ("derivation", "evidence"):
            refs[digest(old, kind).encode()] = digest(new, kind).encode()
        domain = "derivation" if kind == "derivation" else None
        assert digest(new, domain) in pins, (previous, kind)
        if capture:
            assert new == (HERE / capture / name).read_bytes(), (capture, kind)


for layout in ("macos", "portable"):
    verify(EVIDENCE / "unit-wire-bindings-20261105/artifact-successor/operations" / layout, UNIT)
verify(EVIDENCE / "operations-wire-bindings-20261105/portable", PUBLIC)
verify(EVIDENCE / "reporting-wire-parity-20261117/operations", MACOS, "macos")
verify(EVIDENCE / "reporting-wire-x86-20261207/operations", PUBLIC, "x86")
print("Verified 20 Operations pins and eight complete public fixture bodies")
