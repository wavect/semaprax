"""Compare standalone filesystem declarations and checked effects offline."""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import tempfile

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "declarations", HERE.parent / "declarations" / "measure.py"
)
d = importlib.util.module_from_spec(spec)
spec.loader.exec_module(d)
ladder_spec = importlib.util.spec_from_file_location(
    "ladder", HERE.parent / "nesting" / "measure.py"
)
m = importlib.util.module_from_spec(ladder_spec)
ladder_spec.loader.exec_module(m)


def fixtures():
    main = '@id("app.main") fn main() -> i64 { 0 }\n'
    call = "let path = [97u8]; let data = [65u8]; file_write_new(array_as_slice(path), 1usize, array_as_slice(data), 1usize) == 1usize"
    ail_write = "import std/fs (writeFile)\n"
    writer = (
        '@id("probe.writer") fn writer() -> bool uses { fs.write } { ' + call + " }\n"
    )
    for name, ail, spx, status, invalid in [
        ("pure", "export pure func main() -> int { 0 }\n", main, "allowed", False),
        (
            "read",
            'import std/fs (readFile)\nexport func main() -> string ! {FS} { readFile("fixture-no-access") }\n',
            'permit { fs.read }\n@id("probe.read") fn reader() -> bool uses { fs.read } { let path = [97u8]; let data = file_read(array_as_slice(path), 1usize, 1usize); byte_len(bytes_as_slice(data)) == 1usize }\n\n@id("app.main") fn main() -> i64 uses { fs.read } { if reader() { 1 } else { 0 } }\n',
            "allowed",
            False,
        ),
        (
            "write",
            ail_write
            + 'export func main() -> () ! {FS} { writeFile("fixture-no-access", "x") }\n',
            "permit { fs.write }\n"
            + writer
            + '@id("app.main") fn main() -> i64 uses { fs.write } { if writer() { 1 } else { 0 } }\n',
            "denied",
            False,
        ),
        (
            "unused",
            "export func main() -> int ! {FS} { 0 }\n",
            "permit { fs.write }\n" + main,
            "denied",
            False,
        ),
        (
            "disconnected",
            ail_write
            + 'func writer() -> () ! {FS} { writeFile("fixture-no-access", "x") }\nexport pure func main() -> int { 0 }\n',
            "permit { fs.write }\n" + writer + main,
            "denied",
            False,
        ),
        (
            "hidden",
            ail_write
            + 'export pure func main() -> () { writeFile("fixture-no-access", "x") }\n',
            'permit { fs.write }\n@id("probe.writer") fn writer() -> bool { '
            + call
            + " }\n"
            + main,
            "invalid",
            True,
        ),
    ]:
        yield {
            "case": name,
            "ailang": ("module probe\n" + ail).encode(),
            "semaprax": ("module probe;\n" + spx).encode(),
            "status": status,
            "invalid": invalid,
        }


def decode(raw):
    return json.loads(raw, object_pairs_hook=m.unique)


