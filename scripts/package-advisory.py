#!/usr/bin/env python3
"""Prepare and assemble one signed package advisory feed.

`prepare` writes the exact bytes to sign. `assemble` joins detached Ed25519
signatures to them. No private key, clock or network is used. This script does
not verify signatures: `semaprax package audit` is the verifier.
"""

import argparse
import hashlib
import json
from pathlib import Path
import sys

DOMAIN = b"semaprax.package-advisory.v1\0"
MAX = 1024 * 1024


def read(path, limit=MAX):
    with open(path, "rb") as source:
        data = source.read(limit + 1)
    if len(data) > limit:
        raise ValueError("input exceeds its byte limit")
    return data


def unique(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate JSON key")
    return result


def decode(data):
    return json.loads(data, object_pairs_hook=unique)


def encode(value):
    # `isascii` keeps Python and Rust canonical spellings identical.
    text = json.dumps(
        value, sort_keys=True, separators=(",", ":"), ensure_ascii=False, allow_nan=False
    )
    if not text.isascii() or len(text) > MAX:
        raise ValueError("advisory metadata must be bounded ASCII")
    return text.encode()


def publisher(root, role):
    for row in root["roles"]:
        if row["name"] == role and row["namespace"]:
            return row
    raise ValueError("role is not a delegated publisher of this root")


def write(path, data):
    with open(path, "xb") as output:
        output.write(data)


def prepare(args):
    raw = read(args.root)
    root = decode(raw)
    publisher(root, args.role)
    body = decode(read(args.body))
    if not isinstance(body, dict) or set(body) != {"coverage", "advisories"}:
        raise ValueError("body needs exactly coverage and advisories")
    signed = {
        "schema": DOMAIN[:-1].decode(),
        "registry": root["registry"],
        "root_digest": "sha256:" + hashlib.sha256(raw).hexdigest(),
        "role": args.role,
        "version": args.version,
        "expires": args.expires,
        "payload": {"issued": args.issued, **body},
    }
    write(args.out, DOMAIN + encode(signed))


def assemble(args):
    raw = read(args.root)
    message = read(args.message, MAX + len(DOMAIN))
    if not message.startswith(DOMAIN):
        raise ValueError("message has a different signature domain")
    signed = decode(message[len(DOMAIN) :])
    if encode(signed) != message[len(DOMAIN) :]:
        raise ValueError("message is not canonical")
    if signed["root_digest"] != "sha256:" + hashlib.sha256(raw).hexdigest():
        raise ValueError("message names a different root")
    role = publisher(decode(raw), signed["role"])
    signatures = {}
    for public, path in args.signature:
        key = bytes.fromhex(public)
        signature = read(path, 64)
        keyid = "sha256:" + hashlib.sha256(key).hexdigest()
        if len(key) != 32 or len(signature) != 64 or keyid in signatures:
            raise ValueError("expected distinct raw Ed25519 keys and signatures")
        if keyid not in role["keyids"]:
            raise ValueError("signing key is not delegated to this role")
        signatures[keyid] = signature.hex()
    if len(signatures) < role["threshold"]:
        raise ValueError("signature threshold is not met")
    rows = [{"keyid": k, "sig": v} for k, v in sorted(signatures.items())]
    write(args.out, encode({"signed": signed, "signatures": rows}))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    first = commands.add_parser("prepare")
    first.add_argument("--role", required=True)
    for name in ("--version", "--issued", "--expires"):
        first.add_argument(name, type=int, required=True)
    first.add_argument("--body", type=Path, required=True)
    first.set_defaults(run=prepare)
    second = commands.add_parser("assemble")
    second.add_argument("--message", type=Path, required=True)
    second.add_argument(
        "--signature", nargs=2, action="append", required=True, metavar=("PUBLIC_HEX", "FILE")
    )
    second.set_defaults(run=assemble)
    for command in (first, second):
        command.add_argument("--root", type=Path, required=True)
        command.add_argument("--out", type=Path, required=True)
    args = parser.parse_args()
    try:
        args.run(args)
    except (KeyError, OSError, TypeError, ValueError) as error:
        # Name the failure, never the draft advisory's contents.
        reason = str(error) if type(error) is ValueError else type(error).__name__
        print(f"package advisory refused: {reason}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
