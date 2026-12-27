"""Supplemental Boolean inputs with a fixed law and explicit truth table (#3368).

The older benchmark uses selected postconditions in whole Projects. These
fixtures measure a different interface and preserve their own evidence.
"""
from __future__ import annotations

import argparse
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
sys.path[:0] = [str(HERE), str(HERE.parent / "cross-language-v1")]
from law16_boolean_source_tokens import authenticated_inputs, compare
from rattle.common import EvidenceError, canonical, parse, require, sha256
from rattle.indexed_context import scratch_directory
from rattle.refresh import compiler_hash
from repair_context.common import CheckedFailure, PINNED_TOKENIZERS, TokenCounter, run

LAW = '''@id("app.not")
law complement(value: bool)
{
    negate(value) == !value
}

'''
FIXED = '''module app;

@id("app.negate")
fn negate(value: bool) -> bool
{
    BODY
}

''' + LAW + '''@id("app.main")
fn main() -> i64
{
    if negate(false) { 2 } else { 0 } + if negate(true) { 1 } else { 0 }
}
'''
# Both outputs are evaluated, even for a wrong answer to the first input.
# High bit = negate(false), low bit = negate(true).
CASES = {"negation": ("!value", 2), "refactor": ("if value { false } else { true }", 2),
         "identity": ("value", 1), "constant": ("true", 3)}
FIX = HERE / "fixtures" / "boolean-single-file-v1"


def selected(source, body):
    # The only edit slot is one entire expression from the fixed inventory.
    return body in {v[0] for v in CASES.values()} and source == FIXED.replace("BODY", body).encode()


def observe(compiler, cwd, name, source, expected):
    path = cwd / "probe.spx"
    path.write_bytes(source)
    events = []

    def invoke(verb, *flags, status=0):
        args = [verb, path.name, *flags]
        result = run([str(compiler), *args], cwd, timeout=30, max_stdout=65536)
        require(result.status == status and not result.stderr and path.read_bytes() == source,
                "unexpected_cli_result", f"{name}: {args} exit {result.status} {result.stderr[:256]!r}")
        events.append(dict(argv=args, exit=status, stdout=result.stdout.decode()))
        return result.stdout

    passed = expected == 2
    invoke("fmt", "--check")
    report = parse(invoke("test", "--json", "--fail-undecided", status=int(not passed)))
    require(report["passed"] is passed and len(report["laws"]) == 1, "law_count")
    law = report["laws"][0]
    require(law["stable_id"] == "app.not" and law["passed"] is passed
            and law["filtered"] == law["runtime_failures"] == 0
            and law["deferred"] is None, "law_identity")
    if passed:
        require(law["decision"] == "proved" and law["proof"] == "body_paths"
                and law["held"] == 64 and law["failure"] is None
                and law["counterexample"] is None, "not_proved")
    else:
        require(law["decision"] == "refuted" and law["counterexample"] is not None
                and law["failure"], "missing_counterexample")
    outcome = parse(invoke("run", "--json"))["payload"]["outcome"]
    require(outcome == dict(kind="returned", type="i64", value=str(expected)), "truth_table")
    return dict(source=source.decode(), sha256=sha256(source), events=events,
                false_input=bool(expected & 2), true_input=bool(expected & 1))


def capture(compiler, scratch):
    compiler = compiler.resolve(strict=True)
    identity = compiler_hash(compiler)
    counter = TokenCounter()
    _, historical = authenticated_inputs()
    results = {}
    with scratch_directory(scratch) as root:
        for name, (body, expected) in CASES.items():
            source = FIXED.replace("BODY", body).encode()
            if expected == 2:
                source = (FIX / f"{name}.spx").read_bytes()
            require(selected(source, body), "unselected_input", name)
            for changed in [source.replace(LAW.encode(), b""),
                            source.replace(b"negate(value) == !value", b"true"),
                            source.replace(b"app.not", b"app.new")]:
                require(not selected(changed, body), "changed_law_accepted")
            row = results[name] = observe(compiler, root, name, source, expected)
            if expected == 2:
                row["cost"] = compare(counter, {
                    "semaprax": (FIX, {f"{name}.spx": source}),
                    "bend": historical[name, "candidate"]["bend"],
                })
    require(compiler_hash(compiler) == identity, "compiler_changed")
    return dict(schema="semaprax.boolean-single-file.v1", compiler_sha256=identity,
                tokenizers={k: counter.identity(k) for k in PINNED_TOKENIZERS},
                observations=results, authority=False)


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--compiler", type=Path, required=True)
    cli.add_argument("--scratch", type=Path, required=True)
    options = cli.parse_args()
    try:
        sys.stdout.buffer.write(canonical(capture(options.compiler, options.scratch)))
    except (EvidenceError, CheckedFailure, OSError, ValueError, KeyError) as error:
        cli.error(str(error))
