"""Read bounded, repeat-checked Project execution traces from a trusted local helper."""

import argparse
import hashlib
import json
from pathlib import Path
import resource
import subprocess
import sys
import tempfile

SCHEMA = "semaprax.project-source-trace.v1"
LIMIT = 4 << 20
DOMAIN = b"semaprax.project-source-trace.payload.v1\0"


class Refusal(ValueError):
    pass


def require(ok, code="invalid-capture"):
    if not ok:
        raise Refusal(code)


def digest(raw):
    return "sha256:" + hashlib.sha256(raw).hexdigest()


def encode(doc):
    return (
        json.dumps(
            doc,
            ensure_ascii=False,
            sort_keys=True,
            separators=(",", ":"),
            allow_nan=False,
        ).encode()
        + b"\n"
    )


def regular(path):
    require(
        path.is_absolute() and not path.is_symlink() and path.is_file(),
        "regular-file-required",
    )


def read(path, limit):
    regular(path)
    with path.open("rb") as f:
        raw = f.read(limit + 1)
    require(0 < len(raw) <= limit, "input-limit")
    return raw


def pin(path):
    regular(path)
    with path.open("rb") as f:
        return "sha256:" + hashlib.file_digest(f, "sha256").hexdigest()


def load(raw):
    def unique(pairs):
        obj = dict(pairs)
        require(len(obj) == len(pairs))
        return obj

    return json.loads(raw.decode("utf8"), object_pairs_hook=unique)


def observe(args, manifest):
    # The helper holds and rechecks every Project input. Its output includes
    # compiler source digests even for files outside the execution path.
    manifest_bytes = read(manifest, 1 << 20)

    def cap():
        resource.setrlimit(resource.RLIMIT_FSIZE, (LIMIT, LIMIT))

    with (
        tempfile.TemporaryDirectory(dir=args.scratch) as root,
        tempfile.TemporaryFile(dir=root) as out,
        tempfile.TemporaryFile(dir=root) as err,
    ):
        proc = subprocess.run(
            [args.helper, manifest, args.role, str(args.steps), str(args.events)],
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=err,
            cwd=root,
            env={"PATH": "/usr/bin:/bin", "TMPDIR": root, "HOME": root, "LC_ALL": "C"},
            preexec_fn=cap,
            timeout=45,
        )
        err.seek(0)
        error = err.read(64)
        if error == b"trace-truncated\n":
            raise Refusal("trace-truncated")
        require(not error and proc.returncode == 0, "execution-refused")
        out.seek(0)
        raw = out.read(LIMIT + 1)
    require(read(manifest, 1 << 20) == manifest_bytes, "manifest-drift")
    require(0 < len(raw) < LIMIT and raw.endswith(b"\n"))
    return digest(manifest_bytes), raw


def decode(raw, args):
    *lines, wire = raw[:-1].split(b"\n")
    env = load(wire)
    payload = wire.partition(b',"payload":')[2][:-1]
    require(
        env["schema"] == SCHEMA
        and env["bytes"] == len(payload)
        and env["digest"]
        == digest(DOMAIN + len(payload).to_bytes(8, "little") + payload)
    )
    doc = env["payload"]
    require(doc["schema"] == SCHEMA and doc["role"] == args.role)
    require(
        doc["limits"]
        == dict(max_steps=args.steps, max_events=args.events, max_bytes=1 << 20)
    )
    rows = doc["events"]
    require(
        len(rows) <= args.events
        and doc["truncation"]
        == dict(recorded_events=len(rows), dropped_events=0, truncated=False)
    )
    steps = doc["fuel"]["steps_used"]
    require(0 <= steps <= args.steps and doc["fuel"]["max_steps"] == args.steps)
    paths = {}
    positions = {}
    for line in lines:
        item = load(line)
        require(type(item) is list and all(type(v) is str for v in item))
        if len(item) == 2:
            path, hash_value = item
            require(
                path not in paths
                and not Path(path).is_absolute()
                and ".." not in Path(path).parts
            )
            paths[path] = hash_value
        else:
            func, expr, position, kind, target = item
            require((func, expr) not in positions)
            positions[func, expr] = (position, kind, target)
    require(paths)
    prev = 0
    for i, row in enumerate(rows):
        source = row["source"]
        require(row["index"] == i and prev < row["step"] <= steps)
        require(source["path"] in paths and source["digest"] == paths[source["path"]])
        row["rolePath"], row["op"], row["target"] = positions[
            row["function_id"], row["expression_id"]
        ]
        require(
            row["rolePath"].startswith(row["phase"])
            and row["phase"] in ("body", "requires", "ensures")
        )
        prev = row["step"]
    return doc, wire


def event(row):
    span = row["span"]
    return [
        row["index"],
        row["step"],
        row["depth"],
        row["function_id"],
        row["phase"],
        row["rolePath"],
        row["op"],
        row["target"],
        row["source"]["path"],
        span["line"],
        span["column"],
        span["start"],
        span["end"],
    ]


