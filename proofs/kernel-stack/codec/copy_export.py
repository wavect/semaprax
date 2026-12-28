"""Private-frame scalar exports of exact Copy sources. No general memory admission."""

import json

import codec_replay as codec

r, need = codec.r, codec.need
MEMORY = codec.STACK / "memory"
IMPORTS = {
    "Frame": (),
    "CopyFrame": ("Frame",),
    "CopyWorker": ("CopyFrame",),
    "CopyExport": ("CopyWorker",),
    "SumWorker": ("CopyWorker",),
    "SumExport": ("CopyExport", "SumWorker"),
}
PARTS = [MEMORY / f"{name}.lean" for name in IMPORTS]
GENERAL = [
    f"FrameMemory.{profile}.{theorem}"
    for profile in ("CopyExport", "SumExport")
    for theorem in ("agrees", "certifies")
]
CASES = ["StackCase5.checked", "StackCase5.exported"]
CLAIM = dict(
    meaning="the canonical source constructs a Pair with one i64 and returns its left field",
    scope="one call to aff.first on a fresh instance, for every i64 and initial page contents",
    ends="the wrapper returns the input, restores the three globals and preserves memory "
    "outside bytes [65512, 65536)",
    failures=[],
    assumes=[
        "a valid instantiated module with one private page, initial globals 65536, 0, 0, "
        "exclusive execution, no re-entry and enough engine stack",
        "the engine executes the modeled wrapper block and worker instructions faithfully",
        "the Lean kernel, SHA-256, the reference graph and this script are right",
    ],
    excluded="main, other source shapes, reuse and the origin of the receipt source "
    "unless compared with --source",
)

# Dispatch on the exact canonical spelling. Lean independently checks the
# spelling, symbol and complete module. The graph pin only rejects drift in
# the companion graph. No graph field supplies code or a proof premise.
PROFILES = {
    "1d253ca68a0851b6ee9c3ddd57fb9dffa95f63b4f966e03e057afffd4db76286": (
        "copy", "Pair.left",
        "03d10941cb8627d1ba6c082760c438b784162af0fe768e93382a4607891e2715",
    ),
    "4ba3d09ae1234d81edbddc2f4bd110d07150ba668e1844f934fca3f1b7f1aea1": (
        "option", "Option::Some",
        "cc6da9116bdbc8e5ac8a65f3cd7fe4ceaec23d6dbe58ac2848ec3d36d736a5bb",
    ),
    "6e5e50948771f69300e73cd440bec4d349b705375e8c9548369325f71cc15f8c": (
        "result", "Result::Err",
        "992511f2ed38b2b37c3d7b7cf1c6525abc715b373237b38b55c5efed8fcb4797",
    ),
    "d87341bb9a4573f97deb3dc69e210a90650889d7e531c4a047ef9745ba6f5b12": (
        "choice", "Choice::Full",
        "58598c0798d1b3d1e032224afdb5fd9dfc0870501390851ceac015977bbefdff",
    ),
}


def library(parts=PARTS, imports=IMPORTS):
    """Join the checked dependency chain and remove its local imports."""
    chunks = []
    for path in parts:
        prefix = "".join(f"import {name}\n" for name in imports[path.stem]).encode()
        code = r.read(path)
        need(code.startswith(prefix), "unexpected memory library dependency")
        chunks.append(code[len(prefix):])
    return b"\n".join(chunks)


def check_inputs(data, raw, reference, size, kind='Copy'):
    graph = json.dumps(data["graph"], sort_keys=True, separators=(",", ":"), allow_nan=False)
    need(r.sha(graph.encode()) == reference, f"{kind} graph differs from the canonical projection")
    need(len(raw) == size, "the file does not have the code of the source")


def candidate(data, raw, names):
    text = data["source"].encode()
    profile = PROFILES.get(r.sha(text))
    if names != ["spx_scalar_6166662e6669727374"] or profile is None:
        return None
    kind, label, reference = profile
    record = kind == "copy"
    check_inputs(data, raw, reference, 940 if record else 1052)
    model = "CopyExport" if record else "SumExport"
    # Only the fixed table above can supply a constructor name to Lean.
    inputs = ("" if record else f".{kind} ") + "text file exportName"
    claim = CLAIM if record else dict(
        CLAIM,
        meaning=f"the canonical source constructs {label} and extracts its single i64 payload",
        ends="the wrapper returns the input, restores the three globals and preserves memory "
        "outside bytes [65480, 65536)",
    )
    given = f"""
namespace StackCase5
open FrameMemory.{model}
set_option maxRecDepth 16384
set_option maxHeartbeats 6000000
def text : List Nat := {r.array(text)}
def file : List Nat := {r.array(raw)}
def exportName : List Nat := {r.array(names[0].encode())}
"""
    judge = given + f"#eval [check {inputs}]\nend StackCase5\n"
    proof = given + f"""
theorem checked : check {inputs} = true := by decide +kernel
theorem exported : Certified {inputs} := certifies checked
#print axioms checked
#print axioms exported
end StackCase5
"""
    row = dict(name=names[0], status="certified", ends="proved", function="aff.first",
               calls=[], host=[], depth_limit="not reached")
    return [row], judge, proof, claim
