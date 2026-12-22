"""Replay complete agent requests and three Thera failure/recovery pairs."""

import argparse
from pathlib import Path
import subprocess
import sys
import tempfile

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compact
from compact import c, live, review, require, read, encode, tool

PROBES = {
    "field": (
        "check",
        b"struct Point {\n    pub let x: Int;\n}\nfn main() -> Int { return 0; }\n",
        b"pub let",
        b"let",
    ),
    "type": (
        "check",
        b"import std.json;\nfn wrap(x: Json) -> json.Json { return json.obj(['k': x]); }\nfn main() -> Int { return 0; }\n",
        b"x: Json",
        b"x: json.Json",
    ),
    "result": (
        "run",
        b"import std.json;\nfn main() -> Result<Int, Error> {\n    let j = json.parse('{bad')?;\n    return Result.Ok(0);\n}\n",
        b"{bad",
        b"{}",
    ),
}

UNITS = ("bytes", *c.VOCAB)
SINGLE = ("editor-buffer", "sketch")
BATCH = ("editor-buffer", "sketch-batch")
CHECK = ("editor-buffer", "sketch-check")
OLD = "sha256:d8aa6929962a3b054e02b143df6da68aab2bda96d98c28553fc58baa7dafd01c"


def sketch(pair):
    draft, other = compact.inputs(pair)
    functions, marker, entry = draft.partition(b"fn main()->i64\n{\n")
    require(
        marker and entry.endswith(b"\n}\n") and b"\n" not in entry[:-3],
        "unexpected main",
    )
    return functions + b"return " + entry[:-3] + b"\n", other


def total(rows):
    return {unit: sum(row[unit] for row in rows) for unit in UNITS}


def exchange(requests, replies):
    sent, received = total(requests), total(replies)
    return {"request": sent, "reply": received, "combined": total([sent, received])}


def batch_bytes(inputs):
    return b"---\n".join(inputs)


def frame(answers):
    return b"".join(str(len(data)).encode() + b"\n" + data for data in answers)


def phase(enc, inputs, answers, controls):
    batch = batch_bytes(inputs)

    def cost(args, value, result):
        return tool.cost(enc, args, result, value)

    one = [cost(SINGLE, data, out) for data, out in zip(inputs, answers, strict=True)]
    many = cost(BATCH, batch, frame(answers))
    validation = cost(CHECK, batch, f"ok {len(inputs)}\n".encode())

    def aggregate(items):
        return exchange([it["request"] for it in items], [it["reply"] for it in items])

    return {
        "canonical": total([c.measure(x, enc) for x in answers]),
        "thera": total([c.measure(x, enc) for x in controls]),
        "payload": total([c.measure(x, enc) for x in inputs]),
        "single": aggregate(one),
        "batch": aggregate([many]),
        "check": aggregate([validation]),
        "batch_wire": many,
        "check_wire": validation,
        "single_wire": one,
    }


def probe_outputs(work, tools):
    reports = {}
    file = work / "probe.thera"
    for name, (command, src, bad, fix) in PROBES.items():
        require(src.count(bad) == 1, "ambiguous correction")
        row = {}
        for step, raw in [("before", src), ("after", src.replace(bad, fix))]:
            file.write_bytes(raw)
            status, out, err = live.invoke(work, tools, command, file.name)
            require(
                status == int(step == "before")
                and read(file, 4096) == raw
                and len(out) + len(err) < 4096,
                "unexpected probe status or source drift",
            )
            if step == "after":
                require(
                    not err
                    and out
                    == (
                        b"Checked 1 source file; 0 issues found.\n"
                        if command == "check"
                        else b""
                    ),
                    "correction drift",
                )
            elif name == "result":
                require(
                    not out
                    and err.startswith(b"error: Enum(EnumObj {")
                    and b"Ref(" in err,
                    "review Thera runtime rendering",
                )
            elif name == "type":
                require(
                    not err
                    and b"bare reference to " in out
                    and b"expected Json, found Json" in out
                    and b"2 issues found" in out,
                    "review Thera type diagnostics",
                )
            else:
                require(
                    not err
                    and b"a struct field must be declared" in out
                    and b"3 issues found" in out,
                    "review Thera field diagnostics",
                )
            row[step] = {
                "source": c.digest(raw),
                "exit": status,
                "stdout": out.decode(),
                "stderr": err.decode(),
            }
        reports[name] = row
        file.unlink()
    return reports


