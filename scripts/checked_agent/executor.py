"""Private macOS execution profile for the local A2A arithmetic skill."""

from contextlib import contextmanager
import hashlib
import hmac
import json
from pathlib import Path
import re
import secrets
import subprocess
import sys
import tempfile
import threading
import time

import model

PROFILE = """
(version 1)
(deny default)
(import "dyld-support.sb")
(allow process-exec (literal (param "TOOL")))
(allow sysctl-read)
(allow file-read-metadata file-test-existence
  (path-ancestors (param "INPUT")) (path-ancestors (param "TOOL")))
(allow file-read* (literal (param "DIR")) (literal (param "INPUT"))
  (literal "/dev/urandom") (literal "/dev/null"))
(allow file-read* file-map-executable (literal (param "TOOL"))
  (subpath "/usr/lib") (subpath "/System/Library"))
"""
MODEL_ONLY = """
(allow file-read* (literal (param "GGUF")))
(allow file-read* file-map-executable
  (subpath (param "SSL_LIB")) (subpath (param "OMP_LIB")) (subpath (param "LLAMA_LIB")) (subpath (param "GGML_EXEC")) (subpath (param "GGML_LIB")))
(allow file-read-metadata file-test-existence
  (path-ancestors (param "GGUF")) (path-ancestors (param "GGML_LIB"))
  (path-ancestors (param "LLAMA_LIB")) (subpath "/opt/homebrew/opt"))
"""
# Set limits before exec in a fresh single-threaded interpreter. Never run
# preexec_fn in the threaded HTTP server. Output files are inherited handles.
LIMITS = """
import os, resource, sys
for kind, cap in [(resource.RLIMIT_CPU, 12), (resource.RLIMIT_FSIZE, 65536),
                  (resource.RLIMIT_CORE, 0)]:
    resource.setrlimit(kind, (cap, cap))
os.execv(sys.argv[1], sys.argv[1:])
"""


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def canonical(data):
    return json.dumps(data, sort_keys=True, separators=(",", ":"), allow_nan=False).encode()


def run(argv, cancel, work, source, extra=None):
    if cancel.is_set():
        raise InterruptedError
    profile = PROFILE + (MODEL_ONLY if extra else "")
    params = {"TOOL": argv[0], "INPUT": source, "DIR": work, **(extra or {})}
    command = [sys.executable, "-IBS", "-c", LIMITS, "/usr/bin/sandbox-exec"]
    for field, path in params.items():
        command.extend(["-D", f"{field}={path}"])
    with tempfile.TemporaryFile(dir=work) as out, tempfile.TemporaryFile(dir=work) as err:
        with subprocess.Popen(
            [*command, "-p", profile, *argv], cwd=work, stdin=subprocess.DEVNULL,
            stdout=out, stderr=err, start_new_session=True, close_fds=True,
            env={"LC_ALL": "C", "HOME": str(work), "TMPDIR": str(work)},
        ) as child:
            deadline = time.monotonic() + 20
            try:
                while child.poll() is None:
                    if cancel.wait(0.02) or time.monotonic() >= deadline:
                        raise InterruptedError
            finally:
                if child.poll() is None:
                    child.kill()
                child.wait()
            if cancel.is_set() or max(out.tell(), err.tell()) >= 65536:
                raise InterruptedError
            out.seek(0)
            err.seek(0)
            return child.returncode, out.read(), err.read()


def source_for(expression):
    if not model.valid(expression):
        raise ValueError("unapproved expression")
    return 'module agent.checked;\n@id("app.main") fn main() -> i64 { ' + expression + ' }\n'


