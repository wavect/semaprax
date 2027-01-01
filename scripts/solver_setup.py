"""Check a contract solver, or install one offline from a pinned local wheel.

The compiler embeds this file for `semaprax verify --install-solver` and
`--check-solver`. It uses only the standard library and never opens a socket.
"""

import base64
import builtins
import contextlib
import csv
import hashlib
import importlib.metadata
import importlib.util
import io
import json
import os
from pathlib import Path
import platform
import re
import selectors
import time
import shutil
import stat
import subprocess
import sys
import zipfile

PACKAGE = "5.5.0.0"
INSTALL_PYTHON = (3, 13)
MINIMUM_PYTHON = (3, 11)
MAX_WHEEL = 128 << 20
MAX_EXPANDED = 512 << 20
MAX_MEMBERS = 512
MAX_TEXT = 1 << 20
DIST = "z3_solver-" + PACKAGE + ".dist-info/"
DATA = "z3_solver-" + PACKAGE + ".data/"
RECEIPT = "semaprax-solver.json"
# The compiler passes the source as an argument so no script file is trusted.
BOOT = (
    "import sys; s = sys.argv.pop(1); "
    "exec(compile(s, 'solver_setup.py', 'exec'), {'__name__': '__main__', 'SOURCE': s})"
)
SOURCE = globals().get("SOURCE")

NEXT = {
    "platform_unsupported": "Use macOS on arm64, or select a Python environment you provisioned yourself with --check-solver.",
    "python_unsupported": "Install: select CPython 3.13 for arm64. Check: select CPython 3.11 or newer.",
    "digest_invalid": "Pass --sha256 as 64 lowercase hexadecimal digits obtained from a source you trust.",
    "wheel_unavailable": "Pass the absolute path of a downloaded regular .whl file, not a symlink.",
    "digest_mismatch": "Do not use this wheel. Compare its origin with the digest you trust, then fetch it again.",
    "wheel_invalid": "Do not use this wheel. Obtain the unmodified z3-solver wheel.",
    "wheel_incompatible": "Obtain the z3-solver==" + PACKAGE + " wheel for macOS arm64 that supports this macOS version.",
    "target_unavailable": "Pass --out as a new absolute path inside an existing directory you own.",
    "install_failed": "Check free space and permissions, then retry with a new --out path.",
    "package_missing": "Run verify --install-solver, then select bin/python inside its --out directory.",
    "version_mismatch": "Select an environment that contains exactly z3-solver==" + PACKAGE + ".",
    "package_changed": "Discard this environment and install again into a new directory from the pinned wheel.",
    "library_unavailable": "Use a solver wheel that matches this Python's architecture and macOS version.",
}


class Refusal(Exception):
    def __init__(self, code, detail):
        super().__init__(detail)
        self.code = code


def require(condition, code, detail):
    if not condition:
        raise Refusal(code, detail)


def host():
    return dict(
        implementation=platform.python_implementation(),
        python=platform.python_version(),
        system=sys.platform,
        machine=platform.machine(),
        macos=platform.mac_ver()[0],
    )


def rows(text):
    """Return the hashed entries of an installed or archived RECORD."""
    result = {}
    try:
        for row in csv.reader(io.StringIO(text), strict=True):
            name, digest, size = row
            require(name not in result, "wheel_invalid", "duplicate RECORD entry")
            result[name] = (digest, size)
    except (csv.Error, ValueError) as error:
        raise Refusal("wheel_invalid", "malformed RECORD") from error
    return result


def matches(stream, entry):
    hasher, size = hashlib.sha256(), 0
    while True:
        block = stream.read(1 << 20)
        if not block:
            break
        hasher.update(block)
        size += len(block)
    encoded = base64.urlsafe_b64encode(hasher.digest()).rstrip(b"=").decode()
    return entry == ("sha256=" + encoded, str(size))


def fields(data, name):
    """Read repeated header values up to the first blank line."""
    values = []
    for line in data.decode("utf-8").splitlines():
        if not line:
            break
        key, separator, value = line.partition(":")
        if separator and key.lower() == name:
            values.append(value.strip())
    return values


