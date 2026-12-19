"""Replay a hash-bound generated Linux guest in an explicit x86 model runner."""

import hashlib
import os
from pathlib import Path
import re
import resource
import subprocess
import tempfile

MAX_IMAGE = 1024 * 1024
MAX_OUTPUT = 1024 * 1024
SCHEMA = "semaprax.model-guest.v1"


class Refusal(ValueError):
    pass


def count(stderr):
    match = re.fullmatch(rb"(?:x86-run: )?([1-9][0-9]*) steps\n", stderr)
    if match is None:
        raise Refusal(f"invalid_count {stderr[:128]!r}")
    return int(match.group(1))


def limits():
    resource.setrlimit(resource.RLIMIT_FSIZE, (MAX_OUTPUT, MAX_OUTPUT))
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
    resource.setrlimit(resource.RLIMIT_CPU, (240, 240))


def replay(
    runner: Path, image: bytes, expected_hash: str, expected_stdout: bytes, root: Path
) -> dict:
    if type(image) is not bytes or len(image) > MAX_IMAGE:
        raise Refusal("image_limit")
    digest = "sha256:" + hashlib.sha256(image).hexdigest()
    if expected_hash != digest:
        raise Refusal("image_drift")
    if type(expected_stdout) is not bytes or len(expected_stdout) > 4096:
        raise Refusal("stdout_limit")
    runner = Path(runner)
    if not runner.is_absolute() or not runner.is_file() or not os.access(runner, os.X_OK):
        raise Refusal("runner_unavailable")
    hasher = hashlib.sha256()
    with runner.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            hasher.update(chunk)
    runner_hash = "sha256:" + hasher.hexdigest()
    results = []
    with tempfile.TemporaryDirectory(prefix="model-guest-", dir=root) as tmp:
        directory = Path(tmp)
        program = directory / "program"
        program.write_bytes(image)
        program.chmod(0o500)
        for seed in (1, 17):
            if program.read_bytes() != image:
                raise Refusal("image_drift")
            with (
                tempfile.TemporaryFile(dir=directory) as stdout,
                tempfile.TemporaryFile(dir=directory) as stderr,
            ):
                try:
                    process = subprocess.run(
                        [
                            str(runner),
                            "--threads",
                            "1",
                            "--cpus",
                            "1",
                            "--count",
                            "--seed",
                            str(seed),
                            "./program",
                        ],
                        cwd=directory,
                        stdin=subprocess.DEVNULL,
                        stdout=stdout,
                        stderr=stderr,
                        timeout=300,
                        preexec_fn=limits,
                        env={"PATH": os.environ.get("PATH", "")},
                    )
                except (OSError, subprocess.SubprocessError) as error:
                    raise Refusal("runner_failed") from error
                if stdout.tell() > MAX_OUTPUT or stderr.tell() > MAX_OUTPUT:
                    raise Refusal("output_limit")
                stdout.seek(0)
                stderr.seek(0)
                output, diagnostic = stdout.read(), stderr.read()
            if process.returncode != 0:
                raise Refusal(f"runner_status {process.returncode} {diagnostic[:320]!r}")
            if output != expected_stdout:
                raise Refusal("stdout_mismatch")
            results.append({"seed": seed, "steps": count(diagnostic), "status": process.returncode})
    return {
        "schema": SCHEMA,
        "image": digest,
        "runner": runner_hash,
        "stdout": "sha256:" + hashlib.sha256(expected_stdout).hexdigest(),
        "runs": results,
    }
