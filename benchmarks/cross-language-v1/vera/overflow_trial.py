"""Check integer overflow attribution against actual boundary executions."""

import argparse
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure as m

sys.path.insert(0, str(m.ROOT / "scripts/graph_review"))
import prove_body
import regression
import review

require = m.require
MAX = (1 << 63) - 1
LAST_SAFE = MAX - 10
FIRST_UNSAFE = LAST_SAFE + 1
ROOT = "probe.bar"


def fixtures(guarded):
    vera_guard = f"@Int.0 <= {LAST_SAFE}" if guarded else "true"
    spx_guard = f"x <= {LAST_SAFE}" if guarded else "true"
    vera = f"""public fn bar(@Int -> @Int)
  requires({vera_guard})
  ensures(@Int.result <= {MAX})
  effects(pure)
{{
  @Int.0 + 10
}}
"""
    spx = f"""module probe;

@id("probe.bar")
fn bar(x: i64) -> i64
    requires {spx_guard}
    ensures result <= {MAX}
{{
    x + 10
}}

@id("app.main")
fn main() -> i64
    ensures result == 0
{{
    0
}}
"""
    return vera.encode(), spx.encode()


def unsafe_argument(value):
    require(
        type(value) is str
        and len(value) <= 19
        and str(int(value)) == value
        and FIRST_UNSAFE <= int(value) <= MAX,
        "expected overflowing i64 argument",
    )
    return int(value)


def vera_outcome(doc, code, guarded, value):
    require(doc.get("file") == "probe.vera", "wrong Vera source")
    if value == LAST_SAFE:
        require(
            code == 0
            and doc.get("ok") is True
            and doc.get("function") == "bar"
            and type(doc.get("value")) is int
            and doc["value"] == MAX
            and not doc.get("stdout"),
            "wrong Vera return",
        )
        return {"kind": "returned", "value": str(doc["value"])}
    expected = "contract_violation" if guarded else "overflow"
    items = doc.get("diagnostics")
    require(
        code == 1
        and doc.get("ok") is False
        and "value" not in doc
        and type(items) is list
        and len(items) == 1
        and items[0]["error_code"] == "E800"
        and items[0]["trap_kind"] == expected,
        "wrong Vera trap",
    )
    return {"kind": "trap", "error_code": "E800", "trap_kind": expected}


def expected_spx(guarded, value):
    if value == LAST_SAFE:
        return dict(kind="returned", type="i64", value=str(MAX))
    kind = "contract" if guarded else "arithmetic"
    return dict(
        kind="failed",
        status={
            "schema": "semaprax.status.v1",
            "class": kind,
            "domain_id": f"semaprax.{kind}.v1",
            "code": 1,
            "retryable": False,
        },
    )


def check_outcome(outcome, guarded, value):
    require(
        review.encode(outcome) == review.encode(expected_spx(guarded, value)),
        "unexpected SEMAPRAX outcome",
    )


def check_proof(doc, code, guarded, info, pins):
    expected = "proved" if guarded else "refuted"
    require(
        doc["schema"] == "semaprax.body-proof.v1"
        and doc["authority"] == "none"
        and doc["source"] == info["source"]
        and doc["graph"] == info["graph"]
        and doc["revision"] == info["revision"]
        and doc["compiler"] == pins["compiler"]
        and doc["tools"] == pins["body"]
        and doc["status"] == expected
        and code == (0 if guarded else 3),
        "proof binding or decision",
    )
    rows = doc["rows"]
    require(
        [r["id"] for r in rows] == ["app.main", ROOT]
        and rows[0]["status"] == "proved"
        and rows[1]["status"] == expected,
        "proof inventory",
    )
    items = rows[1]["obligations"]
    statuses = ["proved", "proved", expected, "proved" if guarded else "blocked"]
    require(
        [(r["phase"], r["status"]) for r in items]
        == list(zip(["requires", "domain", "body", "ensures"], statuses, strict=True)),
        "obligation attribution",
    )
    if not guarded:
        body = items[2]
        require(
            body["reason"] == "arithmetic"
            and body["replay"]["clause"] is None
            and len(body["args"]) == 1,
            "missing body witness",
        )
        unsafe_argument(body["args"][0])
    return items


