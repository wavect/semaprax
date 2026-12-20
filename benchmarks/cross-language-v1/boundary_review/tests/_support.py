"""Locate the real compiler and copy fixtures into private temporary roots."""
from __future__ import annotations

import functools
import json
import os
import pathlib
import shutil
import subprocess
import tempfile
import unittest

from boundary_review.compiler import Compiler

PACKAGE = pathlib.Path(__file__).resolve().parents[1]
REPO = PACKAGE.parents[2]
FIXTURES = PACKAGE / "fixtures"
LAW09_PACK = REPO / "examples" / "law-packs" / "foreign-boundary"


@functools.lru_cache(maxsize=1)
def compiler() -> Compiler:
    explicit = os.environ.get("SEMAPRAX_BIN")
    candidate = pathlib.Path(explicit) if explicit else REPO / "target" / "debug" / "semaprax"
    if not candidate.is_file():
        raise unittest.SkipTest(
            f"no SEMAPRAX compiler at {candidate}; build it with "
            "`cargo build --locked -p semaprax --bin semaprax` or set SEMAPRAX_BIN")
    return Compiler(candidate)


def rustc() -> str:
    found = os.environ.get("RUSTC") or shutil.which("rustc")
    if not found:
        raise unittest.SkipTest("no rustc on PATH and RUSTC unset; provider bodies not executed")
    return found


class TempTree:
    """A private copy of one fixture directory, removed on exit."""

    def __init__(self, name: str) -> None:
        self._tmp = tempfile.TemporaryDirectory(prefix="spx-boundary-")
        # Resolve /var -> /private/var on macOS: the formatter and Project
        # authentication refuse symlinked path components.
        self.root = pathlib.Path(self._tmp.name).resolve() / name
        shutil.copytree(FIXTURES / name, self.root)

    def __enter__(self) -> "TempTree":
        return self

    def __exit__(self, *exc) -> None:
        self._tmp.cleanup()

    def edit(self, relative: str, old: str, new: str) -> None:
        path = self.root / relative
        text = path.read_text(encoding="utf-8")
        assert old in text, f"{old!r} not in {relative}"
        path.write_text(text.replace(old, new, 1), encoding="utf-8")

    def write_json(self, relative: str, obj: object) -> pathlib.Path:
        path = self.root / relative
        path.write_text(json.dumps(obj, indent=2) + "\n", encoding="utf-8")
        return path

    def format_sources(self) -> None:
        """Canonicalize every .spx file with the real formatter (Projects require it)."""
        for path in sorted(self.root.rglob("*.spx")):
            done = subprocess.run([str(compiler().binary), "fmt", str(path)],
                                  capture_output=True, timeout=120, check=False)
            assert done.returncode == 0, done.stderr.decode("utf-8", "replace")


def inventory(root: pathlib.Path) -> dict[str, bytes]:
    return {p.relative_to(root).as_posix(): p.read_bytes()
            for p in sorted(root.rglob("*")) if p.is_file()}
