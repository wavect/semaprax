"""Explicitly requested execution receipts. Reviews never call this module.

A receipt binds the exact source digest and compiler identity to one observed
process outcome. ``effect_diff`` accepts a receipt only when both still match
the currently held inputs, and then tags the fact ``tested`` with the receipt
digest. A receipt is evidence about one invocation, not about other inputs.
"""
from __future__ import annotations

import os
import pathlib
import subprocess
import tempfile

from .compiler import Compiler, diagnostic_code, held_for
from .core import digest_of, read_held, require, sha256

RECEIPT_SCHEMA = "semaprax.boundary-review.execution-receipt.v1"
PROVIDER_SCHEMA = "semaprax.boundary-review.provider-observation.v1"
STDOUT_MODES = ("pipe", "broken_pipe")


def _execute(argv: list[str], stdout_mode: str, env: dict) -> tuple[int, bytes, bytes]:
    require(stdout_mode in STDOUT_MODES, "unknown_stdout_mode", stdout_mode)
    with tempfile.TemporaryDirectory(prefix="spx-observe-") as cwd:
        if stdout_mode == "pipe":
            done = subprocess.run(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                                  capture_output=True, timeout=300, check=False)
            return done.returncode, done.stdout, done.stderr
        read_end, write_end = os.pipe()
        os.close(read_end)  # every physical stdout write now fails with EPIPE
        try:
            done = subprocess.run(argv, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                                  stdout=write_end, stderr=subprocess.PIPE, timeout=300,
                                  check=False)
        finally:
            os.close(write_end)
        return done.returncode, b"", done.stderr


def observe(compiler: Compiler, source: pathlib.Path, target: str,
            stdout_mode: str = "pipe") -> dict:
    """Run ``source`` once on ``target`` (interpreter or native) and return a receipt."""
    require(target in ("interpreter", "native"), "unsupported_execution_target", target)
    held = held_for(source)
    env = {k: os.environ[k] for k in ("PATH", "HOME", "TMPDIR", "LANG", "CC", "CLANG")
           if k in os.environ}
    build_code = None
    adapter = None
    with tempfile.TemporaryDirectory(prefix="spx-observe-bin-") as out:
        if target == "interpreter":
            argv = [str(compiler.binary), "run", str(source.resolve())]
        else:
            binary = pathlib.Path(out).resolve() / "program"
            built = subprocess.run([str(compiler.binary), "build", str(source.resolve()),
                                    "--target", "native", "-o", str(binary)], cwd=out, env=env,
                                   stdin=subprocess.DEVNULL, capture_output=True,
                                   timeout=900, check=False)
            # SPX-B103 remains the normal CLI decision. The transcript
            # emitter is a distinct, explicitly provisioned library profile.
            bridge = os.environ.get("SEMAPRAX_TRANSCRIPT_EMITTER")
            if built.returncode and diagnostic_code(built.stderr, built.stdout) == "SPX-B103" and bridge:
                emitter = pathlib.Path(bridge)
                require(emitter.is_absolute() and emitter.is_file(), "invalid_transcript_emitter")
                adapter = {"profile": "stdout-transcript-v1", "emitter": sha256(emitter.read_bytes()),
                           "optimization": "-O2"}
                emitted = subprocess.run([bridge, str(source.resolve())], cwd=out, env=env,
                                         capture_output=True, timeout=60, check=True)
                adapter["generated_c"] = sha256(emitted.stdout)
                built = subprocess.run([env.get("CLANG", "clang"), "-x", "c", "-std=c11",
                                        "-O2", "-", "-o", str(binary)], cwd=out, env=env,
                                       input=emitted.stdout, capture_output=True, timeout=90)
            build_code = None if built.returncode == 0 else (
                diagnostic_code(built.stderr, built.stdout) or f"exit:{built.returncode}")
            argv = [str(binary)]
        if build_code is None:
            exit_code, stdout, stderr = _execute(argv, stdout_mode, env)
        else:
            exit_code, stdout, stderr = None, b"", b""
    held.recheck()
    receipt = {
        "schema": RECEIPT_SCHEMA, "target": target, "stdout_mode": stdout_mode,
        "source": held.digest_of_file(source), "compiler": compiler.identity,
        "adapter": adapter, "build_refusal": build_code, "exit": exit_code,
        "stdout_hex": stdout.hex(), "stdout_digest": sha256(stdout),
        "stderr_code": diagnostic_code(stderr), "stderr_digest": sha256(stderr),
    }
    receipt["digest"] = digest_of(receipt)
    return receipt


def observe_provider(rustc: str, provider: pathlib.Path, left: int, right: int) -> dict:
    """Compile one Rust provider body with a fixed driver and record ``add(left, right)``.

    This executes the provider outside the SEMAPRAX SDK. It is evidence about the
    Rust body only; it does not observe the generated SDK guard.
    """
    source = read_held(provider)
    driver = ("#[path = \"provider.rs\"] mod provider;\n"
              "fn main() { let a: Vec<i64> = std::env::args().skip(1)"
              ".map(|v| v.parse().unwrap()).collect();"
              " println!(\"{}\", provider::add(a[0], a[1])); }\n")
    with tempfile.TemporaryDirectory(prefix="spx-provider-") as work:
        root = pathlib.Path(work)
        (root / "provider.rs").write_bytes(source)
        (root / "main.rs").write_text(driver, encoding="utf-8")
        built = subprocess.run([rustc, "--edition", "2021", "-O", "-o", str(root / "driver"),
                                str(root / "main.rs")], cwd=work, capture_output=True,
                               timeout=300, check=False,
                               env={k: os.environ[k] for k in
                                    ("PATH", "HOME", "TMPDIR", "RUSTUP_HOME", "RUSTUP_TOOLCHAIN")
                                    if k in os.environ})
        require(built.returncode == 0, "provider_build_failed",
                built.stderr.decode("utf-8", "replace")[:400])
        done = subprocess.run([str(root / "driver"), str(left), str(right)], cwd=work,
                              capture_output=True, timeout=60, check=False, env={})
    require(done.returncode == 0, "provider_run_failed", str(done.returncode))
    observation = {"schema": PROVIDER_SCHEMA, "provider_source": sha256(source),
                   "args": [left, right], "value": int(done.stdout.decode().strip())}
    observation["digest"] = digest_of(observation)
    return observation


def judge_provider(view: dict, observation: dict, oracle) -> dict:
    """Separate the declared range guard from an independent functional oracle."""
    require(observation["provider_source"] == view["inputs"]["provider_source"],
            "stale_provider_observation")
    value = observation["value"]
    lo, hi = view["guard"]["range"]
    in_range = lo <= value <= hi
    expected = oracle(*observation["args"])
    return {
        "observation": observation["digest"], "value": value,
        "declared_range": [lo, hi], "within_declared_range": in_range,
        "expected_guard_outcome": "publish" if in_range else
        f"refuse_import_status_{view['guard']['failure_status']['code']}",
        "guard_outcome_observed": False,
        "oracle_value": expected, "oracle_agrees": value == expected,
        "evidence": "tested:provider_body_outside_sdk",
    }
