"""Replay only trusted receipt.fee fixtures against an immutable original."""

import argparse
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
EDITS = HERE.parents[2] / "scripts/check_edits"
sys.path[:0] = [str(HERE), str(EDITS)]
import attempt  # noqa: E402
import cold_handoff as cold  # noqa: E402
import text_exchange as full  # noqa: E402
from text_exchange import file_sha256, require, wire  # noqa: E402

STEPS = (1, 16, 32)
TASK = full.TASK.replace("the entire file", "one edit attempt")
GUIDE = (
    'Submit ["run",[digest,[[start,end,replacement],...]]] against the original app '
    'each time. Copy the supplied SHA-256 hex digest. Use sorted disjoint half-open '
    'UTF-8 byte ranges and replacement strings. Return the complete accepted {"app":text}.'
)


def run(compiler, work, steps, base, digest, start, replacement):
    request = [digest, [[start, start + 1, replacement]]]
    frame = wire(["run", request])
    candidate = attempt.restore(base, wire(json.loads(frame)[1]))
    require(candidate == full.source(steps, replacement).encode(), "unexpected edit")
    path = work / "amount.spx"
    path.write_bytes(candidate)
    p = subprocess.run([compiler, "run", path.name], cwd=work, input=b"",
                       capture_output=True, timeout=30)
    require(path.read_bytes() == candidate, "source drift")
    return candidate, frame, [p.returncode, p.stdout.decode(), p.stderr.decode()]


def measure(counter, messages):
    rows = {name: cold.charge(frame, counter) for name, frame in messages.items()}
    totals = {key: sum(row[key] for row in rows.values()) for key in cold.METRICS}
    return dict(messages=rows, totals=totals)


def study(compiler, work, counter, steps):
    base = full.source(steps, "x").encode()
    digest = hashlib.sha256(base).hexdigest()
    marker = b"\n    x\n}"
    require(base.count(marker) == 1, "expected one incomplete body")
    start = base.index(marker) + len(b"\n    ")
    initial = {"app": base.decode()}
    handoff = wire([[TASK, GUIDE, digest], initial])
    wrong, first, failure = run(compiler, work, steps, base, digest, start, "x - 1")
    require(failure[:2] == [1, ""] and
            '"domain_id":"semaprax.contract.v1","code":2' in failure[2] and
            "contract: ensures result == x + 1 in receipt.fee\n" in failure[2] and
            f"arguments: x = {steps + 2}\n" in failure[2], failure)
    # Construct the correction only after observing the actual refusal. The
    # failed candidate is longer, but never becomes the receiver's edit base.
    fixed, retry, success = run(compiler, work, steps, base, digest, start, "x + 1")
    require(success == [0, f"{steps + 3}\n", ""], success)
    replies = dict(failure=wire(failure), success=wire(success))
    resident = measure(counter, dict(handoff=handoff, first_call=first, retry=retry,
                                     final=wire({"app": fixed.decode()}), **replies))

    # Recreate every complete frame independently of the saved costs. The
    # same installed packet codec must recover each exact source in order.
    raw, packets = [], []
    for source in (base, wrong, fixed):
        files = {"app": source.decode()}
        encoded = full.codec(compiler, work, "pack", wire(["text1", files]))
        require(full.codec(compiler, work, "unpack", encoded) == wire(files), "packet changed bytes")
        raw.append(files)
        packets.append(json.loads(encoded))

    def baseline(instruction, files):
        return measure(counter, dict(handoff=wire([instruction, files[0]]),
                                     first_call=wire(["run", files[1]]),
                                     retry=wire(["run", files[2]]), final=wire(files[2]), **replies))

    routes = dict(raw=baseline([full.TASK, 'Use {"app":text}.'], raw),
                  text1=baseline([full.TASK, full.GUIDE, full.CODES], packets))
    saved = {route: {k: row["totals"][k] - resident["totals"][k] for k in cold.METRICS}
             for route, row in routes.items()}
    return dict(steps=steps, retained_bytes=len(base), base_sha256=digest,
                source_sha256=[full.sha256(s) for s in (base, wrong, fixed)],
                requests=[json.loads(first), json.loads(retry)], replies=[failure, success],
                routes=routes, independent=resident, savings_vs=saved)


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("compiler", "scratch", "baseline"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    require(all(p.is_absolute() for p in vars(args).values()), "use absolute paths")
    counter = full.TokenCounter()
    pins = [counter.identity(k) for k in cold.VOCABS]
    require(all(p["package_version"] == "0.12.0" for p in pins), "tokenizer version")
    shared = dict(compiler=args.compiler, sender=Path(cold.handoff.__file__),
                  replay=Path(full.__file__), driver=Path(cold.__file__))
    files = dict(**shared, baseline=args.baseline, measurement=Path(__file__),
                 attempt=Path(attempt.__file__), resident=EDITS / "resident.py")

    def snapshot():
        return {key: file_sha256(path) for key, path in files.items()}

    inputs = snapshot()
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        cases = [study(args.compiler, Path(root), counter, n) for n in STEPS]
    # The receipt is consulted only after every attempt. It contributes no
    # answer, coordinates, compiler output or price to the replay above.
    prior = json.loads(args.baseline.read_bytes())
    require(prior["schema"] == "semaprax.cold-handoff.v1" and prior["tokenizers"] == pins and
            prior["sha256"] == {k: inputs[k] for k in shared}, "baseline identity drift")
    for case, old in zip(cases, prior["cases"], strict=True):
        for key in ("steps", "replies", "routes"):
            require(case[key] == old[key], f"{case['steps']}: {key} mismatch")
    require(snapshot() == inputs, "input drift")
    print(json.dumps(dict(schema="semaprax.independent-retry.v1", sha256=inputs,
                          instruction=[TASK, GUIDE], tokenizers=pins, cases=cases),
                     sort_keys=True, indent=1))


if __name__ == "__main__":
    main()
