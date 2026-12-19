"""Audit indexed exact-source files and their effective index Git attributes."""

import argparse
import json
import os
import tempfile
from pathlib import Path
import subprocess
import sys

SUFFIXES = (b".spx", b".spatch", b".rs", b".lean", b".golden", b".jsonl", b".toml")
MAX_PATHS = 100000
MAX_FILE = 32 * 1024 * 1024
MAX_TOTAL = 1024 * 1024 * 1024
MAX_FINDINGS = 100


def git_env():
    return dict(os.environ, GIT_NO_LAZY_FETCH="1", GIT_NO_REPLACE_OBJECTS="1")


def git(root, args, data=None):
    p = subprocess.run(
        ["git", "-C", str(root), *args],
        input=data,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        check=True,
        env=git_env(),
    )
    return p.stdout


def frozen(path):
    # These .gitattributes rules intentionally preserve unconverted evidence.
    if path.startswith((b"docs/evidence/", b"e/")):
        return True
    prefix = b"benchmarks/bend2-law-v1/evidence/"
    if not path.startswith(prefix):
        return False
    directory, sep, _ = path[len(prefix) :].partition(b"/")
    return bool(sep) and directory.startswith((b"law16-unified-", b"law16-guest-cache-"))


def audit(root):
    entries = git(root, ["ls-files", "--stage", "-z"])
    if len(entries) > 32 * 1024 * 1024:
        raise ValueError("index listing exceeds 32 MiB")
    files = []
    for entry in entries.split(b"\0"):
        if not entry:
            continue
        meta, path = entry.split(b"\t", 1)
        mode, oid, stage = meta.split(b" ")
        if path.endswith(SUFFIXES):
            if stage != b"0" or mode not in (b"100644", b"100755"):
                raise ValueError("unmerged or nonregular exact-source index entry")
            files.append((path, oid))
    if not files:
        raise ValueError("no exact-source index entries")
    if len(files) > MAX_PATHS:
        raise ValueError("too many paths")
    files.sort()
    names = b"".join(path + b"\0" for path, _ in files)
    raw = git(root, ["check-attr", "--cached", "-z", "--stdin", "text", "eol"], names)
    parts = raw.split(b"\0")
    if parts.pop() != b"" or len(parts) != len(files) * 6:
        raise ValueError("invalid attribute response")
    attributes = {}
    for i in range(0, len(parts), 3):
        path, key, value = parts[i : i + 3]
        if (path, key) in attributes:
            raise ValueError("duplicate attribute response")
        attributes[path, key] = value
    oids = b"".join(oid + b"\n" for _, oid in files)
    info = git(
        root, ["cat-file", "--batch-check=%(objectname) %(objecttype) %(objectsize)"], oids
    ).splitlines()
    if len(info) != len(files):
        raise ValueError("invalid object inventory")
    sizes = []
    for (_, oid), line in zip(files, info, strict=True):
        actual, kind, size = line.split(b" ")
        size = int(size)
        if actual != oid or kind != b"blob" or size > MAX_FILE:
            raise ValueError("invalid or oversized object")
        sizes.append(size)
    if sum(sizes) > MAX_TOTAL:
        raise ValueError("indexed content exceeds 1 GiB")
    failures = []
    omitted = 0
    pinned = {"files": 0, "carriage_return": 0, "binary_content": 0}
    # Requests live on the task SSD. Avoid writing to a pipe while the child
    # writes large blobs to stdout, and scan one small buffer at a time.
    with tempfile.TemporaryFile() as requests:
        requests.write(oids)
        requests.seek(0)
        proc = subprocess.Popen(
            ["git", "-C", str(root), "cat-file", "--batch"],
            stdin=requests,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            env=git_env(),
        )
        try:
            for (path, oid), size in zip(files, sizes, strict=True):
                header = oid + b" blob " + str(size).encode() + b"\n"
                if proc.stdout.readline(256) != header:
                    raise ValueError("invalid object response")
                remaining = size
                binary = cr = False
                while remaining:
                    data = proc.stdout.read(min(65536, remaining))
                    if not data:
                        raise ValueError("truncated object")
                    remaining -= len(data)
                    binary |= b"\0" in data
                    cr |= b"\r" in data
                if proc.stdout.read(1) != b"\n":
                    raise ValueError("invalid object delimiter")
                reasons = []
                text = attributes.get((path, b"text"))
                if frozen(path):
                    pinned["files"] += 1
                    pinned["binary_content"] += int(binary)
                    pinned["carriage_return"] += int(cr)
                    if text != b"unset":
                        reasons.append("missing_byte_preservation")
                else:
                    if text != b"set" or attributes.get((path, b"eol")) != b"lf":
                        reasons.append("missing_lf_text_attributes")
                    if binary:
                        reasons.append("binary_content")
                    if cr:
                        reasons.append("carriage_return")
                if reasons:
                    if len(failures) < MAX_FINDINGS:
                        failures.append(
                            {"path": path.decode("utf-8", "backslashreplace"), "reasons": reasons}
                        )
                    else:
                        omitted += 1
            if proc.stdout.read(1) or proc.wait() != 0:
                raise ValueError("extra object data or cat-file failure")
        finally:
            proc.stdout.close()
            if proc.poll() is None:
                proc.kill()
            proc.wait()
    return {
        "schema": "semaprax.checkout-eol.v1",
        "files": len(files),
        "lf_inputs": len(files) - pinned["files"],
        "frozen": pinned,
        "bytes": sum(sizes),
        "failures": failures,
        "omitted": omitted,
    }


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument("--root", type=Path, default=Path("."))
    args = p.parse_args()
    try:
        result = audit(args.root)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        print(
            json.dumps({"schema": "semaprax.checkout-eol.v1", "error": str(error)}, sort_keys=True)
        )
        return 2
    print(json.dumps(result, sort_keys=True, ensure_ascii=True, separators=(",", ":")))
    return int(bool(result["failures"]))


if __name__ == "__main__":
    sys.exit(main())