def validate(case, ar, aw, ae, br, bw, be, pr, pw, pe):
    a, b, p = decode(aw), decode(bw), decode(pw)
    bad = case["invalid"]
    m.require(
        not ae
        and ar == int(bad)
        and a.get("file") == "probe.ail"
        and a.get("passed") is not bad
        and type(a.get("errors")) is list
        and a.get("error_count") == len(a["errors"])
        and bool(a["errors"]) == bad,
        "AILANG check",
    )
    m.require(
        not be
        and br == int(bad)
        and b.get("schema") == "semaprax.check-batch.v1"
        and len(b.get("items", [])) == 1,
        "batch check",
    )
    item = b["items"][0]
    m.require(
        item["source"] == m.sha(case["semaprax"]) and item["exit"] == int(bad),
        "batch binding",
    )
    m.require(
        not pe
        and pr == int(case["status"] != "allowed")
        and p.get("schema") == "semaprax.check-fs-readonly.v1"
        and p.get("source") == m.sha(case["semaprax"])
        and p.get("status") == case["status"],
        "policy check",
    )
    if bad:
        m.require(
            any(
                row.get("severity") == "error"
                and row.get("code") == "SPX-E102"
                and "fs.write" in row.get("message", "")
                for row in item["rows"]
            )
            and p["diagnostics"] == item["rows"]
            and len(a["errors"]) == 1
            and "Missing effects: FS" in a["errors"][0]["message"],
            "missing effect diagnostic",
        )
    writers = {"write": ["app.main", "probe.writer"], "disconnected": ["probe.writer"]}
    permits = {
        "allowed": ["fs.read"] if case["case"] == "read" else [],
        "denied": ["fs.write"],
        "invalid": [],
    }
    m.require(p["writers"] == writers.get(case["case"], []), "writer declaration")
    m.require(p["permits"] == permits[case["status"]], "permit drift")
    if not bad:
        m.require(
            item["rows"][-1].get("status") == "verified"
            and p["diagnostics"] == item["rows"][:-1],
            "verification or diagnostics drift",
        )
    return a, b, p


def observe(compiler, ailang, scratch):
    paths = {
        "compiler": compiler,
        "ailang": ailang,
        "driver": Path(__file__),
        "declarations": Path(d.__file__),
        "validator": Path(m.__file__),
    }
    m.require(
        all(p.is_absolute() and p.is_file() for p in paths.values())
        and scratch.is_absolute()
        and scratch.is_dir(),
        "tools or scratch",
    )
    pins = {k: m.file_sha(v) for k, v in paths.items()}
    m.require(
        pins["ailang"]
        == json.loads((HERE.parent / "nesting/local.json").read_bytes())["tools"][
            "ailang"
        ],
        "unexpected AILANG executable",
    )
    results = []
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        env = {
            "PATH": os.environ["PATH"],
            "HOME": root,
            "TMPDIR": root,
            "LC_ALL": "C",
            "GOMAXPROCS": "1",
            "GOMEMLIMIT": "384MiB",
        }
        rc, version, err = d.invoke([ailang, "--version"], work, env)
        m.require(
            rc == 0
            and not err
            and version.startswith(b"AILANG v1.1.0\n")
            and b"154bc3aa5df701f331cfe7da7e44038e5060b26a" in version,
            "AILANG version",
        )
        for case in fixtures():
            (work / "probe.ail").write_bytes(case["ailang"])
            request = json.dumps(
                [case["semaprax"].decode()], separators=(",", ":")
            ).encode()
            ar, aw, ae = d.invoke([ailang, "check", "--json", "probe.ail"], work, env)
            br, bw, be = d.invoke(
                [compiler, "check", "--batch-json"], work, env, request
            )
            pr, pw, pe = d.invoke(
                [compiler, "check", "--fs-readonly-json"], work, env, case["semaprax"]
            )
            a, b, p = validate(case, ar, aw, ae, br, bw, be, pr, pw, pe)
            m.require(
                (work / "probe.ail").read_bytes() == case["ailang"]
                and not (work / "fixture-no-access").exists(),
                "fixture drift or access",
            )
            results.append(
                {
                    "case": case["case"],
                    "ailang_source": m.sha(case["ailang"]),
                    "semaprax_source": m.sha(case["semaprax"]),
                    "batch_request": m.sha(request),
                    "ailang_reply": m.sha(aw),
                    "batch_reply": m.sha(bw),
                    "policy_reply": m.sha(pw),
                    "ailang": a,
                    "batch": b,
                    "policy": p,
                }
            )
    m.require(pins == {k: m.file_sha(v) for k, v in paths.items()}, "tool drift")
    return {
        "schema": "semaprax.ailang-fs-policy.v1",
        "tools": pins,
        "ailang_version": m.sha(version),
        "cases": results,
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    print(
        json.dumps(
            observe(args.compiler, args.ailang, args.scratch),
            ensure_ascii=False,
            sort_keys=True,
            indent=2,
        )
    )
