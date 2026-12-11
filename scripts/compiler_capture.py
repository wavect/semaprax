"""Finite in-memory reads of a local compiler's output and diagnostics."""

from __future__ import annotations

import os
from pathlib import Path
import subprocess
import tempfile


class CompilerStartError(RuntimeError):
    pass


class OutputLimitExceeded(RuntimeError):
    pass


def capture(
    command: list[str], cwd: Path, timeout: float, *,
    max_stdout: int, max_stderr: int, stdin: int | None = None,
) -> bytes:
    # Spool both streams so a verbose compiler cannot fill a pipe or force its
    # entire diagnostic into RAM. The caller chooses its diagnostic preview.
    with tempfile.TemporaryFile() as output, tempfile.TemporaryFile() as diagnostic:
        try:
            process = subprocess.Popen(
                command, cwd=cwd, stdin=stdin, stdout=output, stderr=diagnostic
            )
        except OSError as error:
            raise CompilerStartError(str(error)) from error
        with process:
            try:
                status = process.wait(timeout=timeout)
            except subprocess.TimeoutExpired:
                process.kill()
                raise
        if status:
            diagnostic.seek(0)
            raise subprocess.CalledProcessError(status, command, stderr=diagnostic.read(max_stderr))
        size = os.fstat(output.fileno()).st_size
        if size > max_stdout:
            raise OutputLimitExceeded()
        output.seek(0)
        return output.read(size)
