"""Price complete resident requests against both archived feedback histories."""

import importlib.util
import json
from pathlib import Path

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("feedback", HERE / "measure.py")
feedback = importlib.util.module_from_spec(spec)
spec.loader.exec_module(feedback)
m = feedback.m
r = feedback.r.resident
sender = feedback.r.module("sender", HERE.parents[3] / "scripts/check_edits/sender.py")
RECEIPTS = {
    "local.json": "d89ef35bb31f4280abdffd85ece4eb39e520fb0a2d7c14d7f2168abb43cd03e8",
    "replay.json": "faf428139bd80e0f2d910a2d0b2fca3b1fc877571dd264618adec3f666eaae89",
}


def authenticate(states, frames):
    for name, pin in RECEIPTS.items():
        raw = (HERE / name).read_bytes()
        m.require(m.sha(raw) == "sha256:" + pin, "historical receipt drift")
        old = json.loads(raw)
        m.require(len(states) == len(frames) == 32, "incomplete history")
        m.require(list(map(m.sha, states)) == old["source_sha256"]["semaprax"], "state drift")
        m.require(list(map(m.sha, frames)) == old["frame_sha256"], "frame drift")


def plans(states, original):
    base = states[0]
    changes = [r.decode(frame)[1] for frame in original[1:]]
    before = r.encode([r.digest(base), *changes])
    m.require(r.prepare(base, before) == (states, original), "original replay")
    after = sender.session(base, states[1:])
    restored, frames = r.prepare(base, after)
    m.require(restored == states and frames[0] == original[0], "candidate replay")
    for new, old in zip(frames, original, strict=True):
        m.require(len(new) <= len(old), "larger candidate frame")
    return {
        "client_candidates": [r.encode([s.decode() for s in states[1:]])],
        "cover_plan": [before],
        "sender_plan": [after],
        "cover_wire": original,
        "sender_wire": frames,
    }


def run():
    states, frames = feedback.history("semaprax")
    authenticate(states, frames)
    tiny = [b"abc", b"zbc"]
    samples = {
        "feedback": plans(states, frames),
        "tiny": plans(tiny, [r.encode(["abc"]), r.encode([m.sha(tiny[0]), [[0, 1, "z"]]])]),
    }
    counter = m.TokenCounter()
    identities = {name: counter.identity(name) for name in sorted(m.PINNED_TOKENIZERS)}
    m.require(all(t["package_version"] == "0.12.0" for t in identities.values()), "version drift")

    def count(messages):
        # Encode each complete LF-framed message independently. No BPE merges
        # can span a reply boundary in the interactive protocol.
        return {
            "messages": len(messages),
            "sha256": m.sha(b"".join(messages)),
            "bytes": sum(map(len, messages)),
            **{name: sum(counter.count(value, name) for value in messages) for name in identities},
        }

    return {
        "schema": "semaprax.resident-request-cost.v1",
        "receipts": RECEIPTS,
        "tokenizers": identities,
        "inputs": {p.name: m.sha(p.read_bytes()) for p in (
            Path(__file__), HERE / "measure.py", Path(sender.__file__), Path(r.__file__),
        )},
        "samples": {
            task: {name: count(values) for name, values in sample.items()}
            for task, sample in samples.items()
        },
    }


if __name__ == "__main__":
    print(json.dumps(run(), sort_keys=True, indent=2))
