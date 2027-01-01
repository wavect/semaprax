#!/usr/bin/env python3
"""Opt-in source consumer regression against a deterministic HTTPS fixture."""

import argparse
import json
from pathlib import Path
import subprocess
import tempfile

p = argparse.ArgumentParser()
p.add_argument("--compiler", type=Path, required=True)
p.add_argument("--scratch", type=Path, required=True)
a = p.parse_args()
if (
    not a.compiler.is_absolute()
    or not a.scratch.is_absolute()
    or not a.scratch.is_dir()
):
    p.error("absolute --compiler and existing --scratch required")
source = (
    Path(__file__).resolve().parents[1] / "examples/https-redirect/metadata.spx"
).read_text()
secret = "SECRET_QUERY_NEVER_PRINT_THIS"
url = "https://example.test/data"
call = "https_get_redirect(str_as_bytes(string_as_str(url)), 0usize, true, 4096usize)"
condition = 'valid && status == 302 && redirects == 0 && authorized && origin == "https://example.test"'
assert source.count(call) == source.count(condition) == 1
with tempfile.TemporaryDirectory(prefix="redirect-metadata-", dir=a.scratch) as work:
    root = Path(work)
    spx, fixture = root / "consumer.spx", root / "fixture.json"

    def run(program, responses, native=False):
        spx.write_text(program)
        fixture.write_text(
            json.dumps(
                {
                    "schema": "semaprax.network-fixture.v3",
                    "connections": [],
                    "https": responses,
                }
            )
        )
        args = [
            str(a.compiler),
            "run",
            str(spx),
            "--allow-https",
            "example.test",
            "--https-fixture",
            str(fixture),
        ]
        if native:
            args.append("--native")
        result = subprocess.run(args, cwd=root, capture_output=True, timeout=120)
        assert secret.encode() not in result.stdout + result.stderr, (
            result.stdout,
            result.stderr,
        )
        return result

    first = {
        "url": url,
        "response": f"HTTP/1.1 302 Found\r\nlocation: /end?token={secret}\r\nx-debug-secret: {secret}\r\n\r\n{secret}",
    }
    result = run(source, [first])
    assert result.returncode == 0, (result.stdout, result.stderr)
    other = {
        "url": url,
        "response": f"HTTP/1.1 302 Found\r\nlocation: https://other.test/end?token={secret}\r\n\r\n",
    }
    observed = source.replace(
        condition,
        'valid && status == 302 && redirects == 0 && !authorized && origin == "https://other.test"',
    )
    result = run(observed, [other])
    assert result.returncode == 0, (result.stdout, result.stderr)
    final = {
        "url": f"https://example.test/end?token={secret}",
        "response": f"HTTP/1.1 200 OK\r\nx-debug-secret: {secret}\r\n\r\n{secret}",
    }
    followed = source.replace(
        call, call.replace("0usize, true", "1usize, false")
    ).replace(
        condition,
        'valid && status == 200 && redirects == 1 && authorized && origin == "https://example.test"',
    )
    result = run(followed, [first, final])
    assert result.returncode == 0, (result.stdout, result.stderr)
    refused = source.replace(call, call.replace("0usize, true", "0usize, false"))
    assert run(refused, [first]).returncode != 0
    assert run(source, [first], native=True).returncode != 0
    prefix = "HTTP/1.1 302 semaprax\r\nx-semaprax-redirect-count: 0\r\nx-semaprax-destination-origin: https://example.test\r\nx-semaprax-destination-authorized: true\r\nx-semaprax-http-version: 1.1\r\n"
    for invalid in [
        prefix + "x-semaprax-http-version: 2\r\n\r\n",
        prefix.replace("version: 1.1", "version: 2.1") + "\r\n",
        prefix + "x-semaprax-redirect-count: 1\r\n\r\n",
        prefix.replace("https://example.test", "https://user@example.test") + "\r\n",
        prefix.replace("count: 0", "count: 11") + "\r\n",
        prefix.replace("true", "trueish") + "\r\n",
        prefix,
    ]:
        replacement = (
            "bytes_copy(str_as_bytes(string_as_str(" + json.dumps(invalid) + ")))"
        )
        bad = source.replace(call, replacement).replace(condition, "!valid")
        result = run(bad, [first])
        assert result.returncode == 0, (result.stdout, result.stderr)
