"""Cross-check proof, output and model identities against independent prior runs."""

from pathlib import Path
import sys

from common import CheckedFailure, dumps, file_sha256, sha256, strict_json
from exprc_pair import CASES
from model_evidence import guest
from portable_grammar import expected_plan
from process_proof import HERE, HEADER, STANDARD, UPSTREAM, obligations


def require(ok, label):
    if not ok:
        raise CheckedFailure("process_evidence", label)


def inventory(table, names):
    require(type(table) is dict and set(table) == set(names), "theorem inventory")
    for row in table.values():
        require(
            type(row) is list
            and all(type(x) is str for x in row)
            and row == sorted(set(row))
            and set(row) <= STANDARD,
            "axiom inventory",
        )


def read(path):
    return strict_json(path.read_bytes(), path.name)


def verify(proof, decimal, images, *, published=True):
    model_path = HERE / "model-observations.json"
    exprc_path = HERE / "exprc-observations.json"
    prior = read(exprc_path)
    model = read(model_path)
    grammar = read(HERE / "grammar-observations.json")
    require(
        proof["schema"] == "semaprax.decimal-proof.v1"
        and decimal["schema"] == "semaprax.decimal-pair.v1",
        "schema",
    )
    require(proof["upstream"] == model["upstream"] == UPSTREAM, "upstream")
    require(
        proof["bridge"] == file_sha256(HERE / "Portable.lean")
        and proof["translator_source"] == file_sha256(HERE / "portable.spx"),
        "source drift",
    )
    require(proof["compiler"] == grammar["compiler"], "compiler drift")
    require(
        proof["grammar"]
        == {
            **{k: grammar[k] for k in ("corpus_sha256", "accepted", "refused")},
            "usage_controls": 2,
        },
        "grammar drift",
    )
    require(proof["rejected"] == ["operand", "operation", "header", "exit"], "control coverage")
    inventory(
        proof["bridge_axioms"],
        ["Portable.plan_executable", "Portable.certified", "X86.Demo.compilerCorrect"],
    )
    require(
        decimal["runner"] == model["runner"]
        and decimal["exprc"] == model["exprc"] == prior["exprc"],
        "binary drift",
    )
    require(
        decimal["exprc_receipt"] == file_sha256(exprc_path)
        and decimal["model_receipt"] == file_sha256(model_path),
        "receipt drift",
    )
    require(
        all(len(s["cases"]) == len(CASES) for s in (proof, decimal, prior, model))
        and type(images) is list
        and len(images) == len(CASES),
        "case inventory",
    )
    for i, (name, source, value) in enumerate(CASES):
        claim, pair, rt, old = [s["cases"][i] for s in (proof, decimal, prior, model)]
        require(all(r["name"] == name for r in (claim, pair, rt, old)), "case order")
        line = f"{value}\n".encode()
        plan = expected_plan(source.decode("ascii"))[:-1]
        image = bytes.fromhex(images[i])
        require(
            image.hex() == images[i]
            and claim["image"] == sha256(image) == rt["execution"]["elf_sha256"]
            and claim["bytes"] == len(image) == rt["execution"]["elf_bytes"],
            "image drift",
        )
        require(
            claim["source"] == sha256(source) == rt["semaprax_input"]["sha256"]
            and claim["plan"] == plan.decode("ascii"),
            "projection drift",
        )
        require(pair["value"] == value and claim["line"] == line.decode(), "result drift")
        expected = HEADER + obligations(i, source, value, plan, image)
        require(claim["obligations"] == sha256(expected.encode()), "proof input drift")
        inventory(
            claim["axioms"],
            [
                f"{prefix}{i}"
                for prefix in ("parsing", "source", "lowering", "artifact", "fits", "prints")
            ],
        )
        for key in ("semaprax", "rattle"):
            record = pair[key]
            require(
                record["image"] == claim["image"]
                and record["native_status"] == 0
                and record["native_stdout"] == sha256(line),
                "native execution",
            )
            guest(record["model"], decimal["runner"], claim["image"], line)
            require(record["model"] == old["rattle"], "model execution")
    if published:
        for stem, data in (("process", proof), ("decimal", decimal), ("portable-images", images)):
            require(
                dumps(data) == dumps(read(HERE / f"{stem}-observations.json")),
                "published receipt drift",
            )


if __name__ == "__main__":
    proof, decimal, images = sys.argv[1:]
    verify(read(Path(proof)), read(Path(decimal)), read(Path(images)))
