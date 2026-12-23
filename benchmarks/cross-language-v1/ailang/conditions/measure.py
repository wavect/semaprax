"""Bounded calendar condition pairs and executed lazy-guard witnesses."""

import argparse
import importlib.util
import json
import re
from pathlib import Path
import tempfile
import time

HERE = Path(__file__).resolve().parent
CALENDAR = HERE.parent / "calendar"
spec = importlib.util.spec_from_file_location(
    "calendar_experiment", CALENDAR / "compare.py"
)
calendar = importlib.util.module_from_spec(spec)
spec.loader.exec_module(calendar)

YEARS = (1, 4, 1900, 2000)
PAIRS = (("A", 1, 4), ("B", 4, 1900), ("C", 1900, 2000))
LAZY = (
    ("and_skipped", "gate_and", False, 0, 0),
    ("and_reached", "gate_and", True, 0, None),
    ("or_skipped", "gate_or", True, 0, 1),
    ("or_reached", "gate_or", False, 0, None),
    ("and_value", "gate_and", True, 1, 1),
    ("or_value", "gate_or", False, 1, 1),
)
LAZY += tuple(("div_" + name, *other) for name, *other in LAZY)
LANES = ("ailang", "interpreter", "native", "wasm")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def vectors():
    out = []
    for year in YEARS:
        a, b, c = year % 4 == 0, year % 100 != 0, year % 400 == 0
        decision = a and (b or c)
        out.append(
            {
                "year": year,
                "leaves": [a, b, c],
                "decision": decision,
                "evaluated_by_lazy_semantics": [True, a, a and not b],
            }
        )
    return out


def verify_pairs(rows):
    require(
        type(rows) is list
        and json.dumps(rows, sort_keys=True) == json.dumps(vectors(), sort_keys=True),
        "condition vectors drift",
    )
    by_year = {row["year"]: row for row in rows}
    for condition, left, right in PAIRS:
        i = "ABC".index(condition)
        a, b = by_year[left], by_year[right]
        require(
            a["decision"] != b["decision"]
            and a["leaves"][i] != b["leaves"][i]
            and all(a["leaves"][j] == b["leaves"][j] for j in range(3) if j != i),
            "independence pair invalid",
        )
    return [{"condition": name, "years": [left, right]} for name, left, right in PAIRS]


def expected_packed(rows):
    value = 0
    for index, row in enumerate(rows):
        a, b, c = row["leaves"]
        bits = 8 * a + 4 * b + 2 * c + row["decision"]
        value += bits * (16**index)
    return value


def calendar_source(base, language):
    require(language in ("ail", "spx"), "unknown language")
    text = base.decode("utf-8")
    if language == "spx":
        body = "    y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)\n"
        marker = '@id("app.main")\nfn main() -> i64\n{'
    else:
        body = "{ (y % 4 == 0) && ((y % 100 != 0) || (y % 400 == 0)) }"
        marker = "export func main() -> int ! {} {"
    require(
        text.count(body) == 1 and text.count(marker) == 1,
        "calendar body or entry drift",
    )
    prefix, old = text.split(marker)
    require(old.strip().split() == ["days(2,", "1900)", "}"], "calendar entry shape")
    expressions = []
    for index, year in enumerate(YEARS):
        leaves = [
            f"{year} % 4 == 0",
            f"{year} % 100 != 0",
            f"{year} % 400 == 0",
            f"leap({year})",
        ]
        packed = " + ".join(
            f"{weight} * {calendar.choose(language == 'ail', leaf, 1, 0)}"
            for weight, leaf in zip((8, 4, 2, 1), leaves, strict=True)
        )
        expressions.append(f"({16**index} * ({packed}))")
    return (prefix + marker + "\n    " + " + ".join(expressions) + "\n}\n").encode()


