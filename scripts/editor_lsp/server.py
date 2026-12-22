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
    resident_lint = False
    debounce_ms = None
    modes = set()
    project_prewarm = False
    args = iter(argv)
    for arg in args:
        if arg in ("-h", "--help"):
            print(__doc__)
            print(
                "usage: server.py --compiler PATH --scratch DIR [--project MANIFEST [--project-contracts] [--project-wide] [--project-session [--project-prewarm]]] [--prewarm] [--lint-review | --resident-lint [--debounce-ms N] [--parse-advisory HELPER]]"
            )
            print("--prewarm starts the private checker while loading the protocol")
            print("--project-prewarm starts the project worker before initialization")
            raise SystemExit(0)
        if arg == "--resident-lint" and not resident_lint:
            resident_lint = True
            continue
        if arg == "--debounce-ms" and debounce_ms is None:
            value = next(args, "")
            if not (
                1 <= len(value) <= 4
                and value.isascii()
                and value.isdigit()
                and not value.startswith("0")
                and int(value) <= 1000
            ):
                raise ValueError("expected --debounce-ms 1 through 1000")
            debounce_ms = int(value)
            continue
        if arg == "--lint-review" and not lint_review:
            lint_review = True
            continue
        if arg == "--project-prewarm" and not project_prewarm:
            project_prewarm = True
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
        if (
            flag not in ("--compiler", "--scratch", "--project", "--parse-advisory")
            or flag in paths
        ):
            raise ValueError("unknown or repeated option")
        if not eq:
            value = next(args, "")
        if not value or not os.path.isabs(value):
            raise ValueError("expected an absolute path")
        paths[flag] = value
    if not {"--compiler", "--scratch"} <= paths.keys():
        raise ValueError("required --compiler and --scratch")
    project = paths.get("--project")
    advisory = paths.get("--parse-advisory")
    if advisory and (not resident_lint or project or not os.path.isfile(advisory)):
        raise ValueError("--parse-advisory requires resident lint and a helper file")
    if resident_lint and lint_review:
        raise ValueError("select only one lint mode")
    if debounce_ms is not None and not resident_lint:
        raise ValueError("--debounce-ms requires --resident-lint")
    if project and (lint_review or resident_lint):
        raise ValueError("lint requires standalone documents")
    if project_prewarm and (not project or "--project-session" not in modes):
        raise ValueError("--project-prewarm requires --project-session")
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
        resident_lint,
        debounce_ms,
        project_prewarm,
        advisory,
    )


def main():
    try:
        (
            compiler,
            scratch,
            prewarm,
            project,
            wide,
            resident,
            contracts,
            lint_review,
            resident_lint,
            debounce_ms,
            project_prewarm,
            advisory,
        ) = options(sys.argv[1:])
        project_process = (
            launch.spawn(
                compiler, scratch, args=launch.project_args(project, wide, contracts)
            )
            if project_prewarm
            else None
        )
        try:
            return run_server(
                compiler,
                scratch,
                prewarm,
                project,
                wide,
                resident,
                contracts,
                lint_review,
                resident_lint,
                debounce_ms,
                project_process,
                advisory,
            )
        finally:
            if project_process is not None:
                launch.reap(project_process)
    except (ValueError, OSError) as exc:
        print(f"SEMAPRAX language server stopped: {exc}", file=sys.stderr)
        return 2


def run_server(
    compiler,
    scratch,
    prewarm,
    project,
    wide,
    resident,
    contracts,
    lint_review,
    resident_lint,
    debounce_ms,
    project_process,
    advisory,
):
    prepared = launch.spawn(compiler, scratch) if prewarm else None
    try:
        if resident_lint:
            from interactive.resident import ReviewWorker as Worker
        else:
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
            resident_lint=resident_lint,
            debounce_ms=debounce_ms,
            project_process=project_process,
            parse_advisory=advisory,
        )
    finally:
        worker.abort()


if __name__ == "__main__":
    raise SystemExit(main())
