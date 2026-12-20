"""Compare a bounded static effect policy with AILANG's observed runtime budgets."""

import argparse
import json
import os
from pathlib import Path
import sys
import tempfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[3]
sys.path.insert(0, str(ROOT / "scripts/surface_audit"))
sys.path.insert(0, str(ROOT / "scripts/graph_effects"))
import audit  # noqa: E402
import effects  # noqa: E402

EFFECT = "process.stdout.write"
CASES = {
    "exact": ("@limit=1", 1, 0, b"A\n", None),
    "over": (
        "@limit=1",
        2,
        1,
        b"A\n",
        "budget exhausted: semantic limit=1, used=1 (physical: 1)",
    ),
    "atmin": ("@min=1", 1, 1, b"A\n", "budget underrun: min=1, actual=0"),
    "both": ("@min=1 @limit=1", 1, 0, b"A\n", None),
    "zero": (
        "@limit=0",
        1,
        1,
        b"",
        "budget exhausted: semantic limit=0, used=0 (physical: 0)",
    ),
    "under": ("@min=2", 1, 1, b"A\n", "budget underrun: min=2, actual=0"),
    "two": ("@limit=2", 2, 0, b"A\nA\n", None),
    "usercall": (None, 1, 1, b"A\n", "budget underrun: min=1, actual=0"),
}
POLICIES = (
    ("max_one", 1, None, "within_static_limit", None, 0),
    ("max_two", 2, None, "within_static_limit", None, 0),
    ("max_zero", 0, None, "above_static_limit", None, 3),
    ("min_zero", None, 0, None, "meets_static_minimum", 0),
    ("min_one", None, 1, None, "meets_static_minimum", 0),
    ("min_two", None, 2, None, "impossible_static_minimum", 3),
    ("both_one", 1, 1, "within_static_limit", "meets_static_minimum", 0),
    ("both_impossible", 2, 2, "within_static_limit", "impossible_static_minimum", 3),
)


def spx_source(writes):
    audit.require(type(writes) is int and writes in (1, 2), "write count")
    lines = "".join(f"    let write{i} = stdout_write(view);\n" for i in range(writes))
    conditions = " && ".join(f"write{i} == 2usize" for i in range(writes))
    return (
        """module test.stdout_transcript;
permit { process.stdout.write }
@id("app.main")
fn main() -> i64 uses { process.stdout.write } {
    let data = [65u8, 10u8];
    let view = array_as_slice(data);
"""
        + lines
        + f"    if {conditions} {{ 7 }} else {{ 0 }}\n"
        + "}\n"
    ).encode()


def ailang_source(name):
    audit.require(name in CASES, "unknown AILANG case")
    annotation, count, _, _, _ = CASES[name]
    head = f"module {name}\nimport std/io (println)\n"
    if name == "usercall":
        return (
            head
            + """func one() -> () ! {IO @min=1} {
  println("A");
  ()
}
export func main() -> () ! {IO} { one() }
"""
        ).encode()
    body = '  println("A");\n' * count
    return (
        head
        + f"export func main() -> () ! {{IO {annotation}}} {{\n"
        + body
        + "  ()\n}\n"
    ).encode()


def validate_ailang(name, status, stdout, stderr):
    _, _, wanted_status, wanted_stdout, diagnostic = CASES[name]
    audit.require(
        type(status) is int and status == wanted_status and stdout == wanted_stdout,
        "AILANG outcome",
    )
    if diagnostic is None:
        audit.require(stderr == b"", "unexpected AILANG stderr")
    else:
        expected = (
            "Error: execution failed: effect 'IO' " + diagnostic + "\n"
        ).encode()
        audit.require(stderr.startswith(expected), "AILANG budget diagnostic")
        audit.require(stderr.count(b"Hint:") == 1, "AILANG budget hint")


def validate_policy(
    report, status, maximum, minimum, max_status, min_status, expected_exit
):
    audit.require(
        type(report) is dict
        and type(status) is int
        and status == expected_exit
        and report.get("authority") == "none"
        and report.get("runtime_enforcement") is False,
        "static report status",
    )
    bound = report.get("bound")
    audit.require(
        type(bound) is dict
        and bound.get("status") == "known"
        and type(bound.get("effects")) is dict
        and bound["effects"].get(EFFECT) == 1
        and type(bound.get("normal_return_lower")) is dict
        and bound["normal_return_lower"].get(EFFECT) == 1,
        "static count",
    )
    for key, limit, expected in (
        ("policy", maximum, max_status),
        ("minimum_policy", minimum, min_status),
    ):
        rows = report.get(key)
        audit.require(
            type(rows) is list and len(rows) == (0 if limit is None else 1),
            "policy inventory",
        )
        if limit is not None:
            audit.require(
                type(rows[0]) is dict
                and rows[0].get("effect") == EFFECT
                and rows[0].get("status") == expected,
                "policy classification",
            )