def lazy_source(language, name):
    require(language in ("ail", "spx"), "unknown language")
    if name.startswith("div_"):
        source = lazy_source(language, name[4:])
        old, new = (
            (b"requires value != 0 { true }", b"{ 1 / value == 1 }")
            if language == "spx"
            else (b"  requires { value != 0 }\n{ true }", b"{ 1 / value == 1 }")
        )
        require(source.count(old) == 1, "probe template drift")
        return source.replace(old, new)
    selected = [row for row in LAZY if row[0] == name]
    require(len(selected) == 1, "unknown lazy case")
    _, function, flag, value, _ = selected[0]
    arg = "true" if flag else "false"
    if language == "spx":
        return f"""module conditions;
@id("probe.rhs") fn rhs(value: i64) -> bool requires value != 0 {{ true }}
@id("probe.and") fn gate_and(flag: bool, value: i64) -> bool {{ flag && rhs(value) }}
@id("probe.or") fn gate_or(flag: bool, value: i64) -> bool {{ flag || rhs(value) }}
@id("app.main") fn main() -> i64 {{ if {function}({arg}, {value}) {{ 1 }} else {{ 0 }} }}
""".encode()
    return f"""module conditions
pure func rhs(value: int) -> bool
  requires {{ value != 0 }}
{{ true }}
pure func gate_and(flag: bool, value: int) -> bool {{ flag && rhs(value) }}
pure func gate_or(flag: bool, value: int) -> bool {{ flag || rhs(value) }}
export func main() -> int ! {{}} {{ if {function}({arg}, {value}) then 1 else 0 }}
""".encode()


def status_line(stderr):
    """The status line, without the position lines later interpreters add to it."""
    found = re.fullmatch(
        rb"([^\n]+\n)  fault: 1 / value in probe\.rhs\n  operands: 1 / 0\n"
        rb"  source: conditions\.spx:[1-9][0-9]*:[1-9][0-9]*\n",
        stderr,
    )
    return found[1] if found else stderr


def check_result(lane, proc, expected, division=False):
    if expected is None and division:
        if lane == "wasm":
            body = json.loads(proc.stdout)
            require(
                proc.returncode == 0
                and not proc.stderr
                and body["status"] == "trap"
                and body["code"] is None
                and body["message"] == "Division by zero",
                "wrong Wasm trap",
            )
            return dict(
                outcome="division_by_zero", wasm_status="trap", **calendar.record(proc)
            )
        code, message = {
            "native": (71, b"SEMAPRAX checked arithmetic failure: invalid division\n"),
            "interpreter": (
                1,
                b"single-file execution failed with language status semaprax.status.v1/semaprax.arithmetic.v1/4 (division by zero)\n",
            ),
            "ailang": (
                1,
                b"Error: execution failed: RT001: integer division by zero at conditions.ail:3:5\n",
            ),
        }[lane]
        require(
            proc.returncode == code
            and (status_line(proc.stderr) if lane == "interpreter" else proc.stderr)
            == message
            and not proc.stdout,
            f"unexpected {lane} division outcome {proc.returncode} {proc.stderr[:200]!r}",
        )
        return dict(outcome="division_by_zero", **calendar.record(proc))

    if expected is not None:
        if lane == "wasm":
            value = json.loads(proc.stdout)
            require(
                proc.returncode == 0
                and not proc.stderr
                and value.get("status") == "returned"
                and value.get("values") == [str(expected)],
                "wasm value",
            )
            return {
                "outcome": "returned",
                "value": str(expected),
                "wasm_status": "returned",
                **calendar.record(proc),
            }
        require(
            proc.returncode == 0
            and not proc.stderr
            and proc.stdout == f"{expected}\n".encode(),
            f"{lane} value {proc.returncode} {proc.stdout[:100]!r} {proc.stderr[:300]!r}",
        )
        return {"outcome": "returned", "value": str(expected), **calendar.record(proc)}
    if lane == "ailang":
        ok = (
            proc.returncode == 1
            and not proc.stdout
            and proc.stderr.startswith(
                b"Error: execution failed: contract violation: requires failed in rhs at conditions.ail:"
            )
        )
    elif lane == "interpreter":
        ok = (
            proc.returncode == 1
            and not proc.stdout
            and proc.stderr.startswith(
                b"single-file execution failed with language status semaprax.status.v1/semaprax.contract.v1/1 "
            )
        )
    elif lane == "native":
        ok = (
            proc.returncode == 70
            and not proc.stdout
            and proc.stderr.startswith(
                b"SEMAPRAX contract failure\n  contract: requires value != 0 in probe.rhs\n"
            )
        )
    else:
        value = json.loads(proc.stdout)
        ok = (
            proc.returncode == 0
            and not proc.stderr
            and value.get("status") == "contract_fail"
            and type(value.get("code")) is int
            and value["code"] == 1
        )
    require(ok, lane + " expected reached requires failure")
    return {
        "outcome": "requires_failed",
        **({"wasm_status": "contract_fail", "wasm_code": 1} if lane == "wasm" else {}),
        **calendar.record(proc),
    }


