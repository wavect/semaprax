"""Count a stated local edit conversation, including setup and replay traffic."""

from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import edit_trial as study
import incremental_trial

sys.path.insert(0, str(study.REVIEW))
import edit_packet
import multi_edit
import preview_wire


def run():
    raw = (study.HERE / "edit-local.json").read_bytes()
    pin = study.m.k.sha256(raw)
    # Full reports are represented by their measured costs in this archive.
    study.require(
        pin
        == "sha256:b0c096890f6d9a36fa0e764571381f095524068f4f7baabdc51f5a0e27c74abd",
        "edit archive drift",
    )
    capture = study.m.decode(raw)
    counter = study.m.k.TokenCounter()
    tokens = [counter.identity(t) for t in study.m.k.PINNED_TOKENIZERS]
    study.require(
        capture["schema"] == "semaprax.vera-edit-trial.v1"
        and capture["authority"] == "none"
        and tokens == capture["tokenizers"]
        and set(capture["edits"]) == set(study.EDITS),
        "capture or tokenizer drift",
    )
    source = study.fixtures("semaprax")
    rows = {}
    for name, (left, right) in study.EDITS.items():
        before, after = source[left], source[right]
        sample = capture["edits"][name]
        study.require(
            (sample["before"], sample["after"]) == (left, right), "pair drift"
        )
        for key in (left, right):
            study.require(
                capture["sources"]["semaprax"][key]
                == study.m.k.cost(counter, source[key]),
                "source drift",
            )
        one, multi = edit_packet.pack(before, after), multi_edit.pack(before, after)
        study.require(multi_edit.restore(before, multi) == after, "edit drift")
        reply = study.wire(capture["edits"][name]["semaprax"])
        study.require(
            sample["semaprax"]["full"] == sample["costs"]["full"]["sha256"]
            and study.m.k.cost(counter, reply) == sample["costs"]["compact"],
            "receipt or response drift",
        )
        packed = preview_wire.pack(reply)
        study.require(preview_wire.unpack(packed) == reply, "reply drift")
        rows[name] = {
            k: study.m.k.cost(counter, v)
            for k, v in [
                ("baseline", before),
                ("single", one),
                ("multi", multi),
                ("reference", sample["semaprax"]["full"].encode("ascii")),
                ("compact", reply),
                ("packed", packed),
            ]
        }
        rows[name]["full"] = sample["costs"]["full"]
    # Two distant body insertions in the same eight-function fixture.
    before = incremental_trial.sources("semaprax")["unchanged"]
    after = before.replace(b"    x\n", b"    x + 0\n", 1)
    head, sep, tail = after.rpartition(b"    x\n")
    study.require(bool(sep), "missing separated fixture")
    after = head + b"    x + 0\n" + tail
    packet = multi_edit.pack(before, after)
    study.require(multi_edit.restore(before, packet) == after, "separated edit drift")
    separated = {
        k: study.m.k.cost(counter, v)
        for k, v in [
            ("baseline", before),
            ("single", edit_packet.pack(before, after)),
            ("multi", packet),
        ]
    }
    schemas = {
        name: study.m.k.cost(counter, (study.REVIEW / path).read_bytes())
        for name, path in [
            ("multi", "MULTI_EDIT.md"),
            ("packed", "PREVIEW.md"),
            ("local", "LOCAL_REPLAY.md"),
            ("reference", "AGENT_TRANSPORT.md"),
        ]
    }
    totals = {}
    for unit in ("bytes", *study.m.k.PINNED_TOKENIZERS):
        # Each pair is independent. A full receipt is retained locally before
        # this window. Compare uploading it with a local content check.
        totals[unit] = {}
        for request in ("single", "multi"):
            for response in ("compact", "packed"):
                live = sum(
                    r["baseline"][unit] + r[request][unit] + r[response][unit]
                    for r in rows.values()
                )
                replay = sum(
                    r["baseline"][unit]
                    + r[request][unit]
                    + r["full"][unit]
                    + r[response][unit]
                    for r in rows.values()
                )
                setup = (schemas["multi"][unit] if request == "multi" else 0) + (
                    schemas["packed"][unit] if response == "packed" else 0
                )
                local = replay + sum(
                    r["reference"][unit] - r["full"][unit] for r in rows.values()
                )
                totals[unit][request + "_" + response] = {
                    "local_cold_with_replay": schemas["local"][unit]
                    + setup
                    + live
                    + local,
                    "local_additional_batch_with_replay": live + local,
                    "local_replay_only": local,
                    "cold_with_replay": setup + live + replay,
                    "additional_batch_with_replay": live + replay,
                    "setup": setup,
                    "live_only": live,
                    "replay_only": replay,
                }
        baseline = totals[unit]["single_compact"]
        for item in totals[unit].values():
            # Compare the same storage assumption in both arms. Common
            # local reference setup cancels out of the break-even point.
            for prefix in ("", "local_"):
                key = prefix + "additional_batch_with_replay"
                saving = baseline[key] - item[key]
                item[prefix + "first_cheaper_batch"] = (
                    item["setup"] // saving + 1 if saving > 0 else None
                )
        reference = schemas["reference"][unit]
        selected = totals[unit]["multi_packed"]
        for prefix in ("", "local_"):
            key = prefix + "additional_batch_with_replay"
            selected[prefix + "reference_first_batch"] = selected[key] + reference
            saving = baseline[key] - selected[key]
            selected[prefix + "reference_first_cheaper_batch"] = (
                reference // saving + 1 if saving > 0 else None
            )
    return {
        "capture": pin,
        "schema": "semaprax.edit-conversation-cost.v1",
        "authority": "none",
        "assumptions": "Independent baseline per case. Fresh replay transfers a previously retained full report or only its ASCII digest when a copy is already on the verifier. Each arm returns the selected response. Initial production or transfer of that full report is outside this window. Setup counts the entire local MULTI_EDIT.md, LOCAL_REPLAY.md or PREVIEW.md once for applicable modes. The alternative reference counts AGENT_TRANSPORT.md alone for the combined mode. The single/compact baseline assumes its interface already known. No CLI flags, framing, paths or model conversation.",
        "tokenizers": tokens,
        "schema_cost": schemas,
        "cases": rows,
        "separated_request_only": separated,
        "totals": totals,
    }


if __name__ == "__main__":
    sys.stdout.buffer.write(study.wire(run()))
