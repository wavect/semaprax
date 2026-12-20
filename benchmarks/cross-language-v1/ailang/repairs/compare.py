"""Measure checked mechanical repairs and observe residual error behavior."""

import argparse
import json
import os
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "diagnostics"))
import measure as m  # noqa: E402

LIMIT = 16384


def files(count, blocked):
    comments = "".join(f"# note {i}\n" for i in range(count))
    body = "false" if blocked else "42"
    ail = f"module repair\n{comments}export pure func main() -> int {{ {body} }}\n"
    spx = f'module repair;\n{comments}@id("app.main") fn main() -> i64 {{ {body} }}\n'
    return ail.encode(), spx.encode()


def rebuild(original, projection):
    rows = projection["edits"]
    m.require(type(rows) is list and 0 < len(rows) <= 128, "edit count")
    result = bytearray()
    last = 0
    for i, (start, end, text, code) in enumerate(rows):
        m.require(
            type(start) is int
            and type(end) is int
            and 0 <= last <= start <= end <= len(original)
            and (i == 0 or last < start)
            and type(text) is str
            and code in ("SPX-P001", "SPX-T232"),
            "edit range",
        )
        result.extend(original[last:start])
        result.extend(text.encode())
        last = end
    result.extend(original[last:])
    result.decode()
    m.require(m.sha(result) == projection["candidate_sha256"], "candidate hash")
    return bytes(result)


def check_ailang(path, tools, work, env, original, fix):
    argv = [tools, "check", "--json"] + (["--fix"] if fix else []) + [path.name]
    status, out, err = m.invoke(argv, work, env)
    doc = m.decode(out)
    m.require(
        not err
        and status in (0, 1)
        and doc["passed"] is (status == 0)
        and doc["file"] == path.name
        and type(doc["error_count"]) is int
        and doc["error_count"] == len(doc["errors"])
        and (status == 1) == bool(doc["errors"]),
        "check/exit mismatch",
    )
    if not fix:
        m.require(path.read_bytes() == original, "check changed input")
    return status, out, [row["code"] for row in doc["errors"]]


def observe(compiler, ailang, scratch):
    m.require(
        all(t.is_absolute() and t.is_file() for t in (compiler, ailang))
        and scratch.is_absolute()
        and scratch.is_dir(),
        "tools or scratch",
    )

    def tools():
        return {
            key: m.file_sha(path)
            for key, path in (
                ("compiler", compiler),
                ("ailang", ailang),
                ("script", Path(__file__)),
                ("validator", Path(m.__file__)),
            )
        }

    identity = tools()
    counter = m.TokenCounter()
    pins = [counter.identity(t) for t in m.PINNED_TOKENIZERS]
    m.require(all(x["package_version"] == "0.12.0" for x in pins), "tokenizer identity")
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
        status, version, err = m.invoke([ailang, "--version"], work, env)
        m.require(
            status == 0
            and not err
            and version.startswith(b"AILANG v1.1.0\n")
            and b"154bc3aa5df701f331cfe7da7e44038e5060b26a" in version,
            "version",
        )
        path = work / "repair.ail"

        def request(source, *args):
            status, raw, err = m.invoke(
                [compiler, "editor-buffer", *args], work, env, source
            )
            m.require(status == 0 and not err, "editor-buffer refused")
            return raw

        def semaprax(source, expected, reason, n):
            check = request(source, "check")
            m.validate_check(check, source, "rejected")
            proposal = request(source, "suggest", str(LIMIT))
            summary = m.envelope(proposal, "suggest", source, "rejected")
            m.require(
                len(proposal) <= LIMIT and summary["outcome"] == reason,
                "suggestion outcome",
            )
            result = dict(
                check=m.cost(counter, check),
                suggest=m.cost(counter, proposal),
                source=m.sha(source),
                outcome=reason,
            )
            if reason != "checked":
                m.require(
                    summary["edits"] == [] and "candidate_sha256" not in summary,
                    "partial candidate leaked",
                )
                return result
            rebuilt = rebuild(source, summary)
            m.require(
                len(summary["edits"]) == n
                and rebuilt == expected
                and summary["candidate_warnings"] == 0,
                "wrong proposal",
            )
            preview = request(source, "preview", m.sha(source), m.sha(rebuilt))
            m.require(
                m.envelope(preview, "preview", source, "valid")["source"].encode()
                == rebuilt,
                "preview drift",
            )
            final = request(rebuilt, "check")
            m.require(
                not m.validate_check(final, rebuilt, "valid", 0),
                "candidate diagnostics",
            )
            result.update(
                candidate=m.sha(rebuilt),
                rounds=summary["rounds"],
                preview=m.cost(counter, preview),
                recheck=m.cost(counter, final),
            )
            return result

        for count, blocked in (
            (1, False),
            (4, False),
            (8, False),
            (12, False),
            (13, False),
            (2, True),
        ):
            ail, spx = files(count, blocked)
            path.write_bytes(ail)
            rc, check, codes = check_ailang(path, ailang, work, env, ail, False)
            m.require(
                rc == 1 and codes[0] == "PAR_HASH_COMMENT", "missing comment error"
            )
            rc, after, remaining = check_ailang(path, ailang, work, env, ail, True)
            saved = path.read_bytes()
            corrected = saved.count(b"-- note ")
            m.require(
                0 < corrected <= count
                and saved == ail.replace(b"# note ", b"-- note ", corrected),
                "unexpected file edit",
            )
            check_rc, recheck, confirmed = check_ailang(
                path, ailang, work, env, saved, False
            )
            m.require(
                rc == check_rc
                and remaining == confirmed
                and (rc == 0) == (corrected == count and not blocked),
                "fix verification",
            )
            reason = "unsupported" if blocked else "limit" if count > 12 else "checked"
            result = semaprax(spx, spx.replace(b"# note ", b"// note "), reason, count)
            rows.append(
                dict(
                    comments=count,
                    independent_type_error=blocked,
                    semaprax=result,
                    ailang=dict(
                        source=m.sha(ail),
                        after=m.sha(saved),
                        changed_lines=corrected,
                        exit=rc,
                        remaining=remaining,
                        check=m.cost(counter, check),
                        fix=m.cost(counter, after),
                        recheck=m.cost(counter, recheck),
                    ),
                )
            )
        bindings = []
        for n in (1, 16, 128):
            source = (
                'module repair;\n@id("app.main") fn main() -> i64 {\n'
                + "".join(f"    let x{i}: i32 = 1;\n" for i in range(n))
                + "    0\n}\n"
            ).encode()
            bindings.append(
                dict(
                    bindings=n,
                    **semaprax(source, source.replace(b"1;", b"1i32;"), "checked", n),
                )
            )
    m.require(identity == tools(), "tool drift")
    return dict(
        schema="semaprax.ailang-repair.v1",
        tools=identity,
        tokenizers=pins,
        budget=LIMIT,
        version=m.sha(version),
        cases=rows,
        typed_bindings=bindings,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(
        json.dumps(
            observe(args.compiler, args.ailang, args.scratch), sort_keys=True, indent=2
        )
    )
