"""Compare verified bodies and source-bound contract evolution observations."""

import argparse
import hashlib
import importlib.metadata
import importlib.util
import json
from pathlib import Path
import subprocess
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
spec = importlib.util.spec_from_file_location(
    "kodo_measure", HERE.parent / "kodo/measure_source.py"
)
k = importlib.util.module_from_spec(spec)
spec.loader.exec_module(k)
CASES = ("identity", "wrong_body", "relaxed_post", "narrowed_pre")
LIMIT = 16 << 20


def require(ok, message):
    if not ok:
        raise ValueError(message)


def fixtures(language):
    require(language in ("vera", "semaprax"), "unknown language")
    states = {}
    for case in CASES:
        narrow, relaxed, wrong = (
            case == "narrowed_pre",
            case == "relaxed_post",
            case != "identity",
        )
        if language == "vera":
            pre = "@Int.0 == 0" if narrow else "true"
            post = "true" if relaxed else "@Int.result == @Int.0"
            body = "0" if wrong else "@Int.0"
            source = (
                f"public fn score(@Int -> @Int)\n  requires({pre})\n  ensures({post})\n"
                f"  effects(pure)\n{{\n  {body}\n}}\n"
            )
        else:
            pre = "x == 0" if narrow else "true"
            post = "true" if relaxed else "result == x"
            body = "0" if wrong else "x"
            source = (
                f'module probe;\n\n@id("probe.score")\nfn score(x: i64) -> i64\n'
                f"    requires {pre}\n    ensures {post}\n{{\n    {body}\n}}\n\n"
                '@id("app.main")\nfn main() -> i64\n    ensures result == 0\n{\n    0\n}\n'
            )
        states[case] = source.encode()
    return states


def unique(pairs):
    value = {}
    for key, item in pairs:
        require(key not in value, "duplicate JSON key")
        value[key] = item
    return value


def decode(raw):
    require(len(raw) <= LIMIT, "response limit")
    return json.loads(
        raw,
        object_pairs_hook=unique,
        parse_constant=lambda _: (_ for _ in ()).throw(
            ValueError("invalid JSON constant")
        ),
    )


def semantic_verify(raw, status):
    doc = decode(raw)
    require(
        type(doc) is dict
        and type(doc.get("ok")) is bool
        and type(doc.get("diagnostics")) is list
        and type(doc.get("warnings")) is list
        and type(doc.get("verification")) is dict
        and type(doc.get("obligations")) is list,
        "Vera verification did not reach verifier",
    )
    require(status == (0 if doc["ok"] else 1), "Vera status mismatch")
    summary = doc["verification"]
    require(
        all(
            type(summary.get(k)) is int and summary[k] >= 0
            for k in (
                "tier1_verified",
                "tier3_runtime",
                "total",
                "assumptions",
                "timeout_ms",
            )
        ),
        "invalid verification counts",
    )
    obligations = []
    for row in doc["obligations"]:
        require(
            type(row) is dict
            and type(row.get("kind")) is str
            and type(row.get("status")) is str,
            "invalid Vera obligation",
        )
        obligations.append(
            dict(
                kind=row["kind"], status=row["status"], error_code=row.get("error_code")
            )
        )

    def diagnostics(rows):
        require(
            all(type(row) is dict and type(row.get("severity")) is str for row in rows),
            "invalid Vera diagnostic",
        )
        return [
            dict(severity=row["severity"], error_code=row.get("error_code"))
            for row in rows
        ]

    return dict(
        ok=doc["ok"],
        exit=status,
        verification={
            k: summary[k]
            for k in (
                "tier1_verified",
                "tier3_runtime",
                "total",
                "assumptions",
                "timeout_ms",
            )
        },
        diagnostics=diagnostics(doc["diagnostics"]),
        warnings=diagnostics(doc["warnings"]),
        obligations=obligations,
    )


def refusal(raw, status):
    doc = decode(raw)
    require(
        status == 1
        and type(doc) is dict
        and doc.get("ok") is False
        and type(doc.get("diagnostics")) is list,
        "unexpected Vera against result",
    )
    rows = doc["diagnostics"]
    require(
        any(
            type(row) is dict
            and row.get("error_code") == "E901"
            and "--against" in row.get("description", "")
            for row in rows
        ),
        "Vera against refusal drift",
    )
    return dict(supported=False, exit=status, error_code="E901")


