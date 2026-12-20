#!/usr/bin/env python3
"""Read-only, single-client LSP diagnostics for standalone SEMAPRAX buffers."""

from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
from worker import Worker  # noqa: E402


def options(argv):
    """Parse the two literal paths and the optional switch before any spawn."""
    paths = {}
    prewarm = False
    args = iter(argv)
    for arg in args:
        if arg in ("-h", "--help"):
            print(__doc__)
            print("usage: server.py --compiler PATH --scratch DIR [--prewarm]")
            print("--prewarm starts the private checker while loading the protocol")
            raise SystemExit(0)
        if arg == "--prewarm" and not prewarm:
            prewarm = True
            continue
        flag, eq, value = arg.partition("=")
        if flag not in ("--compiler", "--scratch") or flag in paths:
            raise ValueError("unknown or repeated option")
        if not eq:
            value = next(args, "")
        if not value or not Path(value).is_absolute():
            raise ValueError("compiler and scratch must be absolute existing paths")
        paths[flag] = Path(value)
    if len(paths) != 2:
        raise ValueError("required --compiler and --scratch")
    return paths["--compiler"], paths["--scratch"], prewarm


def main():
    try:
        compiler, scratch, prewarm = options(sys.argv[1:])
        worker = Worker(compiler, scratch)
        try:
            if prewarm:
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
