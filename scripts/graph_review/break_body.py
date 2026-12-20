"""Generate and sample isolated wrong-body mutants of a checked scalar function."""

import argparse
import json
from pathlib import Path
import re
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import impact
import mutation
import regression
import review

MAX_CASES = 16
MAX_PARAMS = 4
MAX_MUTANTS = 8
IDENT = re.compile(r"[A-Za-z_][A-Za-z_0-9]*\Z")
INT = re.compile(r"(?:0|[1-9][0-9]*|-[1-9][0-9]*)\Z")
RANGES = {"i64": (-(2**63), 2**63 - 1), "i32": (-(2**31), 2**31 - 1), "u8": (0, 255)}


def require(value, message):
    if not value:
        raise ValueError(message)


def cases_from_bytes(raw, node):
    require(len(raw) <= 8192, "case input too large")
    cases = json.loads(raw.decode("utf-8"))
    params = node["params"]
    require(
        type(cases) is list
        and 1 <= len(cases) <= MAX_CASES
        and len(params) <= MAX_PARAMS,
        "invalid cases",
    )
    for case in cases:
        require(
            type(case) is list and len(case) == len(params), "argument count mismatch"
        )
        for value, param in zip(case, params, strict=True):
            require(type(value) is str and len(value) <= 32, "invalid argument")
            ty = param["type_id"]
            if ty == "bool":
                require(value in ("true", "false"), "invalid boolean")
            else:
                require(
                    ty in RANGES
                    and INT.fullmatch(value)
                    and RANGES[ty][0] <= int(value) <= RANGES[ty][1],
                    "invalid integer",
                )
    return cases


def candidates(source, node):
    """Admit only a unique canonical function whose entire body is one atom."""
    name = node["name"]
    require(type(name) is str and IDENT.fullmatch(name), "unsupported name")
    ty = node["return_type_id"]
    require(ty in regression.SCALARS, "unsupported return")
    params = node["params"]
    require(
        type(params) is list
        and len(params) <= MAX_PARAMS
        and all(
            type(p.get("name")) is str
            and IDENT.fullmatch(p["name"])
            and p.get("type_id") in regression.SCALARS
            and p.get("ownership_mode") == "value"
            for p in params
        ),
        "unsupported parameters",
    )
    param_names = [p["name"] for p in params if p["type_id"] == ty]
    pattern = (
        rb"(?m)^fn[ \t]+"
        + re.escape(name.encode())
        + rb"[ \t]*\([^{}\n]*\)[^{}\n]*\n(?:    (?:requires|ensures) [^{}\n]*\n)*\{\n    ([A-Za-z_][A-Za-z_0-9]*|-?(?:0|[1-9][0-9]*)(?:u8|i32|i64)?)\n\}"
    )
    matches = list(re.finditer(pattern, source))
    require(len(matches) == 1, "unsupported canonical body")
    match = matches[0]
    atom = match.group(1).decode("ascii")
    constants = (
        ["false", "true"]
        if ty == "bool"
        else (["0", "1"] if ty == "u8" else ["0", "1", "-1"])
    )
    suffix = ty if ty in ("u8", "i32") else ""
    if suffix:
        constants = [v + suffix for v in constants]
    literal = atom.removesuffix(ty)
    require(
        atom in constants
        or atom in param_names
        or (
            ty in RANGES
            and INT.fullmatch(literal)
            and len(literal) <= 20
            and RANGES[ty][0] <= int(literal) <= RANGES[ty][1]
        ),
        "unsupported body atom",
    )
    replacements = list(dict.fromkeys(constants + param_names))
    replacements = [text for text in replacements if text != atom]
    require(0 < len(replacements) <= MAX_MUTANTS, "mutation limit")
    a, b = match.span(1)
    return [(text, source[:a] + text.encode() + source[b:]) for text in replacements]


def _returned(outcome):
    if type(outcome) is not dict or outcome.get("kind") != "returned":
        return None
    ty, value = outcome.get("type"), outcome.get("value")
    if type(value) is not str or len(value) > 32:
        return None
    if ty == "bool":
        return (ty, value) if value in ("true", "false") else None
    if (
        ty not in RANGES
        or not INT.fullmatch(value)
        or not RANGES[ty][0] <= int(value) <= RANGES[ty][1]
    ):
        return None
    return ty, value


def classify(before, after):
    original = _returned(before)
    if original is None:
        return "baseline_not_returned"
    candidate = _returned(after)
    if candidate is not None:
        return "same_sampled_behavior" if original == candidate else "changed_return"
    if review.encode(after) == review.encode(regression.POST):
        return "postcondition_failure"
    return "other_failure"


