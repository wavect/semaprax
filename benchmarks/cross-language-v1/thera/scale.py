"""Replay complete project lookups, conditional snapshots and checked rename."""

import argparse
import json
from pathlib import Path
from statistics import median
import subprocess
import sys
import tempfile
from time import perf_counter_ns

sys.path.insert(0, str(Path(__file__).resolve().parent))
import discovery as d
import scale_rename
from discovery import c, live, review, encode, require, read

PRIOR = "sha256:a0aa86700ffee0dfb6f8c368bd6b5cc3c0d63e1b58a036e4d5b764a4c3164dd3"
REPEATS = 16


def fixtures(large):
    files = d.fixtures(None, True)
    if large:
        for path in ("src/tests.spx", "src/core.spx"):
            files[path] += b"//" + b"x" * (136 << 10) + b"\n"
    return files


def lookups(work, compiler, session, wide, clock):
    argv = [
        sys.executable,
        "-I",
        "-S",
        "-B",
        c.ROOT / "scripts/editor_lsp/server.py",
        "--compiler",
        compiler,
        "--scratch",
        work,
        "--project",
        work / "semaprax.toml",
    ]
    if session:
        argv.append("--project-session")
    if wide:
        argv.append("--project-wide")
    start = perf_counter_ns()
    client = d.Editor(argv, work)
    times = []
    try:
        client.ask("initialize", dict(capabilities={}))
        client.send("initialized", {})
        for turn in range(REPEATS + 1):
            then = perf_counter_ns()
            response = client.ask("workspace/symbol", dict(query="calculator.add"))
            end = perf_counter_ns()
            if turn == 0:
                first = end - start
                rows = response
            else:
                times.append(end - then)
                require(response == rows, "lookup drift")
        client.close()
    finally:
        client.abort()
    require(
        len(rows) == 1
        and rows[0]["location"]["uri"] == (work / "src/core.spx").as_uri(),
        "provider",
    )
    rows[0]["location"]["uri"] = "src/core.spx"
    clock[("wide_" if wide else "") + ("resident" if session else "one_shot")] = {
        "startup_through_first_ms": first / 1e6,
        "steady_median_ms": median(times) / 1e6,
        "steady_total_ms": sum(times) / 1e6,
    }
    return rows


def wide_report(work, compiler, files):
    def invoke(overlay=None, prev=None, standard=False):
        cmd = [compiler, "check", work / "semaprax.toml", "--editor-project"]
        if not standard:
            cmd.append("--wide")
        if overlay:
            cmd.append("--overlay")
        if prev:
            cmd.extend(["--if-revision", prev])
        res = subprocess.run(
            [*cmd, "--json"],
            input=encode(overlay) if overlay else b"",
            capture_output=True,
            cwd=work,
            timeout=30,
            env={"LC_ALL": "C", "TMPDIR": str(work)},
        )
        if standard:
            require(
                res.returncode == 1
                and not res.stdout
                and res.stderr == b"editor project refused\n",
                "standard admission",
            )
            return res.returncode
        require(
            not res.returncode and not res.stderr and len(res.stdout) <= 8 << 20,
            "wide admission",
        )
        report = live.check.parse_json(res.stdout.decode())
        require(report["schema"] == "semaprax.editor-project.v2", "wide profile")
        return report, len(res.stdout)

    sources = {k: v for k, v in files.items() if k.endswith(".spx")}
    result = dict(
        source_bytes=sum(map(len, sources.values())),
        standard_exit=invoke(standard=True),
    )
    app = "src/app.spx"
    for name in ("disk", "candidate"):
        overlay = None
        if name == "candidate":
            sources[app] = (
                sources[app]
                .replace(b"as add;", b"as plus;")
                .replace(b"add(multiply", b"plus(multiply")
            )
            overlay = dict(
                schema="semaprax.project-overlay.v2",
                base_revision=result["disk"]["revision"],
                overlays=[dict(path=app, source=sources[app].decode())],
            )
        report, size = invoke(overlay)
        require(
            report["status"] == "verified"
            and report["sources"]
            == [
                dict(path=k, source=v.decode(), sha256=c.digest(v))
                for k, v in sorted(sources.items())
            ],
            "incomplete inventory",
        )
        revision = report["project_revision"]
        hit, n = invoke(overlay, revision)
        require(
            hit == dict(report, status="unchanged", sources=[], projection=None),
            "conditional response",
        )
        result[name] = dict(
            revision=revision,
            graph=report["graph_digest"],
            full_bytes=size,
            unchanged_bytes=n,
        )
    return result