def inspect_wheel(archive, macos):
    """Check every member before any file is written. Return those to install."""
    members = archive.infolist()
    require(0 < len(members) <= MAX_MEMBERS, "wheel_invalid", "member count limit")
    require(
        sum(m.file_size for m in members) <= MAX_EXPANDED,
        "wheel_invalid",
        "expanded size limit",
    )
    seen, files = set(), {}
    for member in members:
        name = member.filename
        parts = name.rstrip("/").split("/")
        kind = stat.S_IFMT(member.external_attr >> 16)
        require(
            name.isascii()
            and name.isprintable()
            and "\\" not in name
            and ":" not in name
            and not any(part in ("", ".", "..") for part in parts)
            and name.casefold() not in seen
            and not member.flag_bits & 1
            and kind in (0, stat.S_IFREG, stat.S_IFDIR),
            "wheel_invalid",
            "unsafe archive member",
        )
        seen.add(name.casefold())
        if not member.is_dir():
            files[name] = member
    metadata = [n for n in files if n.endswith(".dist-info/METADATA")]
    require(len(metadata) == 1, "wheel_invalid", "expected one METADATA file")
    require(
        metadata == [DIST + "METADATA"],
        "wheel_incompatible",
        "expected z3-solver==" + PACKAGE,
    )
    for name in (DIST + "WHEEL", DIST + "RECORD", "z3/__init__.py", "z3/lib/libz3.dylib"):
        require(name in files, "wheel_invalid", "missing " + name)
    for name in ("METADATA", "WHEEL", "RECORD"):
        require(
            files[DIST + name].file_size <= MAX_TEXT, "wheel_invalid", "metadata limit"
        )
    require(
        all(name.startswith(("z3/", DIST, DATA)) for name in files),
        "wheel_invalid",
        "unexpected top-level file",
    )
    record = rows(archive.read(DIST + "RECORD").decode("utf-8"))
    require(set(record) == set(files), "wheel_invalid", "RECORD inventory differs")
    require(record[DIST + "RECORD"] == ("", ""), "wheel_invalid", "invalid RECORD entry")
    for name, member in files.items():
        if name != DIST + "RECORD":
            with archive.open(member) as stream:
                require(
                    matches(stream, record[name]), "wheel_invalid", "RECORD hash differs"
                )
    text = archive.read(DIST + "METADATA")
    names = [n.lower().replace("_", "-") for n in fields(text, "name")]
    require(
        names == ["z3-solver"] and fields(text, "version") == [PACKAGE],
        "wheel_incompatible",
        "expected z3-solver==" + PACKAGE,
    )
    current = tuple(int(n) for n in (macos.split(".") + ["0"])[:2])
    admitted = False
    for tag in fields(archive.read(DIST + "WHEEL"), "tag"):
        found = re.fullmatch(r"py3-none-macosx_(\d{1,3})_(\d{1,3})_arm64", tag)
        if found and tuple(map(int, found.groups())) <= current:
            admitted = True
    require(admitted, "wheel_incompatible", "no wheel tag for this macOS arm64 version")
    # The compiler uses the library, so leave out the bundled command line tool.
    return [member for name, member in files.items() if not name.startswith(DATA)]


def read_wheel(path, pin):
    require(re.fullmatch("[0-9a-f]{64}", pin), "digest_invalid", "invalid SHA-256")
    flags = os.O_RDONLY | getattr(os, "O_NOFOLLOW", 0) | getattr(os, "O_NONBLOCK", 0)
    try:
        require(path.is_absolute(), "wheel_unavailable", "expected an absolute path")
        with os.fdopen(os.open(path, flags), "rb") as stream:
            info = os.fstat(stream.fileno())
            require(
                stat.S_ISREG(info.st_mode) and info.st_size <= MAX_WHEEL,
                "wheel_unavailable",
                "expected a regular file within the size limit",
            )
            data = stream.read(MAX_WHEEL + 1)
    except OSError as error:
        raise Refusal("wheel_unavailable", "cannot read the wheel") from error
    require(len(data) <= MAX_WHEEL, "wheel_unavailable", "wheel size limit")
    # Hash and unpack the same bytes, even if the file changes afterwards.
    require(
        hashlib.sha256(data).hexdigest() == pin, "digest_mismatch", "SHA-256 differs"
    )
    return data


