"""Compare live Vera caller discovery with checked SEMAPRAX effect proposals."""

import argparse
import importlib.metadata
import json
from pathlib import Path
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import measure as m

HERE = Path(__file__).resolve().parent
REVIEW = m.ROOT / "scripts/graph_review"
sys.path.insert(0, str(REVIEW))
import effect_frontier as frontier  # noqa: E402

require = m.require


def wire(value):
    return (
        json.dumps(
            value,
            ensure_ascii=False,
            allow_nan=False,
            sort_keys=True,
            separators=(",", ":"),
        )
        + "\n"
    ).encode()


def vera_source(stop):
    def row(name):
        return "<IO>" if stop and name in ("right", "root") else "pure"

    return "".join(
        f"public fn {name}(@Int -> @Int)\n  requires(true)\n  ensures(@Int.result == @Int.0)\n  effects({row(name)})\n{{\n  {body}\n}}\n"
        for name, body in [
            ("leaf", "@Int.0"),
            ("left", "leaf(@Int.0)"),
            ("right", "leaf(@Int.0)"),
            ("root", "left(right(@Int.0))"),
            ("unused", "@Int.0"),
        ]
    )


def spx_source(stop):
    rows = [
        ("leaf", "x"),
        ("left", "leaf(x)"),
        ("right", "leaf(x)"),
        ("root", "left(right(x))"),
        ("unused", "x"),
    ]
    result = "module probe;\npermit { network.read }\n"
    for name, body in rows:
        effect = " uses { network.read }" if stop and name in ("right", "root") else ""
        result += f'@id("lib.{name}") fn {name}(x: i64) -> i64{effect} {{ {body} }}\n'
    return result + '@id("app.main") fn main() -> i64 { 0 }\n'


def add_effect(source, name):
    before = f"fn {name}(x: i64) -> i64 {{"
    after = f"fn {name}(x: i64) -> i64 uses {{ network.read }} {{"
    require(source.count(before) == 1, "fixture edit mismatch")
    return source.replace(before, after)


def check(compiler, work, source, expected, code):
    path = work / "check.spx"
    raw = source.encode()
    path.write_bytes(raw)
    env = {
        "LC_ALL": "C",
        "PATH": "/usr/bin:/bin",
        "TMPDIR": str(work),
        "HOME": str(work),
    }
    status, out, err = m.invoke([compiler, "check", "check.spx", "--json"], work, env)
    require(
        not err and status == expected, f"check status {status}, stderr {err[:250]!r}"
    )
    decoder = json.JSONDecoder()
    text = out.decode()
    rows = []
    while text.strip():
        text = text.lstrip()
        obj, end = decoder.raw_decode(text)
        rows.append(obj)
        text = text[end:]
    codes = sorted(row["code"] for row in rows if row.get("severity") == "error")
    require((code in codes if code else not codes), f"check diagnostics {codes!r}")
    require(path.read_bytes() == raw, "check input drift")
    return dict(exit=status, error_codes=codes, source_sha256=m.k.sha256(raw))


