"""Offline, per-file inventory for the #723 and #724 example projects.

Only the two checked-in codec plans are supported. This reader is for local
measurements and supplies no execution authority or billing evidence.
"""
import argparse
import hashlib
import json
from pathlib import Path
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "scripts"))
from token_measurement import tokenize_all  # noqa: E402

FIXTURES = ("shiftsim-typed-record-successor", "catalog-scoped-record-successor")


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def require(ok, label):
    if not ok:
        raise ValueError(label)


def sources(rows):
    files = {}
    for row in rows:
        path = row["path"]
        data = row["source"].encode()
        require(path not in files and digest(data) == row["sha256"], "duplicate or corrupt source")
        files[path] = data
    return files


def measure(name, data, payloads):
    root = ROOT / "examples" / name
    raw = (root / "semaprax.toml").read_bytes()
    plan = (root / "codec-plan.json").read_bytes()
    selected = tomllib.loads(raw.decode())["modules"]["sources"]
    require(len(set(selected)) == len(selected), "duplicate manifest source")
    bundle = json.loads(data)
    require(bundle["schema"] == "semaprax.json-codec-bundle.v1", "bundle schema")
    require(tomllib.loads(bundle["manifest"]) == tomllib.loads(raw.decode()), "manifest drift")
    original = sources(bundle["authored_sources"])
    candidate = sources(bundle["candidate_sources"])
    require(original.keys() == candidate.keys(), "source closure drift")
    require({p for p in original if not p.startswith("dependencies/")} == set(selected),
            "project source set")
    for path in selected:
        require(original[path] == (root / path).read_bytes(), "authored source drift")
    changed = {path for path in original if original[path] != candidate[path]}
    require(changed == {"src/request.spx", "src/response.spx"}, "mixed output set")
    planned = json.loads(plan)["entries"]
    require(len(planned) == len(bundle["entries"]) == 2, "plan length")
    require({item["source"] for item in planned} == changed, "plan paths")
    for item, entry in zip(planned, bundle["entries"], strict=True):
        path = item["source"]
        require(entry["source_path"] == path and entry["record_id"] == item["record"]
                and entry["profile"] == item["profile"]
                and entry["max_string_bytes"] == item.get("max_string_bytes")
                and entry["max_array_items"] == item.get("max_array_items")
                and entry["authored_sha256"] == digest(original[path])
                and entry["candidate_sha256"] == digest(candidate[path]), "plan entry drift")
    # Keep both the bootstrap entry point and the real command. Each is part
    # of the authoring input. Only the former is in the manifest at this point.
    groups = {
        "original_modules": {p: original[p] for p in selected},
        "other_inputs": {"semaprax.toml": raw, "codec-plan.json": plan,
                         "src/app.command.spx": (root / "src/app.command.spx").read_bytes()},
        "mixed_replacements": {p: candidate[p] for p in sorted(changed)},
        "bundled_dependencies": {p: original[p] for p in sorted(original) if p not in selected},
    }
    inventory = {}
    for group, files in groups.items():
        inventory[group] = {}
        for path, contents in files.items():
            label = f"{name}/{group}/{path}"
            payloads[label] = contents
            inventory[group][path] = {"bytes": len(contents), "sha256": digest(contents)}
    return {"bundle": digest(data), "authored": bundle["authored_project_revision"],
            "candidate": bundle["candidate_project_revision"], "inventory": inventory}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="directory with <example>.json bundles")
    args = parser.parse_args()
    payloads = {}
    rows = {name: measure(name, (args.directory / (name + ".json")).read_bytes(), payloads)
            for name in FIXTURES}
    encodings = tokenize_all(payloads)
    for name, row in rows.items():
        for group, files in row["inventory"].items():
            for path, record in files.items():
                for enc, metadata in encodings.items():
                    record[enc] = metadata["tokens"].pop(f"{name}/{group}/{path}")
    for metadata in encodings.values():
        require(not metadata.pop("tokens"), "unattributed input")
    print(json.dumps({"schema": "semaprax.example-codec-inventory.v1", "encodings": encodings,
                      "examples": rows, "billed_cost": None, "cumulative_authorship": None,
                      "execution_origin_verified": False}, indent=2, sort_keys=True))


if __name__ == "__main__":
    main()
