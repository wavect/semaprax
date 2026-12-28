"""One closed literal length and one immutable list head behind semaprax_main."""

import codec_replay as codec
import copy_export

r, need = codec.r, codec.need
IMPORTS = {
    "Frame": (),
    "TextPool": ("Frame",),
    "LiteralExport": ("Frame", "TextPool"),
    "ListCell": ("Frame",),
    "ListExport": ("Frame", "ListCell"),
}
PARTS = [copy_export.MEMORY / f"{name}.lean" for name in IMPORTS]
GENERAL = ["FrameMemory.LiteralExport.certifies", "FrameMemory.ListExport.certifies"]
CASES = ["StackCase6.checked", "StackCase6.exported"]
ASSUMES = [
    "a fresh validated instance with the specified imports, enough engine stack, "
    "exclusive access, no re-entry and faithful execution of the modeled Wasm operations",
    "the Lean kernel, SHA-256, the reference graph and this script are right",
]
LITERAL = dict(
    meaning="the canonical source measures the UTF-8 bytes of one borrowed literal",
    scope="one call of semaprax_main after initialization of the literal pool",
    ends="the call returns 4, including the embedded NUL in the length",
    failures=[],
    assumes=ASSUMES + ["the host does not write through __spx_byte_memory between "
                       "initialization and return"],
    excluded="the memory export, other calls, general UTF-8 decoding and the origin of "
    "the receipt source unless compared with --source",
)
CELL = dict(
    meaning="the canonical source constructs a singleton list and selects its head",
    scope="one call of semaprax_main with a fresh heap and one memory.grow response",
    ends="the call returns 42 on growth, or reaches the failure import on refusal",
    failures=["env.spx_contract_fail(20) when the list cannot obtain the next page"],
    assumes=ASSUMES + ["a single initial page and the specified memory.grow behavior"],
    excluded="the failure import implementation, reuse, general list programs and the "
    "origin of the receipt source unless compared with --source",
)

# Dispatch only. The proof binds every source, name and module byte independently.
PROFILES = {
    "1b2a009a68e626f9773dd63fada4b8b46b2a1b08182335ade41f494014395787": (
        "LiteralExport", LITERAL, 718,
        "ee38246fde9c61f622f902564f2a70d3aa3027253571c89c3c6b462ca746271d",
    ),
    "76e254c9b492755d794517f01f2b3b77e6730ece70c274cf8e0fdfc1a1a030c0": (
        "ListExport", CELL, 850,
        "5ee2ba409720641be4391c3f54d32746b4917ebde65514cc0c71041a9ad65f4d",
    ),
}


def candidate(data, raw, names):
    text = data["source"].encode()
    projection = PROFILES.get(r.sha(text))
    if projection is None:
        return None
    model, claim, size, reference = projection
    expected = ["semaprax_main"]
    if model == "LiteralExport":
        expected.append("__spx_byte_memory")
    if names != expected:
        return None
    copy_export.check_inputs(data, raw, reference, size, model)
    given = f"""
namespace StackCase6
open FrameMemory.{model}
set_option maxRecDepth 16384
set_option maxHeartbeats 6000000
def text : List Nat := {r.array(text)}
def file : List Nat := {r.array(raw)}
def exportName : List Nat := {r.array(names[0].encode())}
"""
    judge = given + "#eval [check text file exportName]\nend StackCase6\n"
    proof = given + """
theorem checked : check text file exportName = true := by decide +kernel
theorem exported : Certified text file exportName := certifies checked
#print axioms checked
#print axioms exported
end StackCase6
"""
    rows = [dict(name=names[0], status="certified", ends="proved")]
    if len(names) == 2:
        rows.append(dict(name=names[1], status="uncertified",
                         reason="the proof covers the entry function only"))
    return rows, judge, proof, claim
