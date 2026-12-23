#!/usr/bin/env python3
"""How many broken sources does the grammar refuse (#3009)?

  negative.py SEMAPRAX

From 200 committed sources, one token is deleted, and in a second copy two
neighbors are swapped. The copies that SEMAPRAX refuses with a parse error are
the negative corpus, beside the committed files that it refuses the same way.
The sample is the same for the same committed files.
"""

import collections
import json
import pathlib
import random
import re
import subprocess
import sys
import tempfile

import check
import gbnf_reader
import test_grammar

ROOT = check.HERE.parents[1]


def parse_error(compiler, path):
    """The code of the first parse error, or None."""
    run = subprocess.run(
        [compiler, "fmt", str(path), "--check", "--json"],
        capture_output=True,
        text=True,
        timeout=60,
    )
    found = re.search(r'"code":\s*"(SPX-P\d+)"', run.stdout + run.stderr)
    return found and found[1]


def mutants(source, words, rng):
    stream, bad = check.tokens(source, words)
    if stream is None or len(stream) < 3:
        return
    _, text, at = stream[rng.randrange(len(stream))]
    yield "delete", source[:at] + source[at + len(text) :]
    pairs = [(a, b) for a, b in zip(stream, stream[1:]) if a[1] != b[1]]
    (_, first, at), (_, second, then) = pairs[rng.randrange(len(pairs))]
    between = source[at + len(first) : then]
    yield "swap", source[:at] + second + between + first + source[then + len(second) :]


def main(compiler):
    listed = subprocess.check_output(["git", "ls-files", "*.spx"], cwd=ROOT, text=True)
    paths = [ROOT / name for name in listed.splitlines()]
    words = set()
    for tree in check.rules().values():
        check.literals(tree, words)
    productions = gbnf_reader.read((check.HERE / "semaprax.gbnf").read_text())
    empty, _ = gbnf_reader.empty_and_left(productions)

    def refused(source):
        return gbnf_reader.recognize(productions, empty, source) is not None

    rng = random.Random(3009)
    counts = collections.Counter()
    for name in sorted(test_grammar.INVALID):
        if parse_error(compiler, ROOT / name):
            counts["committed", "broken"] += 1
            counts["committed", "refused"] += refused((ROOT / name).read_text())
    small = [
        p
        for p in paths
        if p.stat().st_size <= 8192 and str(p.relative_to(ROOT)) not in test_grammar.INVALID
    ]
    rng.shuffle(small)
    taken = 0
    with tempfile.TemporaryDirectory(dir=ROOT / "target") as directory:
        copy = pathlib.Path(directory) / "mutant.spx"
        for path in small:
            if taken == 200:
                break
            if parse_error(compiler, path):
                continue
            taken += 1
            for kind, source in mutants(path.read_text(), words, rng):
                copy.write_text(source)
                counts[kind, "made"] += 1
                code = parse_error(compiler, copy)
                if not code:
                    continue
                hit = refused(source)
                counts[kind, "broken"] += 1
                counts[kind, "refused"] += hit
                counts["code", code] += 1
                counts["admitted", code] += not hit
                if not hit:
                    print(f"admitted {code} {kind} {path.relative_to(ROOT)}", file=sys.stderr)
    for kind in ("committed", "delete", "swap"):
        broken, hit = counts[kind, "broken"], counts[kind, "refused"]
        share = 100 * hit / broken if broken else 0
        print(f"{kind}: {counts[kind, 'made']} made, {broken} parse errors, {hit} refused ({share:.1f}%)")
    codes = sorted(c for k, c in counts if k == "code")
    print(json.dumps({c: [counts["admitted", c], counts["code", c]] for c in codes}))


if __name__ == "__main__":
    main(str(pathlib.Path(sys.argv[1]).resolve()))
