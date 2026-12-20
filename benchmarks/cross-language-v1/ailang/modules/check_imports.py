"""Confirm both AILANG inputs resolve the provider outside the editor."""

import argparse
import json
from pathlib import Path
import subprocess
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure


def run(ailang, scratch):
    m = measure.m
    measure.r.resident.regular(ailang)
    measure.require(scratch.is_absolute() and scratch.is_dir(), "scratch")
    reference = m.LADDER / "local.json"
    files = {
        "ailang": ailang,
        "reference": reference,
        "driver": Path(__file__).resolve(),
        "fixtures": Path(measure.__file__),
    }
    pins = {k: m.ladder.file_sha(v) for k, v in files.items()}
    measure.require(
        pins["ailang"] == json.loads(reference.read_bytes())["tools"]["ailang"],
        "release drift",
    )
    rows = []
    for provider, consumer in measure.fixtures("ailang"):
        for present in (True, False):
            with measure.e.directory(scratch) as root:
                work = Path(root)
                if present:
                    (work / "helper.ail").write_bytes(provider)
                (work / "probe.ail").write_bytes(consumer)
                check = subprocess.run(
                    [str(ailang), "check", "probe.ail"],
                    cwd=work,
                    env={
                        "HOME": root,
                        "TMPDIR": root,
                        "GOMAXPROCS": "1",
                        "LC_ALL": "C",
                    },
                    stdin=subprocess.DEVNULL,
                    capture_output=True,
                    timeout=30,
                )
                output = check.stdout + check.stderr
                measure.require(
                    check.returncode == 0
                    if present
                    else check.returncode > 0 and b"helper" in output,
                    "unexpected import verdict",
                )
                rows.append(
                    dict(
                        provider=m.sha(provider) if present else None,
                        consumer=m.sha(consumer),
                        exit=check.returncode,
                        stdout=m.sha(check.stdout),
                        stderr=m.sha(check.stderr),
                    )
                )
    measure.require(
        pins == {k: m.ladder.file_sha(v) for k, v in files.items()}, "tool drift"
    )
    return dict(schema="semaprax.module-import-control.v1", tools=pins, checks=rows)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(run(args.ailang, args.scratch), sort_keys=True, indent=2))
