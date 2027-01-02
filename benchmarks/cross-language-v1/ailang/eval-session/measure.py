"""Check a Project expression session, then compare it with a cold edit loop.

The regression part fails on any disagreement between the session and separate
`check` and `interpret` processes. The benchmark part repeats the same module
edits in both loops and reports time, bytes and peak memory. No time is a pass
condition. Every process runs on private copies below --scratch.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import select
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[4]
SHOP = ROOT / "tests/projections/eval_session/shop"
FILES = ["semaprax.toml"] + [
    f"src/{name}.spx" for name in ["app", "core", "host", "quote", "tests"]
]
CORE, QUOTE = "src/core.spx", "src/quote.spx"
SCHEMA = "semaprax.eval-session.v1"
TIMEOUT = 60
LIMIT = 4 << 20
UNDO = 8

SHAPE = "Figure::Box { width: 6, height: 7 }"
BROKEN_CONTRACT = "total(Figure::Box { width: 8, height: 8 })"
SIGNATURE = "fn scale(n: i64) -> i64\n"
LOCAL_SCALE = '@id("shop.quote.scale")\n'
# A variant with the name that `shop.core` uses for the imported `Figure`.
LOCAL_VARIANT = """@id("shop.quote.shape")
variant Shape {
    @id("shop.quote.shape.dot")
    Dot,
    @id("shop.quote.shape.wide")
    Wide {
        @id("shop.quote.shape.wide.size")
        size: i64,
    },
}

@id("shop.quote.measure")
fn measure(shape: Shape) -> i64
{
    match shape { Shape::Dot {} => 0, Shape::Wide { size: w } => scale(w), }
}

