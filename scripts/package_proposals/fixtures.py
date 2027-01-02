"""Private, offline consumer fixtures for package proposals."""

import hashlib
import json
from pathlib import Path
import struct


def _with_dependency(raw: bytes) -> bytes:
    """Bind a dependency to a CLI subject using the Subject-v3 wire format.

    This fixture requires a range-only edge. Project subjects pin an exact leaf. Catalog creation
    replays these envelopes through the compiler before either consumer uses them.
    """
    envelope = json.loads(raw)
    schema = envelope["schema"]
    if schema != "semaprax.offline-semantic-package-subject.v3":
        raise ValueError("unexpected subject schema")
    text = raw.decode("utf-8")
    marker = ',"dependencies":[],"capabilities":['
    if text.count(marker) != 1:
        raise ValueError("unexpected subject dependencies")
    text = text.replace(
        marker,
        ',"dependencies":[{"package":"vendor.base","range":"^1.0.0"}],"capabilities":[',
        1,
    )
    payload = text[text.index(',"payload":') + len(',"payload":') : -1].encode()
    digest = hashlib.sha256(
        schema.encode() + b"\0" + struct.pack("<Q", len(payload)) + payload
    ).hexdigest()
    return (
        f'{{"schema":"{schema}","digest":"sha256:{digest}","bytes":{len(payload)},"payload":'.encode()
        + payload
        + b"}"
    )


def setup(run, base: Path) -> dict:
    """Create independent locked direct and diamond consumers and a new catalog.

    ``run`` invokes the compiler, returns stdout bytes, and raises ValueError on
    refusal. The caller supplies an empty private directory and trusted time.
    """
    base = Path(base).resolve()
    subjects = base / "subjects"
    subjects.mkdir()
    consumers = base / "consumers"
    consumers.mkdir()

    def subject(name, version, body, dependent=False):
        source = subjects / f"{name}-{version}.spx"
        source.write_text(
            f'module {name};\n@id("{name}.value") fn value() -> i64 {{ {body} }}\n@id("{name}.main") fn main() -> i64 {{ 0 }}\n'
        )
        run("fmt", source)
        raw = run("package", "subject", source, "--version", version)
        if dependent:
            raw = _with_dependency(raw)
        path = subjects / f"{name}-{version}.json"
        path.write_bytes(raw)
        return path

    old = subject("vendor.base", "1.0.0", "42")
    new = subject("vendor.base", "1.1.0", "43")
    left = subject("vendor.left", "1.0.0", "1", True)
    right = subject("vendor.right", "1.0.0", "2", True)

    def catalog(path, *entries):
        report = json.loads(
            run(
                "package",
                "catalog",
                "--out",
                path,
                "--issued",
                "1000",
                "--expires",
                "2000",
                *entries,
            )
        )
        return report["pin"]

    old_catalog = base / "old-catalog"
    old_pin = catalog(old_catalog, old, left, right)
    new_pin = catalog(base / "catalog", new, left, right)

    def project(name, root):
        draft = base / (name + "-source")
        (draft / "src").mkdir(parents=True)
        (draft / "semaprax.toml").write_text(f"""schema = "semaprax.manifest.v1"

[package]
name = "consumer"
version = "0.1.0"

[modules]
entry = "consumer.app"
sources = ["src/app.spx", "src/tests.spx"]
tests = ["consumer.tests"]

[exports]
web = ["consumer.main"]

[dependencies]
{root} = "^1.0.0"
""")
        (draft / "src/app.spx").write_text("""module consumer.app;
use function @id("vendor.base.value") from vendor.base as value;
@id("consumer.main") fn main() -> i64 { value() }
""")
        (draft / "src/tests.spx").write_text("""module consumer.tests;
use function @id("consumer.main") from consumer.app as answer;
@id("consumer.tests.test_value") fn test_value() -> i64 { if answer() >= 42 { 0 } else { 1 } }
@id("consumer.tests.main") fn main() -> i64 { test_value() }
""")
        run("fmt", draft / "src/app.spx")
        run("fmt", draft / "src/tests.spx")
        out = consumers / name
        run(
            "package",
            "install",
            draft,
            f"{root}@1.0.0",
            "--out",
            out,
            "--directory",
            old_catalog,
            "--pin",
            old_pin,
            "--at",
            "1500",
        )
        return out

    project("direct", "vendor.base")
    first = project("single", "vendor.left")
    diamond = consumers / "diamond"
    args = (
        "package",
        "update",
        first,
        "vendor.right@1.0.0",
        "--out",
        diamond,
        "--directory",
        old_catalog,
        "--pin",
        old_pin,
        "--at",
        "1500",
    )
    review = json.loads(run(*args))
    run(*args, "--approve", review["review"])
    first.rename(base / "single")
    return {"package": "vendor.base", "version": "1.1.0", "pin": new_pin}