def run_case(compiler, ailang, node, work, env, spx, ail, expected, division=False):
    (work / "conditions.spx").write_bytes(spx)
    ail_name = (
        "calendar.ail" if ail.startswith(b"module calendar\n") else "conditions.ail"
    )
    (work / ail_name).write_bytes(ail)
    for target, output in (("native", work / "app"), ("wasm", work / "pkg")):
        proc = calendar.command(
            [compiler, "build", "conditions.spx", "--target", target, "-o", output],
            work,
            env,
        )
        require(
            proc.returncode == 0 and not proc.stderr,
            "SEMAPRAX build refused: " + repr(proc.stderr[:300]),
        )
    commands = {
        "ailang": [
            ailang,
            "run",
            "--entry",
            "main",
            "--verify-contracts",
            ail_name,
        ],
        "interpreter": [compiler, "run", "conditions.spx"],
        "native": [work / "app"],
        "wasm": [
            node,
            "--disable-wasm-trap-handler",
            calendar.WASM,
            work / "pkg/app.wasm",
            "1",
        ],
    }
    results = {
        lane: check_result(lane, calendar.command(argv, work, env), expected, division)
        for lane, argv in commands.items()
    }
    require(
        (work / "conditions.spx").read_bytes() == spx
        and (work / ail_name).read_bytes() == ail,
        "source drift",
    )
    return {
        "spx_sha256": calendar.sha(spx),
        "ailang_sha256": calendar.sha(ail),
        "native_sha256": calendar.digest(work / "app"),
        "wasm_sha256": calendar.digest(work / "pkg/app.wasm"),
        "expected": None if expected is None else str(expected),
        "lanes": results,
    }


def validate_report(report):
    require(
        type(report) is dict
        and report.get("schema") == "semaprax.ailang-conditions.v1",
        "schema",
    )
    require(
        json.dumps(report.get("vectors"), sort_keys=True)
        == json.dumps(vectors(), sort_keys=True)
        and report.get("independence_pairs") == verify_pairs(vectors()),
        "vectors",
    )
    cases = report.get("cases")
    require(type(cases) is list and len(cases) == len(LAZY) + 1, "case inventory")
    expected = [("calendar", expected_packed(vectors()))] + [
        (row[0], row[4]) for row in LAZY
    ]
    for row, (name, value) in zip(cases, expected, strict=True):
        require(
            row.get("case") == name
            and row.get("expected") == (None if value is None else str(value))
            and type(row.get("lanes")) is dict
            and set(row["lanes"]) == set(LANES),
            "case identity",
        )
        for field in ("spx_sha256", "ailang_sha256", "native_sha256", "wasm_sha256"):
            require(
                type(row.get(field)) is str
                and re.fullmatch(r"sha256:[0-9a-f]{64}", row[field]),
                "artifact hash",
            )
        for lang, key in (("spx", "spx_sha256"), ("ail", "ailang_sha256")):
            source = (
                calendar_source(calendar.FILES[lang].read_bytes(), lang)
                if name == "calendar"
                else lazy_source(lang, name)
            )
            require(row[key] == calendar.sha(source), "case source identity")
        division = name.startswith("div_")
        for lane in LANES:
            item = row["lanes"][lane]
            require(
                type(item) is dict
                and all(
                    type(item.get(field)) is str
                    and re.fullmatch(r"sha256:[0-9a-f]{64}", item[field])
                    for field in ("stdout_sha256", "stderr_sha256")
                ),
                "stream hash",
            )
            require(
                item.get("outcome")
                == (
                    ("division_by_zero" if division else "requires_failed")
                    if value is None
                    else "returned"
                ),
                "lane outcome",
            )
            require(
                type(item.get("exit")) is int
                and item["exit"]
                == (
                    0
                    if value is not None or lane == "wasm"
                    else (71 if division else 70)
                    if lane == "native"
                    else 1
                ),
                "lane status",
            )
            if lane == "wasm":
                require(
                    item.get("wasm_status")
                    == (
                        ("trap" if division else "contract_fail")
                        if value is None
                        else "returned"
                    ),
                    "wasm status",
                )
                if value is None and not division:
                    require(
                        type(item.get("wasm_code")) is int and item["wasm_code"] == 1,
                        "wasm selector",
                    )
                if division and value is None:
                    require(
                        "wasm_code" not in item,
                        "division cannot claim contract selector",
                    )
            elif value is None:
                require(item["stdout_sha256"] == calendar.sha(b""), "failure stdout")
            if value is not None:
                require(item.get("value") == str(value), "lane value")
                if lane != "wasm":
                    require(
                        item.get("stdout_sha256")
                        == calendar.sha(f"{value}\n".encode()),
                        "lane stdout",
                    )
    return True


