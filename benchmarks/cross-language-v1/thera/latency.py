"""Compare closed-workspace symbol lookup latency across two resident servers.

Timings are observations, emitted on stderr; stdout is replayable evidence.
"""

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
from discovery import c, live, review, encode, require, read

REPEATS = 16
TRIALS = 2


def summarize(samples):
    require(len(samples) == REPEATS and all(x >= 0 for x in samples), "timing samples")
    return dict(
        median_ms=median(samples) / 1e6, max_ms=max(samples) / 1e6, samples_ns=samples
    )


def lookup(
    work, tools, prior, spx, scenario, *, project_prewarm=False, capture_answer=False
):
    files = d.fixtures(prior, spx)
    if scenario != "references":
        # A second closed declaration called add would make even the
        # provider-open query return different amounts of work.
        extra = "src/extra.spx" if spx else "unrelated.thera"
        require(files[extra].count(b"fn add(") == 1, "unrelated control drift")
        files[extra] = files[extra].replace(b"fn add(", b"fn sum(")
        if spx:
            # SEMAPRAX searches persistent IDs as well as display names.
            files[extra] = files[extra].replace(b'"other.add"', b'"other.sum"')
    for name, data in files.items():
        path = work / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(data)
    provider = "src/core.spx" if spx else "core.thera"
    argv = (
        [
            sys.executable,
            "-I",
            "-S",
            "-B",
            c.ROOT / "scripts/editor_lsp/server.py",
            "--compiler",
            tools["compiler"],
            "--scratch",
            work,
            "--project",
            work / "semaprax.toml",
            "--project-session",
            *(["--project-prewarm"] if project_prewarm else []),
        ]
        if spx
        else [tools["runtime"], tools["frontend"], "lsp"]
    )
    started = perf_counter_ns()
    client = d.Editor(argv, work)
    try:
        client.ask(
            "initialize",
            dict(
                processId=None,
                rootUri=work.as_uri(),
                workspaceFolders=[dict(uri=work.as_uri(), name="comparison")],
                capabilities=dict(textDocument=dict(diagnostic={})),
            ),
        )
        client.send("initialized", {})
        if scenario != "closed-symbol":
            client.send(
                "textDocument/didOpen",
                dict(
                    textDocument=dict(
                        uri=(work / provider).as_uri(),
                        languageId="semaprax" if spx else "thera",
                        version=1,
                        text=files[provider].decode(),
                    )
                ),
            )
        if scenario == "references":
            method = "textDocument/references"
            params = dict(
                textDocument=dict(uri=(work / provider).as_uri()),
                position=dict(line=3 if spx else 0, character=4 if spx else 8),
                context=dict(includeDeclaration=False),
            )
        else:
            method, params = "workspace/symbol", dict(query="add")
        samples = []
        for turn in range(REPEATS + 1):
            then = perf_counter_ns()
            rows = client.ask(method, params)
            end = perf_counter_ns()
            if turn == 0:
                first = end - started
                answer = rows
            else:
                require(rows == answer, "lookup drift")
                samples.append(end - then)
        client.close()
    finally:
        client.abort()
    paths = {(work / path).as_uri(): path for path in files}

    def loc(location):
        path = paths[location["uri"]]
        start, end = location["range"]["start"], location["range"]["end"]
        require(
            start["line"] == end["line"]
            and files[path].splitlines()[start["line"]][
                start["character"] : end["character"]
            ]
            == b"add",
            ("invalid span", location),
        )
        return dict(path=path, range=location["range"])

    if scenario == "references":
        locations = sorted(
            (loc(row) for row in answer),
            key=lambda x: (
                x["path"],
                x["range"]["start"]["line"],
                x["range"]["start"]["character"],
            ),
        )
        require(
            [
                [
                    x["path"],
                    x["range"]["start"]["line"],
                    x["range"]["start"]["character"],
                ]
                for x in locations
            ]
            == (
                [["src/app.spx", 9, 4], ["src/tests.spx", 11, 7]]
                if spx
                else [["app.thera", 1, 31], ["other.thera", 1, 34]]
            ),
            ("reference locations", locations),
        )
    elif scenario == "closed-symbol" and not spx:
        require(answer == [], ("expected empty closed Thera lookup", answer))
        locations = []
    else:
        matches = [
            row
            for row in answer
            if row["name"] == "add"
            and row["location"]["uri"] == (work / provider).as_uri()
        ]
        require(len(answer) == len(matches) == 1, ("provider symbol", spx, answer))
        locations = [loc(matches[0]["location"])]
        require(
            locations[0]["range"]["start"]
            == ({"line": 3, "character": 3} if spx else {"line": 0, "character": 7}),
            "wrong provider declaration",
        )
    evidence = dict(
        scenario=scenario,
        locations=locations,
        response_count=len(answer),
        sources={k: c.digest(v) for k, v in sorted(files.items())},
        repeats=REPEATS,
    )
    if capture_answer:
        evidence["raw_answer"] = answer
    for name, data in files.items():
        require(read(work / name, 4096) == data, "source drift")
        (work / name).unlink()
    if spx:
        (work / "src").rmdir()
    require(not list(work.iterdir()), "unexpected artifacts")
    return evidence, dict(startup_through_first_ms=first / 1e6, **summarize(samples))


