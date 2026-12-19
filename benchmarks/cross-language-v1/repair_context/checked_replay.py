"""Verify the checked write routine on Linux and on the executable x86 model."""

import argparse
from pathlib import Path
import subprocess
import tempfile

from checked_kernel import verify
from common import compiler_argv, compiler_identity, dumps, file_sha256, run, run_ok, sha256
from exprc_pair import CASES
from model_guest import replay
from x86_grammar import SOURCE, encode, verify as verify_fragment
from x86_image import link_checked
from x86_replay import reference, require


def execute(args, root):
    reference()
    argv = compiler_argv(args.semaprax)
    translator = root / "translator"
    run_ok(
        [*argv, "build", str(SOURCE), "--target", "native", "-o", str(translator)], root, timeout=60
    )
    pairs = []
    for name, source, value in CASES:
        (root / "input.post").write_bytes(source)
        result = run([str(translator), "input.post"], root, timeout=5, max_stdout=512)
        require(verify_fragment(source, result), "invalid input")
        image = link_checked(bytes.fromhex(result.stdout.decode("ascii")))
        require(image == link_checked(encode(source)), "wrong arithmetic payload")
        pairs.append((source, image))
    workspace = root / "kernel"
    workspace.mkdir()
    modules = {}
    for unit in ("Model", "X86", "Linux", "Stack", "Memory", "Refine", "Checked"):
        # The workflow has just checked the sources, one at a time, in a clean checkout.
        compiled = SOURCE.parent / f"{unit}.olean"
        (workspace / compiled.name).symlink_to(compiled)
        modules[unit] = file_sha256(SOURCE.parent / f"{unit}.lean")
    proof = verify(args.lean.resolve(strict=True), workspace, pairs)
    rows = []
    for (name, original, value), (source, image) in zip(CASES, pairs, strict=True):
        require(original == source, "case drift")
        executable = root / name
        with executable.open("xb") as f:
            f.write(image)
        executable.chmod(0o500)
        require(executable.read_bytes() == image, "publication drift")
        expected = value.to_bytes(8, "little", signed=True)
        result = run([str(executable)], root, timeout=5, max_stdout=8)
        require(
            (result.status, result.stdout, result.stderr) == (0, expected, b""), "write success"
        )
        with open("/dev/full", "wb", buffering=0) as full:
            fail = subprocess.run(
                [str(executable)],
                cwd=root,
                stdin=subprocess.DEVNULL,
                stdout=full,
                stderr=subprocess.PIPE,
                timeout=5,
                env={},
            )
        require((fail.returncode, fail.stderr) == (1, b""), "write failure was masked")
        guest = replay(args.runner, image, sha256(image), expected, root)
        rows.append(
            dict(
                name=name,
                value=value,
                source=sha256(source),
                size=len(image),
                output=result.stdout.hex(),
                status=result.status,
                full_status=fail.returncode,
                guest=guest,
            )
        )
    return dict(
        schema="semaprax.checked-write.v1",
        compiler=compiler_identity(argv, root, 30),
        source=file_sha256(SOURCE),
        modules=modules,
        kernel=proof,
        cases=rows,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for argument in ("--lean", "--semaprax", "--runner"):
        parser.add_argument(argument, type=Path, required=True)
    with tempfile.TemporaryDirectory() as work:
        print(dumps(execute(parser.parse_args(), Path(work))).decode(), end="")
