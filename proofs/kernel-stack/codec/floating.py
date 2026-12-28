"""One pure binary f64 export. Only Lean decides admission and execution."""

import re

import codec_replay as codec
import entries

r, need = codec.r, codec.need
PARTS = [codec.STACK / "float" / name for name in ("Machine.lean", "Exports.lean")]
GENERAL = ["F64Difference.Projected." + name for name in ("agrees", "conditional", "certifies")]
CASES = ["StackCase4.checked", "StackCase4.exported"]
# Only these checker-owned constructor names can enter a Lean declaration.
OPERATIONS = {
    "+": ("add", "addition", 0xA0),
    "-": ("sub", "subtraction", 0xA1),
    "*": ("mul", "multiplication", 0xA2),
    "/": ("div", "division", 0xA3),
}


def claim(operator):
    name, operation, opcode = OPERATIONS[operator]
    return dict(
        meaning=f"the canonical source spells {operation} of two f64 parameters in the "
        "order that the selected Wasm export reads them",
        scope="the single named export, for every pair of 64-bit inputs and incoming call depth",
        ends=f"the wrapper resets depth and returns the engine's f64.{name} (0x{opcode:02x}) "
        "result bits at depth zero",
        failures=[],
        assumes=[
            "the engine validates and instantiates the module and executes the modeled "
            "instructions with enough memory and stack",
            f"the engine implements WebAssembly f64.{name} with exact IEEE 754 {operation} "
            "result bits for non-NaNs, including signed zeros, subnormals and infinities, "
            "and WebAssembly's permitted NaN choices for this call",
            "the Lean kernel, SHA-256 and this script are right",
        ],
        excluded="the implementation of floating-point arithmetic, uncalled function bodies, "
        "and the origin of the receipt source unless compared with --source",
    )


def tail(node, ty):
    body = node["body"]
    need(
        node["identity_origin"] == "explicit"
        and node["return_type_id"] == body["type_id"] == body["tail"]["type_id"] == ty
        and node["effects"] == node["requires_graph"] == node["ensures_graph"] == node["calls"] == []
        and body["kind"] == "block" and body["statements"] == [],
        "not a pure scalar expression",
    )
    return body["tail"]


def declaration(graph):
    """Treat graph fields as hints. Render only validated names and bounded numbers."""
    nodes = [
        n for n in graph["nodes"]
        if n["kind"] == "function" and n["identity_origin"] != "compiler_owned"
    ]
    need(len(nodes) == 2 and graph["permits"] == [], "expected two pure functions")
    main_first = nodes[0]["id"] == graph["entrypoint"]
    main, fn = nodes if main_first else nodes[::-1]
    result = tail(main, "i64")
    need(
        main["name"] == "main" and main["id"] == graph["entrypoint"] and main["params"] == []
        and result["kind"] == "int" and re.fullmatch(r"[0-9]{1,19}", result["value"])
        and int(result["value"]) < 2**63,
        "expected literal main",
    )
    expr = tail(fn, "f64")
    first, second = fn["params"]
    need(
        first["type_id"] == second["type_id"] == "f64"
        and first["ownership_mode"] == second["ownership_mode"] == "value"
        and first["id"] != second["id"]
        and expr["kind"] == "binary" and expr["op"] in OPERATIONS,
        "expected a supported binary f64 operation",
    )

    def parameter(operand):
        need(
            operand["kind"] == "place" and operand["type_id"] == "f64"
            and operand["place"]["projections"] == [],
            "expected direct parameter",
        )
        return operand["place"]["root"]

    left, right = parameter(expr["left"]), parameter(expr["right"])
    pair = first["id"], second["id"]
    need((left, right) in (pair, pair[::-1]), "expected both parameters")
    names = [graph["module"], fn["id"], fn["name"], first["name"], second["name"]]
    operator = expr["op"]
    fields = [*map(r.spelling, names), str(left == second["id"]).lower(),
              r.spelling(main["id"]), str(int(result["value"])), str(main_first).lower(),
              "." + OPERATIONS[operator][0]]
    return fn["id"], "⟨" + ", ".join(fields) + "⟩", operator


def candidate(data, raw, names):
    if len(names) != 1:
        return None
    try:
        stable, decl, operator = declaration(data["graph"])
    except (ValueError, KeyError, TypeError, IndexError):
        return None
    # The same source can export just main. Leave it on the scalar route.
    # Lean independently checks the exact symbol and wrapper in the file.
    if names[0] != entries.PREFIX + stable.encode().hex():
        return None
    given = f"""
namespace StackCase4
open F64Difference.Projected
set_option maxRecDepth 8192
set_option maxHeartbeats 5000000
def d : Declaration := {decl}
def text : List Nat := {r.array(data["source"].encode())}
def file : List Nat := {r.array(raw)}
def exportName : List Nat := {r.array(names[0].encode())}
"""
    judge = given + "#eval [spelled d text, check d text file exportName]\nend StackCase4\n"
    proof = given + """
theorem checked : check d text file exportName = true := by decide +kernel
theorem exported : Certified d text file exportName := certifies checked
#print axioms checked
#print axioms exported
end StackCase4
"""
    row = dict(name=names[0], status="certified", ends="proved", function=stable,
               calls=[], host=[], depth_limit="not reached")
    return row, judge, proof, claim(operator)
