"""Time matching one-shot and resident executions of the finite grid."""

import argparse
from pathlib import Path
import sys
import tempfile
from time import perf_counter_ns

sys.path.insert(0, str(Path(__file__).resolve().parent))
import campaign_trial as trial
import resident_campaign as resident

review, require = trial.review, trial.require


def pins():
    return {
        Path(module.__file__).name: review._file_digest(Path(module.__file__))
        for module in (
            sys.modules[__name__],
            trial.fixture,
            trial,
            resident,
            resident.preview_worker,
        )
    }


def compare(compiler, scratch):
    require(review._preview_worker.get() is None, "ambient worker")
    tools = pins()
    source = scratch / "case.spx"
    source.write_bytes(trial.fixture.SOURCE)
    timings = []
    baseline = None
    for mode in ("resident", "one-shot", "resident"):
        start = perf_counter_ns()
        if mode == "resident":
            result, counts = resident.generate(compiler, source, scratch)
            require(
                counts == dict(worker_graph=1, worker_interpret=634, worker_trace=0),
                "worker counts",
            )
        else:
            result = trial.campaign.generate(compiler, source, scratch)
        raw = trial.campaign.render(result, False, review.MAX_REPORT)
        compact = trial.campaign.render(result, True, review.MAX_REPORT)
        elapsed = perf_counter_ns() - start
        if baseline is None:
            baseline = (raw, compact)
        require(baseline == (raw, compact), "campaign drift")
        timings.append(dict(mode=mode, elapsed_ns=elapsed))
    evidence = trial.summarize(*baseline)
    require(pins() == tools, "driver drift")
    return dict(
        schema="semaprax.resident-grid-trial.v1",
        authority="none",
        tools=tools,
        samples=timings,
        graph_calls=1,
        interpreter_calls=634,
        evidence=evidence,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    require(
        args.compiler.is_absolute() and args.scratch.is_absolute(),
        "absolute paths required",
    )
    with tempfile.TemporaryDirectory(dir=args.scratch) as root:
        saved = tempfile.tempdir
        try:
            tempfile.tempdir = root
            result = compare(args.compiler, Path(root))
        finally:
            tempfile.tempdir = saved
    sys.stdout.buffer.write(review.encode(result))


if __name__ == "__main__":
    main()
