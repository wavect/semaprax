"""Review a checked body edit and flag contracts allowing multiple results."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import contract_order as order
import preview_edit
import regression
import review
import smt_compare
from regression import require


def assessment(item):
    """Project a fresh order analysis without inferring uniqueness from absence."""
    if item is None:
        return None
    status = item["status"]
    result = dict(feasibility=status, uniqueness="unknown")
    if status in ("unsupported", "unexamined"):
        result["reason"] = item["reason"]
        return result

    require(status in ("feasible", "empty_domain", "infeasible"), "bad strength")
    evidence = item["witnesses"]
    require(
        item["ambiguous"] is ("ambiguous" in evidence)
        and ("domain" in evidence) == (status != "empty_domain")
        and ("empty_result" in evidence) == (status == "infeasible"),
        "inconsistent strength evidence",
    )
    if status == "infeasible":
        result["empty_result"] = evidence["empty_result"]
    if item["ambiguous"]:
        pair = evidence["ambiguous"]
        left, right = pair["results"]
        require(
            status != "empty_domain"
            and type(pair["args"]) is list
            and type(left) is type(right)
            and type(left) in (bool, int)
            and left != right,
            "invalid alternatives",
        )
        result.update(uniqueness="ambiguous", alternatives=pair)
    elif status == "feasible":
        require("feasible" in evidence, "missing feasible witness")
        result["uniqueness"] = "unique"
    return result


def depends_on_input(term):
    """Check affine syntax on both sides, including terms multiplied by zero."""
    if term[0] == "int":
        return False
    if term[0] == "var":
        require(term[1] == "x0", "result in affine bound")
        return True
    if term[:2] == ("unary", "-"):
        return depends_on_input(term[2])
    require(term[0] == "binary" and term[1] in ("+", "-", "*"), "non-affine term")
    left = depends_on_input(term[2])
    right = depends_on_input(term[3])
    require(term[1] != "*" or not (left and right), "nonlinear product")
    return left or right


class AffineBudget(Exception):
    """The preview cannot afford an exact assessment of this row."""


class AffineStrength:
    """Extra work shared by both snapshots, independent of the order comparison."""

    MAX_INPUTS = 4096

    def __init__(self):
        self.remaining = order.MAX_STEPS

    def charge(self, cost):
        if cost > self.remaining:
            raise AffineBudget
        self.remaining -= cost

    def assess(self, node, ordinary):
        if not ordinary or ordinary["feasibility"] != "unsupported":
            return ordinary
        try:
            return self.analyze(node)
        except AffineBudget:
            return dict(
                feasibility="unexamined",
                uniqueness="unknown",
                reason="affine valuation budget",
            )
        except (ValueError, KeyError, TypeError, IndexError, RecursionError):
            return ordinary
        except ArithmeticError:
            return dict(
                feasibility="unsupported",
                uniqueness="unknown",
                reason="affine bound overflows on an admitted input",
            )

    def analyze(self, node):
        checked = smt_compare.Fragment(node)
        require(checked.parameters == 1, "one integer input required")
        (clause,) = checked.post[1]
        require(
            clause[0] == "binary"
            and clause[1] in ("==", ">=", "<=")
            and clause[2] == ("var", "r"),
            "expected one result bound",
        )
        require(depends_on_input(clause[3]), "expected variable arithmetic")

        # For a single input, a total order predicate is constant between
        # successive literal anchors. Split each anchor into its own cell.
        domain = order.Contract(dict(node, ensures_graph=[]))
        cuts = sorted({v + offset for v in domain.constants for offset in (0, 1)})
        self.charge(len(cuts) * (domain.size + 1))
        ranges = [
            range(lo, stop)
            for lo, stop in zip(cuts, cuts[1:])
            if domain.pre((lo,))
        ]
        count = sum(r.stop - r.start for r in ranges)
        require(count <= self.MAX_INPUTS, "affine input limit")
        if not count:
            return dict(feasibility="empty_domain", uniqueness="unknown")

        self.charge(count * checked.count)
        result = dict(feasibility="feasible", uniqueness="unique", affine_inputs=count)
        step = {"==": 0, ">=": 1, "<=": -1}[clause[1]]
        for choices in ranges:
            for x in choices:
                # The endpoint is always permitted if all operations succeed.
                # Any other permitted i64 implies the adjacent one also fits.
                end = smt_compare.evaluate(clause[3], {"x0": x})
                other = end + step
                if (
                    step
                    and order.LO <= other <= order.HI
                    and "alternatives" not in result
                ):
                    result.update(
                        uniqueness="ambiguous",
                        alternatives=dict(args=[x], results=[end, other]),
                    )
                # Continue past a witness: a later overflow invalidates the row.
        return result


def summarize(preview, inventories=None):
    contracts = preview["contracts"]
    rows = contracts["rows"]
    proofs = preview["after"]["rows"]
    # Both producers enumerate persistent IDs in lexical order. Check coverage
    # before allowing even one clear verdict.
    ids = [r["id"] for r in rows if r["kind"] != "removed"]
    require(
        ids and ids == sorted(set(ids)) == [p["id"] for p in proofs],
        "candidate inventory mismatch",
    )
    by_id = {p["id"]: p["status"] for p in proofs}
    summary = []
    affine = AffineStrength()
    status = preview["status"]
    for row in rows:
        identity = row["id"]
        before = assessment(row["strength_before"])
        after = assessment(row["strength_after"])
        require(
            (before is None) == (row["kind"] == "added")
            and (after is None) == (row["kind"] == "removed"),
            "missing assessment",
        )
        if inventories is not None:
            base, edit = inventories
            if before is not None:
                before = affine.assess(base[identity], before)
            if after is not None:
                after = affine.assess(edit[identity], after)
        entry = dict(
            id=identity,
            proof=by_id.get(identity),
            before=before,
            after=after,
            relation=row["status"],
        )
        comparison = row["comparison"]
        if comparison and "inputs" in comparison:
            entry.update(
                inputs=comparison["inputs"],
                permitted_results_on_shared=comparison["permitted_results_on_shared"],
            )
            for key in ("added_result", "removed_input"):
                if key in comparison["witnesses"]:
                    entry[key] = comparison["witnesses"][key]
        summary.append(entry)
        if status == "clear" and after and after["uniqueness"] != "unique":
            status = "review"
    return status, summary


def generate(compiler, before, after):
    driver = Path(__file__).resolve()
    tool = regression.file_digest(driver)
    evaluator = Path(smt_compare.__file__).resolve()
    evaluator_id = regression.file_digest(evaluator)
    # The body preview independently recompiles both proofs, validates their
    # bindings and assesses the complete module with require_unique=False.
    preview, base, edit = preview_edit.generate_with_relations(
        compiler, before, after, "body"
    )
    status, rows = summarize(preview, (base[1], edit[1]))
    require(
        regression.file_digest(driver) == tool
        and regression.file_digest(evaluator) == evaluator_id
        and review.digest(review.read(before, review.MAX_SOURCE))
        == preview["before"]["source"]
        and review.digest(review.read(after, review.MAX_SOURCE))
        == preview["after"]["source"],
        "input or driver drift",
    )
    return dict(
        schema="semaprax.strength-preview.v1",
        authority="none",
        driver=tool,
        affine_evaluator=evaluator_id,
        status=status,
        preview=preview,
        rows=rows,
    )


def render(report, compact, budget, prior=None):
    raw = review.encode(report)
    require(len(raw) <= review.MAX_REPORT, "full report too large")
    require(prior is None or raw == prior, "stale receipt")
    out = raw
    if compact:
        brief = preview_edit.brief(report["preview"], review.digest(raw))
        brief.update(
            schema="semaprax.compact-strength-preview.v1",
            authority="none",
            ordinary=report["preview"]["status"],
            status=report["status"],
            rows=report["rows"],
        )
        out = review.encode(brief)
    require(
        type(budget) is int and len(out) <= budget <= review.MAX_REPORT,
        "response limit",
    )
    return out


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "before", "after", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument("--compact", action="store_true")
    parser.add_argument("--max-bytes", type=int, default=review.MAX_REPORT)
    args = parser.parse_args()
    saved = tempfile.tempdir
    try:
        require(
            args.scratch.is_absolute() and args.scratch.is_dir(),
            "absolute private scratch required",
        )
        require(0 < args.max_bytes <= review.MAX_REPORT, "invalid byte budget")
        tempfile.tempdir = str(args.scratch)
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        report = generate(args.compiler, args.before, args.after)
        wire = render(report, args.compact, args.max_bytes, prior)
        sys.stdout.buffer.write(wire)
        return preview_edit.EXIT[report["status"]]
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
    ) as error:
        print(f"Strength preview refused. {error}", file=sys.stderr)
        return 2
    finally:
        tempfile.tempdir = saved


if __name__ == "__main__":
    raise SystemExit(main())
