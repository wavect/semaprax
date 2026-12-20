"""Compare pinned SEMAPRAX binaries and AILANG on identical repair inputs."""

import argparse
import json
import os
from pathlib import Path
import sys
import tempfile
import time

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare  # noqa: E402

m = compare.m
REPEATS = 3


def bindings(count):
    return (
        'module repair;\n@id("app.main") fn main() -> i64 {\n'
        + "".join(f"    let x{i}: i32 = 1;\n" for i in range(count))
        + "    0\n}\n"
    ).encode()


def normalize_suggest(raw, source):
    projection = m.envelope(raw, "suggest", source, "rejected")
    return {key: value for key, value in projection.items() if key != "rounds"}


def verify_suggest(raw, source, expected, outcome, count):
    m.require(len(raw) <= compare.LIMIT, "suggest output limit")
    doc = m.envelope(raw, "suggest", source, "rejected")
    m.require(doc["outcome"] == outcome, "unexpected suggestion outcome")
    if outcome != "checked":
        m.require(
            doc["edits"] == [] and "candidate_sha256" not in doc, "partial candidate"
        )
        return None
    candidate = compare.rebuild(source, doc)
    m.require(
        candidate == expected
        and len(doc["edits"]) == count
        and doc["candidate_warnings"] == 0,
        "candidate mismatch",
    )
    return candidate