def run(compiler, source_path, target, cases_path, scratch):
    require(
        all(p.is_absolute() for p in (compiler, source_path, cases_path, scratch))
        and scratch.is_dir()
        and type(target) is str
        and target,
        "absolute paths and target required",
    )
    original = review.read(source_path, review.MAX_SOURCE)
    raw_cases = review.read(cases_path, 8192)
    binary = regression.file_digest(compiler)
    tools = [
        Path(__file__).resolve(),
        Path(mutation.__file__).resolve(),
        Path(impact.__file__).resolve(),
        Path(regression.__file__).resolve(),
        Path(review.__file__).resolve(),
        Path(mutation.run_impacted.__file__).resolve(),
        Path(impact.policy.__file__).resolve(),
        Path(review.review_clauses.__code__.co_filename).resolve(),
        Path(review.review_divisors.__code__.co_filename).resolve(),
    ]
    hashes = {p.name: regression.file_digest(p) for p in tools}

    def unchanged():
        require(
            review.read(source_path, review.MAX_SOURCE) == original
            and review.read(cases_path, 8192) == raw_cases
            and regression.file_digest(compiler) == binary
            and all(regression.file_digest(p) == hashes[p.name] for p in tools),
            "input or tool drift",
        )

    old_temp = tempfile.tempdir
    try:
        tempfile.tempdir = str(scratch)
        graph, selected = review.compile_snapshot(compiler, original)
        require(selected == binary, "compiler drift")
        baseline, nodes, other = impact.checked(graph, original, binary)
        require(
            target in nodes and nodes[target].get("persistent") is True,
            "invalid target",
        )
        info, node = regression.checked(compiler, original, target, binary)
        require(
            info["graph"] == baseline["graph"]
            and info["revision"] == baseline["revision"],
            "graph drift",
        )
        values = cases_from_bytes(raw_cases, node)
        generated = candidates(original, node)
        with tempfile.TemporaryDirectory(prefix="break-body-", dir=scratch) as name:
            work = Path(name)
            (work / "probe.spx").write_bytes(original)
            fmt = subprocess.run(
                [str(compiler), "fmt", "probe.spx", "--check"],
                cwd=work,
                env={"LC_ALL": "C"},
                stdin=subprocess.DEVNULL,
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=60,
            )
            require(
                fmt.returncode == 0 and (work / "probe.spx").read_bytes() == original,
                "source is not canonical",
            )

            def evaluate(source, data, function):
                (work / "probe.spx").write_bytes(source)
                result = []
                for args in values:
                    unchanged()
                    result.append(
                        regression.evaluate(
                            compiler, work, source, data, function, args
                        )
                    )
                    unchanged()
                return result

            baseline_cases = evaluate(original, info, node)
            mutants = []
            for replacement, source in generated:
                unchanged()
                item = {"replacement": replacement, "source": review.digest(source)}
                try:
                    candidate_graph, selected = review.compile_snapshot(
                        compiler, source
                    )
                except ValueError as exc:
                    if (
                        str(exc)
                        != "graph refused input; run semaprax check for diagnostics"
                    ):
                        raise
                    item.update(status="invalid", reason="compile_refused", cases=[])
                    mutants.append(item)
                    continue
                require(selected == binary, "compiler drift")
                try:
                    snapshot, changed, changed_other = impact.checked(
                        candidate_graph, source, binary
                    )
                except ValueError:
                    item.update(status="invalid", reason="unsupported_graph", cases=[])
                    mutants.append(item)
                    continue
                reason = mutation.check_candidate(
                    nodes, changed, other, changed_other, target, []
                )
                if reason:
                    item.update(status="invalid", reason=reason, cases=[])
                    mutants.append(item)
                    continue
                candidate_info, candidate_node = regression.checked(
                    compiler, source, target, binary
                )
                require(
                    candidate_info["graph"] == snapshot["graph"]
                    and candidate_info["revision"] == snapshot["revision"],
                    "candidate graph drift",
                )
                if candidate_info["interface"] != info["interface"]:
                    item.update(
                        status="invalid", reason="changed_contract_dependency", cases=[]
                    )
                    mutants.append(item)
                    continue
                observed = evaluate(source, candidate_info, candidate_node)
                rows = [
                    {
                        "arguments": args,
                        "baseline": before,
                        "candidate": after,
                        "classification": classify(before["outcome"], after["outcome"]),
                    }
                    for args, before, after in zip(
                        values, baseline_cases, observed, strict=True
                    )
                ]
                item.update(status="sampled", graph=snapshot["graph"], cases=rows)
                mutants.append(item)
        unchanged()
        report = {
            "schema": "semaprax.break-body.v1",
            "authority": "none",
            "compiler": binary,
            "tools": hashes,
            "graph": baseline["graph"],
            "revision": baseline["revision"],
            "source": review.digest(original),
            "cases_sha256": review.digest(raw_cases),
            "target": target,
            "arguments": values,
            "baseline": baseline_cases,
            "mutants": mutants,
        }
        wire = review.encode(report)
        require(len(wire) <= review.MAX_REPORT, "report exceeds limit")
        return wire
    finally:
        tempfile.tempdir = old_temp


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for key in ("compiler", "source", "cases", "scratch"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--target", required=True)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        prior = review.read(args.verify, review.MAX_REPORT) if args.verify else None
        output = run(args.compiler, args.source, args.target, args.cases, args.scratch)
        require(
            prior is None
            or (
                prior == output and review.read(args.verify, review.MAX_REPORT) == prior
            ),
            "stale or different receipt",
        )
        sys.stdout.buffer.write(output)
        return 0
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.TimeoutExpired,
        RecursionError,
    ) as exc:
        print(f"break-body refused: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
