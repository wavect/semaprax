"""Reproduce review IX from complete, digest-bound requests on both languages."""

import argparse
import importlib.util
import json
from pathlib import Path
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
spec = importlib.util.spec_from_file_location(
    "rename", HERE.parent / "rename/measure.py"
)
r = importlib.util.module_from_spec(spec)
spec.loader.exec_module(r)
m = r.m
client = r.module("source_check", ROOT / "scripts/source_lines/check.py")
require = m.require


def ordered(rows):
    require(
        [(x["extra_declarations"], x["language"]) for x in rows]
        == [(n, lang) for n in (0, 32) for lang in ("ailang", "semaprax")],
        "history order or length",
    )


def match(prior, observed):
    for key in ("raw", "simultaneous", "resident", "replies", "full_replies"):
        require(prior.get(key) == observed.get(key), "review IX drift: " + key)


def samples(counter, manifest):
    require(len(manifest) == 34, "example count")
    result = []
    for name, digest in sorted(manifest.items()):
        require(
            Path(name).parent == Path("examples") and name.endswith(".spx"),
            "example path",
        )
        path = ROOT / name
        r.resident.regular(path)
        source = path.read_bytes()
        require(m.sha(source) == digest, "example drift")
        raw = m.cost(counter, source)
        dictionary = client.literals.pack(source)
        if dictionary:
            require(client.literals.unpack(dictionary) == source, "dictionary mismatch")
        alternatives = {}
        for token in m.PINNED_TOKENIZERS:
            packet = client.packet.pack(source, counter, token)
            require(client.packet.unpack(packet) == source, "example round trip")
            choices = dict(raw=raw, packet=m.cost(counter, packet))
            if dictionary:
                choices["dictionary"] = m.cost(counter, dictionary)
            key = min(choices, key=lambda k: choices[k][token])
            choices.pop("raw")
            alternatives[token] = dict(selected=key, **choices)
        require(path.read_bytes() == source, "changed example")
        result.append(dict(file=name, raw=raw, alternatives=alternatives))
    return result


def trial(compiler, ailang, work, env, counter, prior):
    lang, n = prior["language"], prior["extra_declarations"]
    states, plan, _ = r.history(lang, n)
    frames = r.checked_frames(states, plan)

    def costs(seq):
        return [m.cost(counter, s) for s in seq]

    replies, _ = r.independent(compiler, ailang, work, env, states, lang, False)
    observed = dict(
        raw=costs(states),
        simultaneous=costs(frames),
        resident=costs([plan]),
        replies=costs(replies),
    )
    if lang == "semaprax":
        full, _ = r.independent(compiler, ailang, work, env, states, lang, True)
        observed["full_replies"] = costs(full)
        path = work / "base.spx"
        path.write_bytes(states[0])
        for mode, expected in [(False, replies), (True, full)]:
            r.compare(r.resident.run(compiler, path, work, plan, mode), expected)
        path.unlink()
    match(prior, observed)
    alternatives = {}
    checked = set()
    for token in m.PINNED_TOKENIZERS:
        options = client.alternatives(states[0], plan, counter, token)
        chosen = client.encode(states[0], plan, counter, token)
        require("packet" in options and chosen in options.values(), "missing request")
        for request in options.values():
            if request in checked:
                continue
            checked.add(request)
            base, reconstructed = client.split(request)
            require(
                base == states[0]
                and reconstructed == plan
                and r.checked_frames(states, reconstructed) == frames,
                "transport drift",
            )
            if lang == "semaprax":
                for mode, expected in [(False, replies), (True, full)]:
                    r.compare(client.run(compiler, work, request, mode), expected)
            else:
                replay, _ = r.independent(
                    compiler,
                    ailang,
                    work,
                    env,
                    r.resident.prepare(base, reconstructed)[0],
                    lang,
                    False,
                )
                require(replay == replies, "AILANG replay drift")
        costs_by_mode = {k: m.cost(counter, v) for k, v in options.items()}
        selected = min(options, key=lambda key: costs_by_mode[key][token])
        require(chosen == options[selected], "choice drift")
        charge = sum(x[token] for x in observed["replies"])
        alternatives[token] = dict(
            **costs_by_mode,
            selected=selected,
            previous=observed["raw"][0][token]
            + observed["resident"][0][token]
            + charge,
            total=counter.count(chosen, token) + charge,
            reply_tokens=charge,
        )
    return dict(
        language=lang, extra_declarations=n, alternatives=alternatives, **observed
    )


def run(compiler, ailang, scratch):
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch")
    paths = dict(
        compiler=compiler,
        ailang=ailang,
        driver=Path(__file__).resolve(),
        client=Path(client.__file__),
        sender=Path(client.__file__).with_name("request.py"),
        tokenizer=ROOT / "scripts/token_measurement.py",
        counter=HERE.parents[1] / "kodo/measure_source.py",
        packet=Path(client.packet.__file__),
        dictionary=Path(client.literals.__file__),
        resident=Path(client.resident.__file__),
        rename=Path(r.__file__),
        edits=Path(r.edits.__file__),
        single=Path(r.edits.client.__file__),
        session=Path(m.__file__),
        ladder=Path(m.ladder.__file__),
        tokens=HERE.parents[1] / "repair_context/common.py",
        examples=HERE / "examples.json",
        prior=HERE.parent / "rename/local.json",
    )
    pins = {k: m.ladder.file_sha(v) for k, v in paths.items()}
    prior = json.loads(paths["prior"].read_bytes(), object_pairs_hook=m.ladder.unique)
    require(
        prior["schema"] == "semaprax.rename-check.v1"
        and pins["ailang"] == prior["tools"]["ailang"],
        "unexpected reference or executable",
    )
    counter = m.TokenCounter()
    identities = [counter.identity(t) for t in m.PINNED_TOKENIZERS]
    require(
        identities == prior["tokenizers"]
        and all(i["package_version"] == "0.12.0" for i in identities),
        "tokenizer drift",
    )
    ordered(prior["rows"])
    examples = samples(
        counter,
        json.loads(paths["examples"].read_bytes(), object_pairs_hook=m.ladder.unique),
    )
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
        rows = [
            trial(compiler, ailang, Path(root), env, counter, row)
            for row in prior["rows"]
        ]
    ordered(rows)
    require(pins == {k: m.ladder.file_sha(v) for k, v in paths.items()}, "tool drift")
    return dict(
        schema="semaprax.source-transfer.v1",
        tools=pins,
        tokenizers=identities,
        rows=rows,
        examples=examples,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(
        json.dumps(
            run(args.compiler, args.ailang, args.scratch), sort_keys=True, indent=2
        )
    )
