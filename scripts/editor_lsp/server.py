#!/usr/bin/env python3
"""Read-only, single-client LSP diagnostics for standalone SEMAPRAX buffers."""

import argparse
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from worker import Worker  # noqa: E402


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument(
        "--prewarm",
        action="store_true",
        help="start the private checker while loading the protocol",
    )
    args = parser.parse_args()
    try:
        worker = Worker(args.compiler, args.scratch)
        try:
            if args.prewarm:
                worker.start()
            from session import serve

            return serve(worker, sys.stdin.buffer, sys.stdout.buffer)
        finally:
            worker.abort()
    except (ValueError, OSError) as exc:
        print(f"SEMAPRAX language server stopped: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