def invoke_ailang(ailang, name, source, work, env):
    path = work / (name + ".ail")
    path.write_bytes(source)
    status, stdout, stderr = audit.run(
        [ailang, "run", "--caps", "IO", "--entry", "main", path.name], work, env
    )
    audit.require(path.read_bytes() == source, "AILANG source drift")
    return status, stdout, stderr


def compare(compiler, ailang, scratch):
    audit.require(
        compiler.is_absolute()
        and compiler.is_file()
        and ailang.is_absolute()
        and ailang.is_file()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute executables and scratch required",
    )
    files = (
        compiler,
        ailang,
        Path(__file__).resolve(),
        Path(audit.__file__).resolve(),
        Path(effects.__file__).resolve(),
    )
    before = {str(path): audit.file_digest(path) for path in files}
    with tempfile.TemporaryDirectory(prefix="ailang-effects-", dir=scratch) as root:
        work = Path(root)
        home = work / "home"
        home.mkdir()
        env = {
            "LC_ALL": "C",
            "PATH": os.environ.get("PATH", os.defpath),
            "HOME": str(home),
            "TMPDIR": str(work),
            "GOMAXPROCS": "1",
        }
        version_status, version, version_error = audit.run(
            [ailang, "--version"], work, env
        )
        audit.require(
            version_status == 0
            and not version_error
            and version.startswith(b"AILANG v1.1.0\n"),
            "AILANG version",
        )
        ailang_rows = []
        for name in CASES:
            source = ailang_source(name)
            status, stdout, stderr = invoke_ailang(ailang, name, source, work, env)
            validate_ailang(name, status, stdout, stderr)
            ailang_rows.append(
                {
                    "case": name,
                    "source_sha256": audit.digest(source),
                    "exit": status,
                    "stdout": stdout.decode("ascii"),
                    "stdout_sha256": audit.digest(stdout),
                    "stdout_bytes": len(stdout),
                    "stderr_sha256": audit.digest(stderr),
                    "budget_diagnostic": CASES[name][4],
                }
            )
        sources = []
        for count in (1, 2):
            path, checked = audit.observe(
                compiler, work, env, f"writes{count}", spx_source(count)
            )
            if count == 1:
                audit.require(
                    checked["exit"] == 0 and not checked["errors"],
                    "single write refused",
                )
                single_path = path
            else:
                audit.require(
                    checked["exit"] == 1 and "SPX-T269" in checked["errors"],
                    "two-write control",
                )
            sources.append({"writes": count, **checked})
        policies = []
        for name, maximum, minimum, max_status, min_status, expected_exit in POLICIES:
            max_path = min_path = None
            if maximum is not None:
                max_path = work / (name + "-max.json")
                max_path.write_text(
                    json.dumps({EFFECT: maximum}, separators=(",", ":")) + "\n"
                )
            if minimum is not None:
                min_path = work / (name + "-min.json")
                min_path.write_text(
                    json.dumps({EFFECT: minimum}, separators=(",", ":")) + "\n"
                )
            report, status = effects.generate(
                compiler,
                single_path,
                "app.main",
                max_path,
                scratch,
                minimums_path=min_path,
            )
            validate_policy(
                report, status, maximum, minimum, max_status, min_status, expected_exit
            )
            policies.append(
                {
                    "case": name,
                    "exit": status,
                    "maximum": maximum,
                    "minimum": minimum,
                    "upper_status": max_status,
                    "minimum_status": min_status,
                    "report_sha256": audit.digest(effects.review.encode(report)),
                    "graph_sha256": report["graph"],
                }
            )
        audit.require(
            single_path.read_bytes() == spx_source(1), "SEMAPRAX source drift"
        )
    audit.require(
        before == {str(path): audit.file_digest(path) for path in files}, "tool drift"
    )
    return {
        "schema": "semaprax.ailang-budget-comparison.v1",
        "authority": "none",
        "compiler_sha256": before[str(compiler)],
        "ailang_sha256": before[str(ailang)],
        "script_sha256": before[str(Path(__file__).resolve())],
        "surface_audit_sha256": before[str(Path(audit.__file__).resolve())],
        "effects_sha256": before[str(Path(effects.__file__).resolve())],
        "ailang_version_sha256": audit.digest(version),
        "ailang": ailang_rows,
        "semaprax_sources": sources,
        "semaprax_static_policies": policies,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(
        json.dumps(
            compare(args.compiler, args.ailang, args.scratch), indent=2, sort_keys=True
        )
    )
