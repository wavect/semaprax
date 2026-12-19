"""Static, trusted test stand-in for the few compiler commands the adapters call.

It is NOT a SEMAPRAX implementation and proves nothing about the real compiler.
Behavior is fully determined by markers in the input files:
  compact: input is JSON {"root", "revision", "selected", "mutate"?}
  check:   `// BAD:SPX-X000` makes check fail with that code
  run:     `// PANIC:SPX-X000` fails at run time; `// EXIT:n` exits n
"""

from __future__ import annotations

import hashlib
import json
import pathlib
import sys


def field(name: str, value: str) -> bytes:
    data = value.encode("utf-8")
    return name.encode() + b" " + str(len(data)).encode() + b" " + data + b"\n"


def wire(profile: str, spec: dict, selected: bytes) -> bytes:
    digest = "sha256:" + hashlib.sha256(selected).hexdigest()
    return (b"SEMAPRAX-MODEL-TEXT 2\n" + field("profile", profile) + field("root", spec["root"])
            + field("source_revision", spec["revision"]) + field("source_digest", digest)
            + b"dict 0\nbody\n" + selected)


def compact(args: list[str]) -> int:
    profile, path = args[0], pathlib.Path(args[1])
    spec = json.loads(path.read_text(encoding="utf-8"))
    if spec.get("mutate"):
        counter = path.with_suffix(".count")
        calls = int(counter.read_text()) + 1 if counter.exists() else 1
        counter.write_text(str(calls))
        spec["revision"] = f"{spec['revision']}-{calls}"
    selected = json.dumps(spec["selected"], ensure_ascii=False, separators=(",", ":")).encode("utf-8")
    produced = wire({"graph": "full-graph", "context": "agent-context-v2", "task-context": "task-context-v1"}[profile], spec, selected)
    if "--replay" in args:
        offered = pathlib.Path(args[args.index("--replay") + 1]).read_bytes()
        if offered != produced:
            sys.stderr.write("replay mismatch\n")
            return 1
        sys.stdout.buffer.write(selected)
        return 0
    sys.stdout.buffer.write(produced)
    return 0


def marker(text: str, name: str) -> str | None:
    for line in text.splitlines():
        if f"// {name}:" in line:
            return line.split(f"// {name}:", 1)[1].strip()
    return None


def main() -> int:
    args = sys.argv[1:]
    if args[:2] == ["version", "--json"]:
        print(json.dumps({"version": "0.0.0-fixture", "commit": None}))
        return 0
    if args[:2] == ["agent", "skill"]:
        print(json.dumps({"schema": "semaprax.agent-skill.v1", "digest": "sha256:fixture", "bytes": 2, "payload": {}}))
        return 0
    if args[:2] == ["help", "diagnostic"]:
        return 0 if args[2].startswith("SPX-") else 2
    if args[0] == "compact":
        return compact(args[1:])
    text = pathlib.Path(args[1]).read_text(encoding="utf-8")
    if args[0] == "check":
        code = marker(text, "BAD")
        if code is None:
            return 0
        print(json.dumps({"code": code, "severity": "error", "message": "fixture failure", "path": "main.spx",
                          "location": {"line": 1, "column": 1, "start": 0, "end": 1}, "help": "fixture help"}))
        return 1
    if args[0] == "run":
        code = marker(text, "PANIC")
        if code is not None:
            sys.stderr.write(f"error[{code}]: fixture contract failure\n")
            return 1
        return int(marker(text, "EXIT") or 0)
    return 2


if __name__ == "__main__":
    raise SystemExit(main())
