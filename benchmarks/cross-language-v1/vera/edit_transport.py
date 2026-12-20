"""Measure identical cached-baseline transport for both languages, then replay SEMAPRAX."""

import argparse
from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import edit_trial as study

sys.path.insert(0, str(study.REVIEW))
import edit_packet

m = study.m
require = m.require


def run(compiler, scratch):
    require(
        scratch.is_absolute() and scratch.is_dir(), "expected private absolute scratch"
    )
    original = study.HERE / "edit-local.json"
    data = original.read_bytes()
    report = m.decode(data)
    require(
        report["tools"]["files"]["compiler"] == m.file_hash(compiler)
        and report["tools"]["files"]["driver"] == m.file_hash(Path(study.__file__)),
        "study binding drift",
    )
    counter = m.k.TokenCounter()
    require(
        report["tokenizers"]
        == [counter.identity(name) for name in m.k.PINNED_TOKENIZERS],
        "tokenizer drift",
    )
    rows = {}
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "PATH": "/usr/bin:/bin"}
        for lang, response in (("vera", "vera"), ("semaprax", "compact")):
            sources = study.fixtures(lang)
            cases = {}
            baselines = set()
            for name, (left, right) in study.EDITS.items():
                sample = report["edits"][name]
                require(
                    [sample["before"], sample["after"]] == [left, right], "pair drift"
                )
                before, after = sources[left], sources[right]
                for key in (left, right):
                    require(
                        report["sources"][lang][key] == m.k.cost(counter, sources[key]),
                        "source drift",
                    )
                encoded = edit_packet.pack(before, after)
                require(edit_packet.restore(before, encoded) == after, "lossy edit")
                hex_row = m.decode(encoded)
                hex_row[1] = m.k.sha256(before)
                if lang == "semaprax":
                    base = work / "before.spx"
                    base.write_bytes(before)
                    packet = work / "edit.json"
                    packet.write_bytes(encoded)
                    code, out, err = m.invoke(
                        [
                            sys.executable,
                            "-I",
                            "-B",
                            study.REVIEW / "edit_packet.py",
                            "preview",
                            "--compiler",
                            compiler,
                            "--before",
                            base,
                            "--packet",
                            packet,
                            "--scratch",
                            work,
                            "--profile",
                            "body",
                            "--compact",
                        ],
                        work,
                        env,
                    )
                    require(
                        not err
                        and code
                        == edit_packet.preview.EXIT[sample["semaprax"]["status"]]
                        and out == study.wire(sample["semaprax"])
                        and base.read_bytes() == before
                        and packet.read_bytes() == encoded,
                        "packet replay drift",
                    )
                cases[name] = dict(
                    packet=m.k.cost(counter, encoded),
                    hex_packet=m.k.cost(counter, study.wire(hex_row)),
                    baseline=left if left not in baselines else None,
                )
                baselines.add(left)
            totals = {}
            for unit in ["bytes", *m.k.PINNED_TOKENIZERS]:
                base = sum(report["sources"][lang][key][unit] for key in baselines)
                requests = sum(row["packet"][unit] for row in cases.values())
                replies = report["totals"][response][unit]
                fresh = sum(
                    report["sources"][lang][key][unit]
                    for pair in study.EDITS.values()
                    for key in pair
                )
                totals[unit] = dict(
                    baselines=base,
                    packets=requests,
                    responses=replies,
                    combined=base + requests + replies,
                    hex_total=base
                    + sum(c["hex_packet"][unit] for c in cases.values())
                    + replies,
                    cached_whole=base
                    + sum(
                        report["sources"][lang][key][unit]
                        for _, key in study.EDITS.values()
                    )
                    + replies,
                    fresh_sources=fresh,
                    fresh_total=fresh + replies,
                )
            rows[lang] = dict(cases=cases, totals=totals)
    require(
        original.read_bytes() == data
        and m.file_hash(compiler) == report["tools"]["files"]["compiler"],
        "source or tool drift",
    )
    return dict(
        schema="semaprax.vera-edit-transport.v1",
        authority="none",
        study=m.k.sha256(data),
        driver=m.file_hash(Path(__file__).resolve()),
        codec=m.file_hash(Path(edit_packet.__file__).resolve()),
        languages=rows,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    prior = args.verify.read_bytes() if args.verify else None
    wire = study.wire(run(args.compiler, args.scratch))
    require(prior is None or wire == prior, "replay drift")
    sys.stdout.buffer.write(wire)
