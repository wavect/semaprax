"""Cross-check both generations of executable images and the model receipts."""

from pathlib import Path
import sys

from common import CheckedFailure, REPO_ROOT, dumps, file_sha256, sha256, strict_json
from exprc_pair import CASES
from x86_grammar import encode, SOURCE
from x86_image import link_checked

BASE = REPO_ROOT / "proofs/postfix"


def require(condition, label):
    if not condition:
        raise CheckedFailure("model_evidence", label)


def guest(record, runner, image, output):
    require(record["image"] == image and record["stdout"] == sha256(output), "guest bytes")
    require(record["runner"] == runner, "runner drift")
    require([r["seed"] for r in record["runs"]] == [1, 17], "seed coverage")
    for run in record["runs"]:
        require(
            run["status"] == 0 and type(run["steps"]) is int and run["steps"] > 0, "guest failure"
        )


def verify(model, write):
    for record, expected in [(model, "model"), (write, "write")]:
        prior = BASE / f"{expected}-observations.json"
        require(
            dumps(record) == dumps(strict_json(prior.read_bytes(), prior.name)),
            "published receipt drift",
        )
    require(write["source"] == file_sha256(SOURCE), "emitter drift")
    for name in ("Model", "X86", "Linux", "Stack", "Memory", "Checked", "Refine", "Simulation"):
        require(write["modules"][name] == file_sha256(BASE / f"{name}.lean"), "module drift")
    for name, digest in model["references"].items():
        require(file_sha256(BASE / name) == digest, "prior inventory changed")
    old, rt = [
        strict_json((BASE / f"{name}-observations.json").read_bytes(), name)
        for name in ("x86", "exprc")
    ]
    for rows in (model, write, old, rt):
        require(len(rows["cases"]) == len(CASES), "case count")
    for i, (name, source, value) in enumerate(CASES):
        earlier, other, paired, new = [r["cases"][i] for r in (old, rt, model, write)]
        for row in (earlier, other, paired, new):
            require((row["name"], row["value"]) == (name, value), "expression mismatch")
        raw = value.to_bytes(8, "little", signed=True)
        require(
            new["source"]
            == earlier["source"]
            == other["semaprax_input"]["sha256"]
            == sha256(source),
            "source",
        )
        require(
            (new["output"], new["status"], new["full_status"]) == (raw.hex(), 0, 1), "write result"
        )
        guest(paired["semaprax"], model["runner"], earlier["image"], raw)
        guest(
            paired["rattle"],
            model["runner"],
            other["execution"]["elf_sha256"],
            f"{value}\n".encode(),
        )
        guest(new["guest"], model["runner"], sha256(link_checked(encode(source))), raw)
        require(earlier["image"] != new["guest"]["image"], "stale linker")


if __name__ == "__main__":
    left, right = sys.argv[1:]
    verify(
        strict_json(Path(left).read_bytes(), "model"),
        strict_json(Path(right).read_bytes(), "write"),
    )
