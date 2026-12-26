"""Check the installed unpacker against the original independent Python codec."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent))
import codec  # noqa: E402


def digest(data):
    return hashlib.sha256(data).hexdigest()


def compare(compiler, round_trip=False):
    if round_trip:
        sys.path.insert(0, str(HERE.parents[6] / "thera"))
        import corpus
        enc = corpus.encoders()

    # Keep prior execution claims tied to the measured compiler and source.
    evidence = (HERE / "results.json").read_bytes()
    if digest(evidence) != "1bd6acbefe56aca40a68ca1dc73874b38003621bd334a1f5735550e9de2590fe":
        raise ValueError("unexpected historical receipt")
    receipt = json.loads(evidence)
    base = "ailang/model-bank/suite/paired/transport/compact/"
    for name in ("direct/packet.json", "codec.py"):
        if digest((HERE.parent / name).read_bytes()) != receipt["inputs"]["files"][base + name]:
            raise ValueError("changed historical input " + name)
    bank = json.loads((HERE / "packet.json").read_bytes())
    tasks = {"residue", "interval", "quotient", "compose"}
    passed = dict(public="passed", hidden="passed", extra="passed")
    wrong = dict(public="passed", hidden="wrong_result", extra="wrong_result")
    for task in tasks:
        if (receipt["controls"][task + "-reference"]["phases"] != passed
                or receipt["controls"][task + "-mutant"]["phases"] != wrong):
            raise ValueError("invalid historical control " + task)
    for row, prior in zip(bank["rows"], receipt["batches"]["packet"]["rows"], strict=True):
        raw = row["answer"].encode()
        files = codec.unpack(raw)
        if (digest(raw) != prior["answer_sha256"] or row["model"] != prior["model"]
                or not prior["accepted"] or not prior["public_bundle"]
                or set(files) != tasks or set(prior["tasks"]) != tasks):
            raise ValueError("incomplete trial")
        for task, source in files.items():
            facts = dict(sha256=digest(source.encode()), passed=True, phases=passed)
            if facts != prior["tasks"][task]:
                raise ValueError("different source or phase outcome " + task)
        expected = codec.wire(files)
        with tempfile.TemporaryDirectory() as working:
            command = [compiler, "source-packet", "unpack"]
            run = subprocess.run(command, cwd=working, input=raw,
                                 capture_output=True, timeout=30, check=False)
            if (run.returncode or run.stderr or run.stdout != expected
                    or any(Path(working).iterdir())):
                raise ValueError((row["model"], run.returncode, run.stderr[:160]))
            if round_trip:
                packed = subprocess.run(
                    [compiler, "source-packet", "pack"], cwd=working, input=expected,
                    capture_output=True, timeout=30, check=False,
                )
                if (packed.returncode or packed.stderr or any(Path(working).iterdir())
                        or packed.stdout != codec.pack(files)
                        or codec.wire(codec.unpack(packed.stdout)) != expected):
                    raise ValueError("pack changed sources or order")
                print(json.dumps(dict(
                    model=row["model"], files=len(files), launches=2,
                    sources=corpus.measure(expected, enc),
                    packet=corpus.measure(packed.stdout, enc),
                ), sort_keys=True))
                continue
        print(row["model"], "input", len(raw), "output", len(expected),
              "files", len(files), "launches", 1)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    parser.add_argument("compiler", type=Path)
    parser.add_argument("--round-trip", action="store_true")
    args = parser.parse_args()
    compare(args.compiler.resolve(strict=True), args.round_trip)
