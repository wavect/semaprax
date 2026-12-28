"""Offline recount of whole authored Boolean inputs, with historical outcomes."""
from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path
import sys

ROOT = Path(__file__).resolve().parent
sys.path[:0] = [str(ROOT), str(ROOT.parent / "cross-language-v1")]
import law16_boolean_negation_process_capsule as negation
import law16_boolean_project_edit as edit
import law16_boolean_refactor_cell as refactor
from repair_context.common import CheckedFailure, PINNED_TOKENIZERS, TokenCounter

FIX = ROOT / "fixtures"
NEG = ROOT / "evidence/law16-boolean-negation-process-v2"
REF = ROOT / "evidence/law16-boolean-refactor-cell-v1"
EDIT = ROOT / "evidence/law16-boolean-project-edit-v1"
PINS = {
    FIX / "boolean-negation-pair-v1.json": "824fd1539d6d1ce19daa6bc2a736e897f446c0e405a38839489c9c5cc9640dd7",
    NEG / "manifest.json": "e27943ec14bd7f7f0b2905dbbdcd2c8722c671ef00c8602323b660b6e688cbc7",
    REF / "result.json": "b02331b9223672e6119931df53c76583632408046e15f86fb623e633a9bce5e5",
    EDIT / "result.json": "41adb14d9d462d554833e7288a4bce07753772771006ccf1470b698eea569060",
}
# The refactor law inventory binds the two entry files only. Pin the remaining
# three files independently, and compare them with the actual retained copies.
SUPPORT = {
    "core/core.spx": "79ca3e75303ff52c305458af8c9e81b1ff52da7c7fc0bb994b86e8e017d273a5",
    "tests/tests.spx": "fed58ed7a469fcfd90b3a0c59ef27b44b71d15529cbd522df8088dfdde29e443",
    "semaprax.toml": "95185a19dcdb69bafcffca217fcf84ae45953e821244c2059168756a5aab0717",
}
PROJECT = set(SUPPORT) | {"src/app.spx"}
EDIT_FILES = {
    "bend": {"main.bend", "core.bend", "tests.bend"},
    "semaprax": PROJECT | {"relay/relay.spx"},
}
PROVIDER = {"bend": "core.bend", "semaprax": "core/core.spx"}


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def read(path):
    require(not path.is_symlink() and path.is_file(), f"missing regular file {path}")
    return path.read_bytes()


def tree(path, names):
    require(not path.is_symlink() and path.is_dir(), f"missing input tree {path}")
    paths = list(path.rglob("*"))
    require(not any(p.is_symlink() for p in paths), f"link in {path}")
    actual = {p.relative_to(path).as_posix() for p in paths if not p.is_dir()}
    require(actual == names, f"incomplete or extended scope {path}")
    return {name: read(path / name) for name in sorted(names)}


def authenticated_inputs():
    for path, pin in PINS.items():
        require(digest(read(path)) == pin, f"receipt pin {path}")
    # Reuse the offline raw-stream and command checks. Never execute the
    # historical commands. Only fixed local paths below supply counted bytes.
    statuses = {
        "negation": negation.review(NEG)["status"],
        "refactor": refactor.verify(REF)["status"],
        "edit": edit.review(EDIT)["status"],
    }
    pairs = {}
    inventory = json.loads(read(REF / "law-inventory.json"))
    for state in ("candidate", "attack"):
        bend = FIX / ("bend-boolean-negation-v1.bend" if state == "candidate"
                      else "bend-boolean-negation-law-gaming-v1.bend")
        sem = FIX / "boolean-negation-project-v1" / state
        project = tree(sem, PROJECT)
        program = read(bend)
        for run in ("fresh", "repeat"):
            require(read(NEG / "bend" / state / f"{run}-input.bend") == program,
                    "negation Bend input changed")
            require(tree(NEG / "semaprax" / state / f"{run}-project", PROJECT) == project,
                    "negation Project input changed")
        pairs["negation", state] = {
            "bend": (bend.parent, {bend.name: program}), "semaprax": (sem, project),
        }

        root = FIX / "law16-boolean-refactor-v1"
        name = f"bend-{state}.bend"
        sem = root / f"semaprax-{state}"
        project = tree(sem, PROJECT)
        program = read(root / name)
        require(tree(REF / "inputs" / sem.name, PROJECT) == project and
                read(REF / "inputs" / name) == program, "refactor inputs changed")
        for key, data in (("bend", program), ("semaprax_app", project["src/app.spx"])):
            require(digest(data) == inventory[state][key]["sha256"], "refactor entry drift")
        for leaf, pin in SUPPORT.items():
            require(digest(project[leaf]) == pin, f"refactor support drift {leaf}")
        pairs["refactor", state] = {"bend": (root, {name: program}), "semaprax": (sem, project)}

    for state in ("before", "after", "attack"):
        lanes = pairs["edit", state] = {}
        for lane, names in EDIT_FILES.items():
            path = FIX / "law16-boolean-project-edit-v1" / f"{lane}-{state}"
            files = tree(path, names)
            require(files == tree(EDIT / "inputs" / path.name, names), "edit inputs changed")
            lanes[lane] = path, files
    return statuses, pairs


