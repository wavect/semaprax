"""Independent graph and single-file interpreter evidence for the print histories."""

import hashlib
import json
from pathlib import Path
import subprocess
import tempfile

CASES = Path(__file__).resolve().parents[4] / "proofs/kernel-stack/print/cases"
OUT = "process.stdout.write"
ERR = "process.stderr.write"
# Function names and numbers of requires/ensures clauses, in declaration order.
DECLARATIONS = {
    "broken": [("half", 0, 1), ("main", 0, 0)],
    "exits": [("find", 0, 1), ("main", 0, 0)],
    "nested": [("next", 1, 1), ("main", 0, 0)],
    "tail": [("gcd", 1, 0), ("count", 0, 0), ("main", 0, 0)],
    "twice": [("fib", 1, 0), ("main", 0, 0)],
}
# find(9) returns 8, find(4) returns -1. next prints before returning.
# Failed postconditions discard staged output on the JSON route.
RETURNS = {
    "exits": (7, b"found 8\none\n", b"none\n"),
    "nested": (9, b"next next got 3\nnext next ", b""),
    "twice": (2, b"fib = 5\n", b""),
}
POST = {
    "schema": "semaprax.status.v1",
    "domain_id": "semaprax.contract.v1",
    "code": 2,
    "class": "contract",
    "retryable": False,
}


def need(ok, what):
    if not ok:
        raise ValueError(what)


def sha(raw):
    return "sha256:" + hashlib.sha256(raw).hexdigest()


def validate_sources(name, states):
    need(name in DECLARATIONS, "unknown print case")
    base = (CASES / (name + ".spx")).read_bytes()
    if name == "nested":
        need(base.count(b"n + 1") == 1, "next edit site")
        need(states == [base, base.replace(b"n + 1", b"n"), base], "nested history")
    else:
        need(len(states) == 2 and states[0] == base and states[1].startswith(base), "base")
        extra = states[1][len(base):].strip()
        need(extra.startswith(b"//") and len(extra.splitlines()) == 1, "comment only")


def identity(name, graph):
    entry = name + ".main"
    permits = [ERR, OUT] if name == "exits" else [OUT]
    need(graph["view"] == {"kind": "module"} and graph["module"] == name, "module")
    need(graph["entrypoint"] == entry and sorted(graph["permits"]) == permits, "authority")
    functions = [n for n in graph["nodes"] if n["kind"] == "function"]
    need(len(functions) == len(DECLARATIONS[name]), "function count")
    rows = []
    for fn, (label, pre, post) in zip(functions, DECLARATIONS[name]):
        need(fn["id"] == name + "." + label and fn["name"] == label, "function identity")
        need(fn["persistent"] is True and fn["identity_origin"] == "explicit", "explicit id")
        expected = [] if label in ("gcd", "count", "fib") else permits
        need(sorted(fn["effects"]) == expected, "effects")
        need(len(fn["requires_graph"]) == pre and len(fn["ensures_graph"]) == post, "clauses")
        rows.append({k: fn[k] for k in (
            "id", "name", "params", "result", "return_type_id", "effects",
            "requires_graph", "ensures_graph",
        )})
    return dict(schema=graph["schema"], module=name, entrypoint=entry,
                permits=graph["permits"], functions=rows)


def execution(name, edited, process):
    code = process.returncode
    context = f"{name} state {int(edited)}, exit {code}, reply {process.stdout[:480]!r}"

    def expect(ok, what):
        need(ok, f"expected {what} for {context}")

    try:
        raw = json.loads(process.stdout)
    except ValueError as exc:
        raise ValueError(f"invalid run JSON for {context}") from exc
    expect(isinstance(raw, dict), "JSON object")
    result = dict(exit_code=code, run_sha256=sha(process.stdout))
    if name == "tail":
        # count(300,0) = 45150. A diagnostic replaces the entire envelope,
        # so even the staged gcd line is not observable in this response.
        message = "command-line program `main` returned 45150, outside the exit status range 0..=255"
        expect(
            code == 1 and raw.get("code") == "SPX-F116" and raw.get("severity") == "error"
            and raw.get("message") == message and "stdout" not in raw and "stderr" not in raw,
            "SPX-F116 for 45150",
        )
        return dict(result, diagnostics=[raw], outcome=None, stdout=None, stderr=None)
    expect(raw.get("schema") == "semaprax.single-file-command.v1", "command envelope")
    if name == "broken" or (name == "nested" and edited):
        expected, out, err = dict(kind="failed", status=POST), b"", b""
        expect(code == 1, "postcondition exit 1")
    else:
        value, out, err = RETURNS[name]
        expected = dict(kind="returned", type="i64", value=str(value))
        expect(code == value, f"command exit {value}")
    expect(raw.get("outcome") == expected, str(expected))
    expect(raw.get("stdout") == list(out) and raw.get("stderr") == list(err),
           f"stdout {out!r} and stderr {err!r}")
    return dict(result, diagnostics=[], **raw)


def observe(compiler: Path, scratch: Path, name: str, states: list[bytes]) -> dict:
    """Check each distinct input once. Restoration reuses the first observation."""
    validate_sources(name, states)
    compiler = compiler.resolve(strict=True)
    observed = {}
    baseline = None
    with tempfile.TemporaryDirectory(dir=scratch.resolve(strict=True)) as tmp:
        path = Path(tmp) / (name + ".spx")

        def invoke(*args):
            run = subprocess.run(
                [compiler, *args], cwd=tmp, stdin=subprocess.DEVNULL,
                env={"HOME": tmp, "TMPDIR": tmp}, capture_output=True, timeout=30,
            )
            need(not run.stderr, f"{name} {args[0]} stderr {run.stderr[:300]!r}")
            need(path.read_bytes() == source, "input drift")
            return run

        for index, source in enumerate(states):
            if source in observed:
                continue
            path.write_bytes(source)
            graph = invoke("graph", path.name)
            need(graph.returncode == 0, f"{name} graph refusal: {graph.stdout[:300]!r}")
            document = json.loads(graph.stdout)
            current = identity(name, document)
            bodies = {f["id"]: f["body"] for f in document["nodes"] if f["kind"] == "function"}
            if baseline is None:
                baseline, original = current, bodies
            else:
                need(current == baseline, "signature, contract or effect drift")
                changed = {key for key, body in bodies.items() if body != original[key]}
                need(changed == ({"nested.next"} if name == "nested" else set()), "body drift")
            runtime = execution(name, index == 1, invoke("run", path.name, "--json"))
            observed[source] = dict(source_sha256=sha(source), graph_sha256=sha(graph.stdout),
                                    revision=document["revision"], **runtime)
    return dict(identity=baseline, distinct_inputs=len(observed),
                states=[observed[source] for source in states])
