"""Measure work avoided on local edits to eight independent identity functions."""

import argparse
import hashlib
import importlib.metadata
from pathlib import Path
import sys
import tempfile
from time import perf_counter_ns as clock
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import edit_trial as edit
import measure as m

sys.path.insert(0, str(edit.REVIEW))
import preview_session
import preview_edit
import edit_packet
import review

require = m.require


def sources(lang):
    def module(change):
        parts = []
        for i in range(8):
            selected = i == 6
            weak = selected and change == "weaken"
            wrong = selected and change in ("weaken", "break")
            if selected and change == "spacing":
                parts.append("\n")
            if lang == "vera":
                post = "true" if weak else "@Int.result == @Int.0"
                body = "0" if wrong else "@Int.0"
                parts.append(
                    f"public fn score{i}(@Int -> @Int)\n  requires(true)\n  ensures({post})\n  effects(pure)\n{{\n  {body}\n}}\n"
                )
            else:
                post = "true" if weak else "result == x"
                body = "0" if wrong else "x"
                parts.append(
                    f'@id("probe.score{i}")\nfn score{i}(x: i64) -> i64\n    requires true\n    ensures {post}\n{{\n    {body}\n}}\n'
                )
        if lang == "semaprax":
            parts.insert(0, "module probe;\n")
            parts.append(
                '@id("app.main")\nfn main() -> i64 ensures result == 0 { 0 }\n'
            )
        return "\n".join(parts).encode()

    return {
        k: module(k) for k in ("unchanged", "spacing", "break", "weaken", "restore")
    }


def vera_run(work, data):
    from vera.obligations.session import VerificationSession
    from vera.lsp.extensions import speculative_edit

    file = work / "probe.vera"
    base = data["unchanged"]
    file.write_bytes(base)

    def initialize():
        session = VerificationSession()
        result = session.verify_source(base.decode(), file=str(file))
        require(
            result.ok and len(result.obligations) == 16, "unexpected Vera obligations"
        )
        return session, result.obligations

    rows = {}
    start = clock()
    session, obligations = initialize()
    init = clock() - start
    for case, candidate in data.items():
        start = clock()
        reply = speculative_edit(
            session, obligations, file.as_uri(), candidate.decode()
        )
        elapsed = clock() - start
        counts = session.last_run_stats
        require(
            reply["ok"] is (case != "break") and reply["proof_delta"] is not None,
            "Vera decision",
        )
        fresh, original = initialize()
        oracle = speculative_edit(fresh, original, file.as_uri(), candidate.decode())
        require(edit.wire(reply) == edit.wire(oracle), "Vera replay disagreement")
        rows[case] = dict(
            verified=counts.verified_fns,
            replayed=counts.replayed_fns,
            elapsed_ns=elapsed,
            reply=reply,
        )
    require(file.read_bytes() == base, "Vera baseline drift")
    return dict(initialization_ns=init, edits=rows)


def spx_run(work, data, compiler, incremental, expected):
    import against
    import body_proof

    path = work / "before.spx"
    base = data["unchanged"]
    path.write_bytes(base)
    original = hashlib.file_digest

    def counted(stream, *args, **kwargs):
        if Path(stream.name) != compiler:
            return original(stream, *args, **kwargs)
        t = clock()
        digest = original(stream, *args, **kwargs)
        metrics["compiler_hash_ns"] += clock() - t
        metrics["compiler_hashes"] += 1
        return digest

    def measure(f):
        nonlocal metrics
        metrics = dict(compiler_hash_ns=0, compiler_hashes=0)
        calls = [graphs, proofs, solves, attempts, comparisons]
        before = [x.call_count for x in calls]
        start = clock()
        result = f()
        metrics["elapsed_ns"] = clock() - start
        for key, x, n in zip(
            ("graphs", "proofs", "solves", "attempts", "comparisons"),
            calls,
            before,
            strict=True,
        ):
            metrics[key] = x.call_count - n
        return result, metrics

    rows = {}
    metrics = {}
    with (
        patch.object(hashlib, "file_digest", counted),
        patch.object(
            review, "compile_snapshot", wraps=review.compile_snapshot
        ) as graphs,
        patch.object(body_proof, "prove", wraps=body_proof.prove) as proofs,
        patch.object(body_proof, "_solve", wraps=body_proof._solve) as solves,
        patch.object(body_proof, "_check", wraps=body_proof._check) as attempts,
        patch.object(against, "row", wraps=against.row) as comparisons,
    ):
        session, init = measure(
            lambda: preview_session.Session(
                compiler, path, "body", work, incremental=incremental
            )
        )
        for version, (case, candidate) in enumerate(data.items(), 1):
            packet = edit_packet.pack(base, candidate)
            (code, raw), counters = measure(lambda: session.preview(packet, version))
            require(raw == expected[case], "SEMAPRAX fresh differential failed")
            row = m.decode(raw)
            require(
                code == (3 if case in ("break", "weaken") else 0)
                and row["contracts"]["status"]
                == ("breaking" if case == "weaken" else "compatible")
                and row["delta"]["counts"]["lost"] == int(case == "break"),
                "SEMAPRAX decision",
            )
            rows[case] = dict(
                **counters,
                exit=code,
                full=m.k.sha256(raw),
                compact=m.decode(
                    preview_edit.render(row, True, review.MAX_REPORT, None)
                ),
            )
    require(path.read_bytes() == base, "baseline drift")
    return dict(
        initialization=init,
        edits=rows,
        cache=dict(session.stats) if incremental else None,
    )


