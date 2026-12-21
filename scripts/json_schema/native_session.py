"""Private, request-local native specialization of the checked v5 project."""

from dataclasses import dataclass
from pathlib import Path
import subprocess

from admission import expect
import generate
import native_wire
from table import digest, encode

DRIVER = Path(__file__).with_name("native_driver.c")
# Keep diagnose reachable even when the backend prunes unreferenced functions.
ENTRY = (
    generate.SMOKE.replace("validate", "diagnose")
    .replace("diagnose(input)", "diagnose(input, 0)")
    .encode()
)


def _tool(path):
    expect(path.is_absolute() and path.is_file(), "paths")
    st = path.stat()
    return st.st_dev, st.st_ino, st.st_size, st.st_mtime_ns, st.st_ctime_ns


def _invoke(work, args, data=b""):
    result = subprocess.run(
        args,
        cwd=work,
        input=data,
        capture_output=True,
        timeout=60,
        env={
            "HOME": str(work),
            "TMPDIR": str(work),
            "LC_ALL": "C",
            "PATH": "/usr/bin:/bin",
        },
    )
    expect(result.returncode == 0 and not result.stderr, "native-execution")
    return result.stdout


@dataclass
class Session:
    work: Path
    report: dict
    binding: str
    tools: dict
    pins: dict

    def check(self):
        expect(
            all(_tool(path) == key for path, key in self.tools.items()), "tool-drift"
        )
        expect(
            self.report.get("binding") == self.binding
            and digest(encode({k: v for k, v in self.report.items() if k != "binding"}))
            == self.binding,
            "stale",
        )
        for path, pin in self.pins.items():
            expect(
                not path.is_symlink()
                and path.is_file()
                and digest(path.read_bytes()) == pin,
                "dependency-drift",
            )

    def run(self, documents):
        data = native_wire.request(documents)
        self.check()
        raw = _invoke(self.work, [self.work / "native"], data)
        self.check()
        return native_wire.response(raw, documents)


def prepare(schema, compiler, emitter, cc, work):
    """The caller owns a fresh private directory and supplies trusted tools."""
    expect(work.is_absolute() and work.is_dir() and not any(work.iterdir()), "paths")
    tools = {path: _tool(path) for path in (compiler, emitter, cc)}
    originals = [DRIVER, generate.EXACT, *(generate.HERE / n for n in generate.SUPPORT)]
    pins = {path: digest(path.read_bytes()) for path in originals}
    source, report = generate.compile_module(schema, compiler, work, diagnostics=True)
    app = work / "app"
    src = app / "src"
    expect(
        report["schema"] == digest(schema)
        and report["source"] == digest(source)
        and report["integer"] == pins[generate.EXACT]
        and all(
            report["support"][n] == pins[generate.HERE / n] for n in generate.SUPPORT
        ),
        "dependency-drift",
    )
    (src / "app.spx").write_bytes(ENTRY)
    (work / "native_driver.c").write_bytes(DRIVER.read_bytes())
    pins.update(
        {
            src / "app.spx": digest(ENTRY),
            src / "validator.spx": report["source"],
            src / "exact.spx": report["integer"],
            src / "tests.spx": digest((src / "tests.spx").read_bytes()),
            app / "semaprax.toml": digest((app / "semaprax.toml").read_bytes()),
            work / "native_driver.c": pins[DRIVER],
            **{src / name: pin for name, pin in report["support"].items()},
        }
    )
    session = Session(work, report, report["binding"], tools, pins)
    session.check()
    # emit_entry rechecks the final entry under with_authenticated_project.
    _invoke(work, [emitter])
    pins[work / "entry.c"] = digest((work / "entry.c").read_bytes())
    session.check()
    _invoke(
        work,
        [
            cc,
            "-std=c11",
            "-O1",
            '-DSPX_ENTRY_C="entry.c"',
            "native_driver.c",
            "-lm",
            "-o",
            "native",
        ],
    )
    pins[work / "native"] = digest((work / "native").read_bytes())
    # A launch failure or a driver that only returns success must never
    # produce a ready handle. Invalid JSON precedes every schema predicate.
    expect(session.run([b""]) == [[1, 0]], "native-control")
    return session
