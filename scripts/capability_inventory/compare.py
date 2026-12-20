"""Observe exact-token inventory alongside the frozen v1 manifest."""

import argparse
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]
sys.path.insert(0, str(HERE))
import inventory  # noqa: E402
import review  # noqa: E402


def fixture(permits, effects, body):
    return (
        "module audit;\npermit { "
        + ", ".join(permits)
        + ' }\n@id("app.main") fn main() -> i64 uses { '
        + ", ".join(effects)
        + " } { "
        + body
        + " }\n"
    ).encode()


def run(compiler, scratch, tokens=False):
    inventory.require(
        scratch.is_absolute() and scratch.is_dir(), "absolute scratch required"
    )
    binary = inventory.regression.file_digest(compiler)
    counter = None
    pins = []
    if tokens:
        sys.path.insert(0, str(ROOT / "benchmarks/cross-language-v1/repair_context"))
        from common import PINNED_TOKENIZERS, TokenCounter

        counter = TokenCounter()
        pins = [counter.identity(name) for name in PINNED_TOKENIZERS]
        inventory.require(
            all(x["package_version"] == "0.12.0" for x in pins), "tokenizer pin"
        )

    def cost(data):
        result = dict(bytes=len(data), sha256=review.digest(data))
        if counter:
            result.update(
                {name: counter.count(data, name) for name in PINNED_TOKENIZERS}
            )
        return result

    body = 'let name = "fixture"; let path = string_as_str(name); let contents = file_read_text(path); string_len(contents)'
    cases = [
        ("fs_builtin", ["fs.read"], body, False),
        ("filesystem", ["filesystem.read"], "0", True),
        ("both", ["filesystem.read", "fs.read"], "0", False),
        ("unknown", ["audit.write"], "0", False),
    ]
    observations = []
    with tempfile.TemporaryDirectory(prefix="cap-compare-", dir=scratch) as name:
        work = Path(name)
        for label, caps, body, allowed in cases:
            source = fixture(caps, caps, body)
            path = work / "fixture.spx"
            path.write_bytes(source)
            wire = inventory.generate(compiler, path, work)
            doc = json.loads(wire)
            inventory.require(
                doc["module_permits"] == sorted(caps), "exact permit mismatch"
            )
            with (
                tempfile.TemporaryFile(dir=work) as out,
                tempfile.TemporaryFile(dir=work) as err,
            ):
                proc = subprocess.run(
                    [compiler, "capability-manifest", "fixture.spx"],
                    cwd=work,
                    env={"LC_ALL": "C"},
                    stdin=subprocess.DEVNULL,
                    stdout=out,
                    stderr=err,
                    timeout=60,
                )
                out.seek(0)
                err.seek(0)
                stdout, stderr = out.read(review.MAX_REPORT + 1), err.read(65537)
            inventory.require(
                len(stdout) <= review.MAX_REPORT and len(stderr) <= 65536,
                "v1 output limit",
            )
            if allowed:
                manifest = json.loads(stdout)
                inventory.require(
                    proc.returncode == 0
                    and not stderr
                    and manifest["schema"] == "semaprax.capability-manifest.v1"
                    and manifest["payload"]["module_permits"] == ["filesystem.read"]
                    and manifest["payload"]["ambient_authority"]["filesystem"]
                    == "declared",
                    "v1 expected exact filesystem projection",
                )
            else:
                inventory.require(
                    proc.returncode == 1 and not stdout and b"SPX-K202" in stderr,
                    "v1 expected vocabulary refusal",
                )
            inventory.require(
                path.read_bytes() == source
                and inventory.regression.file_digest(compiler) == binary,
                "input drift",
            )
            observations.append(
                dict(
                    case=label,
                    capabilities=caps,
                    source=cost(source),
                    exact_inventory=cost(wire),
                    v1=dict(
                        exit=proc.returncode, stdout=cost(stdout), stderr=cost(stderr)
                    ),
                )
            )
    return dict(
        schema="semaprax.capability-vocabulary-comparison.v1",
        authority="none",
        compiler=binary,
        tokenizers=pins,
        cases=observations,
        nonclaims=["no_aliasing", "no_host_io", "no_grant", "not_equivalent_tasks"],
    )


def main():
    p = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    p.add_argument("--compiler", type=Path, required=True)
    p.add_argument("--scratch", type=Path, required=True)
    p.add_argument("--tokens", action="store_true")
    a = p.parse_args()
    try:
        sys.stdout.buffer.write(review.encode(run(a.compiler, a.scratch, a.tokens)))
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as error:
        print(f"capability comparison refused: {error}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
