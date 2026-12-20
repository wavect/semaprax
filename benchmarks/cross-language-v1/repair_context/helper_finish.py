"""Bind release helper success instructions to previously pinned ELF bytes.

This replay does not execute the ELF. The saved-word check is an independent
layout control; any processor semantics must come from checked Lean theorems.
"""

import argparse
import json
import re
from pathlib import Path
import tempfile

from common import file_sha256, sha256, strict_json
from native_elf import inspect_elf
from process_proof import UPSTREAM, HERE, audit, lean_run, literal, require

INVENTORY = HERE / "native-isa-observations.json"
LAYOUTS = {
    "depth": (
        "spx_rt_add",
        bytes.fromhex("4801d60f8144010000"),
        bytes.fromhex("488931"),
        ".rcx",
        ".rsi",
        "add_bytes",
    ),
    "multiplication": (
        "spx_rt_mul",
        bytes.fromhex("486bc6090f8143010000"),
        bytes.fromhex("488902"),
        ".rdx",
        ".rax",
        "mul_bytes",
    ),
    "token_limit": (
        "spx_rt_sub",
        bytes.fromhex("48f7de0f8144010000"),
        bytes.fromhex("488932"),
        ".rdx",
        ".rsi",
        "neg_bytes",
    ),
}
PROLOGUE = bytes.fromhex("55415741565350")
CONTINUATION = bytes.fromhex("31ede9eb000000")
EPILOGUE = bytes.fromhex("89e84883c4085b415e415f5dc3")
# SHA-256 of helper symbol bytes extracted from the three pinned historical ELFs.
# These pins identify the extraction, not a current compiler or executable.
EXTRACTED = {
    "depth": "8d9c43a19e836c4e236b29dad257a7262450bd416e579e3000b0e113e5be6fff",
    "multiplication": "e6919bbaecca08733ab715878c17d321b6e5a9fa7e4456501e0b6dec1a0a6e01",
    "token_limit": "f64e0bf3aeb558a5551a859848424103daf1c1eeffd23938d6208620adfae799",
}
MAX_IMAGE = 8 * 1024 * 1024


def checked_extraction(name, data):
    require(
        name in EXTRACTED
        and type(data) is bytes
        and len(data) == 622
        and sha256(data) == "sha256:" + EXTRACTED[name],
        "unpinned historical helper extraction",
    )
    return data


def check_helper(name, body):
    require(
        name in LAYOUTS and type(body) is bytes and len(body) >= 598, "helper bounds"
    )
    _, arithmetic, store, _, _, _ = LAYOUTS[name]
    require(
        body[:7] == PROLOGUE and body[7 : 7 + len(arithmetic)] == arithmetic,
        "arithmetic branch",
    )
    displacement = int.from_bytes(arithmetic[-4:], "little", signed=True)
    require(7 + len(arithmetic) + displacement == 340, "jno destination")
    require(
        body[340:343] == store and body[343:350] == CONTINUATION,
        "success store or continuation",
    )
    jump = int.from_bytes(body[346:350], "little", signed=True)
    require(350 + jump == 585, "success jump destination")
    require(body[585:598] == EPILOGUE, "ABI epilogue")
    return {
        "store": list(store),
        "jump_destination": 585,
        "saved_word_order": ["scratch", "rbx", "r14", "r15", "rbp", "return_rip"],
        "return_stack_delta": 48,
    }


def stack_control(stack, pointer, output):
    """Independent word-level layout; never presented as processor proof."""
    require(
        type(stack) is list
        and len(stack) == 6
        and all(type(v) is int and 0 <= v < 2**64 for v in stack),
        "expected six saved words",
    )
    require(
        type(pointer) is int
        and type(output) is int
        and 0 <= pointer < 2**47 - 48
        and 0 <= output < 2**47 - 8
        and pointer % 8 == 0
        and output % 8 == 0,
        "unaligned or noncanonical slot",
    )
    require(
        output + 8 <= pointer or pointer + 48 <= output, "output overlaps live stack"
    )
    _, rbx, r14, r15, rbp, ret = stack
    return {
        "rbx": rbx,
        "r14": r14,
        "r15": r15,
        "rbp": rbp,
        "rip": ret,
        "rsp": pointer + 48,
    }


