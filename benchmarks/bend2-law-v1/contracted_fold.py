"""Compare two trusted emitters and probe their contracted scalar loop offline."""

import argparse
from pathlib import Path
import subprocess
import sys

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))
from parallel_fold import flags, identity, require


def capture(args):
    root, old, new = (
        path.resolve(strict=True) for path in (args.scratch, args.before, args.after)
    )
    require(root.is_dir() and not any(root.iterdir()), "fresh work directory required")
    source = (HERE.parents[1] / "scripts/graph_review/contracted-fold.spx").read_text()
    alternate = source.replace("seed >= 0 && seed < 4294967296", "seed != 42").replace(
        "result >= 0 && result < 4294967296", "seed != 1 && result < 4294967296"
    )
    require("seed != 42" in alternate and "seed != 1" in alternate, "fixture drift")

    def run(*argv):
        proc = subprocess.run(
            argv, cwd=root, stdin=subprocess.DEVNULL, capture_output=True, timeout=60
        )
        require(proc.returncode == 0, f"{argv[0]} failed: {proc.stderr[:700]!r}")
        return proc.stdout

    for name, text in (("normal", source), ("probe", alternate)):
        src = root / (name + ".spx")
        src.write_text(text)
        before = run(old, src.name)
        unit = run(new, src.name)
        prefix, added = unit.split(b"    /* checked affine countdown */\n")
        _, suffix = added.split(b"    }\n", 1)
        require(prefix + suffix == before, "change outside shortcut")
        path = root / (name + ".c")
        path.write_bytes(unit)
        print(name, identity(path))
        if name == "normal":
            run("clang", *flags(0)[:-3], path.name, "-o", "normal")
            require(run(root / "normal") == b"2552465940\n", "wrong answer")
        else:
            guard, body = added.split(b") {\n", 1)
            require(
                guard.startswith(b"    if (spx_ctx->trace == NULL"), "missing guard"
            )
            (root / "instrumented.c").write_bytes(
                prefix + guard + b") {\n        ++hits;\n" + body
            )
            (root / "check.c").write_bytes((HERE / "contracted_fold.c").read_bytes())
            run("clang", *flags(0)[:-3], "check.c", "-o", "check")
            require(run(root / "check") == b"", "unexpected probe output")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("before", "after", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    capture(parser.parse_args())