def compare_report(full, compact, status, compact_status, case):
    a, b = decode(full), decode(compact)
    expected = "breaking" if case in ("relaxed_post", "narrowed_pre") else "compatible"
    expected_exit = 3 if expected == "breaking" else 0
    require(
        type(a) is dict
        and a.get("status") == expected
        and status == expected_exit
        and type(b) is dict
        and b.get("status") == expected
        and compact_status == expected_exit
        and b.get("receipt") == k.sha256(full)
        and type(b.get("rows")) is list,
        "against status or receipt drift",
    )
    require(
        type(a.get("rows")) is list
        and len(a["rows"]) == len(b["rows"])
        and all(
            type(full_row) is dict
            and type(short_row) is list
            and len(short_row) == 11
            and short_row[0] == full_row.get("id")
            and short_row[2] == full_row.get("status")
            for full_row, short_row in zip(a["rows"], b["rows"], strict=True)
        ),
        "compact rows mismatch",
    )
    rows = [
        row for row in a["rows"] if type(row) is dict and row.get("id") == "probe.score"
    ]
    require(
        len(rows) == 1 and type(rows[0].get("comparison")) is dict,
        "missing target comparison",
    )
    witnesses = rows[0]["comparison"].get("witnesses")
    require(type(witnesses) is dict, "missing witnesses")
    compact_rows = [
        row
        for row in b["rows"]
        if type(row) is list and len(row) == 11 and row[0] == "probe.score"
    ]
    require(
        len(compact_rows) == 1
        and compact_rows[0][2] == rows[0].get("status")
        and type(compact_rows[0][8]) is list
        and len(compact_rows[0][8]) == 3
        and compact_rows[0][8][0] == rows[0]["comparison"].get("status")
        and compact_rows[0][8][2] == witnesses,
        "compact comparison mismatch",
    )
    kind = {"relaxed_post": "added_result", "narrowed_pre": "removed_input"}.get(case)
    selected = None
    if kind:
        selected = witnesses.get(kind)
        require(
            type(selected) is dict
            and type(selected.get("args")) is list
            and len(selected["args"]) == 1
            and type(selected["args"][0]) is int,
            "missing comparison witness",
        )
        x = selected["args"][0]
        require(-(1 << 63) <= x < (1 << 63), "witness outside i64")
        if kind == "removed_input":
            require(x != 0, "invalid removed-input witness")
        else:
            require(
                type(selected.get("result")) is int
                and -(1 << 63) <= selected["result"] < (1 << 63)
                and selected["result"] != x,
                "invalid added-result witness",
            )
    return dict(
        status=expected,
        exit=status,
        witness_kind=kind,
        witness=selected,
        # This is a contract-only observation, not a proof of the body.
        scope="contracts_only",
    )


def invoke(argv, work, env):
    with (
        tempfile.TemporaryFile(dir=work) as out,
        tempfile.TemporaryFile(dir=work) as err,
    ):
        result = subprocess.run(
            [str(x) for x in argv],
            cwd=work,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=err,
            timeout=120,
        )
        require(out.tell() <= LIMIT and err.tell() <= LIMIT, "process output limit")
        out.seek(0)
        err.seek(0)
        return result.returncode, out.read(), err.read()


def file_hash(path):
    require(path.is_absolute() and path.is_file(), "absolute file required")
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


