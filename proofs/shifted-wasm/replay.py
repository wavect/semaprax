"""Offline, single-subject consumer. The model and expected property are held here."""
import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
GOLDEN = HERE.parents[1] / "src/proof_export/testdata/shifted.lean.golden"
ID = "app.t.shifted"
EXPORT = b"spx_scalar_" + ID.encode().hex().encode()
REVISION = "sha256:d8b4fbed4a598bf89a7ae5d5654edee31467cead6cb562fc84d3735486b5f53e"
PINS = {
    "observe.mjs": "96c92b6a6df7b2d37140a44b29e9600d53d7c29eab0b337d6b5f236544eb947d",
    "shifted.spx": "bcf36067da06348cb1821902add17424177467fa5f6484445b5420540a2e576f",
    "shifted.lean.golden": "eb84489d2a290bf5f6cd230fd7bb23a9248fe3c9e93ff025dee0ae2135700b18",
    "Refinement.lean": "d3e0dc4b614e35e6de44bfb693df36a1266b9adc7ee242398461b2cc91bf2b35",
}
CASES = [(0, 0), (1, 2), (1000, 1000), (-1, 0), (0, -1), (1001, 1),
         (1, 1001), (-(2**63), 0), (0, 2**63 - 1)]


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def checked(path):
    data = path.read_bytes()
    require(sha(data) == PINS[path.name], f"reviewed input changed: {path.name}")
    return data


def small(data):
    require(len(data) < 128, "not a one-byte length")
    return bytes([len(data)]) + data


def decode(blob):
    # This profile allows exactly these canonical section encodings. In particular
    # a different type, memory, start function, optional section or extra export
    # cannot be hidden behind a matching function body.
    types = bytes.fromhex("04 60 02 7e7e 01 7e 60 01 7e 01 7e 60 01 7f 00 60 00 01 7e")
    names = (b"add", b"sub", b"mul", b"div", b"rem", b"neg", b"contract_fail")
    imports = b"\x07" + b"".join(
        small(b"env") + small(b"spx_" + name) + bytes([0, ty])
        for name, ty in zip(names, (0, 0, 0, 0, 0, 1, 2), strict=True))
    sections = [(1, types), (2, imports), (3, bytes([3, 0, 3, 0])),
                (6, bytes([1, 127, 1, 65, 0, 11])),
                (7, b"\x01" + small(EXPORT) + bytes([0, 9]))]
    prefix = b"\0asm\x01\0\0\0" + b"".join(bytes([tag]) + small(data) for tag, data in sections)
    # Code payload length 174 (canonical unsigned LEB128). Lean checks all
    # three bodies, including size prefixes, local groups and the final end.
    prefix += bytes([10, 174, 1])
    require(len(blob) == len(prefix) + 174 and blob.startswith(prefix), "unsupported Wasm envelope")
    return blob[len(prefix):]


def call(argv, cwd, exit_code=0):
    p = subprocess.run(argv, cwd=cwd, capture_output=True, timeout=90, check=False,
                       env={"HOME": str(cwd), "TMPDIR": str(cwd), "LC_ALL": "C"})
    require(p.returncode == exit_code, f"{Path(argv[0]).name} exit {p.returncode}: "
            + (p.stderr + p.stdout)[:800].decode(errors="replace"))
    return p.stdout


def verify(lean, blob, directory):
    code = decode(blob)
    document = (f"def submitted : List Nat := {list(code)}\n".encode()
                + checked(HERE / "Refinement.lean") + b"\n" + checked(GOLDEN))
    path = directory / "Check.lean"
    path.write_bytes(document)
    output = call([lean, "-Dlinter.unusedVariables=false", path], directory).decode().splitlines()
    expected = ["'Shifted.exactCode' does not depend on any axioms"]
    for name in ("Shifted.refinement", "Shifted.disposition", "Shifted.success", "Shifted.failure",
                 "SemapraxExport.spx_app_2et_2eshifted_range_0",
                 "SemapraxExport.spx_app_2et_2eshifted_ensures_0"):
        expected.append(f"'{name}' depends on axioms: [propext, Quot.sound]")
    for index in (2, -2):
        expected[index] = expected[index].replace("propext, Quot", "propext, Classical.choice, Quot")
    require(output == expected, f"unexpected Lean theorem/axiom inventory: {output}")
    return {"document_sha256": sha(document), "kernel": output}


