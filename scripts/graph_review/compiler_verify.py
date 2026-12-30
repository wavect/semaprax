"""Private entry point for the embedded semaprax verify --contracts command."""

import importlib.metadata
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT))
import verify_contracts as verifier
import regression
import review
from regression import require


def tools():
    require(
        importlib.metadata.version("z3-solver") == "5.5.0.0",
        "expected z3-solver==5.5.0.0",
    )
    result = verifier.tool_ids()
    # Include the dispatcher and every bundled module, even when a branch
    # (such as counterexample replay) is unused in this particular proof.
    for path in sorted(ROOT.glob("*.py")):
        result["review"][path.name] = regression.file_digest(path)
    return result


def check(compiler, data, raw, binary, before):
    graph = review.decode(raw)
    nodes = graph["nodes"]
    declarations = [n for n in nodes if n["kind"] in ("function", "function_template")]
    require(len(declarations) <= review.MAX_FUNCTIONS, "function inventory too large")
    records = any(n["kind"] == "record" for n in nodes) or any(
        n["id"].startswith("quantifier:") for n in declarations
    )
    unsupported = {}
    for node in declarations:
        key = node["id"]
        if key.startswith("quantifier:"):
            continue
        if node["effects"]:
            unsupported[key] = "effects"
        elif not node["ensures_graph"]:
            if not (records and not node["requires_graph"]):
                unsupported[key] = "missing_postcondition"
        elif node["identity_origin"] != "explicit" or not node["persistent"]:
            unsupported[key] = "missing_explicit_id"
        elif records and (
            len(node["params"]) != 1 or node["return_type_id"] not in ("bool", "i64")
        ):
            unsupported[key] = "unsupported_record_signature"
    if not any(n.get("ensures_graph") for n in declarations):
        unsupported.update({n["id"]: "missing_postcondition" for n in declarations})
    reason = "unsupported_declarations"
    if not unsupported and declarations:
        try:
            if records:
                import record_contracts

                return record_contracts.analyze(compiler, data, raw, binary, before)
            return verifier._analyze(compiler, data, raw, binary, False)
        except ValueError as error:
            # Admission failures yield an inventory. Never retry a failed
            # analysis through a weaker checker or mask a bad replay.
            if not str(error).startswith(
                (
                    "unsupported ",
                    "expected module graph",
                    "range width",
                    "expected a direct quantified",
                    "pure record module required",
                    "record expression budget",
                    "quantified contract event budget",
                )
            ):
                raise
            reason = str(error)
    return dict(
        engine="record_contracts" if records else "graph_contracts",
        status="incomplete",
        reason=reason,
        functions=[
            dict(
                id=n["id"],
                status="incomplete",
                reason=unsupported.get(n["id"], "unverified_module"),
            )
            for n in declarations
        ],
        templates=[],
    )


def verify(compiler, source, projection, receipt=None):
    require(projection in ("full", "summary"), "unknown projection")
    prior = review.read(receipt, review.MAX_REPORT) if receipt else None
    before = tools()
    data = review.read(source, review.MAX_SOURCE)
    raw, binary = review.compile_snapshot(compiler, data)
    analysis = check(compiler, data, raw, binary, before)
    require(
        before == tools()
        and regression.file_digest(compiler) == binary
        and review.read(source, review.MAX_SOURCE) == data,
        "source or tool drift",
    )
    common = dict(
        status=analysis["status"],
        authority="none",
        runtime_limits_proved=False,
        engine=analysis["engine"],
    )
    full = review.encode(
        dict(
            **common,
            schema="semaprax.contract-verification.v1",
            source=review.digest(data),
            graph=review.digest(raw),
            compiler=binary,
            tools=before,
            analysis={k: v for k, v in analysis.items() if k != "tools"},
        )
    )
    require(len(full) <= review.MAX_REPORT, "receipt too large")
    if receipt:
        require(
            prior == full == review.read(receipt, review.MAX_REPORT),
            "stale or changed receipt",
        )
    if projection == "summary":
        inventory = [
            [row["id"], row["status"], *([row["reason"]] if row.get("reason") else [])]
            for row in analysis["functions"] + analysis["templates"]
        ]
        summary = dict(
            **common,
            schema="semaprax.contract-summary.v1",
            receipt=review.digest(full),
            functions=inventory,
        )
        for key in ("scope", "reason"):
            if key in analysis:
                summary[key] = analysis[key]
        full = review.encode(summary)
    require(len(full) <= review.MAX_REPORT, "response too large")
    return verifier.prove_body.EXIT[analysis["status"]], full


if __name__ == "__main__":
    try:
        # The CLI supplied this private directory. No ambient scratch search.
        tempfile.tempdir = str(ROOT)
        compiler, source, projection, *extra = sys.argv[1:]
        require(len(extra) <= 1, "unexpected verifier option")
        code, wire = verify(
            Path(compiler), Path(source), projection, Path(extra[0]) if extra else None
        )
    except (
        OSError,
        ImportError,
        ValueError,
        TypeError,
        KeyError,
        AttributeError,
        ArithmeticError,
        RecursionError,
        subprocess.SubprocessError,
    ) as error:
        print(
            "Contract verification refused.", ascii(str(error))[:512], file=sys.stderr
        )
        sys.exit(2)
    sys.stdout.buffer.write(wire)
    sys.exit(code)