def validation(work, tools, inputs, controls, enc):
    # Independent programs intentionally define the same entry name. Thera's
    # directory checker visits one file per module. Keep unrelated files out.
    files = [work / f"{key}.thera" for key in c.PAIRS]
    for path, raw in zip(files, controls, strict=True):
        path.write_bytes(raw)
    status, out, err = live.invoke(work, tools, "check", ".")
    require(
        (status, out, err) == (0, b"Checked 6 source files; 0 issues found.\n", b""),
        f"Thera check changed: {out[:250]!r} {err[:150]!r}",
    )
    require(
        all(read(path, 4096) == raw for path, raw in zip(files, controls, strict=True)),
        "check modified source",
    )
    command = c.measure(b"thera check .\n", enc)
    report = exchange(
        [command] + [c.measure(raw, enc) for raw in controls], [c.measure(out, enc)]
    )
    # Break the same last program on both sides to detect prefix-only checks.
    old = controls[-1]

    def break_return(raw):
        require(raw.count(b"bucket(") == 2, "wrong compact Thera case")
        return raw.replace(b"bucket(", b"missing(", 1)

    files[-1].write_bytes(break_return(old))
    status, bad, err = live.invoke(work, tools, "check", ".")
    require(
        status == 1
        and not err
        and b"bucket.thera" in bad
        and b"bucket" in bad
        and b"Checked 6 source files;" in bad,
        "Thera accepted invalid last member",
    )
    for path in files:
        path.unlink()
    invalid = inputs[:-1] + [inputs[-1].replace(b"fn bucket(", b"fn missing(", 1)]
    process = subprocess.run(
        [tools["compiler"], *CHECK],
        cwd=work,
        env={"LC_ALL": "C", "TMPDIR": str(work)},
        input=batch_bytes(invalid),
        capture_output=True,
        timeout=60,
    )
    require(
        (process.returncode, process.stdout, process.stderr)
        == (1, b"", b"editor-buffer sketch-check refused member 6\n"),
        "wrong sketch rejection",
    )
    return {
        "thera": report,
        "thera_command": command,
        "thera_stdout": out.decode(),
        "negative": {"thera": bad.decode(), "semaprax": process.stderr.decode()},
    }


def run(args):
    tools = {
        "compiler": args.compiler,
        "runtime": args.thera / "runtime/target/release/thera-rt",
        "frontend": args.frontend,
    }
    require(
        all(p.is_absolute() and p.is_file() for p in tools.values())
        and args.scratch.is_absolute()
        and args.scratch.is_dir(),
        "absolute paths required",
    )

    def pins():
        live.inventory(args.thera, args.frontend)
        require(
            c.digest(read(c.HERE / "compact.json", 1 << 20)) == OLD,
            "prior receipt drift",
        )
        return {k: review._file_digest(p) for k, p in tools.items()} | {
            "sdk": live.SDK,
            "prior": OLD,
            "drivers": live.local_pins()
            | {
                str(p.relative_to(c.ROOT)): review._file_digest(p)
                for p in (
                    Path(__file__),
                    Path(compact.__file__),
                    Path(tool.__file__),
                    c.HERE / "drafts.py",
                )
            },
        }

    identities = pins()
    cases = {
        key: (value, pair) for key, value, pair in live.sources() if "thera" in pair
    }
    enc = c.encoders()
    rows = {}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        work = Path(dest)
        probes = probe_outputs(work, tools)
        for label, suffix in [("original", ""), ("edited", "-edited")]:
            inputs, answers, controls = [], [], []
            for key in c.PAIRS:
                value, pair = cases[key + suffix]
                raw, other = sketch(pair)
                canonical = tool.invoke(args.compiler, work, SINGLE, raw)
                require(
                    canonical == pair["spx"] and not list(work.iterdir()),
                    "wrong single expansion",
                )
                f = work / "probe.thera"
                f.write_bytes(other)
                require(
                    live.invoke(work, tools, "run", f)
                    == (0, f"{value}\n".encode(), b"")
                    and read(f, 4096) == other,
                    "Thera result drift",
                )
                status, _, err = live.invoke(work, tools, "fmt", f)
                require(
                    status == 0 and not err and read(f, 4096) == pair["thera"],
                    "Thera format drift",
                )
                f.unlink()
                inputs.append(raw)
                answers.append(canonical)
                controls.append(other)
            batch = batch_bytes(inputs)
            require(
                tool.invoke(args.compiler, work, BATCH, batch) == frame(answers),
                "batch order or framing drift",
            )
            require(
                tool.invoke(args.compiler, work, CHECK, batch) == b"ok 6\n",
                "validation drift",
            )
            require(not list(work.iterdir()), "unexpected write")
            rows[label] = phase(enc, inputs, answers, controls)
            rows[label]["validation"] = validation(work, tools, inputs, controls, enc)
            require(not list(work.iterdir()), "unexpected validation artifacts")
    require(identities == pins(), "tool drift")
    return {
        "schema": "semaprax.thera.workflows.v1",
        "tools": identities,
        "phases": rows,
        "probes": probes,
        "order": list(c.PAIRS),
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "thera", "frontend", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    args = parser.parse_args()
    try:
        report = encode(run(args))
        if args.verify:
            require(report == read(args.verify, 1 << 20), "receipt drift")
        sys.stdout.buffer.write(report)
    except (
        ValueError,
        TypeError,
        OSError,
        KeyError,
        IndexError,
        subprocess.SubprocessError,
    ) as err:
        sys.exit(f"workflow comparison refused: {err}")
