"""One local, operator-invoked Apple container VM per SEMAPRAX request."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import select
import signal
import stat
import subprocess
import sys
import tempfile
import time
import uuid

CLI = "/opt/homebrew/bin/container"
IMAGE = "python:3.12-slim"
PIN = "sha256:5e2bdb1b0d542d5039cffb8181c65930093949194a65c365dfb1b0fe13a4fa5b"
COMPILER = "c24f9f39038707d135a8d51ad8327ba696d71b5098b030a4d5a3d8945b6bc96b"
PYTHON = "/usr/local/bin/python3"
IMAGE_ENV = [
    "PYTHON_VERSION=3.12.16",
    "PATH=/usr/local/bin:/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin",
    "LANG=C.UTF-8",
    "PYTHON_SHA256=b5796915dc45ff745cfb4e990a7e7c93d6f546328a102ce31448d69ebc37575c",
    "GPG_KEY=7169605F62C751356D054A26A821E680E5FA6305",
]
HEX = r"[0-9a-f]{64}"
MAX_SOURCE = 65536
REFUSALS = frozenset(
    """
    COMPILER_DIGEST_MISMATCH COMPILER_REFUSED EFFECT_GRANT_REFUSED INPUT_DRIFT
    PROGRAM_FAILED RESULT_NOT_I64 SOURCE_DIGEST_MISMATCH SOURCE_TOO_LARGE
    SOURCE_NOT_UTF8 FUEL_EXHAUSTED CALL_DEPTH_EXCEEDED
""".split()
)
ERRORS = frozenset(
    """
    COMPILER_FAILED CPU_LIMIT GUEST_FAILURE INVALID_REQUEST ISOLATION_CAPABILITIES
    ISOLATION_CPU ISOLATION_INPUTS ISOLATION_MEMORY ISOLATION_MOUNTS
    ISOLATION_NETWORK ISOLATION_PLATFORM ISOLATION_PROC ISOLATION_UNVERIFIED
    ISOLATION_USER ISOLATION_WRITABLE OUTPUT_LIMIT RESULT_INVALID TIMEOUT
