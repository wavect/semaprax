"""Check the published release and independent target evidence together."""

from pathlib import Path
import sys

from common import CheckedFailure, PINNED_TOKENIZERS, dumps, file_sha256, sha256, strict_json
from exprc_pair import CASES
from independent_pair import cases
from independent_proof import BAD_PLANS
from model_evidence import guest
from process_evidence import inventory
from process_proof import HERE, UPSTREAM


def require(ok, label):
    if not ok:
        raise CheckedFailure("independent_evidence", label)


def read(path):
    return strict_json(path.read_bytes(), path.name)


def records():
    return [read(HERE / f"{k}-observations.json") for k in ("production", "folded", "independent")]


def verify(prod, folded, direct, *, published=True):
    ref = read(HERE / "model-observations.json")
    compiler = read(HERE / "grammar-observations.json")["compiler"]
    require(
        prod["schema"] == "semaprax.production-replay.v1" and prod["compiler"] == compiler,
        "compiler",
    )
    require(prod["translator_source"] == file_sha256(HERE / "compiler.spx"), "source compiler")
    native = prod["native"]
    wasm = prod["wasm"]
    require(
        native["model"] == file_sha256(HERE / "ProductionNative.lean")
        and wasm["proof"] == file_sha256(HERE / "ProductionWasm.lean"),
        "production proof drift",
    )
    require(
        folded["model"] == file_sha256(HERE / "Folded.lean")
        and folded["source"] == file_sha256(HERE / "folded.spx"),
        "runtime drift",
    )
    require(
        wasm["compiler"]
        == folded["compiler"]
        == direct["compiler"]
        == compiler["executable_sha256"],
        "compiler drift",
    )
    require(folded["runner"] == ref["runner"] and folded["exprc"] == ref["exprc"], "runner drift")
    require(
        len(folded["cases"]) == len(native["cases"]) == len(wasm["cases"]) == len(CASES),
        "case inventory",
    )
    for i, (name, source, value) in enumerate(CASES):
        n, w, f = [entry["cases"][i] for entry in (native, wasm, folded)]
        require(
            all(
                (e["name"], e["source"], e["value"]) == (name, sha256(source), value)
                for e in (n, w, f)
            ),
            "case substitution",
        )
        require(n["generated"] == w["generated"], "generated source drift")
        helper = {
            "depth": "spx_rt_add",
            "token_limit": "spx_rt_sub",
            "multiplication": "spx_rt_mul",
        }.get(name)
        require(
            set(n["functions"]) == ({"main", helper} if helper else {"main"}), "helper inventory"
        )
        inventory(
            n["axioms"],
            [
                "sourceParse",
                "sourceValue",
                "argument",
                "badCall",
                "badEntry",
                "exactModule",
                "projection",
                "equivalent",
            ]
            + (["badArithmetic"] if helper else []),
        )
        inventory(
            w["axioms"],
            [
                "encoding",
                "source_result",
                "machine_result",
                "checked",
                "exactModule",
                "projection",
                "equivalent",
                "rejected",
            ],
        )
        inventory(f["axioms"], ["fileEq", "correct", "reject"])
        expected = f"{value}\n".encode()
        require(
            w["mutation_refused"] is True and n["status"] == 0 and n["stdout"] == sha256(expected),
            "backend result",
        )
        for role in ("folded", "rattle"):
            row = f[role]
            require(
                (row["status"], row["stdout"], row["write_failure"]) == (0, sha256(expected), 1),
                "output",
            )
            guest(row["guest"], ref["runner"], row["guest"]["image"], expected)
        require(
            f["rattle"]["guest"] == ref["cases"][i]["rattle"]
            and f["folded"]["guest"]["image"] != f["rattle"]["guest"]["image"],
            "model substitution",
        )
    pair = direct["comparison"]
    require(
        pair["exprc"] == ref["exprc"] and pair["plans"] == folded["frontend"],
        "comparison provenance",
    )
    require(
        direct["upstream"] == UPSTREAM
        and direct["sources"]
        == {
            k: file_sha256(HERE / k)
            for k in ("Independent.lean", "Portable.lean", "portable.spx", "elf.spx")
        },
        "independent source",
    )
    require(
        direct["sizes"] == [511, 512]
        and set(direct["corruptions"]) == {"magic", "operand", "opcode", "exit"}
        and direct["malformed"] == len(BAD_PLANS)
        and direct["usage_controls"] == 2,
        "control drift",
    )
    require(
        len(cases()) == direct["proved"] == pair["cases"]
        and pair["full_checks"] == 18
        and pair["noncorpus_boundaries"] == pair["layouts_per_case"] == 2,
        "incomplete comparison",
    )
    require(pair["tokenizers"] == PINNED_TOKENIZERS, "vocabularies")
    for group, count in (("fixed_nine", 9), ("accepted_corpus", 356)):
        require(pair[group] == count, "corpus count")
        for enc in PINNED_TOKENIZERS:
            for layout in ("minimal", "spaced"):
                row = pair["totals"][group][enc][layout]
                require(sum(row[k] for k in ("win", "tie", "loss")) == count, "token inventory")
    if published:
        require(dumps([prod, folded, direct]) == dumps(records()), "published receipt drift")


if __name__ == "__main__":
    verify(*(read(Path(name)) for name in sys.argv[1:]))
