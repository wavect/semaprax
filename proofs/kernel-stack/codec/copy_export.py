"""One exact source and its private-frame scalar export. No general memory admission."""

import json

import codec_replay as codec

r, need = codec.r, codec.need
PARTS = [codec.STACK / "memory" / f"{name}.lean"
         for name in ("Frame", "CopyFrame", "CopyWorker", "CopyExport")]
GENERAL = ["FrameMemory.CopyExport.agrees", "FrameMemory.CopyExport.certifies"]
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
SOURCE = "1d253ca68a0851b6ee9c3ddd57fb9dffa95f63b4f966e03e057afffd4db76286"
GRAPH = "03d10941cb8627d1ba6c082760c438b784162af0fe768e93382a4607891e2715"


def library():
    """Join just this closed chain, checking each internal import before removing it."""
    chunks = [r.read(PARTS[0])]
    for parent, path in zip(PARTS, PARTS[1:]):
        prefix = f"import {parent.stem}\n".encode()
        code = r.read(path)
        need(code.startswith(prefix), "unexpected Copy library dependency")
        chunks.append(code[len(prefix):])
    return b"\n".join(chunks)


def candidate(data, raw, names):
    text = data["source"].encode()
    if names != ["spx_scalar_6166662e6669727374"] or r.sha(text) != SOURCE:
        return None
    graph = json.dumps(data["graph"], sort_keys=True, separators=(",", ":"), allow_nan=False)
    need(r.sha(graph.encode()) == GRAPH, "Copy graph differs from the canonical projection")
    need(len(raw) == 940, "the file does not have the code of the source")
    given = f"""
namespace StackCase5
open FrameMemory.CopyExport
set_option maxRecDepth 16384
set_option maxHeartbeats 6000000
def text : List Nat := {r.array(text)}
def file : List Nat := {r.array(raw)}
def exportName : List Nat := {r.array(names[0].encode())}
"""
    judge = given + "#eval [check text file exportName]\nend StackCase5\n"
    proof = given + """
theorem checked : check text file exportName = true := by decide +kernel
theorem exported : Certified text file exportName := certifies checked
#print axioms checked
#print axioms exported
end StackCase5
"""
    row = dict(name=names[0], status="certified", ends="proved", function="aff.first",
               calls=[], host=[], depth_limit="not reached")
    return row, judge, proof
