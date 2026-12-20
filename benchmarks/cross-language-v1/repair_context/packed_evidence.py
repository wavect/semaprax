"""Recompute packed comparison statistics and bind a fresh deterministic replay."""

from pathlib import Path
import re
import sys

from common import dumps, file_sha256, sha256, strict_json
from launch_pairs import summarize as summarize_launches
from packed_metrics import SCHEMA, summarize
from packed_replay import records
from process_proof import HERE, require


def unpack(data):
    chunks = {key: bytearray() for key in ("RESULT", "DIRECT", "FOLDED")}
    for line in data.splitlines():
        match = re.fullmatch(rb"PACKED_(RESULT|DIRECT|FOLDED) ([0-9]+) (.+)", line)
        require(match is not None, "malformed output record")
        label, offset, part = match.groups()
        buf = chunks[label.decode()]
        require(len(buf) == int(offset) and len(part) <= 4096, "out-of-order record")
        buf.extend(part)
    return tuple(strict_json(bytes(raw), label) for label, raw in chunks.items())


def load():
    return tuple(
        strict_json((HERE / f"packed-{suffix}.json").read_bytes(), suffix)
        for suffix in ("observations", "direct-launches", "folded-launches")
    )


def verify(result, direct, folded):
    prior = strict_json((HERE / "source-observations.json").read_bytes(), "compiler")
    require(result["schema"] == "semaprax.packed-linux.v1", "unknown version")
    require(
        (result["compiler"], result["lean"], result["upstream"])
        == (prior["semaprax"], prior["lean"], prior["upstream"]),
        "compiler drift",
    )
    sources = {
        **prior["sources"],
        **{n: file_sha256(HERE / n) for n in ("Packed.lean", "packed.spx")},
    }
    require(
        sources == result["sources"]
        and all(file_sha256(HERE / n) == h for n, h in sources.items()),
        "source drift",
    )
    metrics = result["metrics"]
    require(metrics["schema"] == SCHEMA, "metrics version")
    for key in ("runner", "exprc"):
        require(metrics[key] == prior["comparison"][key], "benchmark tool drift")
    inventory = records()
    rows = metrics["cases"]
    require(len(rows) == len(inventory) == 375, "case inventory")
    for row, (name, source, value) in zip(rows, inventory, strict=True):
        require(
            (row["name"], row["source"], row["value"]) == (name, sha256(source), value),
            "case drift",
        )
        for role in ("direct", "folded", "packed"):
            item = row[role]
            require(
                re.fullmatch("sha256:[0-9a-f]{64}", item["image"]) is not None,
                "invalid file identity",
            )
            require(
                all(
                    type(item[k]) is int and item[k] > 0
                    for k in ("bytes", "seed_1_steps", "seed_17_steps")
                ),
                "invalid cost",
            )
        require(row["packed"]["image"] != row["direct"]["image"], "direct fallback")
    # Compare both previous baselines against the 363 identical prior inputs.
    old = prior["comparison"]["groups"]["all"]
    for role in ("direct", "folded"):
        for key, metric in (
            ("bytes", old["image_bytes"]),
            ("seed_1_steps", old["model_steps"]["1"]),
            ("seed_17_steps", old["model_steps"]["17"]),
        ):
            require(
                sum(r[role][key] for r in rows[: old["cases"]]) == metric[role],
                "prior result drift",
            )
    for role, run in (("direct", direct), ("folded", folded)):
        require(metrics[f"against_{role}"] == summarize(rows, role), "metric totals")
        require(
            run["schema"] == "semaprax.postfix-linux-launch.v1"
            and run["comparison"] == sha256(dumps(metrics)),
            "timing identity",
        )
        require(
            run["clock"] == "perf_counter_ns"
            and run["warmups_per_side"] == 1
            and run["even_order"] == "ABBA BAAB"
            and run["odd_order"] == "BAAB ABBA",
            "timing protocol",
        )
        require(
            summarize_launches(inventory, run["samples"]) == run["summary"],
            "timing summary",
        )


if __name__ == "__main__":
    published = load()
    verify(*published)
    if len(sys.argv) == 2:
        replay = unpack(Path(sys.argv[1]).read_bytes())
        verify(*replay)
        require(dumps(replay[0]) == dumps(published[0]), "deterministic replay drift")
    for role, run in zip(("direct", "folded"), published[1:], strict=True):
        print(role, published[0]["metrics"][f"against_{role}"], run["summary"])