def status(doc):
    outcome = doc["outcome"]
    key = outcome["kind"]
    if key == "language_failure":
        info = outcome["status"]
        return [key, info["domain_id"], info["code"]]
    require(key in ("returned", "fuel_exhausted", "call_depth_exceeded"))
    return [key]


def summarize(capture, doc, wire, full):
    manifest, raw = capture
    # Each execution visit counts. Depth is zero-based in the compiler trace.
    counts = {}
    for row in doc["events"]:
        ident = row["function_id"]
        agg = counts.setdefault(ident, [0, 0, 0, 0, 0, 0])
        agg[0] += 1
        agg[1] = max(agg[1], row["depth"])
        agg[2] += row["op"] == "call"
        agg[3 + ("requires", "body", "ensures").index(row["phase"])] += 1
    result = dict(
        manifest=manifest,
        capture=digest(raw),
        entry=doc["stable_id"],
        status=status(doc),
        steps=doc["fuel"]["steps_used"],
        events=len(doc["events"]),
        functions=counts,
    )
    if doc["outcome"]["kind"] != "returned" and doc["events"]:
        result["last"] = event(doc["events"][-1])
    if full:
        # Keep the canonical envelope byte-for-byte, including original field order.
        result["trace"] = wire.decode()
    return result


def compare(before, after):
    require(
        all(
            before[k] == after[k]
            for k in (
                "project_schema",
                "project",
                "module",
                "role",
                "stable_id",
                "limits",
            )
        ),
        "incompatible-roots",
    )

    def key(row):
        # Exclude spans, expression IDs, literal values and source revisions.
        return tuple(
            row[k]
            for k in ("depth", "function_id", "phase", "rolePath", "op", "target")
        )

    old, new = before["events"], after["events"]
    at = next(
        (i for i, (left, right) in enumerate(zip(old, new)) if key(left) != key(right)),
        min(len(old), len(new)),
    )
    difference = None
    if len(old) != at or len(new) != at:
        difference = dict(
            index=at,
            before=event(old[at]) if at < len(old) else None,
            after=event(new[at]) if at < len(new) else None,
        )
    return dict(
        first=difference,
        outcomeChanged=before["outcome"] != after["outcome"],
        fuelChanged=before["fuel"] != after["fuel"],
    )


def execute(args):
    tool = pin(args.helper)
    require(
        args.scratch.is_absolute()
        and args.scratch.is_dir()
        and not args.scratch.is_symlink(),
        "scratch-directory",
    )
    require(
        1 <= args.steps <= 1_000_000
        and 1 <= args.events <= 4096
        and 1 <= args.max_bytes <= LIMIT,
        "limits",
    )
    require(
        0 <= args.radius <= 8 and (args.focus is not None or not args.radius),
        "window-limit",
    )
    prior = read(args.verify, LIMIT) if args.verify else None
    current = observe(args, args.manifest)
    doc, wire = decode(current[1], args)
    result = dict(
        schema="semaprax.project-debug.v1",
        helper=tool,
        role=args.role,
        current=summarize(current, doc, wire, args.full),
    )
    if args.focus is not None:
        i = args.focus
        rows = doc["events"]
        require(0 <= i < len(rows), "event-range")
        result["focus"] = i
        result["radius"] = args.radius
        result["window"] = [
            event(row) for row in rows[max(0, i - args.radius) : i + args.radius + 1]
        ]
    if args.baseline:
        base = observe(args, args.baseline)
        old, prior_wire = decode(base[1], args)
        result["comparison"] = compare(old, doc)
        result["baseline"] = summarize(base, old, prior_wire, args.full)
        # Reobserve each tree across the comparison. Never load a source
        # path, executable or parameter from prior evidence.
        require(
            current == observe(args, args.manifest)
            and base == observe(args, args.baseline),
            "source-drift",
        )
    require(tool == pin(args.helper), "helper-drift")
    data = encode(result)
    require(len(data) <= args.max_bytes, "budget-exceeded")
    require(prior is None or prior == data, "replay-mismatch")
    return data


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("manifest", "scratch", "helper", "baseline", "verify"):
        parser.add_argument(
            "--" + name, type=Path, required=name not in ("baseline", "verify")
        )
    parser.add_argument("--role", choices=("entry", "test"), default="entry")
    parser.add_argument("--steps", type=int, default=100000)
    parser.add_argument("--events", type=int, default=4096)
    parser.add_argument("--focus", type=int)
    parser.add_argument("--radius", type=int, default=0)
    parser.add_argument("--max-bytes", type=int)
    parser.add_argument("--full", action="store_true")
    args = parser.parse_args()
    if args.max_bytes is None:
        args.max_bytes = LIMIT if args.full else 8192
    try:
        data = execute(args)
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        RecursionError,
        subprocess.SubprocessError,
    ) as exc:
        # Never pass through helper stderr, locations, source or JSON data.
        print(
            str(exc) if isinstance(exc, Refusal) else "execution-refused",
            file=sys.stderr,
        )
        return 2
    sys.stdout.buffer.write(data)
    return 0


if __name__ == "__main__":
    sys.exit(main())
