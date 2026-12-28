"""Write all stored receipts again for one compiler, in the order they pin each other.

Every receipt names the digest of the compiler it was made with, so another
compiler needs new receipts even when it emits the same modules. A refused step
stops the run and leaves the receipts after it as they were.
"""

import argparse
import hashlib
from pathlib import Path
import re
import subprocess
import sys

HERE = Path(__file__).resolve().parent
CODEC, TOTAL = HERE / "codec", HERE / "total"
RECURSIVE = "countdown firstfault mutual shortcircuit".split()


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "node", "lean", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    base = ["--compiler", args.compiler, "--lean", args.lean, "--scratch", args.scratch]
    node = ["--node", args.node]

    def step(script, output, *options, pin=None):
        result = subprocess.run(
            [sys.executable, "-B", script, *base, *options], stdout=subprocess.PIPE
        )
        if result.returncode or not result.stdout:
            sys.exit(f"refused: {script.relative_to(HERE)}")
        digest = hashlib.sha256(result.stdout).hexdigest()
        if pin:
            path, name = pin
            text, count = re.subn(
                rf'^{name} = "[0-9a-f]{{64}}"$',
                f'{name} = "{digest}"',
                path.read_text(),
                flags=re.M,
            )
            if count != 1:
                sys.exit(f"refused: no single {name} in {path.name}")
            path.write_text(text)
        output.write_bytes(result.stdout)
        print(digest, output.relative_to(HERE), flush=True)

    replay = CODEC / "codec_replay.py"
    step(HERE / "replay.py", HERE / "receipt.json", *node, pin=(replay, "V4"))
    check = TOTAL / "check_total.py"
    step(replay, CODEC / "receipt.json", pin=(check, "CODEC"))
    step(check, TOTAL / "receipt.json")
    for name in RECURSIVE:
        folder = CODEC / "recursive"
        source = folder / f"{name}.spx"
        if not source.is_file():
            source = HERE / "cases" / f"{name}.spx"
        options = ["--source", source, "--finite"]
        step(CODEC / "verify.py", folder / f"{name}.json", *node, *options)


if __name__ == "__main__":
    main()
