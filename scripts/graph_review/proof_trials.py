"""Run bounded generated inputs against checked scalar bodies; sampling is not proof."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import prove_body
import regression
import review
from regression import require


def tool_ids():
    tools = prove_body.tool_ids()
    tools["trial_tools"] = {
        name: regression.file_digest(Path(__file__).resolve().with_name(name))
        for name in ("trial_inputs.py", "proof_trials.py")
    }
    return tools


def generate(compiler, source):
    tools = tool_ids()
    import body_proof
    import trial_inputs

    data = review.read(source, review.MAX_SOURCE)
    info, nodes = prove_body.snapshot(compiler, data)
    rows = []
    with tempfile.TemporaryDirectory(prefix="spx-trials-") as temp:
        work = Path(temp)
        (work / "probe.spx").write_bytes(data)
        for identity, node in sorted(nodes.items()):
            proof = body_proof.prove(node)
            generated = trial_inputs.generate(node)
            trials = []
            for values in generated["inputs"]:
                observation = regression.evaluate(
                    compiler, work, data, info, node, values
                )
                trials.append(
                    dict(
                        arguments=values,
                        proof_status=proof["status"],
                        outcome=observation["outcome"],
                        interpreter=observation["interpreter"],
                    )
                )
            status = generated["status"]
            if any(t["outcome"]["kind"] != "returned" for t in trials):
                status = "failure"
            rows.append(dict(id=identity, status=status, proof=proof, trials=trials))
    require(
        review.read(source, review.MAX_SOURCE) == data
        and tool_ids() == tools
        and regression.file_digest(compiler) == info["compiler"],
        "input or tool drift",
    )
    statuses = {row["status"] for row in rows}
    status = (
        "failure"
        if "failure" in statuses
        else "sampled"
        if statuses == {"generated"}
        else "incomplete"
    )
    return dict(
        schema="semaprax.proof-trials.v1",
        authority="none",
        status=status,
        source=info["source"],
        graph=info["graph"],
        revision=info["revision"],
        compiler=info["compiler"],
        tools=tools,
        rows=rows,
    )


def render(result, compact, budget, prior):
    raw = review.encode(result)
    require(len(raw) <= review.MAX_REPORT, "report too large")
    require(prior is None or prior == raw, "stale receipt")
    wire = raw
    if compact:
        wire = review.encode(
            dict(
                schema="semaprax.compact-proof-trials.v1",
                receipt=review.digest(raw),
                status=result["status"],
                rows=[
                    [r["id"], r["status"], r["proof"]["status"], len(r["trials"])]
                    for r in result["rows"]
                ],
            )
        )
    require(len(wire) <= budget <= review.MAX_REPORT, "response limit")
    return wire


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "source", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "absolute scratch required",
        )
        require(0 < args.max_bytes <= review.MAX_REPORT, "invalid byte budget")
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        result = generate(args.compiler, args.source)
        sys.stdout.buffer.write(render(result, args.compact, args.max_bytes, prior))
        return {"sampled": 0, "failure": 3, "incomplete": 4}[result["status"]]
    except (
        OSError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        ImportError,
        RecursionError,
        subprocess.SubprocessError,
    ) as exc:
        print(f"Proof trials refused. {exc}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
