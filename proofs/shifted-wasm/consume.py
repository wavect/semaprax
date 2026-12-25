"""Portable offline consumer. Keep this verifier independent of the supplied pack."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent
INVENTORY = "a17b407c6f16db6d47b464da835f02ec031d60e328a90e4fa0ecdf798c005b40"
GOLDEN = Path("src/proof_export/testdata/shifted.lean.golden")
FILES = {"shifted.spx", "shifted.lean.golden", "Refinement.lean", "observe.mjs",
         "shifted.wasm.hex", "replay.py"}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def read(path):
    require(path.is_file() and not path.is_symlink(), "missing or linked input")
    with path.open("rb") as f:
        data = f.read(262145)
    require(len(data) <= 262144, "input over budget")
    return data


def load(pack):
    require({p.name for p in pack.iterdir()} == FILES | {"inventory.json"}, "unexpected pack inventory")
    inventory = read(pack / "inventory.json")
    require(digest(inventory) == INVENTORY, "wrong independent inventory pin")
    spec = json.loads(inventory)
    data = {name: read(pack / name) for name in FILES}
    require({k: digest(v) for k, v in data.items()} == spec["inputs"], "changed subject or proof")
    return spec, data


def pack_into(directory):
    directory.mkdir()
    for name in FILES | {"inventory.json"}:
        path = ROOT.parents[1] / GOLDEN if name == GOLDEN.name else ROOT / name
        (directory / name).write_bytes(read(path))
    load(directory)


def negative_controls(pack):
    """Corruptions include a consistent re-hash under the wrong proposition."""
    for name in ("Refinement.lean", "shifted.wasm.hex", "shifted.lean.golden", "observe.mjs",
                 "profile", "subject", "partial", "producer-cache", "axioms"):
        with tempfile.TemporaryDirectory() as work:
            bad = Path(work)
            for entry in pack.iterdir():
                (bad / entry.name).write_bytes(read(entry))
            inv = json.loads(read(bad / "inventory.json"))
            if name in FILES:
                path = bad / name
                value = read(path)
                if name == "shifted.wasm.hex":
                    blob = bytes.fromhex(value.decode()).replace(b"\x42\xe8\x07", b"\x42\xe9\x07", 1)
                    value = (blob.hex() + "\n").encode()
                    inv["wasm_sha256"] = digest(blob)
                elif name == "Refinement.lean":
                    value = value.replace(b"1000", b"1001")
                else:
                    value += b"\n"
                require(value != read(path), "mutation missed")
                path.write_bytes(value)
                inv["inputs"][name] = digest(value)
            elif name == "partial":
                (bad / "shifted.spx").unlink()
            elif name == "producer-cache":
                (bad / "Check.olean").write_bytes(b"producer")
            elif name == "axioms":
                inv["kernel_certificate"]["kernel"].pop()
            else:
                inv["profile" if name == "profile" else "graph_revision"] = "stale"
            (bad / "inventory.json").write_text(json.dumps(inv, indent=2, sort_keys=True) + "\n")
            try:
                load(bad)
            except ValueError:
                continue
            raise ValueError("accepted corrupt pack: " + name)


def consume(args):
    spec, data = load(args.pack)
    tools = {name: getattr(args, name).resolve(strict=True) for name in ("compiler", "lean", "node")}
    if args.controls:
        negative_controls(args.pack)
    with tempfile.TemporaryDirectory() as fresh:
        workspace = Path(fresh)
        run = workspace / "proofs/shifted-wasm"
        run.mkdir(parents=True)
        (workspace / GOLDEN).parent.mkdir(parents=True)
        for k, v in data.items():
            (workspace / GOLDEN if k == GOLDEN.name else run / k).write_bytes(v)
        blob = bytes.fromhex(data["shifted.wasm.hex"].decode())
        require(digest(blob) == spec["wasm_sha256"], "module mismatch")
        (run / "held.wasm").write_bytes(blob)
        cmd = [sys.executable, "-I", "-B", run / "replay.py", "--artifact", run / "held.wasm"]
        for key, path in tools.items():
            cmd.extend(["--" + key, path])
        if args.controls:
            cmd.append("--controls")
        output = subprocess.run(cmd, check=True, stdout=subprocess.PIPE, timeout=180, cwd=run,
                                env={"HOME": fresh, "TMPDIR": fresh, "LC_ALL": "C"})
        report = json.loads(output.stdout)
        require(report["proof"] == spec["kernel_certificate"], "changed theorem or axiom inventory")
        require(report["subject"] == spec["graph_revision"] and report["graph_sha256"] == spec["graph_sha256"]
                and report["artifact_sha256"] == spec["wasm_sha256"]
                and report["abi"]["schema"] == spec["profile"], "stale replay")
        require(report["compiler"]["commit"] == spec["compiler"]["commit"] and
                "v" + report["compiler"]["version"] == spec["compiler"]["tag"], "wrong compiler build")
        return {"schema": "semaprax.shifted.offline.v1", "inventory_sha256": INVENTORY,
                "checks": ["independent_pin", "closed_inputs", "fresh_rebuild", "graph", "abi",
                           "exact_bytes", "kernel", "interpreter_and_node", "release_build_identity"],
                "corrupt_pack_cases": 9 if args.controls else 0, "replay": report}


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--pack", type=Path, required=True)
    parser.add_argument("--create", action="store_true")
    parser.add_argument("--controls", action="store_true")
    for option in ("compiler", "lean", "node"):
        parser.add_argument("--" + option, type=Path)
    args = parser.parse_args()
    if args.create:
        pack_into(args.pack)
    else:
        if not all((args.compiler, args.lean, args.node)):
            parser.error("explicit compiler, lean and node executables required")
        print(json.dumps(consume(args), indent=2, sort_keys=True))
