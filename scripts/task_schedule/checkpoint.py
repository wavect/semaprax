"""Replay a bounded recursive search decision with an explicit local driver."""
import subprocess

from recording import decode, digest, encode, require


def execute(options):
    with options.source.open("rb") as stream:
        source = stream.read(1_048_577)
    require(len(source) <= 1_048_576, "callback module too large")
    with options.trace.open("rb") as stream:
        record = decode(stream.read(65537))
    require(isinstance(record, dict) and record.get("schema") == "semaprax.task-checkpoint.v1",
            "expected one CPU checkpoint")
    require(record.get("source") == digest(source), "callback source drift")
    child = record["child"]
    require(child is None or (type(child) is list and len(child) == 2),
            "invalid child budget")
    seed, cap = child or [0, 0]
    workers, steps = record["workers"], record["max_steps"]
    depth, points = record["depth"], record["points"]
    args = [workers, steps, depth, points, seed, cap]
    require(all(type(arg) is int and 0 <= arg < 2**64 for arg in args),
            "invalid checkpoint parameter")
    require(1 <= workers <= 4 and 1 <= steps <= 1_000_000 and depth <= 7,
            "checkpoint limits exceeded")
    require(child is None or 1 <= seed < 2**(depth + 1), "invalid child")
    forced = 0
    expected = dict(record)
    if record["reason"] == "external":
        point = record["ordinal"]
        require(type(point) is int and 0 <= point < 510, "invalid external decision")
        forced = point + 1
        # The driver refuses a forced point outside the originally admitted
        # prefix. A fresh parent budget reproduces an observed external stop.
        expected.update(points=point, reason="parent")
    driver = options.driver.resolve(strict=True)
    result = subprocess.run([driver, "--project", *map(str, args), str(forced)],
                            input=source, capture_output=True, timeout=120)
    require(result.returncode == 0, "driver refused source, limits or replay")
    decision, sep, projection = result.stdout.partition(b"\n")
    require(sep and projection and encode(decode(decision)) == encode(expected),
            "checked callback result or decision differs")
    return dict(replayed_decisions=True, source=record["source"], ordinal=record["ordinal"],
                reason=record["reason"], projection=digest(projection),
                replayed_os_wakes=False)
