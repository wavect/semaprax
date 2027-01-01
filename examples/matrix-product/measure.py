"""One native build, four verified paths. Process times include setup and checks."""

from pathlib import Path
import hashlib
import json
import os
import platform
import shutil
import statistics
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
from verify import ROOT, SPX, execute, stage  # noqa: E402


def sha(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def measure(program, baseline, transpose):
    start = time.monotonic_ns()
    text = execute(program, str(int(baseline)), str(int(transpose)))
    elapsed = (time.monotonic_ns() - start) / 1e6
    expected = f"verified {str(baseline).lower()} {str(transpose).lower()}\n".encode()
    if text != expected:
        raise ValueError((text, expected))
    return round(elapsed, 3)


def main():
    with tempfile.TemporaryDirectory(dir=os.environ["TMPDIR"]) as tmp:
        folder = Path(tmp)
        stage(folder)
        shutil.copyfile(ROOT / "measure.spx", folder / "src/app.spx")
        execute(SPX, "fmt", folder)
        program = folder / "native"
        execute(SPX, "build", folder, "--target", "native", "-o", program)
        result = {
            "platform": platform.platform(),
            "compiler_sha256": sha(SPX),
            "source_sha256": {
                file: sha(folder / file)
                for file in ("src/app.spx", "src/product.spx", "semaprax.toml")
            },
            "executable_sha256": sha(program),
            "samples_ms": {},
        }
        modes = [
            ("dense", False, False),
            ("scalar_dense", True, False),
            ("transposed", False, True),
            ("scalar_transposed", True, True),
        ]
        samples = result["samples_ms"]
        for name, base, turn in modes:
            measure(program, base, turn)
            samples[name] = []
        for n in range(3):
            for name, base, turn in modes if n % 2 == 0 else reversed(modes):
                samples[name].append(measure(program, base, turn))
        result["median_ms"] = {
            name: statistics.median(times) for name, times in samples.items()
        }
        print(json.dumps(result, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
