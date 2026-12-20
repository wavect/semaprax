"""Local comparison of incremental session work across two script revisions."""

import argparse
import copy
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
from time import perf_counter_ns
from unittest.mock import patch

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
sys.path.insert(0, str(HERE))

CHANGED_TOOLS = {
    "against.py",
    "prove_body.py",
    "preview_edit.py",
    "preview_session.py",
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sources(trial, language):
    values = trial.sources(language)
    values["repeat_spacing"] = values["spacing"]
    values["repeat_restore"] = values["restore"]
    return values


def semantic(value, replacements, in_tools=False):
    """Normalize only explicitly identified, changed script digests in tool fields."""
    if isinstance(value, dict):
        return {
            k: semantic(v, replacements, in_tools or k == "tools")
            for k, v in value.items()
        }
    if isinstance(value, list):
        return [semantic(v, replacements, in_tools) for v in value]
    if in_tools and isinstance(value, str) and value in replacements:
        return replacements[value]
    return value


def file_hash(path):
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


def manifest(directory):
    return {path.name: file_hash(path) for path in sorted(directory.glob("*.py"))}


def verify_origins(scripts):
    """Reject mixed revisions, including lazily imported review modules."""
    names = {
        path.stem
        for directory in (scripts, ROOT / "scripts/graph_review")
        for path in directory.glob("*.py")
    }
    for name in names:
        module = sys.modules.get(name)
        origin = getattr(module, "__file__", None) if module else None
        if origin is not None:
            require(Path(origin).resolve().parent == scripts, f"mixed module: {name}")


def worker(compiler, scratch, scripts, repeat):
    import edit_trial

    edit_trial.REVIEW = scripts
    import incremental_trial as trial
    import against
    import body_proof
    import body_replay
    import edit_packet
    import preview_edit
    import preview_session
    import prove_body
    import regression
    import review

    verify_origins(scripts)
    data = sources(trial, "semaprax")
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        saved_temp = tempfile.tempdir
        tempfile.tempdir = str(work)
        try:
            before, after = work / "before.spx", work / "after.spx"
            before.write_bytes(data["unchanged"])
            expected = {}
            for name, source in data.items():
                after.write_bytes(source)
                expected[name] = review.encode(
                    preview_edit.generate(compiler, before, after, "body")
                )

            def new_session():
                return preview_session.Session(
                    compiler, before, "body", work, incremental=True
                )

            launches = []

            def run_once(instrument):
                start = perf_counter_ns()
                session = new_session()
                if not instrument:
                    launches.append(perf_counter_ns() - start)
                rows = {}
                for version, (name, source) in enumerate(data.items()):
                    metrics = dict(
                        tool_inventories=0,
                        tool_reads=0,
                        tool_bytes=0,
                        compiler_hashes=0,
                        graphs=0,
                        proofs=0,
                        solves=0,
                        attempts=0,
                        comparisons=0,
                        replays=0,
                        cache_clones=0,
                        cache_deepcopies=0,
                        baseline_deepcopies=0,
                    )
                    inside = [False]
                    digest = regression.file_digest
                    read = review.read
                    fullhash = hashlib.file_digest
                    inventory = prove_body.tool_ids
                    deep = copy.deepcopy
                    clone = getattr(prove_body._ProofCache, "clone", None)

                    def count_digest(path):
                        if inside[0]:
                            metrics["tool_reads"] += 1
                            metrics["tool_bytes"] += Path(path).stat().st_size
                        return digest(path)

                    def count_read(path, *args, **kwargs):
                        if inside[0]:
                            metrics["tool_reads"] += 1
                            metrics["tool_bytes"] += Path(path).stat().st_size
                        return read(path, *args, **kwargs)

                    def count_hash(stream, *args, **kwargs):
                        if Path(stream.name).resolve() == compiler:
                            metrics["compiler_hashes"] += 1
                        return fullhash(stream, *args, **kwargs)

                    def count_inventory():
                        metrics["tool_inventories"] += 1
                        inside[0] = True
                        try:
                            return inventory()
                        finally:
                            inside[0] = False

                    def count_deep(value, *args, **kwargs):
                        if isinstance(value, prove_body._ProofCache):
                            metrics["cache_deepcopies"] += 1
                        if value is session._cached:
                            metrics["baseline_deepcopies"] += 1
                        return deep(value, *args, **kwargs)

                    def count_clone(value):
                        metrics["cache_clones"] += 1
                        return clone(value)

                    from contextlib import ExitStack

                    with ExitStack() as stack:
                        if instrument:
                            stack.enter_context(
                                patch.object(regression, "file_digest", count_digest)
                            )
                            stack.enter_context(
                                patch.object(review, "read", count_read)
                            )
                            stack.enter_context(
                                patch.object(hashlib, "file_digest", count_hash)
                            )
                            stack.enter_context(
                                patch.object(prove_body, "tool_ids", count_inventory)
                            )
                            stack.enter_context(
                                patch.object(copy, "deepcopy", count_deep)
                            )
                            if clone is not None:
                                stack.enter_context(
                                    patch.object(
                                        prove_body._ProofCache, "clone", count_clone
                                    )
                                )
                            calls = {}
                            for key, module, attr in (
                                ("graphs", review, "compile_snapshot"),
                                ("proofs", body_proof, "prove"),
                                ("solves", body_proof, "_solve"),
                                ("attempts", body_proof, "_check"),
                                ("comparisons", against, "row"),
                                ("replays", body_replay, "replay"),
                            ):
                                calls[key] = stack.enter_context(
                                    patch.object(
                                        module, attr, wraps=getattr(module, attr)
                                    )
                                )
                        start = perf_counter_ns()
                        code, raw = session.preview(
                            edit_packet.pack(data["unchanged"], source), version
                        )
                        elapsed = perf_counter_ns() - start
                        if instrument:
                            for key, mock in calls.items():
                                metrics[key] = mock.call_count
                    require(raw == expected[name], f"cold oracle mismatch: {name}")
                    require(
                        code == (3 if name in ("break", "weaken") else 0),
                        "unexpected decision",
                    )
                    rows[name] = dict(
                        work=metrics, elapsed_ns=elapsed, report=json.loads(raw)
                    )
                require(before.read_bytes() == data["unchanged"], "baseline drift")
                return rows

            measured = run_once(True)
            timing = [run_once(False) for _ in range(repeat)]
            verify_origins(scripts)
            return dict(
                initialization_ns=launches,
                edits={
                    k: dict(
                        work=v["work"],
                        report=v["report"],
                        elapsed_ns=[run[k]["elapsed_ns"] for run in timing],
                    )
                    for k, v in measured.items()
                },
            )
        finally:
            tempfile.tempdir = saved_temp


def run(compiler, scratch, prior, lsp, repeat):
    require(compiler.is_absolute() and compiler.is_file(), "absolute compiler required")
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    require(
        prior.is_absolute() and (prior / "preview_session.py").is_file(),
        "prior script directory required",
    )
    require(1 <= repeat <= 5, "repeat must be between 1 and 5")
    if lsp:
        require(lsp.is_absolute() and lsp.is_dir(), "absolute LSP folder required")
        sys.path.append(str(lsp))
    import incremental_trial as trial

    current = ROOT / "scripts/graph_review"
    drivers = [
        Path(__file__).resolve(),
        HERE / "incremental_trial.py",
        HERE / "edit_trial.py",
        HERE / "measure.py",
        HERE.parent / "kodo/measure_source.py",
    ]

    def pins():
        return dict(
            compiler=file_hash(compiler),
            prior=manifest(prior),
            current=manifest(current),
            drivers={str(p.relative_to(ROOT)): file_hash(p) for p in drivers},
            vera=trial.m.vera_identity(),
            sources={
                lang: {
                    k: "sha256:" + hashlib.sha256(v).hexdigest()
                    for k, v in sources(trial, lang).items()
                }
                for lang in ("semaprax", "vera")
            },
        )

    initial = pins()
    replacements = {}
    for name in CHANGED_TOOLS:
        old, new = initial["prior"].get(name), initial["current"].get(name)
        require(old is not None and new is not None, f"missing pinned tool: {name}")
        if old != new:
            replacements[old] = replacements[new] = "<changed tool:" + name + ">"
    outputs = {}
    for name, scripts in (("prior", prior), ("current", current)):
        command = [
            sys.executable,
            "-I",
            "-B",
            str(Path(__file__).resolve()),
            "--worker",
            "--compiler",
            str(compiler),
            "--scratch",
            str(scratch),
            "--prior-dir",
            str(scripts),
            "--repeat",
            str(repeat),
        ]
        result = subprocess.run(
            command, check=True, stdout=subprocess.PIPE, timeout=420
        )
        outputs[name] = json.loads(result.stdout)
    order = list(sources(trial, "semaprax"))
    require(
        list(outputs["prior"]["edits"]) == sorted(order)
        and list(outputs["current"]["edits"]) == sorted(order),
        "edit inventory mismatch",
    )
    for name in order:
        left, right = outputs["prior"]["edits"][name], outputs["current"]["edits"][name]
        require(
            semantic(left["report"], replacements)
            == semantic(right["report"], replacements),
            f"cross-version disagreement: {name}",
        )
        for row, counts in ((left, (4, 1, 1, 0)), (right, (2, 0, 0, 1))):
            work = row["work"]
            actual = tuple(
                work[k]
                for k in (
                    "tool_inventories",
                    "baseline_deepcopies",
                    "cache_deepcopies",
                    "cache_clones",
                )
            )
            require(actual == counts, f"unexpected work counters: {name}: {actual}")
            raw = (
                json.dumps(
                    row.pop("report"),
                    ensure_ascii=False,
                    allow_nan=False,
                    sort_keys=True,
                    separators=(",", ":"),
                )
                + "\n"
            ).encode()
            row["report_sha256"] = "sha256:" + hashlib.sha256(raw).hexdigest()
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        vera = trial.vera_run(Path(root), sources(trial, "vera"))
    require(pins() == initial, "benchmark input or tool drift")

    return dict(
        schema="semaprax.session-work.v1",
        authority="none",
        prior=outputs["prior"],
        current=outputs["current"],
        vera=vera,
        pins=initial,
        order=order,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch", "prior-dir"):
        parser.add_argument("--" + name, type=Path, required=True)
    parser.add_argument("--lsp-dir", type=Path)
    parser.add_argument("--repeat", type=int, default=2)
    parser.add_argument("--worker", action="store_true", help=argparse.SUPPRESS)
    args = parser.parse_args()
    result = (
        worker(args.compiler, args.scratch, args.prior_dir, args.repeat)
        if args.worker
        else run(args.compiler, args.scratch, args.prior_dir, args.lsp_dir, args.repeat)
    )
    sys.stdout.write(json.dumps(result, sort_keys=True, separators=(",", ":")) + "\n")


if __name__ == "__main__":
    main()
