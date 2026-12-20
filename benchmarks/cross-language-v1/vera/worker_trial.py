"""Compare independent Python proof invocations with one bounded worker."""

import argparse
import os
from pathlib import Path
import selectors
import struct
import subprocess
import sys
import tempfile
from time import perf_counter_ns as clock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import incremental_trial as trial
from incremental_trial import m, edit, require, preview_edit

LIMIT = 256 * 1024
DRIVER = edit.REVIEW / "buffer_preview.py"


def receive(child):
    data = bytearray()
    end = clock() + 90_000_000_000
    with selectors.DefaultSelector() as selector:
        selector.register(child.stdout, selectors.EVENT_READ)
        while True:
            remaining = (end - clock()) / 1e9
            require(remaining > 0 and selector.select(remaining), "worker timeout")
            chunk = os.read(child.stdout.fileno(), min(65536, LIMIT + 1 - len(data)))
            require(chunk and len(data) + len(chunk) <= LIMIT, "worker output")
            data.extend(chunk)
            if b"\n" in chunk:
                require(
                    data.endswith(b"\n") and data.count(b"\n") == 1, "worker framing"
                )
                return bytes(data)


def run(compiler, scratch):
    require(
        compiler.is_absolute()
        and compiler.is_file()
        and scratch.is_absolute()
        and scratch.is_dir(),
        "absolute paths required",
    )

    def tools():
        return dict(
            engine=preview_edit.tools("body"),
            compiler=m.file_hash(compiler),
            files={
                p.name: m.file_hash(p)
                for p in (
                    Path(__file__).resolve(),
                    Path(trial.__file__),
                    DRIVER,
                    Path(edit.__file__),
                    Path(m.__file__),
                    edit.REVIEW / "preview_session.py",
                    edit.REVIEW / "edit_packet.py",
                )
            },
        )

    pins = tools()
    sources = edit.fixtures("semaprax")
    before = sources["identity"]
    edits = {name: sources[b] for name, (a, b) in edit.EDITS.items() if a == "identity"}
    frames = {
        k: struct.pack(">4sII", b"SPX1", len(before), len(v)) + before + v
        for k, v in edits.items()
    }
    rows = {}
    with tempfile.TemporaryDirectory(dir=scratch) as root:
        work = Path(root)
        env = {"LC_ALL": "C", "PATH": "/usr/bin:/bin", "TMPDIR": root, "HOME": root}
        cmd = [
            sys.executable,
            "-I",
            "-B",
            str(DRIVER),
            "--compiler",
            str(compiler),
            "--scratch",
            root,
            "--profile",
            "body",
        ]
        cold = 0
        for key, data in frames.items():
            start = clock()
            run = subprocess.run(
                cmd, cwd=work, env=env, input=data, capture_output=True, timeout=90
            )
            elapsed = clock() - start
            cold += elapsed
            reply = m.decode(run.stdout)
            expected = 0 if key in ("unchanged", "move") else 3
            require(
                run.returncode == expected
                and not run.stderr
                and run.stdout == edit.wire(reply)
                and len(run.stdout) <= LIMIT
                and reply["schema"] == "semaprax.buffer-preview.v1"
                and reply["authority"] == "none"
                and reply["before"] == m.k.sha256(before)
                and reply["after"] == m.k.sha256(edits[key])
                and preview_edit.EXIT[reply["preview"]["status"]] == expected,
                "cold control",
            )
            rows[key] = dict(
                cold_ns=elapsed,
                cold_input=len(data),
                cold_output=len(run.stdout),
                exit=expected,
                result_sha256=m.k.sha256(run.stdout),
            )
        require(not list(work.iterdir()), "cold scratch leak")
        start = clock()
        with subprocess.Popen(
            cmd + ["--session"],
            env=env,
            cwd=work,
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        ) as worker:
            try:
                for version, (key, source) in enumerate(edits.items(), 1):
                    req = (
                        frames[key]
                        if version == 1
                        else struct.pack(">4sII", b"SPX2", version, len(source))
                        + source
                    )
                    worker.stdin.write(req)
                    worker.stdin.flush()
                    wire = receive(worker)
                    elapsed = clock() - start
                    reply = m.decode(wire)
                    row = rows[key]
                    require(
                        set(reply) == {"version", "exit", "result"}
                        and reply["version"] == version
                        and reply["exit"] == row["exit"]
                        and m.k.sha256(edit.wire(reply["result"]))
                        == row["result_sha256"],
                        "cold and warm responses differ",
                    )
                    row.update(
                        warm_ns=elapsed, warm_input=len(req), warm_output=len(wire)
                    )
                    start = clock()
                worker.stdin.close()
                require(
                    worker.wait(timeout=10) == 0
                    and not worker.stderr.read(1)
                    and not worker.stdout.read(1),
                    "unexpected worker exit",
                )
                shutdown = clock() - start
            finally:
                if worker.poll() is None:
                    worker.kill()
        require(not list(work.iterdir()), "worker scratch leak")
    require(tools() == pins, "tool drift")
    return dict(
        schema="semaprax.local-worker-trial.v1",
        authority="none",
        tools=pins,
        order=list(edits),
        edits=rows,
        cold_ns=cold,
        warm_ns=sum(r["warm_ns"] for r in rows.values()) + shutdown,
        shutdown_ns=shutdown,
        bytes={
            k: sum(r[k] for r in rows.values())
            for k in ("cold_input", "cold_output", "warm_input", "warm_output")
        },
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "scratch", "verify"):
        parser.add_argument("--" + name, type=Path, required=name != "verify")
    args = parser.parse_args()
    result = run(args.compiler, args.scratch)
    if args.verify:
        require(
            trial.stable(result) == trial.stable(m.decode(args.verify.read_bytes())),
            "worker trial drift",
        )
    sys.stdout.buffer.write(edit.wire(result))
