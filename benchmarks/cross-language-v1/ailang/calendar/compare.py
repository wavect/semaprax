"""Checked Gregorian workloads on the selected AILANG and SEMAPRAX tools."""

import argparse
import calendar
import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
WASM = ROOT / "proofs/rattle-list/wasm_runner.mjs"
RELEASE = "154bc3aa5df701f331cfe7da7e44038e5060b26a"
DEV = "9fad89efdb6eb53162d8a55c8551a0a13762613b"
TASK = "benchmarks/contract_leap_year.yml"
FILES = {"ail": HERE / "calendar.ail", "spx": HERE / "calendar.spx"}
LANES = ("ailang", "interpreter", "native", "wasm")
BATCH = 40


def require(ok, message):
    if not ok:
        raise ValueError(message)


def sha(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def digest(path):
    with path.open("rb") as f:
        return "sha256:" + hashlib.file_digest(f, "sha256").hexdigest()


def cases():
    for y in (1900, 2000, 2024, 2023):
        yield ("leap", y, int(calendar.isleap(y)))
    for m, y in ((2, 2000), (2, 1900), (4, 2023)):
        yield ("days", (m, y), calendar.monthrange(y, m)[1])
    for y in range(1600, 2000, BATCH):
        yield ("batch", y, BATCH * 12)
    yield ("requires", (0, 1900), None)
    yield ("requires", (13, 2000), None)
    yield ("ensures", (2, 1900), None)


def choose(ail, condition, yes, no):
    return (
        f"(if {condition} then {yes} else {no})"
        if ail
        else f"(if {condition} {{ {yes} }} else {{ {no} }})"
    )


def add(exprs):
    if len(exprs) == 1:
        return exprs[0]
    middle = len(exprs) // 2
    return f"({add(exprs[:middle])} + {add(exprs[middle:])})"


def program(base, lang, kind, arg):
    ail = lang == "ail"
    marker = (
        "export func main() -> int ! {} {"
        if ail
        else '@id("app.main")\nfn main() -> i64\n{'
    )
    text = base.decode()
    require(
        text.count(marker) == 1
        and text.split(marker)[1].strip().split() == ["days(2,", "1900)", "}"],
        "unexpected entry",
    )
    prefix = text.split(marker)[0]
    if kind == "ensures":
        expr = (
            "(y % 4 == 0) && ((y % 100 != 0) || (y % 400 == 0))"
            if ail
            else "y % 4 == 0 && (y % 100 != 0 || y % 400 == 0)"
        )
        require(prefix.count(expr) == 1, "century control drift")
        prefix = prefix.replace(expr, "y % 4 == 0")
    if kind == "batch":
        # Each contribution is 0 or 1. Only a perfect match can reach 480.
        tests = []
        for m in range(1, 13):
            values = {calendar.monthrange(y, m)[1] for y in range(arg, arg + BATCH)}
            require(m == 2 or len(values) == 1, "unexpected month variability")
            want = "feb" if m == 2 else str(values.pop())
            tests.append(choose(ail, f"days({m}, y) == {want}", 1, 0))
        header = (
            "pure func matches(y: int, feb: int) -> int {"
            if ail
            else '@id("date.matches")\nfn matches(y: i64, feb: i64) -> i64\n{'
        )
        prefix += header + "\n    " + add(tests) + "\n}\n\n"
        call = add(
            [
                f"matches({y}, {calendar.monthrange(y, 2)[1]})"
                for y in range(arg, arg + BATCH)
            ]
        )
    elif kind == "leap":
        call = choose(ail, f"leap({arg})", 1, 0)
    else:
        call = f"days({arg[0]}, {arg[1]})"
    return (prefix + marker + "\n    " + call + "\n}\n").encode()


def outcome(lane, proc, kind, want):
    code, out, err = proc.returncode, proc.stdout, proc.stderr
    if want is not None:
        if lane == "wasm":
            data = json.loads(out)
            ok = (
                code == 0
                and not err
                and data.get("status") == "returned"
                and data.get("values") == [str(want)]
            )
        else:
            ok = code == 0 and not err and out == f"{want}\n".encode()
        require(
            ok, f"{lane} {kind} expected {want}: {code} {out[:200]!r} {err[:350]!r}"
        )
        return "returned"
    require(kind in ("requires", "ensures"), "missing expected result")
    name = "days" if kind == "requires" else "leap"
    status = 1 if kind == "requires" else 2
    if lane == "ailang":
        ok = (
            code == 1
            and not out
            and err.startswith(
                f"Error: execution failed: contract violation: {kind} failed in {name} at calendar.ail:".encode()
            )
        )
    elif lane == "interpreter":
        ok = (
            code == 1
            and not out
            and err.startswith(
                f"single-file execution failed with language status semaprax.status.v1/semaprax.contract.v1/{status} ".encode()
            )
        )
    elif lane == "native":
        ok = (
            code == 70
            and not out
            and err.startswith(
                f"SEMAPRAX contract failure\n  contract: {kind} ".encode()
            )
            and f" in date.{name}\n".encode() in err
        )
    else:
        data = json.loads(out)
        ok = (
            code == 0
            and not err
            and data.get("status") == "contract_fail"
            and type(data.get("code")) is int
            and data["code"] == status
        )
    require(ok, f"{lane} expected {kind} failure: {code} {out[:200]!r} {err[:400]!r}")
    return kind + "_failed"


def command(argv, work, env):
    with (
        tempfile.TemporaryFile(dir=work) as out,
        tempfile.TemporaryFile(dir=work) as err,
    ):
        proc = subprocess.run(
            argv,
            cwd=work,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=err,
            timeout=30,
        )
        require(max(out.tell(), err.tell()) <= 1048576, "output bound")
        out.seek(0)
        err.seek(0)
        return subprocess.CompletedProcess(
            argv, proc.returncode, out.read(1048576), err.read(1048576)
        )


def record(proc):
    return dict(
        exit=proc.returncode,
        stdout_sha256=sha(proc.stdout),
        stderr_sha256=sha(proc.stderr),
    )


def solver(proc, changed):
    require(
        proc.returncode == int(changed) and not proc.stderr, "unexpected solver exit"
    )
    reply = json.loads(proc.stdout)
    require(
        reply["file"] == "calendar.ail"
        and reply["check"] == dict(passed=True, error_count=0, errors=[]),
        "solver check incomplete",
    )
    v = reply["verify"]
    expected = "counterexample" if changed else "verified"
    require(
        v["available"] is True
        and v["outcome"] == expected
        and v["obligations"] == 2
        and v["verified"] == 2 - int(changed)
        and v["counterexample"] == int(changed)
        and v["inconclusive"] == v["errors"] == v["skipped"] == 0
        and v["runtime_contracts"] == "not_measured"
        and v["numeric_model"]["runtime_equivalence"] == "not_established",
        "incomplete solver outcome",
    )
    results = v["results"]
    require(
        len(results) == 2
        and {r["function"]: r["status"] for r in results}
        == {"days": "verified", "leap": expected},
        "proof inventory",
    )
    if changed:
        row = next(r for r in results if r["function"] == "leap")
        model = {r["name"]: r["value"] for r in row["model"]}
        y = int(model["y"])
        require(
            y % 100 == 0 and y % 400 != 0 and model["result"] == "true",
            "wrong counterexample",
        )
    return dict(**record(proc), verification=v)


def validate(rows):
    require(len(rows) == len(list(cases())), "missing cases")
    for row, (kind, arg, want) in zip(rows, cases(), strict=True):
        expected = "returned" if want is not None else kind + "_failed"
        require(
            [row["kind"], row["arg"], row["expected"]]
            == json.loads(json.dumps([kind, arg, want])),
            "workload drift",
        )
        require(set(row["observations"]) == set(LANES), "missing lane")
        for lane, item in row["observations"].items():
            code = (
                0
                if want is not None or lane == "wasm"
                else 70
                if lane == "native"
                else 1
            )
            require(
                item["outcome"] == expected
                and type(item["exit"]) is int
                and item["exit"] == code,
                "incorrect observation",
            )
            if lane != "wasm" and want is not None:
                require(
                    item["stdout_sha256"] == sha(f"{want}\n".encode()), "wrong value"
                )
            if lane == "wasm":
                data = item["result"]
                if want is None:
                    require(
                        data["status"] == "contract_fail"
                        and type(data["code"]) is int
                        and data["code"] == (1 if kind == "requires" else 2),
                        "wrong Wasm refusal",
                    )
                else:
                    require(
                        data["status"] == "returned" and data["values"] == [str(want)],
                        "wrong Wasm result",
                    )
    return True


def compare(compiler, ailang, node, z3, upstream, scratch):
    tools = dict(
        compiler=compiler,
        ailang=ailang,
        node=node,
        z3=z3,
        wasm_runner=WASM,
        runner=Path(__file__),
        task=upstream / TASK,
        **FILES,
    )
    require(
        all(t.is_absolute() and t.is_file() for t in tools.values())
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute paths required",
    )
    identities = {k: digest(v) for k, v in tools.items()}
    require(
        identities["task"]
        == "sha256:5ed809040d38c594d7a6fd93308e38d6b375e70a0a5910e1517abd766445699b",
        "upstream task drift",
    )
    sources = {k: v.read_bytes() for k, v in FILES.items()}
    started = time.monotonic()
    rows = []
    proofs = {}
    bytecode = {}
    with tempfile.TemporaryDirectory(dir=scratch, prefix="calendar-") as directory:
        root = Path(directory)
        env = {
            "PATH": str(z3.parent) + ":/usr/bin:/bin",
            "LC_ALL": "C",
            "HOME": directory,
            "TMPDIR": directory,
            "GOMAXPROCS": "1",
            "GOMEMLIMIT": "384MiB",
        }
        version = command([ailang, "--version"], root, env)
        require(
            version.returncode == 0
            and b"AILANG v1.1.0\n" in version.stdout
            and RELEASE.encode() in version.stdout,
            "unexpected AILANG release",
        )
        for number, (kind, arg, want) in enumerate(cases()):
            require(time.monotonic() - started < 240, "trial deadline")
            work = root / str(number)
            work.mkdir()
            pair = {k: program(v, k, kind, arg) for k, v in sources.items()}
            for lang, data in pair.items():
                (work / f"calendar.{lang}").write_bytes(data)
            if (kind == "days" and arg == (2, 1900)) or kind == "ensures":
                proofs[kind] = solver(
                    command(
                        [ailang, "ai-check", "--strict", "calendar.ail"], work, env
                    ),
                    kind == "ensures",
                )
            if kind == "ensures":
                for enabled in (True, False):
                    options = ["--verify-contracts"] if enabled else []
                    proc = command(
                        [
                            ailang,
                            "run",
                            "--bytecode",
                            "--entry",
                            "main",
                            *options,
                            "calendar.ail",
                        ],
                        work,
                        env,
                    )
                    if enabled:
                        require(
                            proc.returncode == 2
                            and not proc.stdout
                            and b"CTR004:" in proc.stderr,
                            "missing VM refusal",
                        )
                        bytecode["contract_requested"] = dict(
                            **record(proc), outcome="CTR004"
                        )
                    else:
                        require(
                            proc.returncode == 0
                            and proc.stdout == b"29\n"
                            and not proc.stderr,
                            "unexpected unchecked VM",
                        )
                        bytecode["unchecked"] = dict(
                            **record(proc), actual=29, expected=28, outcome="incorrect"
                        )
            observations = {}
            for lane, argv in (
                (
                    "ailang",
                    [
                        ailang,
                        "run",
                        "--entry",
                        "main",
                        "--verify-contracts",
                        "calendar.ail",
                    ],
                ),
                ("interpreter", [compiler, "run", "calendar.spx"]),
                ("native", [work / "app"]),
                (
                    "wasm",
                    [
                        node,
                        "--disable-wasm-trap-handler",
                        WASM,
                        work / "pkg/app.wasm",
                        "1",
                    ],
                ),
            ):
                if lane in ("native", "wasm"):
                    built = command(
                        [
                            compiler,
                            "build",
                            "calendar.spx",
                            "--target",
                            lane,
                            "-o",
                            "app" if lane == "native" else "pkg",
                        ],
                        work,
                        env,
                    )
                    require(
                        built.returncode == 0,
                        f"{lane} build failed: {built.stderr[:360]!r}",
                    )
                proc = command(argv, work, env)
                observations[lane] = dict(
                    **record(proc), outcome=outcome(lane, proc, kind, want)
                )
                if lane == "wasm":
                    observations[lane]["result"] = json.loads(proc.stdout)
            require(
                all(
                    (work / f"calendar.{lang}").read_bytes() == data
                    for lang, data in pair.items()
                ),
                "generated source drift",
            )
            rows.append(
                dict(
                    kind=kind,
                    arg=arg,
                    expected=want,
                    sources={k: sha(v) for k, v in pair.items()},
                    native=digest(work / "app"),
                    wasm=digest(work / "pkg/app.wasm"),
                    observations=observations,
                )
            )
    validate(json.loads(json.dumps(rows)))
    require(
        identities == {k: digest(v) for k, v in tools.items()}, "tool or input drift"
    )
    return dict(
        schema="semaprax.ailang-calendar.v1",
        task_revision=DEV,
        release=RELEASE,
        tools=identities,
        proofs=proofs,
        bytecode=bytecode,
        rows=rows,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "node", "z3", "upstream", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    print(json.dumps(compare(**vars(parser.parse_args())), indent=2, sort_keys=True))
