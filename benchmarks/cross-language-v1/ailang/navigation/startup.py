"""Reapply the review XII timing protocol to the previous and current workers."""

import argparse
import importlib.util
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
BASE = "98b3bce95b8fc782bef96b6b129145ba26ad031e"


def run(compiler, ailang, scratch, previous):
    # Load a private copy of the experiment with this review's manifest.
    spec = importlib.util.spec_from_file_location(
        "outline_startup", HERE.parent / "outline/startup.py"
    )
    experiment = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(experiment)
    experiment.BASE = BASE
    experiment.HERE = HERE
    experiment.PREVIOUS_FILES += ("scripts/editor_lsp/outline.py",)
    experiment.CURRENT_FILES += ("relations", "highlighting", "launch")
    digest = experiment.m.ladder.file_sha
    path = Path(__file__).resolve()
    pin = digest(path)
    result = experiment.run(compiler, ailang, scratch, previous)
    experiment.require(pin == digest(path), "driver drift")
    result["schema"] = "semaprax.navigation-startup.v1"
    result["tools"]["navigation_driver"] = pin
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "scratch", "previous"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(
        json.dumps(
            run(args.compiler, args.ailang, args.scratch, args.previous),
            sort_keys=True,
            indent=2,
        )
    )