MODULES = (
    "NativeISA",
    "HelperBranch",
    "HelperMemory",
    "HelperEpilogue",
    "HelperReturn",
    "HelperSuccess",
    "HelperJoined",
    "HelperPath",
)
ARITHMETIC = {
    "depth": "Demo.alu .add .rsi .rdx",
    "multiplication": "NativeISA.timesNine",
    "token_limit": "Demo.UnOp.neg.instr .rsi",
}


def instructions(name):
    width = len(LAYOUTS[name][1]) - 6
    return [
        (7, width, ARITHMETIC[name]),
        (7 + width, 6, f"Demo.jumpIf .noOverflow {340 - 13 - width}#64"),
        (343, 2, "NativeISA.clear .rbp"),
        (345, 5, "HelperEpilogue.successJump"),
        (585, 2, "HelperEpilogue.movStatus"),
        (587, 4, "HelperEpilogue.skipScratch"),
        (591, 1, "Demo.pop .rbx"),
        (592, 2, "Demo.pop .r14"),
        (594, 2, "Demo.pop .r15"),
        (596, 1, "Demo.pop .rbp"),
        (597, 1, "HelperEpilogue.returnInsn"),
    ]


def inputs(lean):
    return {
        "lean": file_sha256(lean),
        "upstream": UPSTREAM,
        "modules": {name: file_sha256(HERE / (name + ".lean")) for name in MODULES},
        "driver": file_sha256(Path(__file__)),
        "inventory": file_sha256(INVENTORY),
    }


def compile_modules(lean, root):
    checked = {}
    for name in MODULES:
        text = (HERE / (name + ".lean")).read_text(encoding="utf-8")
        expected = [
            name + "." + n for n in re.findall(r"^#print axioms (\w+)$", text, re.M)
        ]
        require(expected, "missing audit")
        checked[name] = audit(
            lean_run(lean, root, name + ".lean", text, name + ".olean"), expected
        )
    return checked


def path_source(name):
    _, _, _, out, dst, _ = LAYOUTS[name]
    width = len(LAYOUTS[name][1]) - 6
    offset = 340 - 13 - width
    rule, result = {
        "depth": ("add", "left + right"),
        "multiplication": ("mul", "left * 9#64"),
        "token_limit": ("neg", "-left"),
    }[name]
    return f"""
theorem machinePath (s : WpEnv) (a : IntRegs) (x : InstrState) (image : U64)
    (left right p p0 p1 p2 p3 p4 v0 v1 v2 v3 target : U64) (old : List Byte)
    (l : a.gpr.get .rsi = left) (r : a.gpr.get .rdx = right)
    (ok : HelperBranch.{rule}OF left right = false)
    (address : a.gpr.get {out} = p)
    (branchLow : (image + 340#64).toNat < 2 ^ 47)
    (jumpLow : (image + 350#64 + 235#64).toNat < 2 ^ 47)
    (plain : Plain x.saved.user) (restarts : s.Restarts x)
    (aligned : p.toNat % 8 = 0) (low : p.toNat < 2 ^ 47)
    (slot : PointsTo s.space s.footprint x.mem .write p.toNat old) (size : old.length = 8)
    (rsp : a.gpr.get .rsp + 8#64 = p0)
    (frame : HelperPath.Frame s {{x with mem := s.space.store x.mem p.toNat ({result}).toBytes}}
      p0 p1 p2 p3 p4 v0 v1 v2 v3 target) :
    HelperPath.Prefix s a x image ({ARITHMETIC[name]}) {width} {offset}#64 {out} {dst}
      (fun b m => m = s.space.store x.mem p.toNat ({result}).toBytes ∧
        b.rip = image + 350#64 + 235#64 ∧
        HelperPath.ReturnContinuation s b {{x with mem := m}} image p4 v0 v1 v2 v3 target) := by
  exact HelperPath.path (s := s) (a := a) (x := x) (base := image)
    (out := {out}) (width := {width}) (offset := {offset}#64)
    (value := fun left {"right" if name == "depth" else "_"} => {result})
    (over := HelperBranch.{rule}OF) (left := left) (right := right)
    HelperBranch.{rule} l r ok (by decide) (by decide) address (by decide) branchLow jumpLow
    plain restarts aligned low slot size rsp frame
#print axioms machinePath
"""


