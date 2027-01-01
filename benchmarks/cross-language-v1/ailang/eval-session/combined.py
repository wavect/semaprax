"""Compare one `edit_eval` request with `edit` plus `eval` and a cold edit loop.

All three lanes make the same accepted edits to the same sources, in the shop
and in a generated 16-module Project that contains it. Refused requests run
first, in their own session, and are never timed. Any disagreement fails the
run. No time is a pass condition. Run with `python3 -IB`.
"""

import argparse
import importlib.util
import itertools
import json
from pathlib import Path
import platform
import shutil
import tempfile
import time


def sibling(name):
    """Load a file beside this one. `-I` leaves this directory off the path."""
    path = Path(__file__).resolve().with_name(name + ".py")
    spec = importlib.util.spec_from_file_location("eval_session_" + name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


base = sibling("measure")
require = base.require
CORE, QUOTE, SIGNATURE = base.CORE, base.QUOTE, base.SIGNATURE

# The imported contract holds for `total(s)`, so every timed edit is accepted.
# The failing call of the original sequence is a case of `refusals`.
STEPS = [
    (name, path, old, new, "total(s)", "4202") if value is None
    else (name, path, old, new, expr, value)
    for name, path, old, new, expr, value in base.EDITS
]
# The sibling's loops read their edits from here.
base.EDITS = STEPS

LANES = ["combined", "separate", "cold"]
EXTRA_MODULES = 11  # With the shop's five, the 16 that a manifest admits.
EXTRA_FUNCTIONS = 24


class Session(base.Session):
    def edit_eval(self, accepted, at=None, **fields):
        """The sibling checks the version of each reply against `self.version`."""
        at = self.version if at is None else at
        reply, elapsed = self.ask("edit_eval", at=at, **fields)
        require((reply["status"] == "ok") == accepted, f"edit_eval {fields}: {reply}")
        return reply, elapsed

    def bind(self):
        self.ok("let", name="s", expr=base.SHAPE)
        self.ok("let", name="t", type="i64", expr="total(s)")


def extra_module(index):
    """A chain of functions that ends in the previous module."""
    name = f"extra{index:02}"
    before = f"extra{index - 1:02}"
    target = (
        ("shop.scale", "shop.core")
        if index == 0
        else (f"shop.{before}.f00", f"shop.{before}")
    )
    parts = [
        f"module shop.{name};\n"
        f'use function @id("{target[0]}") from {target[1]} as previous;\n'
    ]
    for item in range(EXTRA_FUNCTIONS):
        following = f"{name}_f{item + 1:02}(n)"
        if item == 0:
            body = f"previous(n) + {following}"
        elif item + 1 < EXTRA_FUNCTIONS:
            body = f"{following} + {item}"
        else:
            body = "n + 1"
        parts.append(
            f'\n@id("shop.{name}.f{item:02}")\n'
            f"fn {name}_f{item:02}(n: i64) -> i64\n{{\n    {body}\n}}\n"
        )
    return "".join(parts)


def copy_large(target):
    base.copy_shop(target)
    names = [f"extra{index:02}" for index in range(EXTRA_MODULES)]
    for index, name in enumerate(names):
        (target / f"src/{name}.spx").write_text(extra_module(index), encoding="utf-8")
    listed = "".join(f'"src/{name}.spx", ' for name in names)
    core = f'"{CORE}", '
    base.apply(target, "semaprax.toml", core, core + listed)
    use = "from shop.host as wrapped;\n"
    last = names[-1]
    added = f'use function @id("shop.{last}.f00") from shop.{last} as extra;\n'
    base.apply(target, "src/app.spx", use, use + added)
    base.apply(target, "src/app.spx", "+ wrapped()", "+ wrapped() + extra(1)")
    return target


def refusals(compiler, work, project):
    """Each refused request leaves the version, sources, names and undo history."""
    before = base.tree(project)
    good = dict(path=CORE, old="n * 10", new="n * 100", expr="total(s)")
    strict = SIGNATURE + "    requires n <= {}\n"
    cases = [
        ("mismatch", dict(good, old="absent text"), "refused", "edit_mismatch"),
        ("unlisted", dict(good, path="src/missing.spx"), "refused", "unknown_source"),
        ("fragment", dict(good, expr="1;"), "refused", "invalid_fragment"),
        ("syntax", dict(good, new="n *"), "rejected", None),
        ("edit type", dict(good, new="true"), "rejected", None),
        ("expression", dict(good, expr="missing(s)"), "rejected", None),
        ("result type", dict(good, type="bool"), "rejected", None),
        (
            "contract",
            dict(
                path=CORE,
                old=SIGNATURE,
                new=strict.format(50),
                expr=base.BROKEN_CONTRACT,
            ),
            "failed",
            None,
        ),
        # The expression is fine, but the retained `t` no longer evaluates.
        (
            "retained",
            dict(path=CORE, old=SIGNATURE, new=strict.format(10), expr="0"),
            "failed",
            None,
        ),
    ]
    with Session(compiler, work, project) as session:
        session.edit_eval(False, **good)
        session.ok("open")
        session.bind()
        start = session.value("total(s)", "421")

        def unchanged(label):
            require(
                session.value("total(s)", "421") == start,
                f"a refused request changed the session: {label}",
            )

        def refuse(label, fields, status, code, at=None):
            reply, _ = session.edit_eval(False, at=at, **fields)
            require(
                reply["status"] == status and reply.get("code") == code,
                f"{label}: {reply}",
            )
            if status == "failed":
                base.contract_failed(reply)
            return reply

        refuse("version", good, "refused", "stale_version", at=session.version - 1)
        unchanged("version")
        for label, fields, status, code in cases:
            refuse(label, fields, status, code)
            unchanged(label)

        # Another writer changes the module that the edited one imports.
        saved = (project / CORE).read_bytes()
        base.apply(project, CORE, "n * 10", "n * 7")
        stale = dict(path=QUOTE, old="n + 1", new="n + 2", expr="total(s)")
        refuse("dependency", stale, "refused", "stale_project")
        (project / CORE).write_bytes(saved)
        unchanged("dependency")

        # No refusal is in the history: the last change is still the `let`.
        session.ok("undo")
        session.no("eval", expr="t")
        session.ok("let", name="t", type="i64", expr="total(s)")
        # An accepted request is one change, and one undo takes it back.
        reply, _ = session.edit_eval(True, **good)
        require(reply["value"] == "4201", f"accepted edit: {reply}")
        session.value("t", "4201")
        session.ok("undo")
        undone = session.value("total(s)", "421")
        require(undone["module"] == start["module"], "undo of a combined edit")
        session.value("t", "421")

        # Compare the direct checked entry and the ordinary inference
        # path. Also cover a missed guess and a non-printable result.
        session.ok("let", name="text", expr='"ab" + "c"')
        for expression in [
            dict(expr="total(s)", type="i64"),
            dict(expr="7usize"),
            dict(expr="string_take(text)"),
            dict(expr="total(s) == 4201", type="bool"),
            dict(expr="total(s) == 4201"),
            dict(expr="Figure::Dot {}"),
        ]:
            fields = {**good, **expression}
            actual, _ = session.edit_eval(True, **fields)
            expected = session.ok("eval", **expression)
            for key, value in expected.items():
                if key != "request":
                    require(actual[key] == value, f"{key} differs for {expression}")
            session.ok("undo")
            session.value("t", "421")
            session.value("text", '"abc"')
        session.finish()
    require(base.tree(project) == before, "a session wrote to the Project")
    return dict(refused=len(cases) + 3, requests=len(session.transcript))


def combined_loop(compiler, work, project):
    """`measure.session_loop` with one request for each edit."""
    with Session(compiler, work, project) as session:
        session.ok("open")
        startup = time.monotonic_ns() - session.begin
        setup = time.monotonic_ns()
        session.bind()
        setup = time.monotonic_ns() - setup
        rows, answers = [], []
        for name, path, old, new, expr, _ in STEPS:
            sent, received = session.sent, session.received
            answer, elapsed = session.edit_eval(
                True, path=path, old=old, new=new, expr=expr
            )
            answers.append(answer)
            rows.append(
                dict(
                    edit=name,
                    total_ns=elapsed,
                    sent=session.sent - sent,
                    received=session.received - received,
                )
            )
        peak = session.finish()
    return dict(
        startup_ns=startup, bindings_ns=setup, edits=rows, peak_kib=peak
    ), answers, session.transcript


def same_answers(combined, separate):
    """Every field of an `eval` reply except the digest of the request line."""
    for step, left, right in zip(STEPS, combined, separate, strict=True):
        for field in right.keys() - {"request"}:
            require(
                field in left and left[field] == right[field],
                f"combined differs in {field}: {step[0]}: {left} {right}",
            )


def percentile(values, percent):
    """Nearest rank, so that p95 is a measured sample."""
    ordered = sorted(values)
    return ordered[(len(ordered) * percent + 99) // 100 - 1]


def summary(samples, modules):
    lanes = {}
    for lane in LANES:
        runs = [sample[lane] for sample in samples]
        times = [row["total_ns"] for run in runs for row in run["edits"]]
        # Inferred from the protocol, not counted inside the compiler: each
        # session request and each Project check loads and holds the Project.
        holds = 2 if lane == "separate" else 1
        lanes[lane] = dict(
            edit_samples=len(times),
            edit_p50_ns=base.median(times),
            edit_p95_ns=percentile(times, 95),
            edits={
                step[0]: base.median([run["edits"][index]["total_ns"] for run in runs])
                for index, step in enumerate(STEPS)
            },
            per_edit_p95_ns={
                step[0]: percentile([run["edits"][index]["total_ns"] for run in runs], 95)
                for index, step in enumerate(STEPS)
            },
            wire_bytes=sum(row["sent"] + row["received"] for row in runs[0]["edits"]),
            peak_kib_p50=base.median([run["peak_kib"] for run in runs]),
            peak_kib_max=max(run["peak_kib"] for run in runs),
            inferred_project_holds_per_edit=holds,
            listed_sources_per_load=modules,
            # One checked sentinel and one final entry for these i64
            # results. Separate eval also links a type probe.
            expected_project_checks_per_edit=1,
            expected_entry_links_per_edit={"cold": 0, "combined": 2, "separate": 3}[lane],
            processes_per_edit=3 if lane == "cold" else 0,
        )
        if lane != "cold":
            for part in ["startup_ns", "bindings_ns"]:
                found = [run[part] for run in runs]
                lanes[lane][part] = dict(
                    p50=base.median(found), p95=percentile(found, 95)
                )
    return lanes


class Workload:
    def __init__(self, compiler, root, name, copy):
        self.compiler, self.name = compiler, name
        self.work = root / name
        self.work.mkdir()
        self.project = copy(self.work / "project")
        self.before = base.tree(self.project)
        # Time just the caller's reads of the manifest and listed sources.
        # This is a separate warm-cache reference, never subtracted from
        # compiler latency. The compiler also authenticates and rechecks.
        paths = [self.project / name for name in sorted(self.before)]
        self.read_times = []
        for _ in range(12):
            begin = time.monotonic_ns()
            for path in paths:
                path.read_bytes()
            self.read_times.append(time.monotonic_ns() - begin)
        self.samples = []
        self.replies = {}
        self.refusals = refusals(compiler, self.work, self.project)
        self.sources = base.exported_modules(compiler, self.work, self.project)
        # An unreported warm-up gives the answers that every lane must repeat.
        _, self.answers, self.replies["separate"] = base.session_loop(
            compiler, self.work, self.project
        )
        for step, answer, source in zip(
            STEPS, self.answers, self.sources, strict=True
        ):
            require(
                answer["status"] == "ok"
                and answer["value"] == step[5]
                and answer["module"] == base.sha(source),
                f"{name}: {step[0]}: {answer}",
            )

    def run(self, lane):
        if lane == "cold":
            edited = self.work / "cold project"
            shutil.copytree(self.project, edited)
            row = base.cold_loop(
                self.compiler, self.work, edited, self.sources, self.answers
            )
            shutil.rmtree(edited)
            return row
        loop = combined_loop if lane == "combined" else base.session_loop
        row, answers, replies = loop(self.compiler, self.work, self.project)
        same_answers(answers, self.answers)
        require(
            self.replies.setdefault(lane, replies) == replies,
            f"{self.name}: {lane} replies drift",
        )
        return row

    def report(self):
        require(base.tree(self.project) == self.before, "a session wrote to the Project")
        sources = list((self.project / "src").glob("*.spx"))
        return dict(
            fixture=base.sha(json.dumps(self.before, sort_keys=True).encode()),
            modules=len(sources),
            warm_read_only_p50_ns=base.median(self.read_times),
            source_bytes=sum(path.stat().st_size for path in sources),
            refusals=self.refusals,
            answers=[
                {key: answer[key] for key in ["type", "value", "steps", "module"]}
                for answer in self.answers
            ],
            summary=summary(self.samples, len(sources)),
            samples=self.samples,
        )


def measure(compiler, scratch, repeats):
    require(compiler.is_absolute() and compiler.is_file(), "absolute compiler required")
    require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    require(repeats > 0, "at least one repeat required")
    pins = dict(
        compiler=base.file_digest(compiler),
        script=base.file_digest(Path(__file__)),
        sibling=base.file_digest(Path(base.__file__)),
    )
    orders = list(itertools.permutations(LANES))
    with tempfile.TemporaryDirectory(prefix="combined session ", dir=scratch) as name:
        root = Path(name).resolve()
        workloads = [
            Workload(compiler, root, "shop", base.copy_shop),
            Workload(compiler, root, "large", copy_large),
        ]
        for repeat in range(repeats):
            # Six repeats give every order of the lanes once.
            order = orders[repeat % len(orders)]
            reverse = (repeat + repeat // len(orders)) % 2
            for workload in workloads if not reverse else workloads[::-1]:
                sample = {lane: workload.run(lane) for lane in order}
                workload.samples.append(dict(order=order, **sample))
        results = {workload.name: workload.report() for workload in workloads}
    require(pins["compiler"] == base.file_digest(compiler), "compiler drift")
    return dict(
        schema="semaprax.eval-session-combined.v1",
        platform=dict(system=platform.system(), machine=platform.machine()),
        tools=pins,
        repeats=repeats,
        notes=[
            "startup_ns is spawn to the open reply; bindings_ns is two let requests",
            "edit times include the compiler's own file reads, which are not separated",
            "cold times exclude writing the edited source and the exported module",
            "holds, checks and links are expected counts for i64 hits, not instrumented",
        ],
        workloads=results,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", required=True, type=Path)
    parser.add_argument("--scratch", required=True, type=Path)
    parser.add_argument("--repeats", type=int, default=12)
    options = parser.parse_args()
    print(
        json.dumps(
            measure(options.compiler, options.scratch, options.repeats),
            sort_keys=True,
            indent=2,
        )
    )