def controls(lean, node, blob, directory):
    mutants = [(bytes([32,2,32,0,89]), bytes([32,2,15,1,1])),  # early scalar return
               (b"\x42\x00\x59", b"\x42\x00\x5a"),  # ge_s -> ge_u
               (b"\x42\xe8\x07", b"\x42\xe9\x07"),
               (b"\x10\x00\x21\x03", b"\x10\x01\x21\x03"),
               (b"\x20\x02\x0b", b"\x20\x00\x0b")]
    for before, after in mutants:
        altered = blob.replace(before, after, 1)
        require(altered != blob, "missing mutation site")
        decode(altered)
        (directory / "changed.wasm").write_bytes(altered)
        call([node, "-e", "new WebAssembly.Module(require('fs').readFileSync('changed.wasm'))"], directory)
        try:
            verify(lean, altered, directory)
        except ValueError as exc:
            require("rfl" in str(exc), f"unexpected mutation refusal: {exc}")
        else:
            raise ValueError("changed code passed Lean")
    for altered in (blob[:-1], blob + b"\0", blob.replace(b"spx_add", b"spx_sub"),
                    blob.replace(EXPORT, EXPORT[:-1] + b"0")):
        try:
            decode(altered)
        except ValueError:
            continue
        raise ValueError("changed envelope passed")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for tool in ("compiler", "lean", "node"):
        parser.add_argument("--" + tool, required=True, type=Path)
    parser.add_argument("--artifact", type=Path, help="independently obtained app.wasm")
    parser.add_argument("--controls", action="store_true")
    parser.add_argument("--certify", action="store_true",
                        help="build with --certify, which v0.10.1 lacks and later compilers need")
    args = parser.parse_args()
    compiler, lean, node = (p.resolve(strict=True) for p in (args.compiler, args.lean, args.node))
    with tempfile.TemporaryDirectory() as work:
        d = Path(work).resolve()
        version = call([lean, "--version"], d).decode().strip()
        require(version.startswith("Lean (version 4.34.0,"), "wrong kernel version")
        src = d / "shifted.spx"
        src.write_bytes(checked(HERE / src.name))
        graph = call([compiler, "graph", src], d)
        require(sha(graph) == "0e98c1dd32c7cbd59bdb264b6694d611803b8a4e3efb1b1312889422e624ed2b",
                "checked declaration changed")
        package = d / "web"
        form = ["--certify"] if args.certify else []
        call([compiler, "build", src, "--target", "wasm", *form, "--export", ID, "-o", package], d)
        emitted = (package / "app.wasm").read_bytes()
        blob = args.artifact.read_bytes() if args.artifact else emitted
        require(blob == emitted, "artifact differs from clean rebuild")
        manifest = json.loads((package / "semaprax.scalar-exports.json").read_bytes())
        require(manifest["graph_revision"] == REVISION, "wrong graph subject")
        require(manifest["scalar_abi"] == {
            "schema": "semaprax.wasm-scalar.v1",
            "functions": [{"stable_id": ID, "wasm_export": EXPORT.decode(),
                           "parameters": ["i64", "i64"], "result": "i64"}]}, "changed ABI")
        started = time.monotonic_ns()
        proof = verify(lean, blob, d)
        proof_ns = time.monotonic_ns() - started
        if args.controls:
            controls(lean, node, blob, d)
        # Observe real generated Wasm via the standard bindings and compare
        # normalized results with an independent specification and interpreter.
        runner = d / "observe.mjs"
        runner.write_bytes(checked(HERE / "observe.mjs"))
        cases = [[str(a), str(b)] for a, b in CASES]
        observed = json.loads(call([node, runner, json.dumps(cases)], d))
        require(len(observed) == len(CASES), "incomplete runtime result")
        for (a, b), actual in zip(CASES, observed, strict=True):
            valid = 0 <= a <= 1000 and 0 <= b <= 1000
            expected = str(a+b) if valid else ["semaprax.contract.v1", 1]
            report = json.loads(call([compiler, "interpret", src, "--function", ID,
                                      "--arg", str(a), "--arg", str(b)], d, 0 if valid else 1))
            result = report["payload"]["outcome"]
            interpreted = (result["value"] if result["kind"] == "returned" else
                           [result["status"]["domain_id"], result["status"]["code"]])
            require(expected == actual == interpreted, f"{a,b}: {actual}, {interpreted}, {expected}")
        print(json.dumps({"schema": "semaprax.shifted-consumer.v1", "subject": REVISION,
                          "compiler": json.loads(call([compiler, "version", "--json"], d)),
                          "node_version": call([node, "--version"], d).decode().strip(),
                          "graph_sha256": sha(graph), "abi": manifest["scalar_abi"],
                          "observations": list(zip(cases, observed, strict=True)),
                          "adapter": {name: sha((package / name).read_bytes())
                                      for name in ("semaprax.bindings.js", "semaprax.js", "package.json")},
                          "inputs": PINS, "artifact_sha256": sha(blob), "proof": proof, "proof_ns": proof_ns,
                          "origin": "caller_supplied" if args.artifact else "local_rebuild",
                          "kernel": version, "tests": len(CASES), "controls": args.controls,
                          "tools": {name: sha(tool.read_bytes()) for name, tool in
                                    (("compiler", compiler), ("lean", lean), ("node", node))},
                          "assumptions": ["reviewed source model", "closed Wasm blocks",
                                          "checked synchronous non-reentrant imports"],
                          "publication_authority": False}, sort_keys=True))


if __name__ == "__main__":
    main()