def execute(compiler, work, pins, guarded):
    vera, spx = fixtures(guarded)
    vp, sp = work / "probe.vera", work / "probe.spx"
    vp.write_bytes(vera)
    sp.write_bytes(spx)
    env = {
        "HOME": str(work),
        "TMPDIR": str(work),
        "LC_ALL": "C",
        "PATH": "/usr/bin:/bin",
    }

    def invoke(cmd):
        code, raw, err = m.invoke(cmd, work, env)
        require(
            not err and vp.read_bytes() == vera and sp.read_bytes() == spx,
            "command error or source drift",
        )
        return raw, code

    py = [sys.executable, "-I", "-B"]
    cli = [*py, "-c", "from vera.cli import main; main()"]
    vraw, vcode = invoke([*cli, "verify", "--json", vp.name])
    vera_verdict = verify_vera(vraw, vcode, guarded)
    info, node = regression.checked(compiler, spx, ROOT, pins["compiler"])
    sraw, scode = invoke(
        [
            *py,
            prove_body.__file__,
            "--compiler",
            compiler,
            "--scratch",
            work,
            "--source",
            sp,
        ]
    )
    proof = m.decode(sraw)
    items = check_proof(proof, scode, guarded, info, pins)
    inputs = {LAST_SAFE, FIRST_UNSAFE}
    if not guarded:
        inputs.update((int(items[2]["args"][0]), int(vera_verdict["model"]["input"])))
    executions = {}
    for value in sorted(inputs):
        raw, code = invoke(
            [*cli, "run", "--json", "--fn", "bar", vp.name, "--", str(value)]
        )
        actual = vera_outcome(m.decode(raw), code, guarded, value)
        replay = regression.evaluate(compiler, work, spx, info, node, [str(value)])
        check_outcome(replay["outcome"], guarded, value)
        executions[str(value)] = dict(vera=actual, semaprax=replay)
    if not guarded:
        witness = items[2]
        reproduced = executions[witness["args"][0]]["semaprax"]
        require(
            witness["replay"]["interpreter"] == reproduced["interpreter"]
            and review.encode(witness["replay"]["status"])
            == review.encode(reproduced["outcome"]["status"]),
            "proof witness diverged",
        )
    return dict(
        sources=dict(vera=m.k.sha256(vera), semaprax=m.k.sha256(spx)),
        vera=vera_verdict,
        semaprax=dict(
            proof=m.k.sha256(sraw),
            graph=proof["graph"],
            revision=proof["revision"],
            status=proof["status"],
            obligations=items,
        ),
        executions=executions,
    )


def run(compiler, scratch):
    require(compiler.is_absolute() and compiler.is_file(), "absolute compiler required")
    require(
        scratch.is_absolute() and scratch.is_dir(), "private absolute scratch required"
    )

    def identities():
        return dict(
            compiler=m.file_hash(compiler),
            vera=m.vera_identity(),
            body=prove_body.tool_ids(),
            drivers={
                p.name: m.file_hash(p)
                for p in (
                    Path(__file__).resolve(),
                    Path(m.__file__),
                    Path(m.k.__file__),
                )
            },
        )

    saved = tempfile.tempdir
    try:
        tempfile.tempdir = str(scratch)
        pins = identities()
        cases = {}
        for name, guarded in (("unguarded", False), ("guarded", True)):
            with tempfile.TemporaryDirectory(dir=scratch) as root:
                cases[name] = execute(compiler, Path(root), pins, guarded)
        require(pins == identities(), "tool drift")
        return dict(
            schema="semaprax.vera-overflow-trial.v1",
            authority="none",
            tools=pins,
            last_safe=str(LAST_SAFE),
            first_unsafe=str(FIRST_UNSAFE),
            cases=cases,
        )
    finally:
        tempfile.tempdir = saved


def render(doc, prior):
    raw = review.encode(doc)
    require(len(raw) <= m.LIMIT, "report limit")
    require(prior is None or prior == raw, "stale overflow report")
    return raw


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    args = parser.parse_args()
    try:
        require(
            args.verify is None or args.verify.is_absolute(),
            "absolute receipt required",
        )
        prior = review.read(args.verify, m.LIMIT) if args.verify else None
        raw = render(run(args.compiler, args.scratch), prior)
        require(
            prior is None or prior == review.read(args.verify, m.LIMIT), "receipt drift"
        )
        sys.stdout.buffer.write(raw)
        return 0
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        IndexError,
        AttributeError,
        RecursionError,
        subprocess.SubprocessError,
    ) as e:
        print(f"Overflow trial refused. {e}", file=sys.stderr)
        return 2


def read_model(description):
    # The release prints the model in E500's text, not its obligation JSON.
    require(type(description) is str, "missing Vera diagnostic text")
    match = re.fullmatch(
        r"Postcondition does not hold in function 'bar'\.\n +Counterexample:\n +@Int\.0 = ([0-9]{19})\n +@Int\.result = ([0-9]{19})",
        description,
    )
    require(match is not None, "missing Vera counterexample")
    value = unsafe_argument(match[1])
    require(match[2] == str(value + 10), "invalid Vera mathematical result")
    return {"input": str(value), "result": match[2]}


def verify_vera(raw, code, guarded):
    summary = m.semantic_verify(raw, code)
    doc = m.decode(raw)
    require(summary["ok"] is guarded, "Vera verification decision changed")
    rows = {r["kind"]: r for r in doc["obligations"]}
    require(
        len(rows) == len(doc["obligations"])
        and set(rows) == {"requires", "ensures", "int_overflow"}
        and rows["requires"]["status"] == "verified",
        "Vera obligation inventory",
    )
    require(
        rows["ensures"]["status"] == ("verified" if guarded else "violated")
        and rows["int_overflow"]["status"] == ("verified" if guarded else "tier3"),
        "unexpected Vera obligation status",
    )
    if not guarded:
        require(
            [d["error_code"] for d in summary["diagnostics"]] == ["E500"],
            "Vera diagnostic changed",
        )
        summary["model"] = read_model(doc["diagnostics"][0]["description"])
    return summary


if __name__ == "__main__":
    raise SystemExit(main())
