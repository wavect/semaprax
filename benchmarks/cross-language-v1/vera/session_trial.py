"""Measure fresh and reused local speculative sessions over matched edits."""

import argparse
import importlib.metadata
from pathlib import Path
import sys
import tempfile
import time
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import edit_trial as edit
import measure as m

sys.path.insert(0, str(edit.REVIEW))
import edit_packet
import preview_edit
import preview_session

require = m.require
CASES = {k: v for k, v in edit.EDITS.items() if k != "repair"}


def run(compiler, scratch, lsp):
    require(
        compiler.is_absolute()
        and compiler.is_file()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute compiler and scratch required",
    )
    if lsp:
        require(
            lsp.is_absolute() and lsp.is_dir(),
            "absolute trusted LSP dependency directory required",
        )
        sys.path.append(str(lsp))
    from vera.lsp.extensions import speculative_edit
    from vera.obligations.session import VerificationSession

    files = {
        "driver": Path(__file__).resolve(),
        "edit_trial": Path(edit.__file__).resolve(),
        "measure": Path(m.__file__).resolve(),
        "compiler": compiler,
        "python": Path(sys.executable),
        "session": Path(preview_session.__file__).resolve(),
        "packet": Path(edit_packet.__file__).resolve(),
    }

    def identities():
        return {
            "vera": m.vera_identity(),
            "dependencies": {
                n: importlib.metadata.version(n)
                for n in ("lsprotocol", "attrs", "cattrs", "typing-extensions")
            },
            "files": {k: m.file_hash(v) for k, v in files.items()},
            "preview": preview_edit.tools("body"),
        }

    tools = identities()
    sources = {lang: edit.fixtures(lang) for lang in ("vera", "semaprax")}
    counter = m.k.TokenCounter()
    tokenizers = [counter.identity(t) for t in m.k.PINNED_TOKENIZERS]
    require(
        tokenizers
        == m.decode((edit.HERE.parent / "ailang/transfer/local.json").read_bytes())[
            "tokenizers"
        ],
        "tokenizer drift",
    )
    clock = time.perf_counter_ns
    counts = {
        "fresh": {"baseline": 0, "candidate": 0},
        "reused": {"baseline": 0, "candidate": 0},
    }
    active = ["fresh"]
    snapshot = preview_edit.snapshot

    def counted(profile, compiler_path, path, *args):
        counts[active[0]]["baseline" if path.name == "before.spx" else "candidate"] += 1
        return snapshot(profile, compiler_path, path, *args)

    def stats(session):
        value = getattr(session, "last_run_stats", None)
        if value is None:
            return None
        return {k: getattr(value, k) for k in ("replayed_fns", "verified_fns")}

    def vinit(path, source):
        session = VerificationSession()
        result = session.verify_source(source.decode(), file=str(path))
        require(
            result.obligations and len(result.obligations) == 2,
            "Vera baseline inventory",
        )
        return session, result.obligations

    saved = tempfile.tempdir
    try:
        tempfile.tempdir = str(scratch)
        with (
            tempfile.TemporaryDirectory(dir=scratch) as root,
            mock.patch.object(preview_edit, "snapshot", side_effect=counted),
        ):
            work = Path(root)
            before, vpath = work / "before.spx", work / "probe.vera"
            before.write_bytes(sources["semaprax"]["identity"])
            vpath.write_bytes(sources["vera"]["identity"])
            rows = {}
            for case, (old, new) in CASES.items():
                require(old == "identity", "baseline mismatch")
                packet = edit_packet.pack(
                    sources["semaprax"][old], sources["semaprax"][new]
                )
                started = clock()
                spx = preview_session.Session(compiler, before, "body", scratch)
                init_ns = clock() - started
                started = clock()
                code, full = spx.preview(packet, 1)
                spx_ns = clock() - started
                started = clock()
                vera, obligations = vinit(vpath, sources["vera"][old])
                vera_init = clock() - started
                started = clock()
                reply = speculative_edit(
                    vera, obligations, vpath.as_uri(), sources["vera"][new].decode()
                )
                vera_ns = clock() - started
                require(reply["proof_delta"] is not None, "Vera preview refused")
                rows[case] = {
                    "packet": packet,
                    "full": full,
                    "code": code,
                    "vera_reply": edit.wire(reply),
                    "fresh": {
                        "semaprax_init_ns": init_ns,
                        "semaprax_preview_ns": spx_ns,
                        "vera_init_ns": vera_init,
                        "vera_preview_ns": vera_ns,
                        "vera_stats": stats(vera),
                    },
                }
            active[0] = "reused"
            started = clock()
            spx = preview_session.Session(compiler, before, "body", scratch)
            warm_spx_init = clock() - started
            started = clock()
            vera, obligations = vinit(vpath, sources["vera"]["identity"])
            warm_vera_init = clock() - started
            for version, (case, (_, new)) in enumerate(CASES.items(), 1):
                row = rows[case]
                started = clock()
                code, full = spx.preview(row["packet"], version)
                spx_ns = clock() - started
                started = clock()
                reply = speculative_edit(
                    vera, obligations, vpath.as_uri(), sources["vera"][new].decode()
                )
                vera_ns = clock() - started
                require(
                    (code, full) == (row["code"], row["full"])
                    and edit.wire(reply) == row["vera_reply"],
                    "fresh and reused reports differ",
                )
                row["reused"] = {
                    "semaprax_preview_ns": spx_ns,
                    "vera_preview_ns": vera_ns,
                    "vera_stats": stats(vera),
                }
                report = m.decode(full)
                require(
                    report["before"]["source"]
                    == m.k.sha256(sources["semaprax"]["identity"])
                    and report["after"]["source"]
                    == m.k.sha256(sources["semaprax"][new])
                    and report["before"]["compiler"] == tools["files"]["compiler"],
                    "report binding",
                )
                short = preview_edit.render(
                    report, True, preview_edit.review.MAX_REPORT, None
                )
                edit.validate_pair(case, reply, full, short)
                row["result"] = {
                    "exit": code,
                    "report": m.k.sha256(full),
                    "vera": m.k.sha256(row["vera_reply"]),
                    "costs": {
                        name: m.k.cost(counter, raw)
                        for name, raw in (
                            ("packet", row["packet"]),
                            ("compact", short),
                            ("full", full),
                            ("vera", row["vera_reply"]),
                        )
                    },
                }
                del row["packet"], row["full"], row["code"], row["vera_reply"]
            require(
                counts
                == {
                    "fresh": {"baseline": 6, "candidate": 6},
                    "reused": {"baseline": 1, "candidate": 6},
                },
                "snapshot count mismatch",
            )
            require(
                before.read_bytes() == sources["semaprax"]["identity"]
                and vpath.read_bytes() == sources["vera"]["identity"],
                "baseline drift",
            )
    finally:
        tempfile.tempdir = saved
    require(identities() == tools, "tool drift")
    return {
        "schema": "semaprax.vera-session-trial.v1",
        "authority": "none",
        "tools": tools,
        "tokenizers": tokenizers,
        "sources": {
            lang: {k: m.k.sha256(v) for k, v in data.items()}
            for lang, data in sources.items()
        },
        "snapshot_counts": counts,
        "reused_initialization_ns": {"semaprax": warm_spx_init, "vera": warm_vera_init},
        "edits": rows,
    }


def stable(result):
    """Exclude timing and cache observations from replay comparison."""
    return {
        k: v
        for k, v in result.items()
        if k not in ("edits", "reused_initialization_ns")
    } | {"edits": {case: row["result"] for case, row in result["edits"].items()}}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--lsp-dir", type=Path)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    result = run(args.compiler, args.scratch, args.lsp_dir)
    if args.verify:
        require(
            stable(m.decode(args.verify.read_bytes())) == stable(result),
            "session study replay drift",
        )
    sys.stdout.buffer.write(edit.wire(result))
