"""Cross-check every grouped benchmark graph against another trusted compiler."""

import argparse
from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import grouped_trial as trial
import graph_batch
import review


def compare(runtime, graph_adapter, library):
    inputs = dict(
        runtime=runtime,
        graph_adapter=graph_adapter,
        library=library,
        graph_module=trial.m.ROOT / "src/cli_driver/graph_batch.rs",
        comparison=Path(__file__).resolve(),
        client=Path(graph_batch.__file__).resolve(),
        fixtures=Path(trial.prior.__file__).resolve(),
    )
    trial.require(
        all(p.is_absolute() and p.is_file() for p in inputs.values()),
        "expected absolute file paths",
    )

    def pins():
        return {key: trial.m.file_hash(path) for key, path in inputs.items()}

    tools = pins()
    cases = {}
    for name in ("repeated", "distinct"):
        sources = list(trial.prior.sources("semaprax", name).values())
        grouped = graph_batch.CompiledGraphs(
            graph_adapter, sources, tools["graph_adapter"]
        )
        rows = []
        for source in sources:
            single, _ = review.compile_snapshot(runtime, source, tools["runtime"])
            candidate, _ = grouped.take(graph_adapter, tools["graph_adapter"], source)
            trial.require(candidate == single, "ordinary and grouped graphs differ")
            rows.append([review.digest(source), review.digest(candidate)])
        cases[name] = rows
    trial.require(tools == pins(), "input drift")
    return dict(
        schema="semaprax.vera-graph-comparison.v1",
        authority="none",
        tools=tools,
        graphs=cases,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("runtime", "graph-adapter", "library"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    sys.stdout.buffer.write(
        review.encode(compare(args.runtime, args.graph_adapter, args.library))
    )
