"""Build the released AiLang map index under the pinned macOS sandbox."""

import argparse
from pathlib import Path
import shutil
import sys
import subprocess
import tarfile
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import map_study as m  # noqa: E402

s, e, require = m.s, m.e, m.require
SIZES = (1000, 10000, 100000)
ROOT = e.HERE


def source(n, ext):
    require(n in SIZES and ext in ("aos", "spx"), "unsupported workload")
    text = (ROOT / f"scale.{ext}").read_text()
    require(text.count("100000") == 1, "workload placeholder")
    return text.replace("100000", str(n)).encode()


def reference(n):
    index = {str(200000 + i): i for i in range(n, 0, -1)}
    index["200001"] = 17
    return (
        len(index)
        if index.get("200001", -1) == 17 and index.get("200000", -5) == -5
        else -1
    )


LIMIT = (
    'Err#err1(code=RUN001 message="AiBC1 execution failed. phase=exec function=main '
    "pc=76 nodeId=unknown opcode=MAP_BUILDER_PUT_STRING_INT callTarget=unknown "
    "vmCode=AIVM011 vmMessage=VM memory pressure limit exceeded. "
    'detail=MAP_BUILDER growth failed." nodeId=vm)\n'
)


def browser_limit(command, folder):
    # Node prints the minified SDK launcher and temporary file URL on abort.
    # Preserve the digest of the complete diagnostic after path normalization.
    with tempfile.TemporaryFile(dir=folder) as log:
        proc = subprocess.run(
            command,
            cwd=folder,
            env=dict(
                HOME=str(folder), TMPDIR=str(folder), PATH="/usr/bin:/bin", LC_ALL="C"
            ),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=log,
            timeout=30,
        )
        log.seek(0)
        data = log.read(1048577)
        require(len(data) <= 1048576, "stderr limit")
    stderr = data.replace(folder.as_uri().encode(), b"file:///WORK").replace(
        bytes(folder), b"/WORK"
    )
    require(
        proc.returncode == 1
        and not proc.stdout
        and stderr.startswith(b"Aborted(OOM)\nfile:///WORK/aivm.mjs:1\n")
        and b"RuntimeError: Aborted(OOM)" in stderr,
        (proc.returncode, stderr[:100], stderr[-450:]),
    )
    return dict(
        exit=1,
        stdout="",
        diagnostic="Aborted(OOM)",
        normalizedStderr=s.digest(stderr),
        bytes=len(stderr),
    )


def sdk_case(args, sdk, folder, n, enc):
    folder.mkdir()
    raw = source(n, "aos")
    (folder / "app.aos").write_bytes(raw)
    shutil.copyfile(sdk / m.MAP, folder / "map.aos")
    prefix = e.sandbox(sdk, folder)
    build = e.observation(
        [*prefix, sdk / "ailang", "build", "app.aos", "--no-cache", "--out", "out"],
        folder,
        0,
        m.BUILD["stdout"],
    )[0]
    bytecode = folder / "out/app.aibc1"
    ops = m.map_opcodes(bytecode.read_bytes())
    require(ops == [82, 83, 84, 85, 87], "unexpected opcode set")
    artifact = e.file_info(bytecode)
    inputs = {
        "app.aibc1": bytecode,
        "invoke.mjs": ROOT / "invoke.mjs",
        "ai.wasm": sdk / e.PAYLOADS[4],
        "browser.wasm": sdk / e.PAYLOADS[5],
        "aivm.mjs": sdk / e.PAYLOADS[6],
    }
    for dst, src in inputs.items():
        shutil.copyfile(src, folder / dst)
    inputs["map.aos"] = sdk / m.MAP

    def verify():
        require(
            artifact == e.file_info(bytecode)
            and raw == (folder / "app.aos").read_bytes()
            and all(s.pin(folder / dst) == s.pin(src) for dst, src in inputs.items()),
            "AiLang input drift",
        )

    verify()
    node = [args.node, "--disable-warning=ExperimentalWarning", "invoke.mjs"]
    value = reference(n)
    runs = {}
    for mode, command in zip(
        m.MODES,
        (
            [sdk / "bin/aivm-runtime", "run", "app.aibc1"],
            [*node, "ai"],
            [*node, "browser"],
        ),
        strict=True,
    ):
        if n == 100000 and mode == "emscripten":
            runs[mode] = browser_limit([*prefix, *command], folder)
            verify()
            continue
        limited = n == 100000 and mode == "wasi"
        with bytecode.open("rb") as stream:
            runs[mode] = e.observation(
                [*prefix, *command],
                folder,
                3 if limited else value % 256,
                "" if limited else e.ai(value),
                err=LIMIT if limited else "",
                stdin=stream if mode == "wasi" else None,
            )[0]
        verify()
    return dict(
        source=s.costs(raw, enc),
        build=build,
        artifact=artifact,
        mapOpcodes=ops,
        runs=runs,
    )


def pins(args):
    tools = m.pins(args)
    tools["drivers"].update({p: s.pin(ROOT / p) for p in ("scale.aos", "scale_vm.py")})
    return tools


def capture(args):
    tools = pins(args)
    enc = {k: s.tiktoken.get_encoding(k) for k in s.ENCODINGS}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        base = Path(dest)
        with tarfile.open(args.archive) as ar:
            require(all(x.isfile() or x.isdir() for x in ar), "unexpected SDK entry")
            ar.extractall(base, filter="data")
        sdk = base / s.RELEASE

        def sdk_files():
            return {
                f: e.file_info(sdk / f)
                for f in (*e.PAYLOADS, m.MAP, "sdk-runtime.toml")
            }

        files = sdk_files()
        require(
            s.pin(sdk / m.MAP) == s.pin(args.upstream / "src" / m.MAP)
            and (sdk / "sdk-runtime.toml").read_bytes()
            == (args.upstream / "sdk-runtime.toml").read_bytes(),
            "SDK source drift",
        )
        library = s.costs((sdk / m.MAP).read_bytes(), enc)
        cases = {str(n): sdk_case(args, sdk, base / str(n), n, enc) for n in SIZES}
        require(files == sdk_files() and tools == pins(args), "tool drift")
    return dict(
        schema="semaprax.ailangcore-scale-vm.v1",
        tools=tools,
        sdk=files,
        library=library,
        cases=cases,
    )


def main(flags, run):
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for k in ("node", "scratch", *flags, "verify"):
        parser.add_argument("--" + k, type=Path, required=k != "verify")
    args = parser.parse_args()
    require(
        all(v is None or v.is_absolute() for v in vars(args).values()),
        "absolute paths required",
    )
    raw = s.encode(run(args)) + b"\n"
    require(len(raw) <= 65536, "report limit")
    if args.verify:
        require(args.verify.read_bytes() == raw, "replay mismatch")
    sys.stdout.buffer.write(raw)


if __name__ == "__main__":
    main(("archive", "upstream"), capture)