def source_for(name, body):
    _, _, store, base, reg, theorem = LAYOUTS[name]
    cut = "NativeISA.slice body 340 3"
    decoders = "".join(
        f"""
theorem at{offset} (cpu) : Decodes cpu (NativeISA.slice body {offset} {width}) ({instr}) := by
  have raw : encodePortably (Encode.baseline .long64 []) ({instr}) =
      some (NativeISA.slice body {offset} {width}) := by kernel_rfl
  exact fun _ => encodePortablyDecodes _ _ _ _ (Encode.extends_baseline rfl) raw
#print axioms at{offset}
"""
        for offset, width, instr in instructions(name)
    )
    return f"""import HelperPath
open X86 X86.User X86.User.Linux
set_option maxHeartbeats 32000000
set_option maxRecDepth 8192
def body : List Nat := {literal(body)}
theorem exactStore : encodePortably (Encode.baseline .long64 []) (HelperMemory.store {base} {reg}) =
    some ({cut}) := by
  rw [show {cut} = {literal(store)} from by kernel_rfl]
  exact HelperMemory.{theorem}
theorem machineStore (s : WpEnv) (a : IntRegs) (x : InstrState) (p : U64) (old : List Byte)
    (plain : Plain x.saved.user) (restarts : s.Restarts x)
    (address : a.gpr.get {base} = p) (aligned : p.toNat % 8 = 0) (low : p.toNat < 2 ^ 47)
    (held : PointsTo s.space s.footprint x.mem .write p.toNat old) (size : old.length = 8) :
    ∃ i, (∀ cpu, Decodes cpu ({cut}) i) ∧
      s.Computes i a x fun b m => b = a ∧
        m = s.space.store x.mem p.toNat (a.gpr.get {reg}).toBytes := by
  refine ⟨HelperMemory.store {base} {reg}, ?_, ?_⟩
  · exact fun _ _ => encodePortablyDecodes _ _ _ _ (Encode.extends_baseline rfl) exactStore
  · exact HelperMemory.store_computes plain restarts address aligned low held size

theorem wrongStore : NativeISA.slice (body.set 340 0) 340 3 ≠ {literal(store)} := by decide +kernel
#print axioms exactStore
#print axioms machineStore
#print axioms wrongStore
{decoders}
{path_source(name)}
"""


