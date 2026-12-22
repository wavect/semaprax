"""An explicitly pinned executable interprets data plans from the trusted lowerer."""

from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path
import re

from admission import expect
from build_runtime import identities
from native_session import _invoke, _tool
import native_wire
import runtime_plan
from table import digest, encode


@dataclass
class Session:
    report: dict
    plan: bytes
    binding: str
    channel: object
    check_engine: object

    def check(self):
        self.check_engine()
        expect(
            self.report.get("binding") == self.binding
            and self.report.get("source") == digest(self.plan)
            and digest(encode({k: v for k, v in self.report.items() if k != "binding"}))
            == self.binding,
            "stale",
        )

    def run(self, documents):
        self.check()
        data = (
            len(self.plan).to_bytes(2, "big")
            + self.plan
            + native_wire.request(documents)
        )
        result = self.channel.exchange(data)
        self.check()
        return native_wire.response(result, documents)


@contextmanager
def engine_factory(engine, pin, root, compiler=None):
    from runtime_channel import Channel

    expect(
        isinstance(engine, Path) and engine.is_absolute() and not engine.is_symlink(),
        "paths",
    )
    key = _tool(engine)
    expect(
        type(pin) is str
        and re.fullmatch("sha256:[0-9a-f]{64}", pin)
        and digest(engine.read_bytes()) == pin,
        "engine-pin",
    )
    sources = identities()

    def check():
        if compiler is not None:
            compiler.check()
        expect(_tool(engine) == key, "tool-drift")
        expect(identities() == sources, "dependency-drift")

    check()
    expect(
        _invoke(root, [engine, "--identity"])
        == (" ".join(sources.values()) + "\n").encode(),
        "identity",
    )
    check()
    with Channel(engine, root) as channel:

        def prepare(schema, work):
            plan, rows = runtime_plan.lower(schema, compiler)
            report = runtime_plan.bind(schema, plan, rows, pin, sources, compiler)
            session = Session(report, plan, report["binding"], channel, check)
            expect(session.run([b""]) == [[1, 0]], "native-control")
            return session

        yield prepare
        check()