def probe(python):
    source = SOURCE or Path(__file__).read_text(encoding="utf-8")
    process = subprocess.Popen(
        [str(python), "-I", "-B", "-c", BOOT, source, "check"],
        env={}, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
    )
    output = bytearray()
    deadline = time.monotonic() + 60
    try:
        with selectors.DefaultSelector() as selector:
            selector.register(process.stdout, selectors.EVENT_READ)
            while True:
                remaining = deadline - time.monotonic()
                if remaining <= 0 or not selector.select(remaining):
                    raise Refusal("install_failed", "installed solver check timed out")
                chunk = os.read(process.stdout.fileno(), 65537 - len(output))
                if not chunk:
                    break
                output.extend(chunk)
                require(len(output) <= 65536, "install_failed", "solver output limit")
        process.wait(timeout=max(0.001, deadline - time.monotonic()))
        report = json.loads(output)
        require(isinstance(report, dict), "install_failed", "invalid solver report")
        if process.returncode or report.get("status") != "ready":
            code = report.get("code")
            raise Refusal(
                code if isinstance(code, str) and code in NEXT else "install_failed",
                "installed solver check failed",
            )
    finally:
        if process.poll() is None:
            process.kill()
        process.wait()
        process.stdout.close()
    return report


def install(wheel, pin, target):
    here = host()
    require(
        here["system"] == "darwin" and here["machine"] == "arm64",
        "platform_unsupported",
        "installation supports macOS arm64 only",
    )
    require(
        here["implementation"] == "CPython" and sys.version_info[:2] == INSTALL_PYTHON,
        "python_unsupported",
        "installation requires CPython 3.13",
    )
    data = read_wheel(wheel, pin)
    try:
        archive = zipfile.ZipFile(io.BytesIO(data))
        members = inspect_wheel(archive, here["macos"])
    except (
        zipfile.BadZipFile, zipfile.LargeZipFile, zipfile.zlib.error, EOFError,
        NotImplementedError, RuntimeError, UnicodeError, ValueError,
    ) as error:
        raise Refusal("wheel_invalid", "unreadable wheel archive") from error
    try:
        require(target.is_absolute(), "target_unavailable", "expected an absolute path")
        # Do not remove the directory automatically: its contents may change.
        os.mkdir(target, 0o700)
    except OSError as error:
        raise Refusal("target_unavailable", "cannot create a new directory") from error
    try:
        import venv

        venv.EnvBuilder(symlinks=True, with_pip=False).create(target)
        site = target / "lib" / ("python%d.%d" % INSTALL_PYTHON) / "site-packages"
        for member in members:
            path = site / member.filename
            path.parent.mkdir(parents=True, exist_ok=True)
            with archive.open(member) as source, path.open("xb") as output:
                shutil.copyfileobj(source, output)
        python = target / "bin" / "python"
        report = probe(python)
        report.update(
            action="install", wheel_sha256="sha256:" + pin, solver_python=str(python)
        )
        receipt = dict(
            schema="semaprax.solver-receipt.v1",
            authority="none",
            package=PACKAGE,
            wheel_sha256="sha256:" + pin,
        )
        with (target / RECEIPT).open("x", encoding="utf-8") as output:
            output.write(encode(receipt))
        return report
    except (OSError, ValueError, subprocess.SubprocessError) as error:
        raise Refusal("install_failed", "cannot complete the installation") from error


def check_files(distribution, root):
    """Detect accidental drift. RECORD is local, so this cannot stop an attacker."""
    try:
        record_path = distribution.locate_file(DIST + "RECORD")
        with record_path.open("rb") as stream:
            text = stream.read(MAX_TEXT + 1)
        require(0 < len(text) <= MAX_TEXT, "package_changed", "missing RECORD")
        text = text.decode("utf-8")
    except (OSError, UnicodeError) as error:
        raise Refusal("package_changed", "cannot read RECORD") from error
    try:
        record = {n: e for n, e in rows(text).items() if n.startswith("z3/")}
    except Refusal as error:
        raise Refusal("package_changed", "malformed RECORD") from error
    record = {n: e for n, e in record.items() if "/__pycache__/" not in n}
    require(
        0 < len(record) <= MAX_MEMBERS and not any(".." in n.split("/") for n in record),
        "package_changed",
        "unexpected RECORD inventory",
    )
    present = {"z3/" + p.name for p in root.glob("*.py")}
    present |= {"z3/lib/" + p.name for p in (root / "lib").glob("*")}
    # macOS adds ._ metadata files on volumes without extended attributes.
    present = {n for n in present if not n.split("/")[-1].startswith(("._", "__pycache__"))}
    require(present <= set(record), "package_changed", "unrecorded solver file")
    for name, entry in record.items():
        try:
            path = root.parent / name
            require(path.is_file(), "package_changed", "missing solver file")
            with path.open("rb") as stream:
                require(matches(stream, entry), "package_changed", "solver file differs")
        except OSError as error:
            raise Refusal("package_changed", "cannot read solver file") from error


