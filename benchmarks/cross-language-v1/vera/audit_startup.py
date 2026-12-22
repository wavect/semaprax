"""Cross-check the archived Vera XIV study without invoking a compiler."""

from pathlib import Path
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))
import startup_cost as cost
from startup_cost import GRAPH, HERE, ROOT, digest, identity, read, require, same

PROOF = ROOT / "proofs/darwin-countdown"
ARCHIVE = {
    "phases": "1aa698e4809ac159abe23121ff685e4cfbba782695d8397fa466c7d086cff212",
    "session": "e75649991f3b359940ce4c1513d6b4a4c70073cd2b244f61218d1ca32c092f7f",
    "cli": "6104536a43701c45f2a1634cbda5621ed6e9e77c6958dafa577ef17d5c33cc95",
    "cost": "d2d372147620aa73589b0a76f0b8a08c1543edd63772b084d9f4f0ea09d36e4d",
    "native": "256f9dca7f24dfefacfb2570c9f572b70239e6945c8f6bef7d7acbe7f3b9c977",
}


def captures():
    return {
        k: read(
            PROOF / "study-v3.json" if k == "native" else HERE / f"startup-{k}.json",
            "sha256:" + pin,
        )
        for k, pin in ARCHIVE.items()
    }


def phases(doc, tools):
    same(doc["schema"], "semaprax.first-graph-comparison.v1", "probe schema")
    paths = dict(
        builder=GRAPH / "build_worker.py",
        worker=GRAPH / "preview_worker.rs",
        probe=GRAPH / "first_graph.rs",
        fixture=HERE / "recursion/good.spx",
        cli=ROOT / "src/main.rs",
        cli_driver=ROOT / "src/cli_driver.rs",
        manifest=ROOT / "Cargo.toml",
        lock=ROOT / "Cargo.lock",
    )
    pins = {k: digest(v.read_bytes()) for k, v in paths.items()}
    # The archive belongs to 51be3b928. Its worker and proof generator
    # differ from the live checkout and are identified by their exact pins.
    pins["worker"] = cost.XIV_WORKER
    graphs = set()
    for profile in ("development", "optimized"):
        group = doc[profile]
        build = group["build"]
        for name, pin in pins.items():
            same(build["inputs"][name], pin, "build source drift")
        same(build["compiler"], build["binaries"]["worker"], "worker mismatch")
        require(len(group["runs"]) == 3, "missing probe run")
        for run in group["runs"]:
            same(run["source"], pins["fixture"], "fixture drift")
            graphs.add(identity(run["graph"]))
            require(len(run["samples"]) == 6, "missing probe sample")
            for sample in run["samples"]:
                require(
                    set(sample) == {"parse_ns", "verify_ns", "graph_ns"}
                    and all(type(v) is int and v > 0 for v in sample.values()),
                    "invalid probe timing",
                )
    require(len(graphs) == 1, "graph drift")
    build = doc["optimized"]["build"]
    same(build["compiler"], tools["compiler"], "wrong measured worker")
    same(build["binaries"]["cli"], tools["cli"], "wrong measured CLI")
    same(build["inputs"]["semaprax"], tools["library"], "wrong library")


def native(doc, cli):
    same(doc["tools"]["compiler"], cli, "wrong native compiler")
    same(doc["whole_backend_proved"], False, "wrong proof scope")
    same(doc["profile"], "linked-arm64-countdown.v3", "wrong native profile")
    prior = {
        "transfer.py": "sha256:3b2a42aa07337bfc0d5a5c74fb7179d7c59562a0018757f7509544080c100614",
        "verify.py": "sha256:29308598e4bc1002087f698f55348252cb20b2c95a8b47536cf970089d3a9b83",
    }
    for name in (
        "Countdown.lean",
        "Transfer.lean",
        "Return.lean",
        "Frame.lean",
        "Exhaustion.lean",
        "transfer.py",
        "verify.py",
        "machine.py",
        "state.py",
        "decode.py",
        "macho.py",
        "check.py",
    ):
        directory = ROOT / "scripts/verification_audit" if name == "check.py" else PROOF
        same(
            doc["tools"]["validation"][name],
            prior[name] if name in prior else digest((directory / name).read_bytes()),
            "proof source drift",
        )
    args = [row["validation"]["argument"] for row in doc["cases"]]
    same(args, [1, 3, 17, 254, 255, 300], "native arguments")
    for row, n in zip(doc["cases"], args, strict=True):
        expected = (
            (0, "0\n", "")
            if n < 255
            else (
                73,
                "",
                "SEMAPRAX runtime failure: call depth exceeded (256 frames)\n",
            )
        )
        exit_code, out, err = expected
        same(
            row["native"],
            dict(exit=exit_code, stdout=out, stderr=err),
            "native outcome",
        )
        block = row["linked_transfer"]
        same(block["helper"], row["helper"], "mixed helper")
        locations = {}
        for offset, word in [
            *block["frame_words"],
            *block["return_words"],
            *block["status_words"],
            *((block["block_offset"] + 4 * i, w) for i, w in enumerate(block["words"])),
        ]:
            require(
                type(offset) is int
                and offset % 4 == 0
                and type(word) is int
                and 0 <= word < 2**32,
                "bad A64 word",
            )
            same(locations.setdefault(offset, word), word, "conflicting A64 word")
        require(len(locations) == 70, "instruction coverage")


def audit(data):
    tools = data["cli"]["tools"]
    phases(data["phases"], tools)
    native(data["native"], tools["cli"])
    summary = cost.audit(
        data["session"],
        data["cli"],
        read(HERE / "resident-session.json", cost.SESSION),
        archive_xiv=True,
    )
    # Compare computed values separately from the historical analyzer identity.
    same(
        data["cost"]["inputs"]["analyzer"],
        "sha256:27c8c37a22abdc82ea5d80b7993f876300c5c78a0e7e8f54ec9b075846d0f309",
        "wrong archived analyzer",
    )
    summary["inputs"]["analyzer"] = data["cost"]["inputs"]["analyzer"]
    same(summary, data["cost"], "paired summary drift")
    same(data, captures(), "archive drift")


if __name__ == "__main__":
    try:
        audit(captures())
    except (ValueError, TypeError, KeyError, OSError) as exc:
        sys.exit(f"study refused: {exc}")
    print(
        "Verified archived build identities, six timing pairs and six native receipts."
    )
