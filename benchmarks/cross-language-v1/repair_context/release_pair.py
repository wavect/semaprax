"""Compare nine proof-bound production outputs with the pinned Rattle demo."""

from pathlib import Path
import tempfile

from common import (
    PINNED_TOKENIZERS,
    REPO_ROOT,
    TokenCounter,
    dumps,
    file_sha256,
    sha256,
    strict_json,
)
from exprc_pair import CASES, notation, require, run_fixed
from launch_pairs import measure, summarize
from postfix_oracle import validate

HERE = REPO_ROOT / "proofs/postfix"
SCHEMA = "semaprax.release-pair.v1"


def receipts():
    p = HERE / "production-observations.json"
    r = HERE / "exprc-observations.json"
    production = strict_json(p.read_bytes(), "production receipt")
    upstream = strict_json(r.read_bytes(), "Rattle receipt")
    require(
        len(production["native"]["cases"]) == len(upstream["cases"]) == len(CASES),
        "receipt inventory",
    )
    return (
        production,
        upstream,
        {"production": file_sha256(p), "rattle": file_sha256(r)},
    )


def cost(counter, data):
    return {
        "bytes": len(data),
        "sha256": sha256(data),
        **{name: counter.count(data, name) for name in PINNED_TOKENIZERS},
    }


def compare(exprc, modules, binaries, root):
    exprc, root = Path(exprc), Path(root)
    require(exprc.is_absolute() and root.is_absolute(), "absolute paths required")
    require(len(modules) == len(binaries) == len(CASES), "case inventory")
    production, upstream, references = receipts()
    require(file_sha256(exprc) == upstream["exprc"], "compiler drift")
    counter = TokenCounter()
    rows = []
    timed_images = []
    with tempfile.TemporaryDirectory(prefix="release-pair-", dir=root) as tmp:
        work = Path(tmp)
        for (name, source, answer), module, image, old, rattle in zip(
            CASES,
            modules,
            binaries,
            production["native"]["cases"],
            upstream["cases"],
            strict=True,
        ):
            require(
                type(module) is bytes
                and type(image) is bytes
                and len(module) <= 8192
                and 64 <= len(image) <= 1024 * 1024,
                "bounded input",
            )
            require(
                old["name"] == rattle["name"] == name
                and old["value"] == rattle["value"] == answer,
                "case identity",
            )
            require(
                old["source"] == rattle["semaprax_input"]["sha256"] == sha256(source),
                "source drift",
            )
            require(
                old["generated"] == sha256(module) and old["image"] == sha256(image),
                "production image drift",
            )
            require(
                validate(source, module)[-1]["value"] == answer, "generated meaning"
            )
            rattle_text = notation(source, answer)
            status, foreign, error = run_fixed([str(exprc)], rattle_text, work)
            require(
                status == 0
                and not error
                and sha256(foreign) == rattle["execution"]["elf_sha256"],
                "Rattle image drift",
            )
            expected = f"{answer}\n".encode("ascii")
            require(
                old["status"] == 0
                and old["stdout"]
                == rattle["execution"]["stdout_sha256"]
                == sha256(expected),
                "receipt outcome",
            )
            for label, blob in (("rattle", foreign), ("semaprax", image)):
                artifact = work / label
                with artifact.open("xb") as stream:
                    stream.write(blob)
                artifact.chmod(0o500)
                require(artifact.read_bytes() == blob, "artifact drift")
                result = run_fixed([str(artifact)], b"", work)
                require(
                    result == (0, expected, b"") and artifact.read_bytes() == blob,
                    "native outcome",
                )
                artifact.unlink()
            rows.append(
                {
                    "name": name,
                    "value": answer,
                    "input": cost(counter, source),
                    "rattle_notation": cost(counter, rattle_text),
                    "module": cost(counter, module),
                    "module_ascii": module.decode("ascii"),
                    "rattle_elf": {"sha256": sha256(foreign), "bytes": len(foreign)},
                    "semaprax_elf": {"sha256": sha256(image), "bytes": len(image)},
                    "stdout": sha256(expected),
                }
            )
            timed_images.append((source, (foreign, image)))
        evidence = {
            "schema": SCHEMA,
            "references": references,
            "exprc": file_sha256(exprc),
            "tokenizers": PINNED_TOKENIZERS,
            "cases": rows,
        }
        timing = {
            "schema": "semaprax.release-launch-rounds.v1",
            "rounds": [measure(CASES, timed_images, work, evidence) for _ in range(9)],
        }
    verify(evidence, timing)
    return evidence, timing


def verify(evidence, timing):
    production, upstream, references = receipts()
    require(
        type(evidence) is dict
        and evidence.get("schema") == SCHEMA
        and evidence.get("references") == references,
        "evidence identity",
    )
    require(
        evidence.get("exprc") == upstream["exprc"]
        and evidence.get("tokenizers") == PINNED_TOKENIZERS,
        "tools",
    )
    rows = evidence.get("cases")
    require(type(rows) is list and len(rows) == len(CASES), "case inventory")
    counter = TokenCounter()
    for (name, source, answer), row, old, other in zip(
        CASES, rows, production["native"]["cases"], upstream["cases"], strict=True
    ):
        require(
            row["name"] == old["name"] == other["name"] == name
            and row["value"] == old["value"] == other["value"] == answer,
            "case identity",
        )
        module = row["module_ascii"].encode("ascii")
        require(
            len(module) <= 8192 and validate(source, module)[-1]["value"] == answer,
            "module",
        )
        require(
            row["input"] == cost(counter, source)
            and row["rattle_notation"] == cost(counter, notation(source, answer))
            and row["module"] == cost(counter, module),
            "counts",
        )
        require(
            row["input"] == other["semaprax_input"]
            and row["input"]["sha256"] == old["source"]
            and row["rattle_notation"] == other["rattle_input"]
            and row["module"]["sha256"] == old["generated"]
            and row["semaprax_elf"]["sha256"] == old["image"]
            and row["rattle_elf"]["sha256"] == other["execution"]["elf_sha256"],
            "artifact identity",
        )
        require(
            type(row["semaprax_elf"]["bytes"]) is int
            and 64 <= row["semaprax_elf"]["bytes"] <= 1024 * 1024
            and row["rattle_elf"]["bytes"] == other["execution"]["elf_bytes"],
            "artifact lengths",
        )
        require(
            row["stdout"]
            == old["stdout"]
            == other["execution"]["stdout_sha256"]
            == sha256(f"{answer}\n".encode()),
            "outcome",
        )
    require(
        type(timing) is dict
        and timing.get("schema") == "semaprax.release-launch-rounds.v1"
        and type(timing.get("rounds")) is list
        and len(timing["rounds"]) == 9,
        "timing inventory",
    )
    for result in timing["rounds"]:
        require(
            result["schema"] == "semaprax.postfix-linux-launch.v1"
            and result["platform"][::2] == ["Linux", "x86_64"]
            and result["available_cpus"] > 0
            and result["comparison"] == sha256(dumps(evidence)),
            "timing binding",
        )
        require(
            result["summary"] == summarize(CASES, result["samples"]), "timing summary"
        )
        require(
            result["clock"] == "perf_counter_ns"
            and result["warmups_per_side"] == 1
            and result["even_order"] == "ABBA BAAB"
            and result["odd_order"] == "BAAB ABBA",
            "timing method",
        )
    return True
