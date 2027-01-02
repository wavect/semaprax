"""Data-only validation for one closed, fixture-bound native queue."""
import hashlib
import json
import re

from replay import replay

SCHEMA = "semaprax.native-schedule.v1"
MAX_BYTES = 65536
LIMITS = {"events": 132, "wait_edges": 1024, "tasks": 32, "timeout_seconds": 120}
HASHES = {"source", "graph", "compiler", "unit", "clang_version"}
FIELDS = {"schema", "providers", "limits", "workers", "inputs", "dependencies",
          "events", "wakes", "started", "result", "schedule", "digest"}


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def encode(value):
    return json.dumps(value, separators=(",", ":"), sort_keys=True, allow_nan=False).encode()


def digest(data):
    return hashlib.sha256(data).hexdigest()


def _unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "duplicate key")
        result[key] = value
    return result


def decode(data):
    require(len(data) <= MAX_BYTES, "recording exceeds byte limit")
    try:
        return json.loads(data.decode("utf-8"), object_pairs_hook=_unique)
    except (UnicodeError, json.JSONDecodeError, RecursionError):
        raise ValueError("invalid recording") from None


def _waits(events, wakes, workers):
    # A worker keeps the lock after a settlement or a wake until it dispatches,
    # waits, or sees an empty queue. Creation can fail, so bound the number of
    # available workers by actual opportunities to start a helper.
    cursor = idle = 0
    population = 1
    locked = False
    for pos, event in enumerate(events):
        _, kind, _, ready, pending, _, active, _ = event
        while cursor < len(wakes):
            row = wakes[cursor]
            error = f"wait edge {cursor} before event {pos}"
            require(type(row) is list and len(row) == 3 and
                    all(type(x) is int for x in row), error)
            ordinal, mask, change = row
            require(pos <= ordinal < len(events), error)
            if ordinal > pos:
                break
            require(kind in ("dispatch", "success", "failure", "join") and
                    mask == ready and change in (-1, 1), error)
            if change == 1:
                require(pending and active and not ready and idle + active < population, error)
                idle += 1
                locked = False
            else:
                require(idle and not locked, error)
                idle -= 1
                locked = bool(pending)
            cursor += 1
        if locked and pending:
            require(kind == "dispatch", f"event {pos}: worker still holds lock")
        if kind == "dispatch":
            require(active + idle < population, f"event {pos}: no worker available")
            if ready.bit_count() > 1 and not idle:
                population = min(workers, population + 1)
        if kind == "join":
            require(not idle, f"event {pos}: worker still waiting")
        locked = (kind in ("success", "failure", "cancel") and bool(pending)
                  and events[pos + 1][1] not in ("cancel", "drain"))
    require(population == workers, "impossible helper count")
    require(cursor == len(wakes), "wait after close")


def seal(record):
    data = {k: v for k, v in record.items() if k not in ("schedule", "digest")}
    data["schedule"] = digest(encode({k: data[k] for k in
                                      ("workers", "started", "dependencies", "events", "wakes")}))
    data["digest"] = digest(encode(data))
    return data


def validate(record):
    require(type(record) is dict and record.keys() == FIELDS, "unexpected fields")
    require(record["schema"] == SCHEMA and record["providers"] == "none" and
            encode(record["limits"]) == encode(LIMITS), "unsupported schema, providers or limits")
    inputs = record["inputs"]
    require(type(inputs) is dict and inputs.keys() == HASHES, "unexpected input bindings")
    for value in [*inputs.values(), record["result"], record["schedule"], record["digest"]]:
        require(type(value) is str and re.fullmatch("[0-9a-f]{64}", value), "invalid digest")
    events, wakes = record["events"], record["wakes"]
    require(type(events) is list and len(events) <= LIMITS["events"], "event budget exceeded")
    require(type(wakes) is list and len(wakes) <= LIMITS["wait_edges"], "wait budget exceeded")
    report = replay(record["dependencies"], record["workers"], events)
    started = record["started"]
    require(type(started) is int and 0 <= started < record["workers"], "bad helper count")
    _waits(events, wakes, started + 1)
    require(seal(record) == record, "digest mismatch")
    require(len(encode(record)) <= MAX_BYTES, "recording exceeds byte limit")
    return report


def load(path):
    with path.open("rb") as stream:
        record = decode(stream.read(MAX_BYTES + 1))
    validate(record)
    return record


def compare(first, second):
    validate(first)
    validate(second)
    require(first["inputs"] == second["inputs"], "different input bindings")
    return dict(same_result=first["result"] == second["result"],
                same_schedule=first["schedule"] == second["schedule"])
