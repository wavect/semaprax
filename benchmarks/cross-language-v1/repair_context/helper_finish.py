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
    return f"""import HelperJoined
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
            layout = check_helper(name, body)
            program = source_for(name, body)
            axioms = audit(
                lean_run(lean, root, "Finish.lean", program),
                ["exactStore", "machineStore", "wrongStore"]
                + [f"at{o}" for o, _, _ in instructions(name)],
            )
            require(path.read_bytes() == image, "ELF drift")
            rows.append(
                {
                    "case": name,
                    "input_sha256": sha256(image),
                    "helper_sha256": sha256(body),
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
        "machine_semantics": "conditional non-overflow path to offset 585, status move and scratch removal, saved registers through return",
        "stack_control": "independent abstract word layout. Machine steps assume mapped nonaliasing slots and ordinary user mode.",
        "cases": rows,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--lean", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument(
        "--extracted",
        action="store_true",
        help="inputs are pinned historical helper symbol bytes",
    )
    for name in LAYOUTS:
        parser.add_argument("--" + name.replace("_", "-"), type=Path, required=True)
    args = parser.parse_args()
    paths = {name: getattr(args, name) for name in LAYOUTS}
    print(
        json.dumps(
            replay(args.lean, paths, args.scratch, args.extracted),
            indent=2,
            sort_keys=True,
        )
    )
