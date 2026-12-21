"""Vary one scalar in a pinned pure fixture and observe selected sink arguments."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT.parents[3] / "scripts/graph_review"))
import linked_review as cli  # noqa: E402

FIXTURE = "sha256:ae7af19cac3690720c3de03148edafe0c6b26874c00191061b0a5f5029a66071"
# Each probe has a single final call. Only this call's argument is observed
# for repeat, which also makes an earlier call with a constant sibling.
# name -> two expected observations, selected field at take (if used).
PROBES = {
    "declared_private": ([0, 1], None),
    "declared_public": ([4, 4], None),
    "sibling_record": ([6, 6], None),
    "forward_private": ([0, 1], None),
    "forward_public": ([4, 4], None),
    "overwrite": ([0, 0], None),
    "copy": ([0, 1], None),
    "position_matched": ([4, 4], "public"),
    "position_swapped": ([0, 1], "private"),
    "repeat": ([0, 1], None),
    "rebuild_public": ([4, 4], "public"),
    "rebuild_private": ([0, 1], "private"),
}
OUTER = "Outer { inner: Inner { private: x, public: 4 }, other: Inner { private: 6, public: 8 } }"
EXTRA = {
    "tag": (
        "let state = if r.inner.private > 0 { Signal::On { code: 5 } } else { Signal::Off {} }; match state { Signal::On { code } => 5, _ => 0, }",
        [0, 5],
        "control",
    ),
    "nested_public": ("let outcome = reset(r); outcome.inner.public", [4, 4], None),
    "equal_tag": (
        "let state = if r.inner.private > 0 { Signal::On { code: 5 } } else { Signal::On { code: 4 } }; match state { Signal::On { code } => 5, _ => 0, }",
        [5, 5],
        None,
    ),
    "guard": (
        "let d = Outer { inner: Inner { private: 9, public: 4 }, other: r.other }; let outcome = route(Signal::On { code: r.inner.private }, d); outcome.inner.private",
        [0, 9],
        "control",
    ),
    "equal_public": (
        "let d = Outer { inner: Inner { private: 9, public: 4 }, other: r.other }; let outcome = route(Signal::On { code: r.inner.private }, d); outcome.inner.public",
        [4, 4],
        "control",
    ),
}


def cases(fixture):
    for name, (expected, field) in PROBES.items():
        # Replace the two constant-returning observers in a private copy.
        # The computations that supply arguments remain byte-identical.
        body = fixture.replace(
            "fn gate(value: i64) -> i64\n{\n    7",
            "fn gate(value: i64) -> i64\n{\n    value",
        )
        if field:
            body = body.replace(
                "fn take(value: Outer) -> i64\n{\n    7",
                "fn take(value: Outer) -> i64\n{\n    value.inner." + field,
            )
        yield (
            name,
            body,
            f"probe_{name}(r)",
            expected,
            "data" if expected[0] != expected[1] else None,
        )
    for name, (expression, expected, mode) in EXTRA.items():
        yield name, fixture, expression, expected, mode


def measure(args):
    review = cli.review
    require = cli.require
    fixture = review.read(ROOT / "nested.spx", review.MAX_SOURCE)
    require(review.digest(fixture) == FIXTURE, "fixture drift")
    prefix = fixture.decode().split('@id("nested.main")')[0]
    compiler = review._file_digest(args.compiler)
    adapter = cli.pins(args.adapter)
    rows = {}
    policy = review.encode(
        dict(
            schema="semaprax.linked-policy.v2",
            root="nested.observe",
            sources=[dict(index=0)],
            sink=dict(kind="return", require_visit=True),
        )
    )
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        path = Path(dest) / "observation.spx"
        for name, base, expression, expected, mode in cases(prefix):
            samples = []
            for x in (0, 1):
                source = (
                    base
                    + '@id("nested.observe") fn observe(x: i64) -> i64 { let r = '
                    + OUTER
                    + "; "
                    + expression
                    + " }\n"
                    '@id("nested.main") fn main() -> i64 { observe(' + str(x) + ") }\n"
                ).encode()
                path.write_bytes(source)
                subject = cli.checked(args.adapter, path, args.scratch, structured=True)
                decision = cli.evaluate(subject, policy)
                require(
                    decision["tools"] == adapter
                    and decision["source"] == review.digest(source)
                    and decision["boundaries"] == 1
                    and cli.counts(decision) == ([[0, mode, 1]] if mode else []),
                    f"prediction drift in {name}",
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
                    f"unexpected output for {name} at {x}",
                )
                require(path.read_bytes() == source, "generated source drift")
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
        schema="semaprax.nested-interpreter.v1",
        driver=review._file_digest(Path(__file__)),
        compiler=compiler,
        tools=adapter,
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