def changed(before, after, provider):
    require(before.keys() == after.keys(), "edit file set changed")
    names = {k for k in before if before[k] != after[k]}
    require(names == {provider}, "expected only the provider to change")
    return {provider: after[provider]}


def counts(counter, root, files):
    rows = []
    for name, data in sorted(files.items()):
        costs = {key: counter.count(data, key) for key in PINNED_TOKENIZERS}
        rows.append(dict(path=(root / name).relative_to(ROOT).as_posix(),
                         sha256=digest(data), bytes=len(data), **costs))
    total = {key: sum(r[key] for r in rows) for key in ("bytes", *PINNED_TOKENIZERS)}
    return dict(files=rows, total=total)


def compare(counter, pair):
    arms = {lane: counts(counter, *inputs) for lane, inputs in pair.items()}
    sem, bend = arms["semaprax"]["total"], arms["bend"]["total"]
    return dict(**arms, semaprax_minus_bend={k: sem[k] - bend[k] for k in sem})


def report():
    statuses, pairs = authenticated_inputs()
    counter = TokenCounter()
    accepted, rejected = {}, {}
    for (task, state), pair in pairs.items():
        result = compare(counter, pair)
        if state == "attack":
            rejected[task] = result
        else:
            accepted[f"{task}/{state}"] = result
    after = pairs["edit", "after"]
    replaced = {lane: (root, changed(pairs["edit", "before"][lane][1], files, PROVIDER[lane]))
                for lane, (root, files) in after.items()}
    return {
        "schema": "semaprax.bend2-law-benchmark.boolean-source-tokens.v1",
        "bend_commit": edit.BEND_COMMIT,
        "receipts": {p.relative_to(ROOT).as_posix(): pin for p, pin in PINS.items()},
        "reviews": statuses,
        "tokenizers": {name: counter.identity(name) for name in PINNED_TOKENIZERS},
        "accepted": accepted,
        "edit_after_changed_files_only": compare(counter, replaced),
        "rejected_controls": rejected,
        "scope": [
            "Exact file bytes counted separately once, including inline proofs, drivers, comments, tests and manifests. Positive deltas cost SEMAPRAX more.",
            "Negation and refactor compare Bend verdict to selected SEMAPRAX Z3 postcondition. Bend prints both cases. SEMAPRAX main scores false only.",
            "The negation attacks differ in implementation and driver. The SEMAPRAX refactor attack passes ordinary checking but fails the selected Z3 obligation.",
            "Project edit compares ordinary checks and signature refusals. Bend main returns Bool. SEMAPRAX returns i64 and includes a relay and separate tests.",
            "Changed files are complete after-side replacements given retained before sources. No diff encoding or incremental cache claim.",
            "Historical authored fixture proxy only. No tooling, dependency libraries, paths, prompts, retries, provider billing, timing or checked-u32 cells.",
        ],
    }


def render():
    return (json.dumps(report(), indent=2, sort_keys=True, allow_nan=False) + "\n").encode()


def verify(saved, expected):
    require(saved == expected, "source-token receipt differs from full recount")


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    try:
        data = render()
        if args.verify is None:
            sys.stdout.buffer.write(data)
        else:
            verify(read(args.verify), data)
    except (OSError, ValueError, TypeError, KeyError, CheckedFailure) as error:
        parser.error(str(error))


if __name__ == "__main__":
    main()