def measure(compiler, ailang, node, z3, scratch):
    tools = {
        "compiler": compiler,
        "ailang": ailang,
        "node": node,
        "z3": z3,
        "wasm_runner": calendar.WASM,
        "runner": Path(__file__).resolve(),
        "calendar_helper": CALENDAR / "compare.py",
        **calendar.FILES,
    }
    require(
        all(p.is_absolute() and p.is_file() for p in tools.values())
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute inputs",
    )
    identities = {name: calendar.digest(path) for name, path in tools.items()}
    original = {key: path.read_bytes() for key, path in calendar.FILES.items()}
    checked_vectors = vectors()
    pairs = verify_pairs(checked_vectors)
    rows = []
    started = time.monotonic()
    with tempfile.TemporaryDirectory(
        prefix="calendar-conditions-", dir=scratch
    ) as root:
        root = Path(root)
        env = {
            "PATH": str(z3.parent) + ":/usr/bin:/bin",
            "LC_ALL": "C",
            "HOME": str(root),
            "TMPDIR": str(root),
            "GOMAXPROCS": "1",
            "GOMEMLIMIT": "384MiB",
        }
        version = calendar.command([ailang, "--version"], root, env)
        require(
            version.returncode == 0
            and b"AILANG v1.1.0\n" in version.stdout
            and calendar.RELEASE.encode() in version.stdout,
            "AILANG release",
        )
        work = root / "calendar"
        work.mkdir()
        rows.append(
            {
                "case": "calendar",
                **run_case(
                    compiler,
                    ailang,
                    node,
                    work,
                    env,
                    calendar_source(original["spx"], "spx"),
                    calendar_source(original["ail"], "ail"),
                    expected_packed(checked_vectors),
                ),
            }
        )
        for name, _, _, _, expected in LAZY:
            require(time.monotonic() - started < 180, "deadline")
            work = root / name
            work.mkdir()
            rows.append(
                {
                    "case": name,
                    **run_case(
                        compiler,
                        ailang,
                        node,
                        work,
                        env,
                        lazy_source("spx", name),
                        lazy_source("ail", name),
                        expected,
                        name.startswith("div_"),
                    ),
                }
            )
    require(
        identities == {name: calendar.digest(path) for name, path in tools.items()},
        "tool or source drift",
    )
    report = {
        "schema": "semaprax.ailang-conditions.v1",
        "authority": "none",
        "tools": identities,
        "vectors": checked_vectors,
        "independence_pairs": pairs,
        "cases": rows,
    }
    validate_report(report)
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "node", "z3", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(
        json.dumps(
            measure(args.compiler, args.ailang, args.node, args.z3, args.scratch),
            indent=2,
            sort_keys=True,
        )
    )
