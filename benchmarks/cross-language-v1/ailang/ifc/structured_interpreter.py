"""Cross-check selected static dependencies using only the pinned pure fixture."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parents[3] / "scripts/graph_review"))
import linked_review as cli  # noqa: E402

FIXTURE = "sha256:be7d000a8b01c19886f2b200d381c71412a940b8c4881bf84dce0fd2a0fc3c1c"
# Each expression is checked as the body of observe(x). Evaluate it at x=0,1.
# The static prediction concerns the return, not the argument of a nested gate.
CASES = {
    "record-private": (
        "root_pair_private(Pair { private_value: x, visible: 4 })",
        [0, 1],
        "data",
    ),
    "record-sibling": (
        "root_pair_visible(Pair { private_value: x, visible: 4 })",
        [4, 4],
        None,
    ),
    "swap": ("root_pair_swap(x, 4)", [0, 1], "data"),
    "overwrite": ("root_overwrite(x, 4)", [0, 0], None),
    "copy": ("root_copy(x, 4)", [0, 1], "data"),
    "initializer": ("root_initializer(x)", [7, 7], None),
    "repeated": ("root_twice(x, 4)", [4, 4], None),
    "variant-sibling": ("root_choice_right(x, 4)", [4, 4], None),
    "variant-data": ("root_choice_right(4, x)", [0, 1], "data"),
    "variant-tag": ("root_choice_selector(x > 0)", [2, 1], "control"),
    "guard-left": ("root_guard(Choice::Both { left: x, right: 4 })", [7, 1], "control"),
    "guard-right": ("root_guard(Choice::Both { left: 4, right: x })", [1, 1], None),
    "wildcard": (
        "root_wildcard(Choice::Both { left: x, right: 4 })",
        [7, 1],
        "control",
    ),
    "after-guard": ("root_after(Choice::Both { left: x, right: 4 })", [7, 7], None),
    "equal-arms": ("if x > 0 { 7 } else { 7 }", [7, 7], "control"),
}


def measure(args):
    review = cli.review
    require = cli.require
    fixture = review.read(ROOT / "structured.spx", review.MAX_SOURCE)
    require(review.digest(fixture) == FIXTURE, "unexpected fixture bytes")
    # Keep the definitions identical and replace the fixture entry with a
    # closed caller. Only constant templates above can supply code.
    text = fixture.decode()
    begin = text.index('@id("ifc.main")')
    end = text.index('@id("ifc.probe_record_private")')
    compiler = review._file_digest(args.compiler)
    adapter = cli.pins(args.adapter)
    rows = {}
    policy = review.encode(
        dict(
            schema="semaprax.linked-policy.v2",
            root="ifc.observe",
            sources=[dict(index=0)],
            sink=dict(kind="return"),
        )
    )
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        path = Path(dest) / "observation.spx"
        for name, (expression, expected, mode) in CASES.items():
            samples = []
            for x in (0, 1):
                entry = (
                    '@id("ifc.observe") fn observe(x: i64) -> i64 { '
                    + expression
                    + " }\n"
                    '@id("ifc.main") fn main() -> i64 { observe(' + str(x) + ") }\n"
                )
                source = (text[:begin] + entry + text[end:]).encode()
                path.write_bytes(source)
                subject = cli.checked(args.adapter, path, args.scratch, structured=True)
                decision = cli.evaluate(subject, policy)
                require(
                    decision["tools"] == adapter
                    and decision["source"] == review.digest(source)
                    and decision["boundaries"] == 1
                    and [f["mode"] for f in decision["findings"]]
                    == ([mode] if mode else []),
                    name,
                )
                run = subprocess.run(
                    [args.compiler, "run", path],
                    cwd=dest,
                    env={"LC_ALL": "C", "TMPDIR": dest},
                    stdin=subprocess.DEVNULL,
                    capture_output=True,
                    timeout=30,
                )
                require(
                    run.returncode == 0
                    and not run.stderr
                    and run.stdout == f"{expected[x]}\n".encode(),
                    f"unexpected interpreter output for {name} at {x}",
                )
                require(path.read_bytes() == source, "generated input drift")
                samples.append(
                    dict(
                        x=x,
                        value=int(run.stdout),
                        source=decision["source"],
                        receipt=review.digest(cli.render(decision)),
                    )
                )
            changed = samples[0]["value"] != samples[1]["value"]
            require(not changed or mode is not None, "missed observed change")
            rows[name] = dict(
                expression=expression, mode=mode, changed=changed, samples=samples
            )
    require(
        review._file_digest(args.compiler) == compiler
        and cli.pins(args.adapter) == adapter,
        "tool drift",
    )
    return dict(
        schema="semaprax.structured-interpreter.v1",
        compiler=compiler,
        tools=adapter,
        driver=review._file_digest(Path(__file__)),
        fixture=FIXTURE,
        policy=review.decode(policy),
        cases=rows,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(allow_abbrev=False)
    for name in ("adapter", "compiler", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    if not all(p.is_absolute() for p in vars(args).values()):
        parser.error("absolute paths required")
    sys.stdout.buffer.write(cli.review.encode(measure(args)))
