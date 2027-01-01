"""Separate native allocation probe, never used for timing. Unix and Clang."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
from verify import ROOT, SPX, execute, stage  # noqa: E402
from measure import sha  # noqa: E402


def main():
    with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as tmp:
        folder = Path(tmp).resolve()
        stage(folder)
        shutil.copyfile(ROOT / "measure.spx", folder / "src/app.spx")
        execute(SPX, "fmt", folder)
        compiler = folder / "clang"
        compiler.write_text('#!/bin/sh\nexec /usr/bin/clang -include "$0.h" "$@"\n')
        compiler.chmod(0o700)
        shutil.copyfile(ROOT / "allocations.h", folder / "clang.h")
        program = folder / "probe"
        subprocess.run(
            [SPX, "build", folder, "--target", "native", "-o", program],
            env={
                **os.environ,
                "CLANG": str(compiler),
                "PATH": str(folder) + os.pathsep + os.environ["PATH"],
            },
            timeout=120,
            stdout=subprocess.DEVNULL,
            check=True,
        )
        result = {
            "app_sha256": sha(folder / "src/app.spx"),
            "compiler_sha256": sha(SPX),
            "header_sha256": sha(ROOT / "allocations.h"),
            "product_sha256": sha(folder / "src/product.spx"),
            "probe_sha256": sha(program),
            "paths": {},
        }
        for name, base, turn in (
            ("dense", 0, 0),
            ("scalar_dense", 1, 0),
            ("transposed", 0, 1),
            ("scalar_transposed", 1, 1),
        ):
            run = subprocess.run(
                [program, str(base), str(turn)],
                capture_output=True,
                timeout=30,
                check=True,
            )
            expected = f"verified {str(bool(base)).lower()} {str(bool(turn)).lower()}\n".encode()
            if run.stdout != expected:
                raise ValueError(run.stdout[:120])
            calls, size = map(int, run.stderr.split())
            if calls < 10 or size < (102400 + 320 + 8 * 320) * 8:
                raise ValueError("allocator probe missed some vector allocations")
            result["paths"][name] = {"calls": calls, "requested_bytes": size}
        print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
