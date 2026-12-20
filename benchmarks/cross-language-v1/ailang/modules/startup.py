"""Reapply the editor timing protocol to pinned and current module workers."""

import argparse
import importlib.util
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
BASE = "8c9b4a5561b6ab06a45536428b372a0430bcac92"


def run(compiler, ailang, scratch, previous):
    spec = importlib.util.spec_from_file_location(
        "outline_startup", HERE.parent / "outline/startup.py"
    )
    experiment = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(experiment)
    experiment.BASE = BASE
    experiment.HERE = HERE
    experiment.PREVIOUS_FILES += tuple(
        "scripts/editor_lsp/" + name + ".py"
        for name in ("outline", "launch", "relations", "highlighting")
    )
    experiment.CURRENT_FILES += (
        "launch",
        "relations",
        "highlighting",
        "modules",
        "group",
        "module_context",
    )
    digest = experiment.m.ladder.file_sha
    pin = digest(Path(__file__).resolve())
    result = experiment.run(compiler, ailang, scratch, previous)
    experiment.require(pin == digest(Path(__file__).resolve()), "driver drift")
    result["schema"] = "semaprax.modules-startup.v1"
    result["tools"]["modules_driver"] = pin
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
