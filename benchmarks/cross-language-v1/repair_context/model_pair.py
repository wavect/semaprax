"""Replay exact pinned expression images on the executable x86 user-process model."""

import argparse
from pathlib import Path
import tempfile

from common import CheckedFailure, REPO_ROOT, dumps, file_sha256, sha256, strict_json
from exprc_pair import CASES, notation, run_fixed
from model_guest import replay
from x86_grammar import encode
from x86_image import link

HERE = REPO_ROOT / "proofs/postfix"


def check(ok, reason):
    if not ok:
        raise CheckedFailure("model_pair", reason)


def compare(runner: Path, exprc: Path, root: Path):
    paths = [HERE / f"{key}-observations.json" for key in ("x86", "exprc")]
    spx, rt = [strict_json(path.read_bytes(), path.name) for path in paths]
    check(file_sha256(exprc) == rt["exprc"], "unexpected Rattle compiler")
    rows = []
    for (name, source, answer), known, other in zip(CASES, spx["cases"], rt["cases"], strict=True):
        check(known["name"] == name == other["name"], "mismatched cases")
        check(
            known["source"] == sha256(source) == other["semaprax_input"]["sha256"], "input changed"
        )
        check(known["value"] == answer == other["value"], "wrong reference")
        raw = answer.to_bytes(8, "little", signed=True)
        decimal = f"{answer}\n".encode()
        check(known["stdout"] == raw.hex() and known["exit"] == 0, "native output drift")
        check(other["execution"]["stdout_sha256"] == sha256(decimal), "Rattle native output drift")
        local = link(encode(source))
        status, upstream, err = run_fixed([str(exprc)], notation(source, answer), root)
        check(status == 0 and not err, "Rattle compile")
        rows.append(
            {
                "name": name,
                "value": answer,
                "semaprax": replay(runner, local, known["image"], raw, root),
                "rattle": replay(runner, upstream, other["execution"]["elf_sha256"], decimal, root),
            }
        )
    return {
        "schema": "semaprax.postfix-model.v1",
        "runner": file_sha256(runner),
        "upstream": "3237c1496bb7566637d2bacf51c67d8c984d4e56",
        "exprc": file_sha256(exprc),
        "references": {p.name: file_sha256(p) for p in paths},
        "cases": rows,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--runner", type=Path, required=True)
    parser.add_argument("--exprc", type=Path, required=True)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as work:
        result = compare(
            args.runner.resolve(strict=True), args.exprc.resolve(strict=True), Path(work)
        )
        print(dumps(result).decode(), end="")


if __name__ == "__main__":
    main()