def check():
    require(
        platform.python_implementation() == "CPython"
        and sys.version_info[:2] >= MINIMUM_PYTHON,
        "python_unsupported",
        "the verifier requires CPython 3.11 or newer",
    )
    try:
        distribution = importlib.metadata.distribution("z3-solver")
    except importlib.metadata.PackageNotFoundError as error:
        raise Refusal("package_missing", "z3-solver is not installed") from error
    require(
        distribution.version == PACKAGE,
        "version_mismatch",
        "found z3-solver==" + str(distribution.version)[:64],
    )
    root = Path(distribution.locate_file("z3")).resolve()
    check_files(distribution, root)
    spec = importlib.util.find_spec("z3")
    require(
        spec and spec.origin and Path(spec.origin).resolve().parent == root,
        "package_changed",
        "another z3 module shadows the package",
    )
    # Match the verifier: admit only the library bundled with this package.
    os.environ.pop("Z3_LIBRARY_PATH", None)
    builtins.Z3_LIB_DIRS = [str(root / "lib")]
    try:
        with contextlib.redirect_stdout(sys.stderr):
            import z3

            function = z3.z3core.Z3_get_version.__defaults__[0].f
            library = Path(function._objects["0"]._name)
            loaded = ".".join(map(str, z3.get_version()[:3]))
            solver, value = z3.Solver(), z3.Int("x")
            solver.add(value > 0, value < 0)
            answer = solver.check()
            full = z3.get_full_version()
    except Exception as error:
        raise Refusal("library_unavailable", "cannot load the Z3 library") from error
    require(
        library.is_absolute() and library.resolve().parent == root / "lib",
        "library_unavailable",
        "loaded a Z3 library outside the package",
    )
    require(
        loaded == ".".join(PACKAGE.split(".")[:3]),
        "version_mismatch",
        "the loaded Z3 library has another version",
    )
    require(answer == z3.unsat, "library_unavailable", "the Z3 smoke query failed")
    wheel = None
    with contextlib.suppress(OSError, ValueError, AttributeError):
        with (Path(sys.prefix) / RECEIPT).open("rb") as stream:
            wheel = json.loads(stream.read(4096)).get("wheel_sha256")
    return dict(
        report("check", "ready", None, None),
        solver=dict(package=PACKAGE, version=full),
        solver_python=sys.executable,
        wheel_sha256=wheel,
    )


def report(action, status, code, detail):
    return dict(
        schema="semaprax.solver-setup.v1",
        authority="none",
        # An available solver says nothing about which contracts can be proved.
        proof_coverage="not_assessed",
        action=action,
        status=status,
        code=code,
        detail=detail,
        next_action=NEXT[code] if code else None,
        required_package="z3-solver==" + PACKAGE,
        host=host(),
    )


def encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":")) + "\n"


def main(args):
    action = args[0] if args else None
    try:
        if action == "check" and len(args) == 1:
            result = check()
        elif action == "install" and len(args) == 4:
            result = install(Path(args[1]), args[2], Path(args[3]))
        else:
            print("solver_setup.py check | install WHEEL SHA256 OUT", file=sys.stderr)
            return 2
    except Refusal as error:
        code = error.code if error.code in NEXT else "install_failed"
        result = report(action, "refused", code, str(error))
    sys.stdout.write(encode(result))
    return 0 if result["status"] == "ready" else 2


if __name__ == "__main__":
    if not sys.flags.isolated:
        sys.exit("run Python with -I -B")
    sys.exit(main(sys.argv[1:]))