def run(args):
    require(
        all(
            p.is_absolute()
            for p in (args.compiler, args.thera, args.frontend, args.scratch)
        ),
        "absolute paths required",
    )
    prior_bytes = read(c.HERE / "workspace.json", 1 << 20)
    require(c.digest(prior_bytes) == d.PRIOR, "workspace receipt drift")
    prior = live.check.parse_json(prior_bytes.decode())
    tools = dict(
        compiler=args.compiler,
        runtime=args.thera / "runtime/target/release/thera-rt",
        frontend=args.frontend,
    )
    live.inventory(args.thera, args.frontend)
    pins = {k: review._file_digest(v) for k, v in tools.items()}
    require(
        all(pins[k] == prior["tools"][k] for k in ("runtime", "frontend")),
        "upstream tool pin drift",
    )
    drivers = {
        p.name: review._file_digest(p) for p in (Path(__file__), Path(d.__file__))
    }
    evidence, timings = {}, []
    with tempfile.TemporaryDirectory(dir=args.scratch) as dest:
        work = Path(dest)
        for scenario in ("closed-symbol", "open-symbol", "references"):
            evidence[scenario] = {}
            for trial in range(TRIALS):
                order = (
                    ("thera", "semaprax") if trial % 2 == 0 else ("semaprax", "thera")
                )
                row = dict(scenario=scenario, order=list(order), servers={})
                for name in order:
                    observed, elapsed = lookup(
                        work, tools, prior, name == "semaprax", scenario
                    )
                    if name in evidence[scenario]:
                        require(
                            evidence[scenario][name] == observed, "trial evidence drift"
                        )
                    evidence[scenario][name] = observed
                    row["servers"][name] = elapsed
                timings.append(row)
    live.inventory(args.thera, args.frontend)
    require(
        all(review._file_digest(v) == pins[k] for k, v in tools.items()), "tool drift"
    )
    require(
        drivers
        == {p.name: review._file_digest(p) for p in (Path(__file__), Path(d.__file__))},
        "driver drift",
    )
    return dict(
        schema="semaprax.thera.latency.v1",
        thera_revision=c.THERA,
        baseline=d.PRIOR,
        tools=pins,
        drivers=drivers,
        trials=TRIALS,
        query="add",
        closed_symbol_comparable=False,
        evidence=evidence,
    ), timings


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "thera", "frontend", "scratch"):
        parser.add_argument("--" + name, type=Path, required=True)
    args = parser.parse_args()
    try:
        evidence, timing = run(args)
        sys.stdout.buffer.write(encode(evidence))
        print(json.dumps(timing, sort_keys=True), file=sys.stderr)
    except (
        ValueError,
        TypeError,
        OSError,
        KeyError,
        IndexError,
        subprocess.SubprocessError,
    ) as err:
        sys.exit(f"latency comparison refused: {err}")
