"""Run in a private host sandbox with pinned binaries and cached tokenizers."""

import argparse
import base64
import hashlib
from importlib.metadata import version
import io
import json
from pathlib import Path
import subprocess
import sys
import tempfile

import tiktoken

HOST = Path(__file__).resolve().parents[4] / "scripts/json_schema"
sys.path.insert(0, str(HOST))
import build_runtime  # noqa: E402
from generate import digest, encode  # noqa: E402
import runtime_plan  # noqa: E402
import replay_session  # noqa: E402

RELEASE = "sha256:900c7649b0a0056e3ce677a3e2f7a0928947eeb6fb1e12698c4cc00e4835683a"
SCHEMAS = [b'{"type":"integer"}', b'{"type":"string"}']
# Each row contains an explicitly selected schema, lexical JSON and expected verdict.
GROUPS = [
    [(0, "17", True), (1, '"ok"', True), (0, "false", False)],
    [(1, "12", False), (0, "-1", True), (1, r'"\u0061"', True)],
    [(1, '"🦉"', True), (1, "null", False), (0, "[]", False)],
    [(0, ' "1" ', False), (1, '""', True), (0, "0", True)],
]


def require(ok, message):
    if not ok:
        raise ValueError(message)


def tool(path):
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


def source():
    def literal(text):
        return json.dumps(text, ensure_ascii=False)

    calls = ",\n".join(
        f"    check(s{i}, {literal(doc)})" for group in GROUPS for i, doc, _ in group
    )
    return (
        """module probe
import std/json (decode)
import std/jsonschema (compile, Schema, validateCompiled)
import std/result (Ok, Err)
import std/string (join)

pure func check(s: Schema, raw: string) -> string =
  match decode(raw) {
    Err(_) => "parse",
    Ok(value) => match validateCompiled(s, value) {
      Ok(_) => "1",
      Err(_) => "0"
    }
  }

export pure func main() -> string =
"""
        + "".join(
            f"""  match decode({literal(schema.decode())}) {{
    Err(_) => "parse",
    Ok(j{i}) => match compile(j{i}) {{
      Err(_) => "compile",
      Ok(s{i}) =>
"""
            for i, schema in enumerate(SCHEMAS)
        )
        + '  join("", [\n'
        + calls
        + "\n  ])\n"
        + "    }\n  }\n" * len(SCHEMAS)
    ).encode()


def run(args, root, data=b""):
    result = subprocess.run(
        args,
        cwd=root,
        input=data,
        capture_output=True,
        timeout=60,
        env={k: str(root) for k in ("TMPDIR", "HOME", "AILANG_HOME")},
    )
    require(
        result.returncode == 0 and not result.stderr,
        (result.returncode, result.stderr[:500]),
    )
    return result.stdout


def costs(lines):
    counts = {"bytes": sum(map(len, lines))}
    for name in ("cl100k_base", "o200k_base"):
        tokenizer = tiktoken.get_encoding(name)
        counts[name] = sum(
            len(tokenizer.encode_ordinary(raw.decode())) for raw in lines
        )
    return counts


def measure(args, root):
    files = {
        "ailang": args.ailang,
        "engine": args.engine,
        "probe": Path(__file__),
        **{
            name: HOST / name
            for name in (
                "validate_batch.py",
                "replay_session.py",
                "replay_slots.py",
                "diagnostic_batch.py",
            )
        },
    }
    before = {name: tool(path) for name, path in files.items()}
    require(
        before["ailang"] == RELEASE and before["engine"] == args.engine_pin, "tool pin"
    )
    require(b"v1.3.0" in run([args.ailang, "version"], root), "release")
    program = source()
    path = root / "probe.ail"
    path.write_bytes(program)
    upstream = run([args.ailang, "run", "--entry", "main", "probe.ail"], root)
    expected = "".join("1" if ok else "0" for group in GROUPS for _, _, ok in group)
    require(
        upstream == (expected + "\n").encode() and path.read_bytes() == program,
        ("upstream", upstream),
    )
    sources = build_runtime.identities()
    pins = []
    for schema in SCHEMAS:
        plan, errors = runtime_plan.lower(schema)
        pins.append(
            runtime_plan.bind(schema, plan, errors, args.engine_pin, sources)["binding"]
        )
    setup = encode({"schemas": [base64.b64encode(s).decode() for s in SCHEMAS]})
    confirmation = encode({"use": pins})
    frames = [encode({"rows": [[i, doc] for i, doc, _ in group]}) for group in GROUPS]
    requests = setup + confirmation + b"".join(frames)
    cmd = [
        sys.executable,
        "-I",
        "-B",
        HOST / "validate_batch.py",
        "--session",
        "--prepared",
        "--slots",
        "--engine",
        args.engine,
        "--engine-pin",
        args.engine_pin,
        "--scratch",
        root,
    ]
    replies = run(cmd + ["--packet"], root, requests)
    full = run(cmd, root, requests)

    def stream(data):
        return replay_session.Transcript(io.BytesIO(data), digest(data))

    offline = replay_session.expand(
        stream(requests), stream(replies), len(frames), args.engine_pin
    )
    require(full == offline, "expanded mismatch")
    ready, *packets = replies.splitlines(keepends=True)
    require(
        ready == encode({"ready": pins}) and len(packets) == len(frames), "frame count"
    )
    rows = [json.loads(row) for row in full.splitlines()[1:]]
    require([len(row) for row in rows] == list(map(len, GROUPS)), "row count")
    local = "".join("0" if report["errors"] else "1" for row in rows for report in row)
    require(
        local == expected
        and all(not report["truncated"] for row in rows for report in row),
        "verdict",
    )
    handshake = [setup, ready, confirmation]
    payload = frames + packets
    require(
        before == {name: tool(path) for name, path in files.items()}
        and sources == build_runtime.identities(),
        "drift",
    )
    return dict(
        schema="semaprax.ailang-session-replay.v1",
        tools=before,
        tiktoken=version("tiktoken"),
        ailang_source=digest(program),
        ailang_verdicts=upstream.decode().strip(),
        semaprax_verdicts=local,
        expected=expected,
        requests=digest(requests),
        replies=digest(replies),
        expanded=digest(full),
        offline=digest(offline),
        frames=len(frames),
        retained_session=costs(handshake + payload),
        split_packets=costs(handshake * len(frames) + payload),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("engine", "ailang", "scratch"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--engine-pin", required=True)
    args = parser.parse_args()
    require(
        all(p.is_absolute() for p in (args.engine, args.ailang, args.scratch)),
        "absolute paths",
    )
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        print(json.dumps(measure(args, Path(root)), sort_keys=True, indent=2))