def run(compiler, scratch, lsp):
    require(
        compiler.is_absolute()
        and compiler.is_file()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute paths required",
    )
    if lsp:
        require(lsp.is_absolute() and lsp.is_dir(), "absolute LSP folder required")
        sys.path.append(str(lsp))

    def tools():
        return dict(
            vera=m.vera_identity(),
            compiler=m.file_hash(compiler),
            engine=preview_edit.tools("body"),
            lsp=importlib.metadata.version("lsprotocol"),
            files={
                p.name: m.file_hash(p)
                for p in (
                    Path(__file__).resolve(),
                    Path(preview_session.__file__),
                    Path(edit_packet.__file__),
                    Path(edit.__file__),
                    Path(m.__file__),
                    Path(m.k.__file__),
                )
            },
        )

    pins = tools()
    a, b = sources("semaprax"), sources("vera")
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        vera = vera_run(work, b)
        before, after = work / "before.spx", work / "after.spx"
        before.write_bytes(a["unchanged"])
        expected = {}
        for case, source in a.items():
            after.write_bytes(source)
            expected[case] = review.encode(
                preview_edit.generate(compiler, before, after, "body")
            )
        ordinary = spx_run(work, a, compiler, False, expected)
        incremental = spx_run(work, a, compiler, True, expected)
        for key in ("graphs", "proofs", "solves", "compiler_hashes", "comparisons"):
            require(
                sum(r[key] for r in incremental["edits"].values())
                < sum(r[key] for r in ordinary["edits"].values()),
                f"no reduction in {key}",
            )
        require(incremental["cache"]["hits"] > 0, "expected cache hits")
        hits = incremental["cache"]["contract_hits"]
        require(
            hits > 0
            and hits
            == sum(
                ordinary["edits"][k]["comparisons"]
                - incremental["edits"][k]["comparisons"]
                for k in a
            ),
            "contract comparison accounting",
        )
        for mode in (ordinary, incremental):
            calls = [mode["initialization"], *mode["edits"].values()]
            require(
                all(r["attempts"] >= r["solves"] for r in calls)
                and any(r["attempts"] > r["solves"] for r in calls),
                "missing solver shortcut",
            )
    require(pins == tools(), "tool drift")
    return dict(
        schema="semaprax.incremental-trial.v1",
        authority="none",
        tools=pins,
        sources={
            lang: {k: m.k.sha256(v) for k, v in values.items()}
            for lang, values in (("vera", b), ("semaprax", a))
        },
        order=list(a),
        vera=vera,
        baseline_only=ordinary,
        incremental=incremental,
    )


def stable(value):
    if isinstance(value, dict):
        return {k: stable(v) for k, v in value.items() if not k.endswith("_ns")}
    if isinstance(value, list):
        return [stable(v) for v in value]
    return value


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch", "lsp-dir", "verify"):
        parser.add_argument(
            "--" + name, type=Path, required=name in ("compiler", "scratch")
        )
    args = parser.parse_args()
    result = run(args.compiler, args.scratch, args.lsp_dir)
    if args.verify:
        require(
            stable(result) == stable(m.decode(args.verify.read_bytes())),
            "incremental trial drift",
        )
    sys.stdout.buffer.write(edit.wire(result))
