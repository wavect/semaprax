"""Compare complete portable batches and per-path previews on the same inputs."""

import argparse
from pathlib import Path
import tempfile
from common import (
    PINNED_TOKENIZERS,
    TokenCounter,
    compiler_argv,
    compiler_identity,
    dumps,
    run,
    run_ok,
    sha256,
    strict_json,
)
from batch_replay import replay, require
from edits_cost import verify

ROOTS = ("p", "worktrees/review-of-this-change/longer-checkout/demo")


def fixture(n):
    names = [f"src/m{i:02}.spx" for i in range(n)]
    listing = ", ".join(f'"{p}"' for p in names)
    manifest = f"""schema = "semaprax.project.v1"
name = "demo"
entry = "demo.m00"
sources = [{listing}]
web_exports = ["demo.add"]
tests = ["demo.m01"]
""".encode()
    files = []
    for i in range(n):
        name = "main" if i < 2 else f"f{i}"
        extra = '@id("demo.add")\nfn add(x: i64) -> i64 { x + 1 }\n' if i == 0 else ""
        files.append(
            f'module demo.m{i:02};\n{extra}// Example λ {i}\n@id("demo.f{i}")\nfn {name}() -> i64 {{ {i} }}\n'.encode()
        )
    return names, manifest, files


def measure(compiler, root):
    counter = TokenCounter()

    def metrics(data):
        return dict(
            bytes=len(data),
            sha256=sha256(data),
            **{enc: counter.count(data, enc) for enc in PINNED_TOKENIZERS},
        )

    root = root.resolve()
    observations = []
    for n in (2, 8, 16):
        names, manifest, files = fixture(n)
        canonical = None
        for relative in ROOTS:
            base = root / relative
            (base / "src").mkdir(parents=True, exist_ok=True)
            (base / "semaprax.toml").write_bytes(manifest)
            paths = [base / name for name in names]
            for path, data in zip(paths, files, strict=True):
                path.write_bytes(data)
            run_ok([*compiler, "fmt", relative], root, timeout=30)
            inputs = [p.read_bytes() for p in paths]
            require(canonical is None or canonical == inputs, "canonical root dependence")
            canonical = inputs
            run_ok([*compiler, "fmt", relative, "--check"], root, timeout=30)
            for dense in (False, True):
                drift = [
                    src.replace(b"module demo", b"module  demo") if dense or i == 0 else src
                    for i, src in enumerate(inputs)
                ]
                changed = [i for i in range(n) if inputs[i] != drift[i]]
                require(len(changed) == (n if dense else 1), "fixture drift")
                for path, data in zip(paths, drift, strict=True):
                    path.write_bytes(data)

                def capture(mode):
                    argv = [*compiler, "fmt", relative, "--check", mode]
                    first = run(argv, root, timeout=30)
                    require(first.status == 1 and not first.stderr, "expected clean drift report")
                    require(first == run(argv, root, timeout=30), "unstable reply")
                    require(
                        (base / "semaprax.toml").read_bytes() == manifest
                        and [p.read_bytes() for p in paths] == drift,
                        "input modified",
                    )
                    return first.stdout

                old = capture("--edits")
                doc = strict_json(old, "per-file preview")
                require(
                    doc["schema"] == "semaprax.fmt-edits.v1" and doc["checked"] == n, "legacy shape"
                )
                for i, row in zip(changed, doc["changes"], strict=True):
                    require(row["path"] == str(paths[i]), "path")
                    verify(drift[i], inputs[i], row)
                batch = capture("--batch")
                require(replay(manifest, drift, batch) == inputs, "canonical mismatch")
                observations.append(
                    dict(
                        files=n,
                        dense=dense,
                        root=relative,
                        edits=metrics(old),
                        batch=metrics(batch),
                    )
                )
        for left, right in zip(observations[-4:-2], observations[-2:], strict=True):
            require(
                left["batch"] == right["batch"] and left["edits"] != right["edits"], "root control"
            )
    return dict(tool=compiler_identity(compiler, root, 15), observations=observations)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=Path, required=True)
    parser.add_argument(
        "--scratch",
        type=Path,
        help="new private directory to retain fixtures at a reproducible absolute path",
    )
    args = parser.parse_args()
    compiler = compiler_argv(args.semaprax)
    if args.scratch is None:
        with tempfile.TemporaryDirectory() as work:
            result = measure(compiler, Path(work))
    else:
        args.scratch.mkdir(mode=0o700)
        result = measure(compiler, args.scratch)
    print(dumps(result).decode(), end="")