def vera_identity():
    dist = importlib.metadata.distribution("veralang")
    require(dist.version == "0.2.11", "unexpected Vera release")
    entries = [
        entry
        for entry in dist.entry_points
        if entry.group == "console_scripts" and entry.name == "vera"
    ]
    require(
        len(entries) == 1 and entries[0].value == "vera.cli:main",
        "unexpected Vera entry point",
    )
    package = Path(dist.locate_file("vera")).resolve()
    paths = sorted(
        p
        for p in package.rglob("*")
        if p.is_file() and p.suffix in (".py", ".lark", ".mjs", ".wasm")
    )
    require(paths, "missing Vera package")
    digest = hashlib.sha256()
    for path in paths:
        digest.update(path.relative_to(package).as_posix().encode() + b"\0")
        digest.update(bytes.fromhex(file_hash(path)[7:]))
    metadata = dist.read_text("METADATA")
    require(type(metadata) is str and metadata, "missing Vera metadata")
    return dict(
        version=dist.version,
        entry_point=entries[0].value,
        metadata_sha256=k.sha256(metadata.encode()),
        package_sha256="sha256:" + digest.hexdigest(),
        files=len(paths),
        python_version=sys.version.split()[0],
        z3_version=importlib.metadata.version("z3-solver"),
        lark_version=importlib.metadata.version("lark"),
        wasmtime_version=importlib.metadata.version("wasmtime"),
    )


def execute(compiler, work, env, vera, spx):
    against = ROOT / "scripts/graph_review/against.py"
    python = Path(sys.executable)
    vera_cmd = [python, "-I", "-B", "-c", "from vera.cli import main; main()"]
    semantic, raw = {"vera": {}, "semaprax": {}}, {"vera": {}, "semaprax": {}}
    (work / "before.vera").write_bytes(vera["identity"])
    base = work / "before.spx"
    base.write_bytes(spx["identity"])
    for case in CASES:
        vera_path = work / "probe.vera"
        vera_path.write_bytes(vera[case])
        status, response, stderr = invoke(
            [*vera_cmd, "verify", "--json", vera_path.name], work, env
        )
        require(
            not stderr and vera_path.read_bytes() == vera[case],
            "Vera process or source drift",
        )
        semantic["vera"][case] = semantic_verify(response, status)
        raw["vera"][case] = response
        new = work / "after.spx"
        new.write_bytes(spx[case])
        args = [
            python,
            "-I",
            "-B",
            against,
            "--compiler",
            compiler,
            "--before",
            base,
            "--after",
            new,
            "--max-bytes",
            "65536",
        ]
        s, full, err = invoke(args, work, env)
        t, compact, err2 = invoke([*args, "--compact"], work, env)
        require(
            not err
            and not err2
            and base.read_bytes() == spx["identity"]
            and new.read_bytes() == spx[case],
            "against process or source drift",
        )
        semantic["semaprax"][case] = compare_report(full, compact, s, t, case)
        raw["semaprax"][case] = {"full": full, "compact": compact}
    s, result, err = invoke(
        [*vera_cmd, "verify", "--json", "--against", "before.vera", "probe.vera"],
        work,
        env,
    )
    require(
        not err and (work / "before.vera").read_bytes() == vera["identity"],
        "Vera against stderr or source drift",
    )
    semantic["vera_against"] = refusal(result, s)
    raw["vera_against"] = result
    return semantic, raw


def body_trials(compiler, work, env, spx):
    """Keep x as the baseline body under both contracts, then sample the same mutants."""
    cases = work / "arguments.json"
    cases.write_bytes(b'[["0"],["2"]]\n')
    observed = {}
    for kind in ("strong", "weak"):
        data = spx["identity"]
        if kind == "weak":
            data = data.replace(b"ensures result == x", b"ensures true")
        source = work / "body.spx"
        source.write_bytes(data)
        code, raw, err = invoke(
            [
                sys.executable,
                "-I",
                "-B",
                ROOT / "scripts/graph_review/break_body.py",
                "--compiler",
                compiler,
                "--source",
                source,
                "--target",
                "probe.score",
                "--cases",
                cases,
                "--scratch",
                work,
            ],
            work,
            env,
        )
        require(
            code == 0 and not err and source.read_bytes() == data,
            "wrong-body trial refused",
        )
        receipt = decode(raw)
        require(
            receipt["source"] == k.sha256(data)
            and receipt["arguments"] == [["0"], ["2"]]
            and receipt["compiler"] == file_hash(compiler),
            "wrong-body binding",
        )
        mutants = receipt["mutants"]
        require(
            [m["replacement"] for m in mutants] == ["0", "1", "-1"],
            "mutation inventory",
        )
        constant = mutants[0]
        expected = spx["wrong_body" if kind == "strong" else "relaxed_post"]
        require(constant["source"] == k.sha256(expected), "different constant body")
        expected_class = (
            "postcondition_failure" if kind == "strong" else "changed_return"
        )
        require(
            [c["classification"] for c in constant["cases"]]
            == ["same_sampled_behavior", expected_class],
            "constant mutation status",
        )
        observed[kind] = dict(
            source=receipt["source"],
            receipt=k.sha256(raw),
            arguments=receipt["arguments"],
            trials=[
                dict(
                    replacement=m["replacement"],
                    status=m["status"],
                    reason=m.get("reason"),
                    classifications=[c["classification"] for c in m["cases"]],
                )
                for m in mutants
            ],
        )
    return observed


