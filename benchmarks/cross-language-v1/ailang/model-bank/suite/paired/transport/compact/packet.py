"""Transfer self-contained validation files only after all public checks pass."""

import argparse
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent)]
import codec  # noqa: E402
import prepare  # noqa: E402


def checked(compiler, scratch, raw, action):
    if action == "pack":
        packet = codec.pack(prepare.decode(raw, False))
    else:
        packet = raw
    expanded = codec.wire(codec.unpack(packet))
    bundle = prepare.prepare(compiler, scratch, expanded, "raw")
    return {"pack": packet, "unpack": expanded, "prepare": bundle}[action]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("pack", "unpack", "prepare"))
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    args = parser.parse_args()
    try:
        raw = sys.stdin.buffer.read(codec.MAX_BYTES + 1)
        sys.stdout.buffer.write(checked(args.compiler, args.scratch, raw, args.action))
    except (OSError, ValueError, subprocess.TimeoutExpired) as exc:
        print(f"packet refused: {exc}", file=sys.stderr)
        raise SystemExit(2)
