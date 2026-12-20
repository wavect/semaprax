"""Compare three already kernel-approved ELF variants on fixed inputs."""

import hashlib
from pathlib import Path
import tempfile

from common import REPO_ROOT, file_sha256, sha256, strict_json
from exprc_pair import notation, require, run_fixed
from independent_pair import full_control
from launch_pairs import measure
from model_guest import replay
from postfix_oracle import evaluate

HERE = REPO_ROOT / "proofs/postfix"
SCHEMA = "semaprax.postfix-packed-metrics.v1"


def binding(records, direct, folded, packed):
    digest = hashlib.sha256((SCHEMA + "\0").encode())
    for (name, source, answer), a, b, c in zip(
        records, direct, folded, packed, strict=True
    ):
        for value in (name.encode(), source, str(answer).encode(), a, b, c):
            digest.update(len(value).to_bytes(8, "big"))
            digest.update(value)
    return "sha256:" + digest.hexdigest()


def summarize(rows, baseline):
    out = {}
    for key in ("bytes", "seed_1_steps", "seed_17_steps"):
        pairs = [(row[baseline][key], row["packed"][key]) for row in rows]
        out[key] = {
            "baseline": sum(a for a, _ in pairs),
            "packed": sum(b for _, b in pairs),
            "wins": sum(b < a for a, b in pairs),
            "ties": sum(b == a for a, b in pairs),
            "losses": sum(b > a for a, b in pairs),
        }
    return out


def compare(exprc, runner, records, direct, folded, packed, root):
    exprc, runner, root = Path(exprc), Path(runner), Path(root)
    require(
        exprc.is_absolute() and runner.is_absolute() and root.is_absolute(),
        "absolute paths required",
    )
    require(
        0 < len(records) <= 1024
        and len(direct) == len(folded) == len(packed) == len(records),
        "inventory",
    )
    require(len({record[0] for record in records}) == len(records), "duplicate case")
    for (name, source, answer), a, b, c in zip(
        records, direct, folded, packed, strict=True
    ):
        require(
            type(name) is str
            and name
            and type(source) is bytes
            and type(answer) is int,
            "case type",
        )
        require(evaluate(source)[-1]["value"] == answer, "case meaning")
        require(
            all(
                type(image) is bytes and 64 <= len(image) <= 1024 * 1024
                for image in (a, b, c)
            ),
            "image limits",
        )
    prior = strict_json(
        (HERE / "exprc-observations.json").read_bytes(), "exprc receipt"
    )
    model = strict_json(
        (HERE / "model-observations.json").read_bytes(), "model receipt"
    )
    require(
        file_sha256(exprc) == prior["exprc"] and file_sha256(runner) == model["runner"],
        "tool identity drift",
    )
    digest = binding(records, direct, folded, packed)
    rows = []
    with tempfile.TemporaryDirectory(prefix="packed-metrics-", dir=root) as tmp:
        work = Path(tmp)
        for index, ((name, source, answer), a, b, c) in enumerate(
            zip(records, direct, folded, packed, strict=True)
        ):
            status, generated, err = run_fixed(
                [str(exprc)], notation(source, answer), work
            )
            require((status, generated, err) == (0, a, b""), "Rattle bytes drift")
            expected = f"{answer}\n".encode("ascii")
            row = {"name": name, "source": sha256(source), "value": answer}
            for label, image in (("direct", a), ("folded", b), ("packed", c)):
                artifact = work / (str(index) + "-" + label)
                with artifact.open("xb") as stream:
                    stream.write(image)
                artifact.chmod(0o500)
                require(artifact.read_bytes() == image, "artifact write drift")
                status, output, error = run_fixed([str(artifact)], b"", work)
                require((status, output, error) == (0, expected, b""), "native outcome")
                full_control(artifact, work)
                require(artifact.read_bytes() == image, "artifact drift")
                model_result = replay(runner, image, sha256(image), expected, work)
                runs = model_result["runs"]
                require(
                    [r["seed"] for r in runs] == [1, 17]
                    and all(r["status"] == 0 for r in runs),
                    "model outcomes",
                )
                row[label] = {
                    "image": sha256(image),
                    "bytes": len(image),
                    "seed_1_steps": runs[0]["steps"],
                    "seed_17_steps": runs[1]["steps"],
                }
            rows.append(row)
    deterministic = {
        "schema": SCHEMA,
        "binding": digest,
        "exprc": file_sha256(exprc),
        "runner": file_sha256(runner),
        "cases": rows,
        "against_direct": summarize(rows, "direct"),
        "against_folded": summarize(rows, "folded"),
    }
    timing = {}
    for name, reference in (("direct", direct), ("folded", folded)):
        timed_images = [
            (record[1], (base, compact))
            for record, base, compact in zip(records, reference, packed, strict=True)
        ]
        timing[name] = measure(records, timed_images, root, deterministic)
    return deterministic, timing
