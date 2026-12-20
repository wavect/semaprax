"""Price a source-bound simultaneous rename, type error and repair."""

import argparse
import importlib.util
import json
from pathlib import Path
import tempfile
import time

HERE = Path(__file__).resolve().parent


def module(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    value = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(value)
    return value


resident = module("resident", HERE.parents[3] / "scripts/check_edits/resident.py")
edits = module("edits", HERE.parent / "edits/measure.py")
m = edits.m
require = m.require


def source(language, count, name, argument):
    require(language in ("ailang", "semaprax") and count in (0, 32), "unknown workload")
    if language == "ailang":
        pad = "".join(f"pure func pad{i}() -> int {{ {i} }}\n" for i in range(count))
        text = f"""module probe
pure func {name}(x: int) -> int {{ x }}
{pad}export pure func main() -> int {{ {name}({argument}) + {name}(2) }}
"""
    else:
        pad = "".join(
            f'@id("pad.{i}") fn pad{i}() -> i64 {{ {i} }}\n' for i in range(count)
        )
        text = f"""module probe;
@id("probe.value") fn {name}(x: i64) -> i64 {{ x }}
{pad}@id("app.main") fn main() -> i64 {{ {name}({argument}) + {name}(2) }}
"""
    return text.encode()


def history(language, count):
    states = [
        source(language, count, name, arg)
        for name, arg in [
            ("score", "1"),
            ("estimate", "1"),
            ("estimate", "true"),
            ("estimate", "1"),
        ]
    ]
    # Derive the selected locations independently of the client decoder.
    original = states[0]
    starts = [i for i in range(len(original)) if original.startswith(b"score(", i)]
    require(len(starts) == 3, "unexpected rename sites")
    offset = states[1].index(b"estimate(1)") + len("estimate(")
    changes = [
        [[i, i + 5, "estimate"] for i in starts],
        [[offset, offset + 1, "true"]],
        [[offset, offset + 4, "1"]],
    ]
    plan = resident.encode([m.sha(original), *changes])
    cover = resident.encode(
        [
            m.sha(original),
            *[[edits.client.patch(a, b)[1:]] for a, b in zip(states, states[1:])],
        ]
    )
    return states, plan, cover


def checked_frames(states, plan):
    require(
        len(states) == 4 and states[1] == states[3] and len(set(states)) == 3,
        "invalid history",
    )
    actual, frames = resident.prepare(states[0], plan)
    require(actual == states and len(frames) == len(states), "candidate mismatch")
    return frames


def compare(actual, expected):
    require(
        len(expected) == 4 and all(expected) and actual == (1, b"".join(expected)),
        "changed result or incomplete history",
    )


def independent(compiler, ailang, work, env, states, language, full):
    results = []
    elapsed = []
    for i, data in enumerate(states):
        invalid = i == 2
        if language == "ailang":
            target = work / "probe.ail"
            target.write_bytes(data)
            rc, reply, ns = m.cold([ailang, "check", "--json", target.name], work, env)
            require(target.read_bytes() == data, "file changed")
            target.unlink()
            doc = json.loads(reply, object_pairs_hook=m.ladder.unique)
            require(
                doc["file"] == "probe.ail"
                and doc["passed"] is (not invalid)
                and len(doc["errors"]) == doc["error_count"] == int(invalid)
                and (
                    not invalid or "type error" in doc["errors"][0]["message"].lower()
                ),
                "AILANG result drift",
            )
        else:
            flag = "--batch-json" if full else "--brief-json"
            request = m.wire([data.decode()]) if full else data
            rc, reply, ns = m.cold([compiler, "check", flag], work, env, request)
            code = (
                resident.full_line(reply, data) if full else resident.brief_line(reply)
            )
            require(
                code == rc and (not invalid or b"SPX-T205" in reply),
                "SEMAPRAX diagnostic drift",
            )
        require(
            rc == int(invalid) and reply.endswith(b"\n"), "unexpected check outcome"
        )
        results.append(reply)
        elapsed.append(ns)
    require(results[1] == results[3], "repair drift")
    return results, elapsed


def require_prior(prior, states, frames, replies, costs):
    require(
        len(states) == len(frames) == len(replies) == 4
        and [m.sha(s) for s in states] == prior["source_sha256"]
        and costs(states) == prior["full"]
        and costs(replies) == prior["replies"]
        and costs(frames) == prior["edit"],
        "review VIII source or response drift",
    )


def original_edits(compiler, ailang, scratch, reference, counter, costs):
    result = []
    old = json.loads(reference.read_bytes())
    require([r["case"] for r in old["rows"]] == ["tiny", "longer"], "prior workload")
    for (name, spx, ail), prior in zip(edits.cases(), old["rows"], strict=True):
        require(name == prior["case"], "prior case drift")
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            work = Path(root)
            env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
            for lang, base in [("ailang", ail), ("semaprax", spx)]:
                states, patches = edits.states(base)
                frames = [resident.encode([base.decode()])] + [
                    resident.encode(p) for p in patches
                ]
                plan = resident.encode([m.sha(base), *[[p[1:]] for p in patches]])
                reconstructed, _ = resident.prepare(base, plan)
                require(reconstructed == states, "prior source mismatch")
                if lang == "ailang":
                    replies = [
                        edits.ailang_check(ailang, work, env, v, i != 1)
                        for i, v in enumerate(states)
                    ]
                else:
                    replies = [
                        edits.brief_check(compiler, work, env, v, i != 1)
                        for i, v in enumerate(states)
                    ]
                    path = work / "base.spx"
                    path.write_bytes(base)
                    compare(resident.run(compiler, path, work, plan, False), replies)
                require_prior(prior[lang], states, frames, replies, costs)
                result.append(
                    dict(
                        case=name,
                        language=lang,
                        base=m.cost(counter, base),
                        resident=m.cost(counter, plan),
                        replies=costs(replies),
                        previous=prior[lang]["selected"],
                    )
                )
    return result


def run(compiler, ailang, scratch):
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = dict(
        compiler=compiler,
        ailang=ailang,
        driver=Path(__file__).resolve(),
        client=Path(resident.__file__),
        single=Path(edits.client.__file__),
        edits=Path(edits.__file__),
        session=Path(m.__file__),
        reference=m.LADDER / "local.json",
        prior=HERE.parent / "edits" / "local.json",
    )
    pins = {k: m.ladder.file_sha(v) for k, v in files.items()}
    require(
        pins["ailang"]
        == json.loads(files["reference"].read_bytes())["tools"]["ailang"],
        "unexpected AILANG executable",
    )
    counter = m.TokenCounter()
    identities = [counter.identity(t) for t in m.PINNED_TOKENIZERS]
    require(
        all(t["package_version"] == "0.12.0" for t in identities), "tokenizer version"
    )

    def costs(seq):
        return [m.cost(counter, s) for s in seq]

    rows = []
    for count in (0, 32):
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            work = Path(root)
            env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
            data = {}
            for lang in ("ailang", "semaprax"):
                states, plan, cover = history(lang, count)
                frames = checked_frames(states, plan)
                checked_frames(states, cover)
                data[lang] = (states, plan)
                row = dict(
                    language=lang,
                    extra_declarations=count,
                    raw=costs(states),
                    simultaneous=costs(frames),
                    resident=costs([plan]),
                    cover=costs([cover]),
                )
                if lang == "semaprax":
                    spx_path = work / "base.spx"
                    spx_path.write_bytes(states[0])
                    row["batch_requests"] = costs(
                        [m.wire([s.decode()]) for s in states]
                    )
                rows.append(row)
            trial = []
            baseline = {}
            for repeat in range(4):
                timings = {}
                lanes = ["ailang", "full", "stream", "brief"]
                for lane in lanes[repeat:] + lanes[:repeat]:
                    lang = "ailang" if lane == "ailang" else "semaprax"
                    states, plan = data[lang]
                    if lane == "stream":
                        start = time.monotonic_ns()
                        session = resident.run(compiler, spx_path, work, plan, True)
                        timings[lane] = time.monotonic_ns() - start
                    else:
                        replies, ns = independent(
                            compiler, ailang, work, env, states, lang, lane == "full"
                        )
                        require(
                            baseline.setdefault(lane, replies) == replies,
                            "changed replies",
                        )
                        timings[lane] = ns
                compare(session, baseline["full"])
                trial.append(timings)
            for a, b in zip(baseline["brief"], baseline["full"], strict=True):
                m.brief(a, m.decode(b)["items"][0])
            compare(
                resident.run(compiler, spx_path, work, data["semaprax"][1], False),
                baseline["brief"],
            )
            rows[-2]["replies"] = costs(baseline["ailang"])
            rows[-1]["replies"] = costs(baseline["brief"])
            rows[-1]["full_replies"] = costs(baseline["full"])
            rows[-1]["wall_ns"] = trial
    prior_rows = original_edits(
        compiler, ailang, scratch, files["prior"], counter, costs
    )
    require(pins == {k: m.ladder.file_sha(v) for k, v in files.items()}, "tool drift")
    return dict(
        schema="semaprax.rename-check.v1",
        tools=pins,
        tokenizers=identities,
        rows=rows,
        prior_rows=prior_rows,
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
