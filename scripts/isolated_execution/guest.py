"""Guest half of the isolated runner: one check or interpret call in one VM.

Runs as `/usr/local/bin/python3 -I -S -B /job/guest.py OPERATION SOURCE COMPILER`,
where the last two are raw lower-case SHA-256 digests. It confirms the isolation
facts from inside the VM, binds the inputs, runs the pinned compiler once and
prints one JSON object. Source and diagnostic text never leave this process.
Every structured reply exits 0; the host derives its exit status from `status`.
"""

import hashlib
import json
import os
import re
import resource
import selectors
import signal
import stat
import subprocess
import sys
import time

COMPILER = "/spx/semaprax"
SOURCE = "/job/main.spx"
ENTRY = "app.main"
INPUTS = {"/spx": {"semaprax"}, "/job": {"main.spx", "guest.py"}}
COMMANDS = {
    "check": [COMPILER, "check", SOURCE],
    "interpret": [COMPILER, "interpret", SOURCE, "--function", ENTRY],
}

UNPRIVILEGED_ID = 65534
MAX_SOURCE_BYTES = 65_536
MAX_STREAM_BYTES = 262_144
MAX_MEMORY_BYTES = 768 * 1024 * 1024
WALL_SECONDS = 25
# File systems through which a host or a remote machine could share files.
SHARED_FILE_SYSTEMS = {"virtiofs", "9p", "nfs", "nfs4", "cifs", "smb3"}

# No process or address-space limit: the interpreter needs a thread with a large
# reserved stack. The VM itself bounds memory.
LIMITS = {
    resource.RLIMIT_CPU: WALL_SECONDS,
    resource.RLIMIT_NOFILE: 64,
    resource.RLIMIT_FSIZE: 0,
    resource.RLIMIT_CORE: 0,
}

HEX_DIGEST = re.compile(r"[0-9a-f]{64}")
REVISION = re.compile(r"sha256:[0-9a-f]{64}")
VERIFIED = re.compile(r"verified /job/main\.spx \((sha256:[0-9a-f]{64})\)\n")
DIAGNOSTIC = re.compile(r"^error\[(SPX-[A-Z]{1,8}[0-9]{1,5})\]", re.MULTILINE)
DECIMAL = re.compile(r"0|-?[1-9][0-9]{0,18}")
# Deliberately conservative. This boundary cannot rely on its own partial
# lexer to agree with every comment, literal or template in the pinned parser.
GRANT = re.compile(r"\b(?:permit|e?println)\b", re.ASCII)
UNRETURNED = {
    "failed": "PROGRAM_FAILED",
    "fuel_exhausted": "FUEL_EXHAUSTED",
    "call_depth_exceeded": "CALL_DEPTH_EXCEEDED",
}


class Stop(Exception):
    """Ends the request with a fixed code that carries no input text."""

    def __init__(self, status, code):
        super().__init__(code)
        self.status = status
        self.code = code


def refuse(code):
    raise Stop("refused", code)


def fail(code):
    raise Stop("error", code)


def require(fact, code):
    if not fact:
        fail(code)


def read_text(path):
    with open(path, encoding="utf-8") as file:
        return file.read()


# Isolation facts


def check_identity():
    ids = {*os.getresuid(), *os.getresgid(), *os.getgroups()}
    require(ids == {UNPRIVILEGED_ID}, "ISOLATION_USER")
    fields = dict(
        line.split(":", 1) for line in read_text("/proc/self/status").splitlines()
    )
    for name in ("CapInh", "CapPrm", "CapEff", "CapBnd", "CapAmb"):
        require(int(fields[name], 16) == 0, "ISOLATION_CAPABILITIES")