class Executor:
    def __init__(self, compiler, binary, gguf, scratch):
        self.compiler, self.binary, self.gguf, self.scratch = (
            Path(p).resolve(strict=True) for p in (compiler, binary, gguf, scratch)
        )
        self.lock = threading.Lock()
        self.key = secrets.token_bytes(32)
        self.pins = self._tools()

    def _tools(self):
        return {"compilerSha256": digest(self.compiler), "modelSha256": digest(self.gguf),
                "generatorSha256": digest(self.binary)}

    def _model(self, prompt, max_tokens, cancel):
        def generate(argv, event):
            with tempfile.TemporaryDirectory(dir=self.scratch) as root:
                work = Path(root)
                path = work / "prompt"
                if argv[-2] != "-p":
                    raise ValueError
                path.write_bytes(argv[-1].encode("ascii"))
                return run([*argv[:-2], "-f", path], event, work, path, {
                    "GGUF": self.gguf,
                    "SSL_LIB": Path("/opt/homebrew/opt/openssl@3/lib").resolve(strict=True),
                    "OMP_LIB": Path("/opt/homebrew/opt/libomp/lib").resolve(strict=True),
                    "GGML_EXEC": Path("/opt/homebrew/opt/ggml/libexec").resolve(strict=True),
                    "GGML_LIB": Path("/opt/homebrew/opt/ggml/lib").resolve(strict=True),
                    "LLAMA_LIB": (self.binary.parent.parent / "lib").resolve(strict=True),
                })
        return model.generate(generate, str(self.binary), str(self.gguf), prompt,
                              max_tokens, cancel)

    def _evaluate(self, source, cancel):
        with tempfile.TemporaryDirectory(dir=self.scratch) as root:
            work = Path(root)
            path = work / "candidate.spx"
            path.write_bytes(source.encode("ascii"))
            code, out, err = run([self.compiler, "check", path, "--json"], cancel, work, path)
            rows = [json.loads(line) for line in out.splitlines()]
            diagnostics = [{k: row[k] for k in ("code", "severity", "message", "location")
                            if k in row} for row in rows if "code" in row]
            result = {"source": source, "sourceSha256": digest(path), "stdout": "",
                      "diagnostics": diagnostics, "outcome": "diagnostic"}
            if code == 1 and any(d.get("severity") == "error" for d in diagnostics):
                return result
            if code or err or not rows or rows[-1].get("status") != "verified":
                raise ValueError("compiler failed")
            code, out, err = run([self.compiler, "run", path], cancel, work, path)
            if code == 0 and not err and re.fullmatch(rb"-?[0-9]+\n", out):
                result.update(outcome="success", stdout=out.decode("ascii"))
            elif code == 1 and not out and (match := re.search(
                    rb"language status (semaprax\.status\.v1/semaprax\.arithmetic\.v1/[0-9]+) ", err)):
                result.update(outcome="runtime_failure", status=match[1].decode("ascii"))
            else:
                raise ValueError("unrecognized interpreter result")
            return result

    def _seal(self, tenant, data):
        return hmac.digest(self.key, canonical([tenant, data]), "sha256").hex()

    @contextmanager
    def _slot(self, cancel):
        while not self.lock.acquire(timeout=0.02):
            if cancel.is_set():
                raise InterruptedError
        try:
            if cancel.is_set():
                raise InterruptedError
            yield
        finally:
            self.lock.release()

    def __call__(self, tenant, task_id, prompt, max_tokens, cancel):
        with self._slot(cancel):
            if self._tools() != self.pins:
                raise ValueError("tools changed")
            expression = self._model(prompt, max_tokens, cancel)
            data = {**self.pins, "taskId": task_id, "maxTokens": max_tokens,
                    "promptSha256": hashlib.sha256(prompt.encode("ascii")).hexdigest(),
                    **self._evaluate(source_for(expression), cancel)}
            return {**data, "seal": self._seal(tenant, data)}

    def verify(self, tenant, receipt):
        if type(receipt) is not dict:
            return False
        data = dict(receipt)
        seal = data.pop("seal", None)
        if (type(seal) is not str or not re.fullmatch("[a-f0-9]{64}", seal)
                or not hmac.compare_digest(seal, self._seal(tenant, data))):
            return False
        if not self.lock.acquire(timeout=1):
            raise TimeoutError
        try:
            if digest(self.compiler) != data["compilerSha256"]:
                return False
            replay = self._evaluate(data["source"], threading.Event())
            return all(data.get(k) == v for k, v in replay.items())
        finally:
            self.lock.release()
