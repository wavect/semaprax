"""Generate three Linux fixtures, inspect their metadata and never run them."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

from inspect_elf_isa import LEVELS, inspect, read_regular


def probe(path):
    status, wanted = inspect(read_regular(path), LEVELS[1])
    response = subprocess.run(
        [
            sys.executable,
            str(Path(__file__).with_name("inspect_elf_isa.py")),
            str(path),
            "--deployment",
            LEVELS[1],
        ],
        capture_output=True,
        timeout=15,
    )
    if response.returncode != status or response.stderr or json.loads(response.stdout) != wanted:
        raise RuntimeError("unexpected inspector status or fields")
    if status == 2 or wanted["runtime_compatibility"] != "unknown":
        raise RuntimeError(f"unreadable Linux fixture {wanted}")
    return wanted


def trial(compiler):
    with tempfile.TemporaryDirectory() as tmp:
        root = Path(tmp)
        source = root / "sample.spx"
        source.write_text('module sample;\n@id("app.main")\nfn main() -> i64 { 42 }\n')
        native = root / "sample"
        subprocess.run(
            [
                str(compiler),
                "build",
                str(source),
                "--target",
                "native",
                "-o",
                str(native),
                "--json",
            ],
            check=True,
            stdout=subprocess.PIPE,
            timeout=60,
        )
        results = {"semaprax": probe(native)}
        for level, decision in [(LEVELS[1], "within_declared_level"), (LEVELS[2], "exceeds_level")]:
            artifact = root / level
            subprocess.run(
                ["cc", "-x", "c", "-", f"-Wl,-z,{level}", "-o", str(artifact)],
                input=b"int main(void) {return 0;}\n",
                check=True,
                timeout=30,
            )
            doc = probe(artifact)
            if (doc["decision"], doc["needed"]) != (decision, level):
                raise RuntimeError(f"linker did not supply expected ISA declaration {doc}")
            results[level] = doc
        print("ELF_TRACE", json.dumps(results, sort_keys=True))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--semaprax", type=Path, required=True)
    trial(parser.parse_args().semaprax.resolve(strict=True))