def run(compiler, scratch):
    require(compiler.is_absolute() and compiler.is_file(), "absolute compiler required")
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = dict(
        compiler=compiler,
        python=Path(sys.executable),
        driver=Path(__file__).resolve(),
        counter=Path(k.__file__).resolve(),
        common=HERE.parent / "repair_context/common.py",
        packet=HERE.parent / "kodo/source_packet.py",
        against=ROOT / "scripts/graph_review/against.py",
        review=ROOT / "scripts/graph_review/review.py",
        clauses=ROOT / "scripts/graph_review/clauses.py",
        divisors=ROOT / "scripts/graph_review/divisors.py",
        api_diff=ROOT / "scripts/graph_review/api_diff.py",
        impact=ROOT / "scripts/graph_review/impact.py",
        policy=ROOT / "scripts/graph_review/policy.py",
        order=ROOT / "scripts/graph_review/contract_order.py",
        strength=ROOT / "scripts/graph_review/strength.py",
        tokenizer_reference=HERE.parent / "ailang/transfer/local.json",
    )
    for tool in ("break_body", "regression", "mutation", "run_impacted"):
        files[tool] = ROOT / "scripts/graph_review" / (tool + ".py")
    pins = {name: file_hash(path) for name, path in files.items()}
    vera = vera_identity()
    counter = k.TokenCounter()
    tokenizers = [counter.identity(t) for t in k.PINNED_TOKENIZERS]
    require(
        all(t["package_version"] == "0.12.0" for t in tokenizers)
        and tokenizers
        == decode(files["tokenizer_reference"].read_bytes())["tokenizers"],
        "tokenizer identity drift",
    )
    sources = {language: fixtures(language) for language in ("vera", "semaprax")}
    with tempfile.TemporaryDirectory(prefix="vera-contract-", dir=scratch) as root:
        work = Path(root)
        env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "PATH": "/usr/bin:/bin"}
        first, first_raw = execute(
            compiler, work, env, sources["vera"], sources["semaprax"]
        )
        second, second_raw = execute(
            compiler, work, env, sources["vera"], sources["semaprax"]
        )
        require(
            first == second and first_raw["semaprax"] == second_raw["semaprax"],
            "semantic replay drift",
        )
        first["body_trials"] = body_trials(compiler, work, env, sources["semaprax"])
    require(
        vera_identity() == vera
        and pins == {name: file_hash(path) for name, path in files.items()},
        "tool drift",
    )
    return dict(
        schema="semaprax.vera-contract-trial.v1",
        tools=pins,
        vera=vera,
        tokenizers=tokenizers,
        sources={
            language: {name: k.cost(counter, value) for name, value in states.items()}
            for language, states in sources.items()
        },
        observations=first,
        responses=dict(
            vera={
                name: k.cost(counter, value)
                for name, value in first_raw["vera"].items()
            },
            semaprax={
                name: {form: k.cost(counter, value) for form, value in forms.items()}
                for name, forms in first_raw["semaprax"].items()
            },
            vera_against=k.cost(counter, first_raw["vera_against"]),
        ),
        nonclaims=[
            "contract_comparison_does_not_verify_body",
            "no_cross_tool_proof_equivalence",
        ],
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(json.dumps(run(args.compiler, args.scratch), sort_keys=True, indent=2))