def bench(work, compiler, clock):
    result = {}
    for large in (False, True):
        files = fixtures(large)
        (work / "src").mkdir()
        for path, data in files.items():
            (work / path).write_bytes(data)
        a, b = [
            lookups(work, compiler, resident, large, clock)
            for resident in (False, True)
        ]
        require(a == b, "resident parity")
        result["wide" if large else "standard"] = dict(repeats=REPEATS, answer=a)
        if large:
            wide = wide_report(work, compiler, files)
        for path, data in files.items():
            require(read(work / path, 256 << 10) == data, "modified source")
            (work / path).unlink()
        (work / "src").rmdir()
    return result, wide


def verify(data):
    lookup = data["lookup"]
    require(lookup["standard"] == lookup["wide"], "changed symbol")
    require(
        lookup["standard"]
        == dict(
            repeats=REPEATS,
            answer=[
                dict(
                    name="add",
                    kind=12,
                    containerName="calculator.add",
                    location=dict(
                        uri="src/core.spx",
                        range=dict(
                            start=dict(line=3, character=3),
                            end=dict(line=3, character=6),
                        ),
                    ),
                )
            ],
        ),
        "symbol proof",
    )
    wide = data["wide"]
    require(
        wide["standard_exit"] == 1
        and wide["source_bytes"]
        == sum(len(v) for k, v in fixtures(True).items() if k.endswith(".spx"))
        > 256 << 10,
        "fixture",
    )
    require(wide["disk"]["revision"] != wide["candidate"]["revision"], "same candidate")
    for record in (wide["disk"], wide["candidate"]):
        require(
            0
            < record["unchanged_bytes"]
            < 512
            < wide["source_bytes"]
            < record["full_bytes"]
            <= 8 << 20,
            "report sizes",
        )


def run(args):
    def pins():
        return {
            str(p.relative_to(c.ROOT)): review._file_digest(p)
            for p in (
                Path(__file__),
                Path(scale_rename.__file__),
                Path(d.__file__),
                Path(d.patches.__file__),
            )
        }

    drivers = pins()
    raw = read(c.HERE / "discovery.json", 1 << 20)
    require(c.digest(raw) == PRIOR, "ninth receipt drift")
    prior = live.check.parse_json(raw.decode())
    replay = d.run(args)
    tools = {
        "compiler": args.compiler,
        "runtime": args.thera / "runtime/target/release/thera-rt",
        "frontend": args.frontend,
    }
    workspace = live.check.parse_json(read(c.HERE / "workspace.json", 1 << 20).decode())
    inner = c.digest(encode(workspace | {"tools": replay["tools"]}))
    require(
        replay == prior | {"tools": replay["tools"], "replay": inner},
        "discovery replay drift",
    )
    clock = {}
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        work = Path(dest)
        rename = scale_rename.probe(tools, work)
        lookup, wide = bench(work, args.compiler, clock)
        require(not list(work.iterdir()), "unexpected artifacts")
    result = dict(
        schema="semaprax.thera.scale.v1",
        thera_revision=c.THERA,
        baseline=PRIOR,
        replay=c.digest(encode(replay)),
        tools=replay["tools"],
        drivers=drivers,
        lookup=lookup,
        wide=wide,
        rename=rename,
    )
    verify(result)
    live.inventory(args.thera, args.frontend)
    require(pins() == drivers, "scale driver drift")
    for key, path in tools.items():
        require(review._file_digest(path) == result["tools"][key], "tool drift")
    for path, sha in result["tools"]["drivers"].items():
        require(review._file_digest(c.ROOT / path) == sha, "adapter drift")
    if args.timings:
        print(json.dumps(clock, sort_keys=True), file=sys.stderr)
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "thera", "frontend", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    parser.add_argument("--timings", action="store_true")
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
        sys.exit(f"scale comparison refused: {err}")
