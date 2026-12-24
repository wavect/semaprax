"""Run the real SEMAPRAX CLI on held inputs and return its exact JSON bytes.

The runner is the only place that starts a process during a review. It uses an
explicit compiler binary, a fixed environment allowlist, a private temporary
working directory, and writes build candidates only inside that directory,
which it deletes. It never runs a compiled program; see ``observe`` for the
separate, explicitly requested execution receipts.
"""
from __future__ import annotations

import os
import pathlib
import re
import subprocess
import tempfile

from .core import ReviewRefusal, parse_json, read_held, require, sha256
from .hir import PROJECT_GRAPH_SCHEMAS

ENV_ALLOWLIST = ("PATH", "HOME", "TMPDIR", "LANG", "LC_ALL", "CC", "CLANG",
                 "RUSTC", "SEMAPRAX_ARCHIVER", "SDKROOT", "DEVELOPER_DIR")
_CODE = re.compile(r"SPX-[A-Z]+[0-9]+")
TARGETS = ("interpreter", "native", "wasm")


def diagnostic_code(*streams: bytes) -> str | None:
    for stream in streams:
        match = _CODE.search(stream.decode("utf-8", "replace"))
        if match:
            return match.group(0)
    return None


class HeldInputs:
    """Exact bytes of every input a view depends on, rechecked on demand."""

    def __init__(self, paths: list[pathlib.Path], root: pathlib.Path) -> None:
        require(paths, "no_held_inputs")
        self.root = root.resolve()
        self.paths = sorted({p.resolve() for p in paths})
        # Keys are root-relative POSIX names so evidence never embeds local paths.
        self.digests = {p.relative_to(self.root).as_posix(): sha256(read_held(p))
                        for p in self.paths}

    def digest_of_file(self, path: pathlib.Path) -> str:
        return self.digests[path.resolve().relative_to(self.root).as_posix()]

    def recheck(self) -> None:
        for path in self.paths:
            name = path.relative_to(self.root).as_posix()
            require(sha256(read_held(path)) == self.digests[name], "source_drift", name)


def held_for(input_path: pathlib.Path) -> HeldInputs:
    """A source file holds itself; a Project holds every regular file under its root."""
    if input_path.name == "semaprax.toml":
        root = input_path.parent
        files = [p for p in root.rglob("*") if p.is_file()]
        require(len(files) <= 256, "project_too_large", str(root))
        return HeldInputs(files, root)
    return HeldInputs([input_path], input_path.parent)


class Compiler:
    def __init__(self, binary: str | pathlib.Path) -> None:
        self.binary = pathlib.Path(binary).resolve()
        require(self.binary.is_file() and os.access(self.binary, os.X_OK),
                "compiler_not_executable", str(self.binary))
        self.digest = sha256(self.binary.read_bytes())
        version = self._run(["--version"], timeout=60)
        require(version.returncode == 0, "compiler_version_failed",
                version.stderr.decode("utf-8", "replace"))
        self.version = version.stdout.decode("utf-8", "replace").strip()

    @property
    def identity(self) -> dict:
        return {"binary_digest": self.digest, "version": self.version}

    def _run(self, args: list[str], timeout: int, cwd: str | None = None,
             stdout=subprocess.PIPE) -> subprocess.CompletedProcess:
        env = {k: os.environ[k] for k in ENV_ALLOWLIST if k in os.environ}
        with tempfile.TemporaryDirectory(prefix="spx-review-") as scratch:
            return subprocess.run([str(self.binary), *args], cwd=cwd or scratch,
                                  env=env, stdin=subprocess.DEVNULL, stdout=stdout,
                                  stderr=subprocess.PIPE, timeout=timeout, check=False)

    def graph(self, input_path: pathlib.Path) -> tuple[dict, bytes, HeldInputs]:
        """Return the parsed module or Project Graph, its exact bytes and held inputs."""
        held = held_for(input_path)
        done = self._run(["graph", str(input_path.resolve())], timeout=300)
        held.recheck()
        if done.returncode != 0:
            raise ReviewRefusal("compiler_refused_graph",
                                diagnostic_code(done.stderr, done.stdout) or "no_code")
        data = done.stdout.rstrip(b"\n")
        graph = parse_json(data, f"graph {input_path}")
        schema = str(graph.get("schema", "")) if isinstance(graph, dict) else ""
        require(schema.startswith("semaprax.graph.v")
                or schema in PROJECT_GRAPH_SCHEMAS,
                "not_a_semaprax_graph", f"{input_path}: schema {schema!r}")
        return graph, data, held

    def admission(self, input_path: pathlib.Path, target: str) -> dict:
        """Ask the real compiler to build ``target`` into a private directory.

        Native and Core Wasm only. The interpreter has no compile-only route, so
        its admission is never inferred here; it is ``unevaluated`` unless an
        execution receipt supplies observed evidence.
        """
        require(target in ("native", "wasm"), "unsupported_admission_target", target)
        held = held_for(input_path)
        with tempfile.TemporaryDirectory(prefix="spx-review-build-") as out_dir:
            # Resolved: output-parent admission refuses symlinked components (/var on macOS).
            output = pathlib.Path(out_dir).resolve() / (
                "candidate.wasm" if target == "wasm" else "candidate")
            if input_path.name == "semaprax.toml":
                args = ["build", "--manifest-path", str(input_path.resolve()),
                        "--target", target, "--output", str(output)]
            else:
                args = ["build", str(input_path.resolve()), "--target", target,
                        "-o", str(output)]
            done = self._run(args, timeout=900)
            produced = output.exists()
        held.recheck()
        if done.returncode == 0 and produced:
            return {"status": "supported", "code": None, "evidence": "static:compiler_build"}
        code = diagnostic_code(done.stderr, done.stdout)
        return {"status": "refused", "code": code or f"exit:{done.returncode}",
                "evidence": "static:compiler_build"}
