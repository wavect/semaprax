#!/usr/bin/env python3
"""Read-only SEMAPRAX language server with optional manifest navigation."""

import os
import sys

sys.path.insert(0, os.path.dirname(os.path.realpath(__file__)))
import launch  # noqa: E402


def options(argv):
    """Parse only host-provided paths and switches before any spawn."""
    paths = {}
    prewarm = False
    lint_review = False
    modes = set()
    args = iter(argv)
    for arg in args:
        if arg in ("-h", "--help"):
            print(__doc__)
            print(
                "usage: server.py --compiler PATH --scratch DIR [--project MANIFEST [--project-contracts] [--project-wide] [--project-session]] [--prewarm] [--lint-review]"
            )
            print("--prewarm starts the private checker while loading the protocol")
            raise SystemExit(0)
        if arg == "--lint-review" and not lint_review:
            lint_review = True
            continue
        if arg == "--prewarm" and not prewarm:
            prewarm = True
            continue
        if (
            arg in ("--project-wide", "--project-session", "--project-contracts")
            and arg not in modes
        ):
            modes.add(arg)
            continue
        flag, eq, value = arg.partition("=")
        if flag not in ("--compiler", "--scratch", "--project") or flag in paths:
            raise ValueError("unknown or repeated option")
        if not eq:
            value = next(args, "")
        if not value or not os.path.isabs(value):
            raise ValueError("expected an absolute path")
        paths[flag] = value
    if not {"--compiler", "--scratch"} <= paths.keys():
        raise ValueError("required --compiler and --scratch")
    project = paths.get("--project")
    if project and lint_review:
        raise ValueError("--lint-review requires standalone documents")
    if modes and not project:
        raise ValueError("project options require --project")
    if project and (
        ".." in project.split("/")
        or len(project.encode()) > 1024
        or not os.path.isfile(project)
        or os.path.islink(project)
    ):
        raise ValueError("project must be a regular manifest file")
    return (
        paths["--compiler"],
        paths["--scratch"],
        prewarm,
        project,
        "--project-wide" in modes,
        "--project-session" in modes,
        "--project-contracts" in modes,
        lint_review,
    )


def main():
    try:
        compiler, scratch, prewarm, project, wide, resident, contracts, lint_review = (
            options(sys.argv[1:])
        )
        prepared = launch.spawn(compiler, scratch) if prewarm else None
        try:
            from worker import Worker

            worker = Worker(compiler, scratch)
            if prepared is not None:
                worker.start(prepared)
                prepared = None
        finally:
            # Even an import or setup failure must not orphan the checker.
            if prepared is not None:
                launch.reap(prepared)
        try:
            from session import serve

            return serve(
                worker,
                sys.stdin.buffer,
                sys.stdout.buffer,
                project=project,
                wide=wide,
                resident=resident,
                contracts=contracts,
                lint_review=lint_review,
            )
        finally:
            worker.abort()
    except (ValueError, OSError) as exc:
        print(f"SEMAPRAX language server stopped: {exc}", file=sys.stderr)
        return 2


if __name__ == "__main__":
    raise SystemExit(main())