def run(compiler, scratch, lsp):
    require(
        compiler.is_absolute()
        and compiler.is_file()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute compiler and scratch required",
    )
    if lsp:
        require(lsp.is_absolute() and lsp.is_dir(), "absolute LSP directory required")
        sys.path.append(str(lsp))
    from vera.parser import parse_to_ast
    from vera.lsp.workflows import (
        transitive_callers,
        effect_row_rewrite,
        _top_level_fns,
    )
    from vera.obligations.session import VerificationSession

    files = {
        "driver": Path(__file__).resolve(),
        "compiler": compiler,
        "python": Path(sys.executable).resolve(),
        "measure": HERE / "measure.py",
        "counter": Path(m.k.__file__).resolve(),
    }
    files.update({name: REVIEW / name for name in frontier.TOOL_FILES})

    def capture():
        return dict(
            vera=m.vera_identity(),
            dependencies={
                n: importlib.metadata.version(n)
                for n in ("lsprotocol", "attrs", "cattrs", "typing-extensions")
            },
            files={k: m.file_hash(v) for k, v in files.items()},
        )

    tools = capture()
    cases = {}
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root).resolve()
        for name, stop in [("all_undeclared", False), ("existing_stop", True)]:
            vera, spx = vera_source(stop), spx_source(stop)
            program = parse_to_ast(vera, file="probe.vera")
            callers = transitive_callers(program, "leaf", "IO")
            require(callers == ["leaf", "left", "right", "root"], "Vera caller drift")
            decls = _top_level_fns(program)
            rewrites = {fn: effect_row_rewrite(vera, decls[fn], "IO") for fn in callers}
            candidate = vera
            for start, end, replacement in sorted(
                (v for v in rewrites.values() if v is not None), reverse=True
            ):
                candidate = candidate[:start] + replacement + candidate[end:]
            rewritten = [fn for fn in callers if rewrites[fn] is not None]
            for text in (vera, candidate):
                result = VerificationSession().verify_source(
                    text, file=str(work / "probe.vera")
                )
                require(result.ok, f"Vera fixture rejected {result.diagnostics[:1]!r}")
            path = work / "probe.spx"
            path.write_text(spx)
            full = frontier.generate(compiler, path, "lib.leaf", "network.read", work)
            report = m.decode(full)
            missing = [row["id"] for row in report["needs_effect"]]
            covered = [row["id"] for row in report["already_covered"]]
            require(
                missing
                == (
                    ["lib.leaf", "lib.left"]
                    if stop
                    else ["lib.leaf", "lib.left", "lib.right", "lib.root"]
                )
                and ["lib." + fn for fn in rewritten] == missing
                and covered == (["lib.right", "lib.root"] if stop else []),
                "frontier drift",
            )
            require(
                report["compiler"] == tools["files"]["compiler"]
                and report["source"] == m.k.sha256(spx.encode()),
                "frontier binding",
            )
            exact = m.decode(
                frontier.generate(
                    compiler, path, "lib.leaf", "network.read.extra", work
                )
            )
            require(
                [r["id"] for r in exact["needs_effect"]]
                == ["lib.leaf", "lib.left", "lib.right", "lib.root"]
                and exact["already_covered"] == []
                and exact["missing_module_permit"],
                "effect identity drift",
            )
            cases[name] = dict(
                sources={"vera": vera, "semaprax": spx},
                vera_callers=callers,
                vera_rewritten=rewritten,
                vera_verified_candidate=candidate,
                semaprax_frontier=report,
                exact_dotted_frontier=exact,
            )
        baseline = spx_source(True)
        leaf = add_effect(baseline, "leaf")
        both = add_effect(leaf, "left")
        no_permit = both.replace(
            "permit { network.read }", "permit { network.read.extra }"
        )
        checks = {
            "leaf_only": check(compiler, work, leaf, 1, "SPX-E102"),
            "leaf_and_left": check(compiler, work, both, 0, None),
            "missing_exact_permit": check(compiler, work, no_permit, 1, "SPX-E101"),
        }
        check_sources = {
            "leaf_only": leaf,
            "leaf_and_left": both,
            "missing_exact_permit": no_permit,
        }
    require(capture() == tools, "tool drift")
    return dict(
        schema="semaprax.vera-effect-trial.v1",
        authority="none",
        tools=tools,
        cases=cases,
        checks=checks,
        check_sources=check_sources,
        nonclaims=[
            "static_analysis_only",
            "no_effect_execution",
            "vera_closure_does_not_stop_at_declared_rows",
            "semaprax_proposal_not_authority",
        ],
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--lsp-dir", type=Path)
    parser.add_argument("--verify", type=Path)
    args = parser.parse_args()
    prior = args.verify.read_bytes() if args.verify else None
    result = wire(run(args.compiler, args.scratch, args.lsp_dir))
    require(prior is None or prior == result, "effect study replay drift")
    sys.stdout.buffer.write(result)
