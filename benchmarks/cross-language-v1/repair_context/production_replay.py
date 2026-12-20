"""Generate one checked source inventory and compare released executable backends."""

from pathlib import Path
import sys
import shutil
import tempfile

from common import REPO_ROOT, dumps, file_sha256, run_ok, compiler_identity
from exprc_pair import CASES
from postfix_oracle import validate
import production_wasm
import production_native


def sources_for(spx, root):
    compiler = REPO_ROOT / "proofs/postfix/compiler.spx"
    translator = root / "translator"
    run_ok(
        [str(spx), "build", str(compiler), "--target", "native", "-o", str(translator)],
        root,
        timeout=60,
    )
    sources = []
    for _, source, _ in CASES:
        (root / "input.post").write_bytes(source)
        module = run_ok([str(translator), "input.post"], root, timeout=10)
        validate(source, module)
        sources.append(module)
    return sources


def verify(spx, lean, root):
    sources = sources_for(spx, root)
    clang = Path(shutil.which("clang")).resolve(strict=True)
    (root / "wasm").mkdir()
    result = {
        "schema": "semaprax.production-replay.v1",
        "compiler": compiler_identity([str(spx)], root, 30),
        "clang": {
            "version": run_ok([str(clang), "--version"], root, timeout=10).decode().splitlines()[0],
            "executable": file_sha256(clang),
        },
        "translator_source": file_sha256(REPO_ROOT / "proofs/postfix/compiler.spx"),
        "wasm": production_wasm.verify(spx, lean, sources, root / "wasm"),
    }
    result["native"] = production_native.verify(spx, lean, sources, root)
    return result


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as work:
        print(dumps(verify(Path(sys.argv[1]), Path(sys.argv[2]), Path(work))).decode(), end="")
