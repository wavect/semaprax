#!/usr/bin/env python3
"""Paired SEMAPRAX project lookup with and without project prewarm.

Requires only a trusted SEMAPRAX compiler and private scratch directory.
The Thera fixtures' committed workspace receipt supplies the SEMAPRAX sources;
no upstream runtime, tokenizer, or network access is needed.
"""

import argparse
import json
from pathlib import Path
import tempfile
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import latency
from discovery import c, live, review, read, require


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--trials", type=int, default=6)
    args = parser.parse_args()
    require(
        args.compiler.is_absolute() and args.scratch.is_absolute(),
        "absolute paths required",
    )
    require(1 <= args.trials <= 30, "trials must be 1 through 30")
    prior_bytes = read(c.HERE / "workspace.json", 1 << 20)
    require(c.digest(prior_bytes) == latency.d.PRIOR, "workspace receipt drift")
    prior = live.check.parse_json(prior_bytes.decode())
    tool_hash = review._file_digest(args.compiler)
    tools = {"compiler": args.compiler}
    evidence = {}
    timings = []
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        work = Path(dest)
        for scenario in ("closed-symbol", "open-symbol", "references"):
            for trial in range(args.trials):
                order = (False, True) if trial % 2 == 0 else (True, False)
                for enabled in order:
                    observed, elapsed = latency.lookup(
                        work,
                        tools,
                        prior,
                        True,
                        scenario,
                        project_prewarm=enabled,
                        capture_answer=True,
                    )
                    if scenario in evidence:
                        require(evidence[scenario] == observed, "response drift")
                    evidence[scenario] = observed
                    timings.append(
                        dict(scenario=scenario, trial=trial, prewarm=enabled, **elapsed)
                    )
    require(review._file_digest(args.compiler) == tool_hash, "compiler drift")
    # Raw answers include private absolute scratch URIs. Compare them above,
    # then publish only relative locations and the source digests.
    for row in evidence.values():
        del row["raw_answer"]
    print(
        json.dumps(
            dict(
                schema="semaprax.project-prewarm-measurement.v1",
                compiler=tool_hash,
                trials=args.trials,
                evidence=evidence,
                driver=review._file_digest(Path(__file__).resolve()),
                lookup=review._file_digest(Path(latency.__file__).resolve()),
                timings=timings,
            ),
            sort_keys=True,
        )
    )


if __name__ == "__main__":
    main()
