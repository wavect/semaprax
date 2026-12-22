"""Offline cross-check of the pinned Vera XV timings and linked image study."""

from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import audit_startup as previous
import parallel_trial as trial
import startup_cost as cost
from startup_cost import HERE, GRAPH, ROOT, digest, read, require, same

PINS = {
    "build": "3973f1749dbce1f0caa50e5d7e72b3bd7ab85bee22e103b60978153a1ef9e6ad",
    "cli": "7975872f87955851f85695a2f9ea1abda6ec7f55e79addaec3b4412b51ecbfb7",
    "cost": "92415b7462f5b950c1e17a945b9900f64f1321ca106dbd06b3edc8e787183c4d",
    "launch": "87baa8a5fb8c0115663a11fcfd7c684ebd659275dc9679359b53b6dfb9587f41",
    "session": "53a267119a8cdc440f4da936f7273235e7776642ef65a338da27bebdbf0851cf",
    "native": "1bdea5a47f06b7f18362ce662a305e89b9f2c953531cf4d3d328066536fbb831",
}


def captures():
    return {
        key: read(
            previous.PROOF / "study-v4.json"
            if key == "native"
            else HERE / f"parallel-{key}.json",
            "sha256:" + pin,
        )
        for key, pin in PINS.items()
    }


def check_launch(launch, build, tools, prior):
    same(launch["schema"], "semaprax.worker-startup.v1", "launch schema")
    worker = tools["compiler"]
    source = digest((GRAPH / "preview_worker.rs").read_bytes())
    same(launch["compiler"], worker, "wrong timed worker")
    same(launch["source"], source, "worker source drift")
    same(launch["timer"], digest(Path(trial.__file__).read_bytes()), "timer drift")
    same(launch["summary"], trial.summary(launch["rows"]), "startup summary drift")
    # Only the private worker changed. Compiler, probe and linked library
    # are the same artifacts used by the earlier study.
    expected = dict(
        prior,
        compiler=worker,
        inputs=dict(prior["inputs"], worker=source),
        binaries=dict(prior["binaries"], worker=worker),
    )
    same(build, expected, "unexpected build change")
    same(build["inputs"]["semaprax"], tools["library"], "library mismatch")
    same(build["binaries"]["cli"], tools["cli"], "CLI mismatch")


def check_native(doc, prior, cli):
    same(doc["schema"], "semaprax.darwin-countdown.v4", "study version")
    same(doc["profile"], "linked-arm64-countdown.v4", "study profile")
    same(doc["tools"]["compiler"], cli, "compiler drift")
    same(doc["whole_backend_proved"], False, "study scope")
    same(doc["authority"], "none", "study authority")
    # File names are fixed by the checker, never chosen by a report.
    paths = {
        name: previous.PROOF / name
        for name in (
            "verify.py",
            "transfer.py",
            "arena.py",
            "entry.py",
            "exit_path.py",
            "decode.py",
            "machine.py",
            "state.py",
            "macho.py",
            "Countdown.lean",
            "Transfer.lean",
            "Return.lean",
            "Frame.lean",
            "Exhaustion.lean",
            "Arena.lean",
            "Entry.lean",
            "Exit.lean",
            "Runtime.lean",
            "Outcome.lean",
        )
    }
    paths["check.py"] = ROOT / "scripts/verification_audit/check.py"
    same(
        doc["tools"]["validation"],
        {n: digest(p.read_bytes()) for n, p in paths.items()},
        "proof source drift",
    )
    same(len(doc["cases"]), 6, "incomplete native study")
    for row, old in zip(doc["cases"], prior["cases"], strict=True):
        # The same executable must retain the previous text and whole-file
        # digests, source identity, interpreter decision and native outcome.
        for key in (
            "entry",
            "helper",
            "text",
            "linked",
            "input",
            "outcome",
            "native",
            "validation",
        ):
            same(row[key], old[key], "native case drift")
        block = row["linked_transfer"]
        for key in (
            "helper",
            "block_offset",
            "words",
            "frame_words",
            "return_words",
            "status_words",
        ):
            same(block[key], old["linked_transfer"][key], "helper changed")
        initial = block["initial"]
        arena = block["arena"]
        same(initial["argument"], row["validation"]["argument"], "wrong main argument")
        same(initial["entry"], row["entry"], "entry mismatch")
        same(initial["helper"], row["helper"], "callee mismatch")
        same(initial["continuation"], row["entry"] + 120, "wrong continuation")
        same(len(initial["words"]), 30, "main prefix length")
        same(
            initial["words"][28], 0x52800001 + initial["argument"] * 32, "bad immediate"
        )
        same(arena["domain"], "semaprax.runtime.v1", "depth domain")
        same(arena["schema"], "semaprax.status.v1", "status schema")
        same(len(arena["push_words"]), 85, "missing push words")
        same(arena["utf8"], arena["push"] + 340, "validator location")
        same(len(arena["ascii_words"]), 12, "ASCII path length")
        same(
            arena["push_words"][81:84],
            [0xB90026F8, 0x52800020, 0xB90002D8],
            "token publication",
        )
        final = block["exit"]
        same(final["entry"], initial["entry"], "wrong exit image")
        same(final["guard_slot"], initial["guard_slot"], "wrong guard")
        require(
            len(final["words"]) == len({addr for addr, _ in final["words"]}) == 60,
            "exit locations",
        )
        same(dict(final["words"])[0x188], 0xD65F03C0, "wrong main return")
        same(
            final["imports"]["_strcmp"],
            arena["imports"]["_strcmp"],
            "different comparison stubs",
        )
        same(
            final["formats"]["domain"],
            list(b"semaprax.runtime.v1\0"),
            "exit domain drift",
        )


def audit(data):
    old = previous.captures()
    previous.audit(old)
    tools = data["cli"]["tools"]
    check_launch(
        data["launch"], data["build"], tools, old["phases"]["optimized"]["build"]
    )
    same(
        data["cost"],
        cost.audit(
            data["session"],
            data["cli"],
            read(HERE / "resident-session.json", cost.SESSION),
        ),
        "paired cost drift",
    )
    check_native(data["native"], old["native"], tools["cli"])
    same(data, captures(), "archive drift")


if __name__ == "__main__":
    try:
        audit(captures())
    except (ValueError, TypeError, KeyError, IndexError, OSError) as exc:
        sys.exit(f"study refused: {exc}")
    print("Verified 10 launch pairs, 6 Vera timing pairs and 6 linked native cases.")
