"""Check Web and mobile projections and an optional Rust selection against one proof."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import review  # noqa: E402
import regression  # noqa: E402
import verify_contracts  # noqa: E402
from regression import require  # noqa: E402

MANIFEST = "semaprax.scalar-exports.json"
WEB = (
    "app.wasm",
    "index.html",
    "package.json",
    "semaprax.bindings.d.ts",
    "semaprax.bindings.js",
    "semaprax.js",
    MANIFEST,
)
MOBILE = (
    "Semaprax.kt",
    "Semaprax.swift",
    "consumer-rules.pro",
    "jni.c",
    "semaprax.c",
    "semaprax.h",
)


def inventory(directory, names):
    # Never follow paths from a supplied manifest. Reject extra entries
    # without collecting an unbounded directory listing.
    require(directory.is_dir() and not directory.is_symlink(), "invalid directory")
    for path in directory.iterdir():
        require(path.name in names and not path.is_symlink(), "unexpected artifact")
    return {
        name: review.digest(review.read(directory / name, review.MAX_GRAPH))
        for name in names
    }


def agreement(proof, description, manifest, web, root):
    identity = proof["input"]
    require(
        proof["status"] == "proved"
        and proof["uniqueness"] == dict(id=root, status="unique", witness=None),
        "require a proved module and unique export",
    )
    require(
        description["schema"] == "semaprax.mobile-description.v1"
        and description["source"] == identity["source"]
        and description["revision"] == identity["revision"]
        and description["wasm"] == web["app.wasm"],
        "different source, revision or Wasm",
    )
    (function,) = description["functions"]
    require(
        function["stable_id"] == root
        and function["result"] in ("bool", "i64")
        and all(t in ("bool", "i64") for t in function["parameters"]),
        "wrong mobile export",
    )
    abi = dict(function, wasm_export="spx_scalar_" + root.encode().hex())
    require(
        manifest
        == dict(
            schema="semaprax.web.v4",
            module=description["module"],
            graph_revision=identity["revision"],
            capabilities=[],
            scalar_abi=dict(schema="semaprax.wasm-scalar.v1", functions=[abi]),
            artifacts=[
                dict(path=name, sha256=web[name].removeprefix("sha256:"))
                for name in WEB
                if name != MANIFEST
            ],
        ),
        "Web projection mismatch",
    )


def check(args, work):
    rust = args.rust_source is not None

    def tools():
        pins = dict(
            checker=regression.file_digest(Path(__file__).resolve()),
            compiler=regression.file_digest(args.compiler),
            generator=regression.file_digest(args.generator),
        )

        if rust:
            pins["inline"] = regression.file_digest(args.inline)
            pins["builder"] = regression.file_digest(args.builder)
        return pins

    pins = tools()
    if rust:
        source = verify_contracts._read_module(args.source)
        host = review.digest(
            review.read(args.rust_source, verify_contracts.MAX_RUST_HOST)
        )
        # One SDK admission and one module proof. Check the selection before
        # asking either of the other generators to do any work.
        proof = verify_contracts.generate_inline(
            args.compiler,
            args.rust_source,
            args.inline,
            args.builder,
            module=args.source,
            expected_export=args.export,
            unique_result=args.export,
        )
        require(
            proof["input"]["selected_export"] == args.export
            and proof["input"]["rust_source"] == host
            and proof["input"]["source"] == review.digest(source)
            and all(proof["tools"][key] == pins[key] for key in ("inline", "builder")),
            "Rust selection or input drift",
        )
    else:
        source = review.read(args.source, review.MAX_SOURCE)
    local = work / "module.spx"
    local.write_bytes(source)
    web = inventory(args.web, WEB)
    mobile = inventory(args.mobile, MOBILE)
    code, raw = regression.run(
        work, [args.generator, "describe", local, args.mobile, args.export]
    )
    require(code == 0, "mobile generation or byte comparison failed")
    description = review.decode(raw)
    # An edited manifest can agree with edited JS. Require a clean rebuild
    # in a private directory even if all supplied digests agree.
    rebuilt = work / "web"
    code, _ = regression.run(
        work,
        [
            args.compiler,
            "build",
            local,
            "--target",
            "web",
            "--export",
            args.export,
            "-o",
            rebuilt,
        ],
    )
    require(code == 0 and inventory(rebuilt, WEB) == web, "Web rebuild mismatch")
    manifest = review.decode(review.read(rebuilt / MANIFEST, review.MAX_REPORT))
    if rust:
        require(
            source == verify_contracts._read_module(args.source)
            and host
            == review.digest(
                review.read(args.rust_source, verify_contracts.MAX_RUST_HOST)
            ),
            "Rust input drift",
        )
    else:
        proof = verify_contracts.generate(
            args.compiler, local, unique_result=args.export
        )
    agreement(proof, description, manifest, web, args.export)
    require(
        proof["input"]["compiler"] == pins["compiler"]
        and proof["input"]["source"] == review.digest(source)
        and source == review.read(local, review.MAX_SOURCE)
        and (rust or source == review.read(args.source, review.MAX_SOURCE))
        and inventory(args.web, WEB) == web
        and inventory(args.mobile, MOBILE) == mobile
        and tools() == pins,
        "input or tool drift",
    )
    return dict(
        schema="semaprax.checked-exports.v2" if rust else "semaprax.checked-exports.v1",
        authority="none",
        scope="source_proof_and_generated_files_and_rust_selection"
        if rust
        else "source_proof_and_generated_files",
        proof=proof,
        tools=pins,
        description=description,
        web=web,
        mobile=mobile,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in (
        "compiler",
        "generator",
        "source",
        "web",
        "mobile",
        "scratch",
        "verify",
    ):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    for flag in ("rust-source", "inline", "builder"):
        parser.add_argument("--" + flag, type=Path, action="append")
    parser.add_argument("--export", required=True)
    parser.add_argument("--verdict", action="store_true")
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "private absolute scratch required",
        )
        options = (args.rust_source, args.inline, args.builder)
        if any(options):
            require(
                all(value and len(value) == 1 for value in options),
                "Rust options require --rust-source, --inline and --builder exactly once",
            )
            args.rust_source, args.inline, args.builder = (
                value[0] for value in options
            )
        require(not args.verdict or args.verify, "verdict requires full receipt")
        require(0 < len(args.export.encode()) <= 512, "invalid export ID")
        args.mobile = args.mobile.absolute()
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        tempfile.tempdir = str(args.scratch)
        with tempfile.TemporaryDirectory(dir=args.scratch) as root:
            result = check(args, Path(root))
        wire = review.encode(result)
        require(len(wire) <= review.MAX_REPORT, "receipt too large")
        if prior is not None:
            require(
                prior == wire == review.read(args.verify, review.MAX_REPORT),
                "stale receipt",
            )
        if args.verdict:
            wire = review.encode(
                dict(
                    schema="semaprax.checked-exports-verdict.v2"
                    if args.rust_source
                    else "semaprax.checked-exports-verdict.v1",
                    authority="none",
                    scope=result["scope"],
                    export=args.export,
                    proof="proved",
                    uniqueness="unique",
                    full=review.digest(wire),
                )
            )
            require(len(wire) <= 512, "verdict too large")
        sys.stdout.buffer.write(wire)
        return 0
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        ImportError,
        RecursionError,
        subprocess.SubprocessError,
    ) as error:
        print(f"Export verification refused. {error}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