def observe(original, revised, ailang, scratch):
    paths = {
        "original": original,
        "revised": revised,
        "ailang": ailang,
        "driver": Path(__file__),
        "historical_driver": Path(compare.__file__),
        "validator": Path(m.__file__),
    }
    m.require(
        all(p.is_absolute() and p.is_file() for p in paths.values())
        and scratch.is_absolute()
        and scratch.is_dir(),
        "tools or scratch",
    )
    pins = {k: m.file_sha(v) for k, v in paths.items()}
    m.require(pins["original"] != pins["revised"], "identical compiler binaries")
    counter = m.TokenCounter()
    tokenizers = [counter.identity(t) for t in m.PINNED_TOKENIZERS]
    m.require(
        all(t["package_version"] == "0.12.0" for t in tokenizers), "tokenizer identity"
    )
    rows = []
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        env = {
            "PATH": os.environ["PATH"],
            "LC_ALL": "C",
            "HOME": root,
            "TMPDIR": root,
            "GOMAXPROCS": "1",
            "GOMEMLIMIT": "384MiB",
        }
        rc, version, err = m.invoke([ailang, "--version"], work, env)
        m.require(
            rc == 0
            and not err
            and version.startswith(b"AILANG v1.1.0\n")
            and b"154bc3aa5df701f331cfe7da7e44038e5060b26a" in version,
            "version",
        )

        def editor(tool, source, *args):
            status, out, err = m.invoke(
                [tool, "editor-buffer", *args], work, env, source
            )
            m.require(status == 0 and not err, "editor-buffer refused")
            return out

        cases = [("comments", n, False) for n in (12, 13, 128, 129)]
        cases += [("comments", 2, True), ("bindings", 128, False)]
        for kind, count, blocked in cases:
            ail, spx = (
                compare.files(count, blocked)
                if kind == "comments"
                else (None, bindings(count))
            )
            expected = (
                spx.replace(b"# note ", b"// note ")
                if kind == "comments"
                else spx.replace(b"1;", b"1i32;")
            )
            outputs = {"original": [], "revised": [], "ailang": []}
            elapsed = {key: [] for key in outputs}
            path = work / "repair.ail"
            # Reverse order on alternate repetitions to reduce ordering bias.
            for repetition in range(REPEATS):
                order = ["original", "revised", "ailang"]
                if repetition % 2:
                    order.reverse()
                for key in order:
                    if key == "ailang" and ail is None:
                        continue
                    if key == "ailang":
                        path.write_bytes(ail)
                    start = time.perf_counter_ns()
                    if key == "ailang":
                        result = compare.check_ailang(
                            path, ailang, work, env, ail, True
                        )
                        saved = path.read_bytes()
                        corrected = saved.count(b"-- note ")
                        m.require(
                            0 < corrected <= count
                            and saved
                            == ail.replace(b"# note ", b"-- note ", corrected),
                            "AILANG edit",
                        )
                        outputs[key].append((result, saved))
                    else:
                        raw = editor(paths[key], spx, "suggest", str(compare.LIMIT))
                        outputs[key].append(raw)
                    elapsed[key].append(time.perf_counter_ns() - start)
            row = {
                "kind": kind,
                "count": count,
                "independent_type_error": blocked,
                "source": m.sha(spx),
                "tools": {},
            }
            checks, previews, proposals = {}, {}, {}
            for key in ("original", "revised"):
                samples = outputs[key]
                m.require(
                    all(x == samples[0] for x in samples), "nondeterministic suggestion"
                )
                raw = samples[0]
                outcome = (
                    "unsupported"
                    if blocked
                    else "limit"
                    if kind == "comments"
                    and (count > 128 or (key == "original" and count > 12))
                    else "checked"
                )
                candidate = verify_suggest(raw, spx, expected, outcome, count)
                check = editor(paths[key], spx, "check")
                m.validate_check(check, spx, "rejected")
                checks[key] = check
                proposals[key] = raw
                result = {
                    "outcome": outcome,
                    "suggest": m.cost(counter, raw),
                    "check": m.cost(counter, check),
                    "elapsed_ns": elapsed[key],
                }
                if candidate is not None:
                    doc = m.envelope(raw, "suggest", spx, "rejected")
                    expected_rounds = (
                        count if kind == "comments" and key == "original" else 1
                    )
                    m.require(
                        doc["rounds"] == expected_rounds, "unexpected repair rounds"
                    )
                    preview = editor(
                        paths[key], spx, "preview", m.sha(spx), m.sha(candidate)
                    )
                    m.require(
                        m.envelope(preview, "preview", spx, "valid")["source"].encode()
                        == candidate,
                        "preview",
                    )
                    final = editor(paths[key], candidate, "check")
                    m.require(
                        not m.validate_check(final, candidate, "valid", 0),
                        "candidate diagnostics",
                    )
                    previews[key] = preview
                    result.update(
                        rounds=doc["rounds"],
                        candidate=m.sha(candidate),
                        preview=m.cost(counter, preview),
                        recheck=m.cost(counter, final),
                    )
                row["tools"][key] = result
            m.require(checks["original"] == checks["revised"], "check bytes drift")
            if len(previews) == 2:
                m.require(
                    previews["original"] == previews["revised"], "preview bytes drift"
                )
            if (
                row["tools"]["original"]["outcome"]
                == row["tools"]["revised"]["outcome"]
            ):
                m.require(
                    normalize_suggest(proposals["original"], spx)
                    == normalize_suggest(proposals["revised"], spx),
                    "suggestion parity",
                )
            if ail is not None:
                m.require(
                    all(x == outputs["ailang"][0] for x in outputs["ailang"]),
                    "AILANG nondeterminism",
                )
                (rc, fix, remaining), saved = outputs["ailang"][0]
                path.write_bytes(ail)
                _, check, codes = compare.check_ailang(
                    path, ailang, work, env, ail, False
                )
                m.require(codes and codes[0] == "PAR_HASH_COMMENT", "AILANG diagnostic")
                path.write_bytes(saved)
                check_rc, recheck, confirmed = compare.check_ailang(
                    path, ailang, work, env, saved, False
                )
                corrected = saved.count(b"-- note ")
                m.require(
                    rc == check_rc
                    and remaining == confirmed
                    and (rc == 0) == (corrected == count and not blocked),
                    "AILANG recheck",
                )
                row["tools"]["ailang"] = {
                    "source": m.sha(ail),
                    "after": m.sha(saved),
                    "changed_lines": corrected,
                    "exit": rc,
                    "remaining": remaining,
                    "check": m.cost(counter, check),
                    "fix": m.cost(counter, fix),
                    "recheck": m.cost(counter, recheck),
                    "elapsed_ns": elapsed["ailang"],
                }
            rows.append(row)
    m.require(pins == {k: m.file_sha(v) for k, v in paths.items()}, "tool drift")
    return {
        "schema": "semaprax.ailang-repair-matched.v1",
        "tools": pins,
        "tokenizers": tokenizers,
        "ailang_version": m.sha(version),
        "budget": compare.LIMIT,
        "repetitions": REPEATS,
        "cases": rows,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("original", "revised", "ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(
        json.dumps(
            observe(args.original, args.revised, args.ailang, args.scratch),
            sort_keys=True,
            indent=2,
        )
    )