def replay(lean, paths, scratch, extracted=False):
    require(
        lean.is_absolute()
        and lean.is_file()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute tools and scratch",
    )
    require(
        set(paths) == set(LAYOUTS)
        and all(p.is_absolute() and p.is_file() for p in paths.values()),
        "ELF inventory",
    )
    pinned = strict_json(INVENTORY.read_bytes(), "native ISA inventory")
    cases = {row["name"]: row for row in pinned["cases"] if row["name"] in LAYOUTS}
    require(set(cases) == set(LAYOUTS), "pinned helper inventory")
    before = inputs(lean)
    rows = []
    with tempfile.TemporaryDirectory(prefix="helper-finish-", dir=scratch) as root:
        root = Path(root)
        checked = compile_modules(lean, root)
        for name, path in paths.items():
            require(
                path.stat().st_size <= (622 if extracted else MAX_IMAGE), "input limit"
            )
            image = path.read_bytes()
            helper = LAYOUTS[name][0]
            require(helper == cases[name]["helper"], "helper identity")
            if extracted:
                body = checked_extraction(name, image)
            else:
                require(sha256(image) == cases[name]["image"], "unpinned ELF")
                fact = inspect_elf(image)
                require(helper in fact, "helper identity")
                body = fact[helper][1]
            body = checked_extraction(name, body)
            layout = check_helper(name, body)
            program = source_for(name, body)
            axioms = audit(
                lean_run(lean, root, "Finish.lean", program),
                ["exactStore", "machineStore", "wrongStore", "machinePath"]
                + [f"at{o}" for o, _, _ in instructions(name)],
            )
            require(path.read_bytes() == image, "ELF drift")
            rows.append(
                {
                    "case": name,
                    "input_sha256": sha256(image),
                    "helper_sha256": sha256(body),
                    "helper_hex": body.hex(),
                    "lean_source_sha256": sha256(program.encode()),
                    "axioms": axioms,
                    **layout,
                }
            )
    require(before == inputs(lean), "proof or tool drift")
    return {
        "schema": "semaprax.release-helper-finish-replay.v1",
        "authority": "none",
        "inputs": before,
        "input_kind": "pinned historical extracted helper"
        if extracted
        else "pinned historical ELF",
        "checked_modules": checked,
        "machine_semantics": "conditional non-overflow path from arithmetic through return, assuming mapped output and post-store frame",
        "stack_control": "independent abstract word layout. Machine steps assume mapped nonaliasing slots and ordinary user mode.",
        "cases": rows,
    }


def unpack(data):
    """Treat the receipt as an untrusted container. Only exact pinned bytes survive."""
    require(type(data) is bytes and len(data) <= 65536, "receipt size")
    document = strict_json(data, "historical helper bytes")
    require(
        type(document) is dict
        and document.get("schema") == "semaprax.release-helper-finish-replay.v1",
        "receipt schema",
    )
    rows = document.get("cases")
    require(type(rows) is list and len(rows) == len(LAYOUTS), "case inventory")
    symbols = {}
    for row in rows:
        require(type(row) is dict, "helper row")
        name, raw = row.get("case"), row.get("helper_hex")
        require(
            type(name) is str and name in LAYOUTS and name not in symbols,
            "helper identity",
        )
        require(
            type(raw) is str and re.fullmatch("[0-9a-f]{1244}", raw),
            "noncanonical symbol",
        )
        symbols[name] = checked_extraction(name, bytes.fromhex(raw))
    return symbols


def replay_receipt(lean, scratch, receipt):
    require(
        scratch.is_absolute() and scratch.is_dir() and receipt.is_file(),
        "scratch and receipt",
    )

    def read():
        with receipt.open("rb") as source:
            return source.read(65537)

    original = read()
    symbols = unpack(original)
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        paths = {name: Path(root) / name for name in LAYOUTS}
        for name, path in paths.items():
            path.write_bytes(symbols[name])
        report = replay(lean, paths, scratch, True)
    require(read() == original, "receipt drift")
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--lean", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument(
        "--extracted",
        action="store_true",
        help="inputs are pinned historical helper symbol bytes",
    )
    parser.add_argument("--from-receipt", type=Path)
    for name in LAYOUTS:
        parser.add_argument("--" + name.replace("_", "-"), type=Path)
    args = parser.parse_args()
    paths = {name: getattr(args, name) for name in LAYOUTS}
    if args.from_receipt is not None:
        if args.extracted or any(paths.values()):
            parser.error("--from-receipt is exclusive with symbol or ELF inputs")
        result = replay_receipt(args.lean, args.scratch, args.from_receipt)
    else:
        if not all(paths.values()):
            parser.error("provide all three inputs or --from-receipt")
        result = replay(args.lean, paths, args.scratch, args.extracted)
    print(json.dumps(result, indent=2, sort_keys=True))
