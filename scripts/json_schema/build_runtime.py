"""Build the fixed checked schema runtime with explicitly supplied trusted tools."""

import argparse
import os
import tempfile
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))

import generate  # noqa: E402
from admission import expect  # noqa: E402
from native_session import _invoke, _tool  # noqa: E402

HERE = Path(__file__).resolve().parent
DRIVER = HERE / "native_driver.c"
RUNTIME = HERE / "runtime.spx"
ENTRY = b"""module schema.app;
use function @id("schema.runtime.diagnose") from schema.runtime as diagnose;

@id("schema.app.main")
fn main() -> i64
{
    let code = [0u8, 2u8];
    let data = [48u8];
    diagnose(array_as_slice(code), array_as_slice(data), 0)
}
"""
TESTS = b"""module schema.tests;
use function @id("schema.runtime.diagnose") from schema.runtime as diagnose;

@id("schema.tests.main")
fn main() -> i64
{
    let code = [0u8, 2u8];
    let data = [48u8];
    if diagnose(array_as_slice(code), array_as_slice(data), 0) == 0 { 0 } else { 1 }
}
"""


def project(work, compiler, entry=None):
    """Create and verify app/ in a caller-owned fresh absolute work directory."""
    work, compiler = Path(work), Path(compiler)
    expect(
        work.is_absolute() and work.is_dir() and not (work / "app").exists(), "paths"
    )
    _tool(compiler)
    app = work / "app"
    src = app / "src"
    src.mkdir(parents=True)
    manifest = generate.MANIFEST.replace(
        '"src/tests.spx", "src/validator.spx"', '"src/runtime.spx", "src/tests.spx"'
    )
    manifest = manifest.replace(
        '"src/exact.spx"',
        '"src/decimal_value.spx", "src/equality.spx", "src/exact.spx"',
    )
    manifest += 'std.data.json.utf8 = "^0.1.0"\n'
    (app / "semaprax.toml").write_text(manifest, encoding="utf-8")
    (src / "app.spx").write_bytes(ENTRY if entry is None else entry)
    (src / "tests.spx").write_bytes(TESTS)
    for path in (generate.EXACT, *(HERE / name for name in generate.SUPPORT), RUNTIME):
        (src / path.name).write_bytes(path.read_bytes())
    for args in (["fmt", app], ["fmt", app, "--check"], ["check", app], ["test", app]):
        _invoke(work, [compiler, *args])
    return app


def identities():
    paths = (RUNTIME, generate.EXACT, *(HERE / n for n in generate.SUPPORT), DRIVER)
    return {p.name: generate.digest(p.read_bytes()) for p in paths}


def build(compiler, emitter, cc, scratch, output):
    expect(
        all(p.is_absolute() for p in (compiler, emitter, cc, scratch, output)), "paths"
    )
    expect(
        scratch.is_dir() and not output.exists() and not output.is_symlink(), "paths"
    )
    tools = {p: _tool(p) for p in (compiler, emitter, cc)}
    sources = identities()
    identity = " ".join(sources.values())
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        app = project(work, compiler)

        def check():
            expect(
                identities() == sources
                and all(_tool(p) == k for p, k in tools.items()),
                "dependency-drift",
            )
            for name, pin in sources.items():
                if name != DRIVER.name:
                    expect(
                        generate.digest((app / "src" / name).read_bytes()) == pin,
                        "dependency-drift",
                    )

        check()
        _invoke(work, [emitter])
        (work / DRIVER.name).write_bytes(DRIVER.read_bytes())
        expect(
            generate.digest((work / DRIVER.name).read_bytes()) == sources[DRIVER.name],
            "dependency-drift",
        )
        # Link into a private directory on the output volume, then publish
        # only a working executable. link() refuses an existing destination.
        with tempfile.TemporaryDirectory(dir=output.parent) as stage:
            exe = Path(stage) / "engine"
            _invoke(
                work,
                [
                    cc,
                    "-std=c11",
                    "-O1",
                    "-DSPX_RUNTIME_PLAN",
                    '-DSPX_ENTRY_C="entry.c"',
                    '-DSPX_RUNTIME_IDENTITY="' + identity + '"',
                    DRIVER.name,
                    "-lm",
                    "-o",
                    str(exe),
                ],
            )
            expect(
                _invoke(work, [exe, "--identity"]) == (identity + "\n").encode(),
                "identity",
            )
            import native_wire

            docs = [b"0", b""]
            reply = _invoke(
                work, [exe], bytes([0, 2, 0, 2]) + native_wire.request(docs)
            )
            expect(native_wire.response(reply, docs) == [[0], [1, 0]], "native-control")
            check()
            pin = generate.digest(exe.read_bytes())
            os.link(exe, output)
            return pin


def main():
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("compiler", "emitter", "cc", "scratch", "output"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(build(**vars(args)))


if __name__ == "__main__":
    main()