def check_mounts():
    mounts = []
    for line in read_text("/proc/self/mountinfo").splitlines():
        before, after = line.split(" - ", 1)
        mounts.append((before.split()[4], after.split()[0]))
    points = {point for point, _ in mounts}
    require(("/proc", "proc") in mounts, "ISOLATION_PROC")
    require(points.issuperset(INPUTS), "ISOLATION_MOUNTS")
    for point, kind in mounts:
        shared = kind in SHARED_FILE_SYSTEMS or kind.startswith("fuse")
        require(not shared or point in INPUTS, "ISOLATION_MOUNTS")
    for path in ("/", *INPUTS):
        read_only = os.statvfs(path).f_flag & os.ST_RDONLY
        require(read_only, "ISOLATION_WRITABLE")
    for directory, names in INPUTS.items():
        require(set(os.listdir(directory)) == names, "ISOLATION_INPUTS")
        for name in names:
            mode = os.lstat(f"{directory}/{name}").st_mode
            require(stat.S_ISREG(mode), "ISOLATION_INPUTS")


def check_network():
    for line in read_text("/proc/net/dev").splitlines()[2:]:
        name = line.split(":", 1)[0].strip()
        require(name == "lo", "ISOLATION_NETWORK")
    for line in read_text("/proc/net/route").splitlines()[1:]:
        require(line.split()[0] == "lo", "ISOLATION_NETWORK")
    try:
        routes = read_text("/proc/net/ipv6_route")
    except FileNotFoundError:
        return  # The kernel has no IPv6.
    for line in routes.splitlines():
        require(line.split()[-1] == "lo", "ISOLATION_NETWORK")


def cgroup_values(name):
    """Returns the fields of one cgroup v2 file, or none if it is absent."""
    for line in read_text("/proc/self/cgroup").splitlines():
        if line.startswith("0::"):
            group = line[3:].rstrip("/")
            try:
                return read_text(f"/sys/fs/cgroup{group}/{name}").split()
            except OSError:
                return []
    return []


def check_budgets():
    """Accepts a bound set by the VM's size or by its control group."""
    if os.cpu_count() != 1:
        quota = cgroup_values("cpu.max")
        bounded = len(quota) == 2 and quota[0] != "max"
        require(bounded and int(quota[0]) <= int(quota[1]), "ISOLATION_CPU")
    total = os.sysconf("SC_PHYS_PAGES") * os.sysconf("SC_PAGE_SIZE")
    if total > MAX_MEMORY_BYTES:
        limit = cgroup_values("memory.max")
        bounded = len(limit) == 1 and limit[0] != "max"
        require(bounded and int(limit[0]) <= MAX_MEMORY_BYTES, "ISOLATION_MEMORY")


def check_isolation():
    system = os.uname()
    platform = (system.sysname, system.machine)
    require(platform == ("Linux", "aarch64"), "ISOLATION_PLATFORM")
    try:
        check_identity()
        check_mounts()
        check_network()
        check_budgets()
    except (OSError, ValueError, KeyError, IndexError):
        fail("ISOLATION_UNVERIFIED")


def limit_resources():
    for kind, limit in LIMITS.items():
        hard = resource.getrlimit(kind)[1]
        if hard != resource.RLIM_INFINITY:
            limit = min(limit, hard)
        resource.setrlimit(kind, (limit, limit))


# Inputs