""".split()
)


class Refused(Exception):
    pass


class Fault(Exception):
    pass


class Options(argparse.ArgumentParser):
    def error(self, message):
        raise Refused("ARGUMENTS")


def options():
    parser = Options(allow_abbrev=False)
    for name in ("compiler", "scratch", "source-sha256", "compiler-sha256"):
        parser.add_argument("--" + name, required=True)
    parser.add_argument("--operation", choices=("check", "interpret"), required=True)
    parser.add_argument("--timeout", type=int, default=15)
    args = parser.parse_args()
    if not 1 <= args.timeout <= 30:
        raise Refused("TIMEOUT_RANGE")
    return args


def unique(items):
    result = dict(items)
    if len(result) != len(items):
        raise Fault("DUPLICATE_FIELD")
    return result


def decode(raw):
    return json.loads(raw.decode("utf-8"), object_pairs_hook=unique)


def validate(raw, operation):
    data = decode(raw)
    fields = {"status", "code", "value"}
    if not isinstance(data, dict) or set(data) not in (fields, fields | {"revision"}):
        raise Fault("INVALID_REPLY")
    status, code, value = data["status"], data["code"], data["value"]
    if status == "ok":
        valid = code is None
        if "revision" in data:
            valid &= bool(re.fullmatch("sha256:" + HEX, data["revision"]))
        if operation == "check":
            valid &= value is None
        else:
            valid &= (
                isinstance(value, str)
                and bool(re.fullmatch(r"0|-?[1-9][0-9]{0,18}", value))
                and -(2**63) <= int(value) < 2**63
            )
    else:
        valid = (
            status in ("refused", "error")
            and value is None
            and "revision" not in data
            and isinstance(code, str)
            and (
                code in ERRORS
                if status == "error"
                else code in REFUSALS or re.fullmatch(r"SPX-[A-Z]{1,8}[0-9]{1,5}", code)
            )
        )
    if not valid:
        raise Fault("INVALID_REPLY")
    return data


class Budget:
    def __init__(self, seconds):
        self.deadline = time.monotonic() + seconds
        self.cancelled = False

    def cancel(self, *_):
        self.cancelled = True

    def tick(self):
        if self.cancelled:
            raise Fault("CANCELLED")
        remaining = self.deadline - time.monotonic()
        if remaining <= 0:
            raise Fault("TIMEOUT")
        return min(remaining, 0.1)

    def read(self, stream, limit):
        result = bytearray()
        while True:
            if select.select([stream], [], [], self.tick())[0]:
                buf = os.read(stream.fileno(), min(16384, limit + 1 - len(result)))
                if not buf:
                    return bytes(result)
                result.extend(buf)
                if len(result) > limit:
                    raise Fault("SIZE_LIMIT")

    def cli(self, *args, limit=262144):
        self.tick()
        env = {"HOME": str(Path.home()), "PATH": "/usr/bin:/bin:/opt/homebrew/bin"}
        with subprocess.Popen(
            [CLI, *args],
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.DEVNULL,
            start_new_session=True,
        ) as child:
            try:
                raw = self.read(child.stdout, limit)
                while child.poll() is None:
                    try:
                        child.wait(timeout=self.tick())
                    except subprocess.TimeoutExpired:
                        continue
                if child.returncode:
                    raise Fault("CONTAINER_FAILED")
                return raw
            finally:
                if child.poll() is None:
                    try:
                        os.killpg(child.pid, signal.SIGKILL)
                    except ProcessLookupError:
                        pass


def private(path):
    root = Path(path)
    if (
        not root.is_absolute()
        or root.resolve(strict=True) != root
        or not path.isprintable()
        or "," in path
    ):
        raise Refused("SCRATCH")
    info = root.stat()
    if (
        not stat.S_ISDIR(info.st_mode)
        or info.st_uid != os.getuid()
        or stat.S_IMODE(info.st_mode) != 0o700
    ):
        raise Refused("SCRATCH")
    return root


def stage(root, compiler, source, budget):
    binary = root / "compiler"
    job = root / "job"
    for folder in (binary, job):
        folder.mkdir()
        folder.chmod(0o755)
    executable = binary / "semaprax"
    if not Path(compiler).is_absolute():
        raise Refused("COMPILER_PATH")
    digest = hashlib.sha256()
    with os.fdopen(
        os.open(compiler, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "rb"
    ) as src:
        info = os.fstat(src.fileno())
        if not stat.S_ISREG(info.st_mode) or info.st_size > 128 << 20:
            raise Refused("COMPILER_PATH")
        with executable.open("xb") as dest:
            while chunk := src.read(1 << 20):
                budget.tick()
                if dest.tell() + len(chunk) > info.st_size:
                    raise Refused("COMPILER_DRIFT")
                digest.update(chunk)
                dest.write(chunk)
    if digest.hexdigest() != COMPILER:
        raise Refused("COMPILER_DRIFT")
    executable.chmod(0o555)
    (job / "main.spx").write_bytes(source)
    (job / "guest.py").write_bytes(Path(__file__).with_name("guest.py").read_bytes())
    for item in job.iterdir():
        item.chmod(0o444)
    return {"/spx": str(binary), "/job": str(job)}


def verify_config(raw, name, mounts, argv):
    (vm,) = decode(raw)
    cfg = vm["configuration"]
    proc = cfg["initProcess"]
    expected = {
        "id": name,
        "platform": {"architecture": "arm64", "os": "linux"},
        "runtimeHandler": "container-runtime-linux",
        "networks": [],
        "capAdd": [],
        "capDrop": ["ALL"],
        "publishedPorts": [],
        "publishedSockets": [],
        "readOnly": True,
        "ssh": False,
        "rosetta": False,
        "virtualization": False,
        "sysctls": {},
        "useInit": False,
    }
    expected_mounts = [
        {
            "destination": target,
            "source": src,
            "options": ["ro"],
            "type": {"virtiofs": {}},
        }
        for target, src in mounts.items()
    ]
    if (
        vm["id"] != name
        or vm["status"] != {"networks": [], "state": "stopped"}
        or any(cfg[key] != value for key, value in expected.items())
        or cfg["image"]["descriptor"]["digest"] != PIN
        or cfg["resources"]["cpus"] != 1
        or cfg["resources"]["memoryInBytes"] != 768 << 20
        or sorted(cfg["mounts"], key=lambda m: m["destination"])
        != sorted(expected_mounts, key=lambda m: m["destination"])
        or sorted(proc["environment"]) != sorted(IMAGE_ENV)
        or proc["executable"] != PYTHON
        or proc["arguments"] != argv
        or proc["terminal"]
        or proc["user"] != {"raw": {"userString": "65534:65534"}}
        or proc["supplementalGroups"] != []
        or proc["workingDirectory"] != "/"
    ):
        raise Fault("CONFIG_DRIFT")


def remove(name, created):
    cleanup = Budget(12)
    # An interrupted create can still be settling at the service. In that case
    # retry by exact ID and never certify removal without a successful delete.
    while True:
        try:
            cleanup.cli("delete", "--force", name)
            if (
                name.encode()
                not in cleanup.cli("list", "--all", "--quiet").splitlines()
            ):
                return
        except (Fault, OSError):
            pass
        if cleanup.deadline - time.monotonic() < 1:
            raise Fault("TEARDOWN")
        time.sleep(0.2 if created else 0.4)


def execute(args, root, source, budget, receipt):
    mounts = stage(root, args.compiler, source, budget)
    (image,) = decode(budget.cli("image", "inspect", IMAGE))
    if image["configuration"]["descriptor"]["digest"] != PIN:
        raise Fault("IMAGE_DRIFT")
    name = root.name[:36]  # spx- followed by the random UUID
    argv = [
        "-I",
        "-S",
        "-B",
        "/job/guest.py",
        args.operation,
        args.source_sha256,
        COMPILER,
    ]
    flags = []
    for target, path in mounts.items():
        flags.extend(["--mount", f"type=bind,source={path},target={target},readonly"])
    budget.tick()
    created = False
    try:
        actual = budget.cli(
            "create",
            "--name",
            name,
            "--network",
            "none",
            "--no-dns",
            "--read-only",
            "--cap-drop",
            "ALL",
            "--user",
            "65534:65534",
            "--cpus",
            "1",
            "--memory",
            "768M",
            *flags,
            "--entrypoint",
            PYTHON,
            IMAGE,
            *argv,
        )
        created = True
        if actual.strip() != name.encode():
            raise Fault("WRONG_ID")
        verify_config(budget.cli("inspect", name), name, mounts, argv)
        return validate(
            budget.cli("start", "--attach", name, limit=2048), args.operation
        )
    finally:
        try:
            remove(name, created)
        except (Fault, OSError):
            raise Fault("TEARDOWN") from None
        receipt["removed"] = True
        # A signal can also interrupt a CLI read, wait or JSON decode. Once
        # teardown is confirmed the cancellation takes priority in all cases.
        if budget.cancelled:
            raise Fault("CANCELLED") from None


def request(receipt):
    args = options()
    budget = Budget(args.timeout)
    for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
        signal.signal(sig, budget.cancel)
    receipt["operation"] = args.operation
    if not re.fullmatch(HEX, args.source_sha256):
        raise Refused("DIGEST")
    receipt["source_sha256"] = args.source_sha256
    if args.compiler_sha256 != COMPILER:
        raise Refused("COMPILER_DIGEST")
    try:
        source = budget.read(sys.stdin.buffer, MAX_SOURCE)
        source.decode("utf-8")
    except UnicodeDecodeError:
        raise Refused("UTF8") from None
    except Fault as exc:
        if str(exc) == "SIZE_LIMIT":
            raise Refused("SIZE_LIMIT") from None
        raise
    if not source or hashlib.sha256(source).hexdigest() != args.source_sha256:
        raise Refused("SOURCE_DRIFT")
    if sys.platform != "darwin" or platform.machine() != "arm64":
        raise Fault("PLATFORM")
    scratch = private(args.scratch)
    with tempfile.TemporaryDirectory(
        prefix="spx-" + uuid.uuid4().hex + "-", dir=scratch
    ) as root:
        result = execute(args, Path(root), source, budget, receipt)
    if budget.cancelled:
        raise Fault("CANCELLED")
    return result


def main():
    receipt = dict(
        schema="semaprax.isolated.v1",
        image=PIN,
        compiler_sha256=COMPILER,
        operation=None,
        source_sha256=None,
        removed=False,
        value=None,
    )
    try:
        receipt.update(request(receipt))
    except Refused as exc:
        receipt.update(status="refused", code=str(exc))
    except Fault as exc:
        receipt.update(status="error", code=str(exc))
    except Exception:
        # CLI, OS and decoding errors can carry private paths and raw bytes.
        receipt.update(status="error", code="HOST_ERROR")
    print(json.dumps(receipt, sort_keys=True, separators=(",", ":")))
    return {"ok": 0, "refused": 1, "error": 2}[receipt["status"]]


if __name__ == "__main__":
    sys.exit(main())
