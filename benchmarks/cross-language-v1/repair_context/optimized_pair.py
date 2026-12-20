"""Compare approved direct and folded images on native and x86 model execution."""

import hashlib
import os
from pathlib import Path

from common import (
    PINNED_TOKENIZERS,
    REPO_ROOT,
    TokenCounter,
    file_sha256,
    sha256,
    strict_json,
)
from exprc_pair import layouts, notation, require, run_fixed
from independent_pair import accepted_corpus, full_control
from model_guest import replay
from postfix_oracle import evaluate

GROUPS = ("all", "grammar", "nontrivial")
SEEDS = (1, 17)


def metric():
    return {"direct": 0, "folded": 0, "wins": 0, "losses": 0, "ties": 0}


def update(row, direct, folded):
    require(
        type(direct) is int and type(folded) is int and direct >= 0 and folded >= 0,
        "invalid metric",
    )
    row["direct"] += direct
    row["folded"] += folded
    row["wins" if folded < direct else "losses" if folded > direct else "ties"] += 1


def make_group():
    return {
        "cases": 0,
        "image_bytes": metric(),
        "model_steps": {str(seed): metric() for seed in SEEDS},
        "tokens": {
            name: {layout: metric() for layout in ("minimal", "spaced", "executed")}
            for name in PINNED_TOKENIZERS
        },
    }


def model_counts(report, image, runner, expected):
    require(
        report.get("schema") == "semaprax.model-guest.v1"
        and report.get("image") == sha256(image)
        and report.get("runner") == runner
        and report.get("stdout") == sha256(expected),
        "model report binding",
    )
    runs = report.get("runs")
    require(isinstance(runs, list) and len(runs) == 2, "model run count")
    result = {}
    for seed, row in zip(SEEDS, runs, strict=True):
        require(
            row.get("seed") == seed
            and row.get("status") == 0
            and type(row.get("steps")) is int
            and row["steps"] > 0,
            "model seed or status",
        )
        result[seed] = row["steps"]
    return result


def compare(
    exprc: Path,
    runner: Path,
    records: list[tuple[str, bytes, int]],
    direct: list[bytes],
    folded: list[bytes],
    root: Path,
) -> dict:
    exprc, runner, root = map(Path, (exprc, runner, root))
    for tool in (exprc, runner):
        require(
            tool.is_absolute() and tool.is_file() and os.access(tool, os.X_OK),
            "tool unavailable",
        )
    require(root.is_dir(), "work directory unavailable")
    require(
        len(records) > 0 and len(records) == len(direct) == len(folded),
        "case alignment",
    )
    receipt_path = REPO_ROOT / "proofs/postfix/exprc-observations.json"
    model_path = REPO_ROOT / "proofs/postfix/model-observations.json"
    receipt = strict_json(receipt_path.read_bytes(), "exprc receipt")
    model_receipt = strict_json(model_path.read_bytes(), "model receipt")
    exprc_hash = file_sha256(exprc)
    runner_hash = file_sha256(runner)
    require(
        exprc_hash == receipt.get("exprc") == model_receipt.get("exprc"),
        "compiler drift",
    )
    require(runner_hash == model_receipt.get("runner"), "runner drift")
    grammar = {source for source, _ in accepted_corpus()}
    groups = {name: make_group() for name in GROUPS}
    counter = TokenCounter()
    digest = hashlib.sha256()
    names = set()
    sources = set()
    output = root / "optimized-pair-program"
    for (name, source, answer), baseline, optimized in zip(
        records, direct, folded, strict=True
    ):
        require(
            isinstance(name, str)
            and name not in names
            and isinstance(source, bytes)
            and source not in sources
            and type(answer) is int,
            "duplicate or malformed case",
        )
        require(
            type(baseline) is bytes and type(optimized) is bytes,
            "invalid approved images",
        )
        names.add(name)
        sources.add(source)
        parsed = evaluate(source)
        require(parsed[-1]["value"] == answer, "expression value changed")
        expected = f"{answer}\n".encode("ascii")
        rattle = notation(source, answer)
        status, original, error = run_fixed([str(exprc)], rattle, root)
        require(
            (status, error) == (0, b"") and original == baseline, "Rattle bytes differ"
        )
        summaries = []
        for image in (baseline, optimized):
            with output.open("xb") as stream:
                stream.write(image)
            output.chmod(0o500)
            require(output.read_bytes() == image, "artifact changed")
            status, stdout, stderr = run_fixed([str(output)], b"", root)
            require(
                (status, stdout, stderr) == (0, expected, b""),
                "native execution mismatch",
            )
            full_control(output, root)
            output.unlink()
            summaries.append(
                model_counts(
                    replay(runner, image, sha256(image), expected, root),
                    image,
                    runner_hash,
                    expected,
                )
            )
        spaced, minimal = layouts(source)
        memberships = (
            True,
            source in grammar,
            sum(row["token"] in "+-*~" for row in parsed) >= 2,
        )
        for group, present in zip(GROUPS, memberships, strict=True):
            if not present:
                continue
            item = groups[group]
            item["cases"] += 1
            update(item["image_bytes"], len(baseline), len(optimized))
            for seed in SEEDS:
                update(
                    item["model_steps"][str(seed)],
                    summaries[0][seed],
                    summaries[1][seed],
                )
            for encoding in PINNED_TOKENIZERS:
                for layout, value, upstream in (
                    ("minimal", minimal, rattle[:-1]),
                    ("spaced", spaced, rattle),
                    ("executed", source, rattle),
                ):
                    update(
                        item["tokens"][encoding][layout],
                        counter.count(upstream, encoding),
                        counter.count(value, encoding),
                    )
        for data in (
            name.encode(),
            source,
            str(answer).encode(),
            baseline,
            optimized,
            expected,
            str(summaries[0][1]).encode(),
            str(summaries[1][1]).encode(),
            str(summaries[0][17]).encode(),
            str(summaries[1][17]).encode(),
        ):
            digest.update(len(data).to_bytes(8, "big"))
            digest.update(data)
    return {
        "schema": "semaprax.postfix-optimized-pair.v1",
        "cases": len(records),
        "groups": groups,
        "tokenizers": PINNED_TOKENIZERS,
        "exprc": exprc_hash,
        "runner": runner_hash,
        "exprc_receipt": file_sha256(receipt_path),
        "model_receipt": file_sha256(model_path),
        "paired_observations_sha256": digest.hexdigest(),
    }