"""

# name, path, old, new, expression, value (None: a failed contract)
EDITS = [
    ("imported-body", CORE, "n * 10", "n * 100", "total(s)", "4201"),
    ("selected-body", QUOTE, "n + 1", "n + 2", "total(s)", "4202"),
    (
        "imported-contract",
        CORE,
        SIGNATURE,
        SIGNATURE + "    requires n <= 50\n",
        BROKEN_CONTRACT,
        None,
    ),
    (
        "local-variant",
        QUOTE,
        LOCAL_SCALE,
        LOCAL_VARIANT + LOCAL_SCALE,
        "measure(Shape::Wide { size: 5 }) + total(Figure::Dot {})",
        "9",
    ),
]


def require(condition, message):
    if not condition:
        raise ValueError(message)


def sha(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def file_digest(path):
    with path.open("rb") as source:
        return "sha256:" + hashlib.file_digest(source, "sha256").hexdigest()


def unique(pairs):
    found = dict(pairs)
    require(len(found) == len(pairs), "duplicate JSON key")
    return found


def parse(raw):
    return json.loads(raw, object_pairs_hook=unique)


def environment(work):
    return {"HOME": str(work), "TMPDIR": str(work), "LC_ALL": "C"}


def reap(process):
    """Wait for one child; return its own peak RSS in KiB.

    A timer kills by pid. Popen.kill would poll, and could take the status
    that wait4 needs.
    """
    expired = threading.Event()

    def kill():
        expired.set()
        try:
            os.kill(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass

    timer = threading.Timer(TIMEOUT, kill)
    timer.start()
    try:
        _, status, usage = os.wait4(process.pid, 0)
    finally:
        timer.cancel()
    process.returncode = os.waitstatus_to_exitcode(status)
    require(not expired.is_set(), "process deadline exceeded")
    peak = usage.ru_maxrss
    # Darwin reports bytes; Linux reports KiB.
    return (peak + 1023) // 1024 if sys.platform == "darwin" else peak


def cold(compiler, work, *args):
    """Run one process to its end."""
    with tempfile.TemporaryFile(dir=work) as out, tempfile.TemporaryFile(
        dir=work
    ) as err:
        start = time.monotonic_ns()
        process = subprocess.Popen(
            [str(compiler), *map(str, args)],
            cwd=work,
            env=environment(work),
            stdin=subprocess.DEVNULL,
            stdout=out,
            stderr=err,
        )
        peak = reap(process)
        elapsed = time.monotonic_ns() - start
        out.seek(0)
        err.seek(0)
        return dict(
            exit=process.returncode,
            out=out.read(),
            err=err.read(),
            ns=elapsed,
            peak_kib=peak,
        )


class Session:
    """One `interpret --session-json` process on one Project source."""

    def __init__(self, compiler, work, project, source=QUOTE):
        self.version = 0
        self.transcript = []
        self.sent = self.received = 0
        self.err = tempfile.TemporaryFile(dir=work)
        self.begin = time.monotonic_ns()
        self.process = subprocess.Popen(
            [
                str(compiler),
                "interpret",
                "--session-json",
                "--project",
                str(project / "semaprax.toml"),
                "--source",
                source,
            ],
            cwd=work,
            env=environment(work),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=self.err,
            bufsize=0,
        )

    def __enter__(self):
        return self

    def __exit__(self, *_):
        if self.process.returncode is None:
            self.process.kill()
            self.process.wait()
        for stream in [self.process.stdin, self.process.stdout, self.err]:
            stream.close()

    def ask(self, op, at=None, **fields):
        """Send one request and read its reply. Returns the reply and its time."""
        request = {"op": op, "at": self.version if at is None else at, **fields}
        frame = json.dumps(request, separators=(",", ":")).encode()
        start = time.monotonic_ns()
        line = frame + b"\n"
        require(self.process.stdin.write(line) == len(line), "short request")
        raw = bytearray()
        while not raw.endswith(b"\n"):
            left = TIMEOUT - (time.monotonic_ns() - start) / 1e9
            require(
                left > 0 and select.select([self.process.stdout], [], [], left)[0],
                f"no reply to {request}",
            )
            part = os.read(self.process.stdout.fileno(), 65536)
            if not part:
                self.err.seek(0)
                raise ValueError(f"session ended at {request}: {self.err.read()!r}")
            raw.extend(part)
            require(len(raw) <= LIMIT, "reply limit")
        elapsed = time.monotonic_ns() - start
        require(raw.count(b"\n") == 1, "reply framing")
        self.sent += len(line)
        self.received += len(raw)
        self.transcript.append(bytes(raw))
        reply = parse(raw)
        require(
            reply["schema"] == SCHEMA and reply["request"] == sha(frame),
            f"reply identity: {reply}",
        )
        changed = reply["status"] == "ok" and op in ("open", "let", "edit", "edit_eval", "undo")
        require(
            reply["version"] == self.version + changed,
            f"version after {request}: {reply}",
        )
        self.version = reply["version"]
        return reply, elapsed

    def ok(self, op, **fields):
        reply, _ = self.ask(op, **fields)
        require(reply["status"] == "ok", f"{op} {fields}: {reply}")
        return reply

    def value(self, expr, expected):
        reply = self.ok("eval", expr=expr)
        require(reply["value"] == expected, f"{expr}: {reply}")
        return reply

    def no(self, op, code=None, **fields):
        """A request that must not succeed and must not change the version."""
        reply, _ = self.ask(op, **fields)
        require(reply["status"] != "ok", f"{op} {fields} succeeded: {reply}")
        if code is not None:
            require(reply.get("code") == code, f"{op} {fields}: {reply}")
        return reply

    def edit(self, path, old, new):
        return self.ok("edit", path=path, old=old, new=new)

    def finish(self):
        self.process.stdin.close()
        peak = reap(self.process)
        self.err.seek(0)
        noise = self.err.read()
        require(
            self.process.returncode == 0 and not noise and not self.process.stdout.read(),
            f"session end: {self.process.returncode} {noise!r}",
        )
        return peak


def copy_shop(target):
    (target / "src").mkdir(parents=True)
    for name in FILES:
        shutil.copyfile(SHOP / name, target / name)
    return target


def tree(project):
    return {
        str(path.relative_to(project)): sha(path.read_bytes())
        for path in sorted(project.rglob("*"))
        if path.is_file()
    }


def apply(project, path, old, new):
    text = (project / path).read_text(encoding="utf-8")
    require(text.count(old) == 1, f"fixture edit is not unique: {path}: {old!r}")
    (project / path).write_text(text.replace(old, new), encoding="utf-8")


def envelope(run):
    require(run["exit"] in (0, 1) and run["out"], f"interpret: {run}")
    payload = parse(run["out"])["payload"]
    require(
        (run["exit"] == 0) == (payload["outcome"]["kind"] == "returned"),
        f"interpret status: {run}",
    )
    return payload


def agree(reply, payload, label):
    """One session answer against `interpret` on the exported module."""
    outcome = payload["outcome"]
    require(reply["steps"] == payload["fuel"]["steps_used"], f"steps: {label}")
    if reply["status"] == "ok":
        require(
            (outcome["kind"], outcome["type"], outcome["value"])
            == ("returned", reply["type"], reply["value"]),
            f"value: {label}: {reply} {outcome}",
        )
    else:
        require(
            reply["status"] == "failed" and reply["outcome"] == outcome,
            f"outcome: {label}: {reply} {outcome}",
        )


def contract_failed(reply):
    require(
        reply["status"] == "failed"
        and reply["outcome"]["status"]["domain_id"] == "semaprax.contract.v1"
        and reply["outcome"]["status"]["code"] == 1,
        f"expected a failed precondition: {reply}",
    )


def described(reply, reached):
    """`type` and `export` also give a location and the reached identities."""
    location, found = reply["location"], reply["dependencies"]
    require(
        all(type(location[key]) is int and location[key] > 0 for key in ["line", "column"]),
        f"location: {reply}",
    )
    # The set is conservative: it may hold more than the call reaches.
    require(
        len(found) == len(set(found)) and set(reached) <= set(found),
        f"dependencies: {reply}",
    )


def export(session, expr, reached=()):
    """Export `expr`; it must be the module that `eval` ran."""
    evaluated, _ = session.ask("eval", expr=expr)
    exported, _ = session.ask("export", expr=expr)
    for field in ["status", "type", "value", "outcome", "steps", "module"]:
        require(
            evaluated.get(field) == exported.get(field),
            f"export differs from eval in {field}: {expr}: {exported}",
        )
    require(exported["entry"] == "session.eval", f"entry: {exported}")
    source = exported["source"].encode()
    require(sha(source) == exported["module"], f"exported module digest: {expr}")
    described(exported, reached)
    return exported, source


def outside(compiler, work, name, reply, source):
    """The exported source checks and evaluates the same way on its own.

    Exports must already have the spelling of an ordinary formatted file.
    """
    path = work / f"{name}.spx"
    path.write_bytes(source)
    checked = cold(compiler, work, "check", path, "--json")
    require(checked["exit"] == 0, f"exported check: {name}: {checked}")
    payload = envelope(
        cold(compiler, work, "interpret", path, "--function", "session.eval")
    )
    agree(reply, payload, name)
    clean = cold(compiler, work, "fmt", path, "--check")["exit"] == 0
    require(clean, f"noncanonical export: {name}")
    require(path.read_bytes() == source, "a check changed the export")
    formatted = cold(compiler, work, "fmt", path)
    require(formatted["exit"] == 0, f"fmt: {name}: {formatted}")
    again = cold(compiler, work, "fmt", path, "--check")
    require(again["exit"] == 0, f"fmt is not stable: {name}: {again}")
    replay = envelope(
        cold(compiler, work, "interpret", path, "--function", "session.eval")
    )
    require(replay["outcome"] == payload["outcome"], f"formatted outcome: {name}")
    return clean


def first_error(rows, label):
    errors = [row for row in rows if row.get("severity") == "error"]
    require(errors, f"no error diagnostic: {label}: {rows}")
    return errors[0]


def regression(compiler, work):
    """Every accepted and refused step of one session. Returns its replies."""
    project = copy_shop(work / "shop")
    on_disk = copy_shop(work / "shop on disk")
    before = tree(project)
    clean = {}

    def keep(name, reply_source):
        reply, source = reply_source
        clean[name] = outside(compiler, work, name, reply, source)
        return reply["module"]

    with Session(compiler, work, project) as session:
        session.no("edit", path=CORE, old="n * 10", new="n * 100")
        session.ok("open")
        session.no("undo")
        session.ok("let", name="s", expr=SHAPE)
        session.ok("let", name="t", type="i64", expr="total(s)")
        reached = [
            "shop.area",
            "shop.price",
            "shop.quote.scale",
            "shop.quote.total",
            "shop.scale",
        ]
        modules = [keep("start", export(session, "total(s)", reached))]
        session.value("t", "421")
        # `scale` here is the local function, not the one behind `price`.
        session.value("scale(1)", "2")
        typed = session.ok("type", expr="total(s)")
        require(typed["type"] == "i64", f"type: {typed}")
        described(typed, reached)
        require(session.ok("type", expr="total(s)", type="i64")["type"] == "i64", "type")
        session.no("type", expr="total(s)", type="bool")
        session.no("export", expr="total(s)", type="bool")
        # The alias resolves; the declared name is not imported.
        require(session.ok("type", expr="Figure::Dot {}")["type"] == "Shape", "alias")
        session.no("type", expr="Shape::Dot {}")
        session.no("eval", expr="wrapped()")

        # Refused edits keep the accepted revision.
        for path, old, new, at, code in [
            (CORE, "n * 10", "n * 100", session.version - 1, "stale_version"),
            (CORE, "absent text", "x", None, None),
            (CORE, "Shape", "Other", None, None),
            ("src/missing.spx", "a", "b", None, None),
            (CORE, "n * 10", "n *", None, None),
            (CORE, "n * 10", "true", None, None),
            # The module checks, but the retained `t` no longer evaluates.
            (CORE, SIGNATURE, SIGNATURE + "    requires n <= 10\n", None, None),
        ]:
            session.no("edit", code, at=at, path=path, old=old, new=new)
            require(
                session.value("total(s)", "421")["module"] == modules[0],
                f"refused edit changed the session: {old!r}",
            )

        # The first error of a bad edit is that of `check` on the same bytes.
        reply = session.no("edit", path=CORE, old="n * 10", new="missing(n)")
        require(reply["status"] == "rejected", f"bad edit: {reply}")
        inside = first_error(reply["diagnostics"], "session")
        broken = copy_shop(work / "shop broken")
        apply(broken, CORE, "n * 10", "missing(n)")
        run = cold(compiler, work, "check", broken / "semaprax.toml", "--json")
        require(run["exit"] == 1, f"bad edit on disk: {run}")
        rows = [parse(row) for row in (run["out"] or run["err"]).splitlines()]
        separate = first_error(rows, "check")
        for field in ["code", "message", "location"]:
            require(
                inside[field] == separate[field],
                f"diagnostic {field}: {inside} {separate}",
            )
        require(
            inside["path"].endswith(CORE) and separate["path"].endswith(CORE),
            "diagnostic path",
        )

        # Accepted edits replay `s` and `t`, and agree with the same edits on disk.
        for name, path, old, new, expr, value in EDITS:
            session.edit(path, old, new)
            apply(on_disk, path, old, new)
            modules.append(keep(name, export(session, "total(s)")))
            answer = export(session, expr)
            if value is None:
                contract_failed(answer[0])
                require(
                    session.ok("type", expr=expr)["type"] == "i64",
                    "`type` evaluated a failing call",
                )
                session.no("let", name="u", expr=expr)
            else:
                require(answer[0]["value"] == value, f"{name}: {answer[0]}")
            keep(name + "-answer", answer)
            with Session(compiler, work, on_disk) as other:
                other.ok("open")
                other.ok("let", name="s", expr=SHAPE)
                other.ok("let", name="t", type="i64", expr="total(s)")
                twin, _ = other.ask("eval", expr=expr)
                other.finish()
            for field in ["status", "type", "value", "outcome", "steps", "module"]:
                require(
                    twin.get(field) == answer[0].get(field),
                    f"edit on disk differs in {field}: {name}",
                )
        session.value("t", "4202")
        for expr in ["Shape::Dot {}", "Figure::Dot {}"]:
            require(session.ok("type", expr=expr)["type"] == "Shape", expr)
        # The two variants stay different types.
        session.no("eval", expr=f"measure({SHAPE})")

        # Undo walks back through every accepted module.
        for module in reversed(modules[:-1]):
            session.ok("undo")
            reply = session.ok("eval", expr="total(s)")
            require(reply["module"] == module, f"undo: {reply}")
        session.value("t", "421")
        session.ok("undo")
        session.no("eval", expr="t")
        session.value("total(s)", "421")
        session.ok("undo")
        session.no("eval", expr="s")
        session.no("undo")

        # A `let` may move an earlier owned name; undo gives it back.
        session.ok("let", name="text", expr='"ab" + "c"')
        kept = session.value("text", '"abc"')
        session.ok("let", name="copied", expr="text")
        session.value("text", '"abc"')
        session.ok("undo")
        session.ok("let", name="taken", expr="string_take(text)")
        moved = session.no("eval", expr="text")
        require(
            any(row["code"] == "SPX-O101" for row in moved["diagnostics"]),
            f"moved value: {moved}",
        )
        session.ok("undo")
        require(
            session.value("text", '"abc"')["module"] == kept["module"],
            "undo of a move",
        )

        # `open` drops names, edits and the undo history.
        session.edit(CORE, "n * 10", "n * 100")
        session.ok("open")
        session.no("undo")
        session.no("eval", expr="text")
        session.value(f"total({SHAPE})", "421")

        # Only the most recent changes can be undone.
        for index in range(UNDO + 1):
            session.ok("let", name=f"n{index}", expr=str(index))
        for _ in range(UNDO):
            session.ok("undo")
        session.no("undo")
        session.value("n0", "0")
        session.no("eval", expr="n1")
        require(tree(project) == before, "a session wrote to the Project")

        # A change by another writer is refused until the bytes are back.
        saved = (project / CORE).read_bytes()
        apply(project, CORE, "n * 10", "n * 7")
        session.no("eval", "stale_project", expr="n0")
        session.no("undo", "stale_project")
        session.no("let", "stale_project", name="not a name", expr="0")
        session.no("edit", "stale_project", path=CORE, old="x" * 262145, new="z")
        session.no("edit", "stale_project", path=QUOTE, old="n + 1", new="n + 2")
        (project / CORE).write_bytes(saved)
        session.value("n0", "0")
        session.finish()
    return session.transcript, clean


def session_loop(compiler, work, project):
    """Start once, then edit and evaluate. Startup is not part of an edit."""
    with Session(compiler, work, project) as session:
        session.ok("open")
        startup = time.monotonic_ns() - session.begin
        setup = time.monotonic_ns()
        session.ok("let", name="s", expr=SHAPE)
        session.ok("let", name="t", type="i64", expr="total(s)")
        setup = time.monotonic_ns() - setup
        opening = dict(sent=session.sent, received=session.received)
        rows, answers = [], []
        for name, path, old, new, expr, _ in EDITS:
            sent, received = session.sent, session.received
            reply, edit_ns = session.ask("edit", path=path, old=old, new=new)
            require(reply["status"] == "ok", f"{name}: {reply}")
            answer, eval_ns = session.ask("eval", expr=expr)
            answers.append(answer)
            rows.append(
                dict(
                    edit=name,
                    edit_ns=edit_ns,
                    eval_ns=eval_ns,
                    total_ns=edit_ns + eval_ns,
                    sent=session.sent - sent,
                    received=session.received - received,
                )
            )
        peak = session.finish()
    return dict(
        startup_ns=startup,
        bindings_ns=setup,
        opening_bytes=opening,
        edits=rows,
        peak_kib=peak,
    ), answers, session.transcript


def cold_loop(compiler, work, project, exports, answers):
    """Edit on disk, check the Project, then check and run the scratch module.

    `sent` is the edited source and the scratch module that a caller writes.
    `received` is all output of the three processes.
    """
    rows = []
    for (name, path, old, new, _, _), source, answer in zip(
        EDITS, exports, answers, strict=True
    ):
        apply(project, path, old, new)
        scratch = work / "scratch module.spx"
        scratch.write_bytes(source)
        runs = dict(
            project_check=cold(
                compiler, work, "check", project / "semaprax.toml", "--json"
            ),
            check=cold(compiler, work, "check", scratch, "--json"),
            interpret=cold(
                compiler, work, "interpret", scratch, "--function", "session.eval"
            ),
        )
        for part in ["project_check", "check"]:
            require(runs[part]["exit"] == 0, f"{name}: {part}: {runs[part]}")
        agree(answer, envelope(runs["interpret"]), name)
        rows.append(
            dict(
                edit=name,
                **{part + "_ns": run["ns"] for part, run in runs.items()},
                module_ns=runs["check"]["ns"] + runs["interpret"]["ns"],
                total_ns=sum(run["ns"] for run in runs.values()),
                sent=len(source) + (project / path).stat().st_size,
                received=sum(len(run["out"]) + len(run["err"]) for run in runs.values()),
                peak_kib=max(run["peak_kib"] for run in runs.values()),
            )
        )
    return dict(edits=rows, peak_kib=max(row["peak_kib"] for row in rows))


def exported_modules(compiler, work, project):
    """The scratch module of each step, and the bytes that exporting costs."""
    sources = []
    with Session(compiler, work, project) as session:
        session.ok("open")
        session.ok("let", name="s", expr=SHAPE)
        session.ok("let", name="t", type="i64", expr="total(s)")
        for _, path, old, new, expr, _ in EDITS:
            session.edit(path, old, new)
            sources.append(export(session, expr)[1])
        session.finish()
    return sources


def median(values):
    ordered = sorted(values)
    middle = len(ordered) // 2
    if len(ordered) % 2:
        return ordered[middle]
    return (ordered[middle - 1] + ordered[middle]) // 2


def summary(samples):
    """Medians for each edit. Startup stays separate from edit latency."""
    edits = []
    for index, (name, *_) in enumerate(EDITS):
        hot = [sample["session"]["edits"][index] for sample in samples]
        apart = [sample["cold"]["edits"][index] for sample in samples]
        edits.append(
            dict(
                edit=name,
                session_ns=median([row["total_ns"] for row in hot]),
                cold_ns=median([row["total_ns"] for row in apart]),
                cold_module_ns=median([row["module_ns"] for row in apart]),
                session_bytes=hot[0]["sent"] + hot[0]["received"],
                cold_bytes=apart[0]["sent"] + apart[0]["received"],
            )
        )
    return dict(
        session_startup_ns=median([s["session"]["startup_ns"] for s in samples]),
        session_peak_kib=max(s["session"]["peak_kib"] for s in samples),
        cold_peak_kib=max(s["cold"]["peak_kib"] for s in samples),
        edits=edits,
    )


def measure(compiler, scratch, repeats):
    require(compiler.is_absolute() and compiler.is_file(), "absolute compiler required")
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    require(repeats > 0, "at least one repeat required")
    pins = dict(
        compiler=file_digest(compiler),
        script=sha(Path(__file__).read_bytes()),
        fixture=sha(json.dumps(tree(SHOP), sort_keys=True).encode()),
    )
    # The space is deliberate: every operand must survive one. The path is
    # resolved because macOS reaches its temporary directory through a link.
    with tempfile.TemporaryDirectory(prefix="eval session ", dir=scratch) as name:
        root = Path(name).resolve()

        # Two runs at one path, so that no reply may differ for its path.
        runs = []
        for _ in range(2):
            work = root / "regression"
            work.mkdir()
            runs.append(regression(compiler, work))
            shutil.rmtree(work)
        require(runs[0] == runs[1], "a repeated request sequence gave other replies")
        transcript, clean = runs[0]

        work = root / "benchmark"
        work.mkdir()
        project = copy_shop(work / "session shop")
        before = tree(project)
        sources = exported_modules(compiler, work, project)
        samples, baseline = [], None
        # The answers of an unreported warm-up let the cold loop go first.
        _, answers, _ = session_loop(compiler, work, project)
        for repeat in range(repeats):
            sample = {}
            for lane in ["session", "cold"] if repeat % 2 == 0 else ["cold", "session"]:
                if lane == "session":
                    sample[lane], found, replies = session_loop(compiler, work, project)
                    require(found == answers, "session answers drift")
                    baseline = baseline or replies
                    require(replies == baseline, "session replies drift")
                else:
                    edited = copy_shop(work / "cold shop")
                    sample[lane] = cold_loop(compiler, work, edited, sources, answers)
                    shutil.rmtree(edited)
            samples.append(sample)
        require(tree(project) == before, "a session wrote to the Project")
    require(pins["compiler"] == file_digest(compiler), "compiler drift")
    return dict(
        schema="semaprax.eval-session-comparison.v1",
        platform=dict(system=platform.system(), machine=platform.machine()),
        tools=pins,
        regression=dict(
            requests=len(transcript),
            replies=sha(b"".join(transcript)),
            export_passes_fmt_check=clean,
        ),
        answers=[
            {key: answer.get(key) for key in ["status", "type", "value", "steps", "module"]}
            for answer in answers
        ],
        export_source_bytes=[len(source) for source in sources],
        summary=summary(samples),
        samples=samples,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--repeats", type=int, default=3)
    options = parser.parse_args()
    print(
        json.dumps(
            measure(options.compiler, options.scratch, options.repeats),
            sort_keys=True,
            indent=2,
        )
    )