def file_digest(path):
    with open(path, "rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def admit_source(expected):
    with open(SOURCE, "rb") as file:
        source = file.read(MAX_SOURCE_BYTES + 1)
    if len(source) > MAX_SOURCE_BYTES:
        refuse("SOURCE_TOO_LARGE")
    if hashlib.sha256(source).hexdigest() != expected:
        refuse("SOURCE_DIGEST_MISMATCH")
    try:
        text = source.decode("utf-8")
    except UnicodeDecodeError:
        refuse("SOURCE_NOT_UTF8")
    if GRANT.search(text):
        refuse("EFFECT_GRANT_REFUSED")


# Compiler


def collect(process, deadline):
    """Reads both streams, holding at most MAX_STREAM_BYTES of each."""
    output = {process.stdout: bytearray(), process.stderr: bytearray()}
    with selectors.DefaultSelector() as selector:
        for stream in output:
            selector.register(stream, selectors.EVENT_READ)
        while selector.get_map():
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                fail("TIMEOUT")
            for key, _ in selector.select(remaining):
                stream = key.fileobj
                room = MAX_STREAM_BYTES + 1 - len(output[stream])
                chunk = os.read(key.fd, min(room, 65_536))
                output[stream] += chunk
                if not chunk:
                    selector.unregister(stream)
                elif len(output[stream]) > MAX_STREAM_BYTES:
                    fail("OUTPUT_LIMIT")
    try:
        process.wait(max(0, deadline - time.monotonic()))
    except subprocess.TimeoutExpired:
        fail("TIMEOUT")
    return bytes(output[process.stdout]), bytes(output[process.stderr])


def run_compiler(operation):
    deadline = time.monotonic() + WALL_SECONDS
    with subprocess.Popen(
        COMMANDS[operation],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        bufsize=0,
        cwd="/",
        env={"LC_ALL": "C"},
        start_new_session=True,
    ) as process:
        try:
            stdout, stderr = collect(process, deadline)
        finally:
            # A reaped leader's group is gone unless a descendant remains.
            try:
                os.killpg(process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
    if process.returncode not in (0, 1):
        fail("COMPILER_FAILED")
    return process.returncode, stdout, stderr


def refuse_diagnostic(stderr):
    """Keeps the stable code of the first error and drops its text."""
    found = DIAGNOSTIC.search(stderr.decode("utf-8", "replace"))
    refuse(found[1] if found else "COMPILER_REFUSED")


# Results


def check_result(returncode, stdout, stderr):
    if returncode != 0:
        refuse_diagnostic(stderr)
    verified = VERIFIED.fullmatch(stdout.decode("utf-8", "replace"))
    require(verified, "RESULT_INVALID")
    return None, verified[1]


def unique_members(pairs):
    members = dict(pairs)
    if len(members) != len(pairs):
        raise ValueError("duplicate member")
    return members


def interpret_result(returncode, stdout, stderr):
    if returncode != 0 and not stdout:
        refuse_diagnostic(stderr)
    try:
        envelope = json.loads(stdout, object_pairs_hook=unique_members)
        payload = envelope["payload"]
        schemas = (envelope["schema"], payload["schema"])
        source = payload["source"]
        call = (source["path"], payload["function"]["stable_id"], payload["arguments"])
        revision = source["revision"]
        outcome = payload["outcome"]
        kind = outcome["kind"]
        bound = (
            schemas == ("semaprax.interpret.v1",) * 2
            and call == (SOURCE, ENTRY, [])
            and REVISION.fullmatch(revision)
            and (kind == "returned") == (returncode == 0)
        )
        require(bound, "RESULT_INVALID")
        if kind in UNRETURNED:
            refuse(UNRETURNED[kind])
        require(kind == "returned", "RESULT_INVALID")
        if outcome["type"] != "i64":
            refuse("RESULT_NOT_I64")
        value = outcome["value"]
        in_range = DECIMAL.fullmatch(value) and -(2**63) <= int(value) < 2**63
        require(in_range, "RESULT_INVALID")
    except (ValueError, KeyError, TypeError, RecursionError):
        fail("RESULT_INVALID")
    return value, revision


RESULTS = {"check": check_result, "interpret": interpret_result}


def serve(arguments):
    if len(arguments) != 3 or arguments[0] not in COMMANDS:
        fail("INVALID_REQUEST")
    operation, source_digest, compiler_digest = arguments
    for digest in (source_digest, compiler_digest):
        require(HEX_DIGEST.fullmatch(digest), "INVALID_REQUEST")
    check_isolation()
    limit_resources()
    admit_source(source_digest)
    if file_digest(COMPILER) != compiler_digest:
        refuse("COMPILER_DIGEST_MISMATCH")
    completed = run_compiler(operation)
    # The mounts are read-only here, but the host could still change the files.
    after = (file_digest(SOURCE), file_digest(COMPILER))
    if after != (source_digest, compiler_digest):
        refuse("INPUT_DRIFT")
    value, revision = RESULTS[operation](*completed)
    return {"status": "ok", "code": None, "value": value, "revision": revision}


def main():
    try:
        reply = serve(sys.argv[1:])
    except Stop as stop:
        reply = {"status": stop.status, "code": stop.code, "value": None}
    except Exception:  # A traceback could carry input text.
        reply = {"status": "error", "code": "GUEST_FAILURE", "value": None}
    print(json.dumps(reply, separators=(",", ":")), flush=True)


if __name__ == "__main__":
    main()
