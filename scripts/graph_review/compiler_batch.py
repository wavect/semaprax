"""One ordered, all-or-nothing inventory of independent contract receipts."""

from contextlib import contextmanager
from pathlib import Path
import sys
import tempfile

ROOT = Path(__file__).resolve().parent
if "bundle_loader" not in sys.modules:
    sys.path.insert(0, str(ROOT))
import compiler_reads  # noqa: E402
import compiler_verify  # noqa: E402
import review  # noqa: E402
from regression import require  # noqa: E402

MAX_MODULES = 64
MAX_INPUT = 8 << 20
STATUS = {0: "proved", 3: "refuted", 4: "incomplete"}


def inventory(sources):
    remaining = MAX_INPUT
    identities = set()
    pins = []
    for path in sources:
        require(path.is_absolute() and path.name != "semaprax.toml", "expected module")
        info = path.stat()
        key = (info.st_dev, info.st_ino)
        require(key not in identities, "aliased module")
        identities.add(key)
        data = review.read(path, min(remaining, review.MAX_SOURCE))
        remaining -= len(data)
        pins.append((review.digest(str(path).encode("utf-8")), review.digest(data)))
    return pins


@contextmanager
def independent_solver():
    # The first inventory imports the pinned wheel from its checked directory.
    # Do not import it any earlier. The CLI runs one proof at a time in a
    # dedicated process and joins both inventory threads before returning.
    z3 = sys.modules.get("z3")
    if z3 is None:
        yield
        return
    # Z3Py 5.5.0.0 uses this slot for implicit constructors. Swap the Python
    # reference only. Never reset native memory or invalidate existing ASTs.
    previous = z3.z3._main_ctx
    fresh = z3.Context()
    try:
        z3.z3._main_ctx = fresh
        require(z3.main_ctx() is fresh, "unsupported Z3 default context")
        yield
    finally:
        z3.z3._main_ctx = previous


def verify_batch(compiler, sources, replay):
    require(2 <= len(sources) <= MAX_MODULES, "invalid batch size")
    prior = review.read(replay, review.MAX_REPORT) if replay is not None else None
    pins = inventory(sources)
    modules = []
    remaining = review.MAX_REPORT
    tools = binary = None
    overall = 0
    with compiler_reads.checking(compiler, scratch=ROOT, batch=True):
        for path, (name, expected) in zip(sources, pins, strict=True):
            # Each call creates a fresh graph and runs the normal engine, including
            # interpreter replay for counterexamples. Share only pinned tool reads.
            with independent_solver():
                code, wire = compiler_verify._verify(
                    compiler, path, "full", None, None, None, pinned_tools=tools
                )
            remaining -= len(wire)
            require(remaining >= 0, "combined receipts too large")
            receipt = review.decode(wire, review.MAX_REPORT)
            if not modules:
                tools, binary = receipt["tools"], receipt["compiler"]
            require(
                code in STATUS
                and receipt["status"] == STATUS[code]
                and receipt["schema"] == "semaprax.contract-verification.v1"
                and receipt["authority"] == "none"
                and receipt["runtime_limits_proved"] is False
                and receipt["source"] == expected
                and receipt["compiler"] == binary
                and receipt["tools"] == tools
                and review.encode(receipt) == wire,
                "batch receipt or input drift",
            )
            modules.append(dict(path_digest=name, receipt=receipt))
            if code == 3 or overall == 0:
                overall = code
        result = review.encode(
            dict(
                schema="semaprax.contract-batch.v1",
                authority="none",
                runtime_limits_proved=False,
                status=STATUS[overall],
                modules=modules,
            )
        )
        require(len(result) <= review.MAX_REPORT, "batch report too large")
        if replay is not None:
            require(
                prior == result == review.read(replay, review.MAX_REPORT),
                "stale or changed batch receipt",
            )
        require(
            compiler_verify.checked_identities(compiler) == (tools, binary)
            and inventory(sources) == pins,
            "batch source or tool drift",
        )
    return overall, result


if __name__ == "__main__":
    try:
        tempfile.tempdir = str(ROOT)
        compiler, replay, *inputs = sys.argv[1:]
        code, wire = verify_batch(
            Path(compiler), list(map(Path, inputs)), Path(replay) if replay else None
        )
    except Exception as error:
        print("Contract batch refused.", ascii(str(error))[:512], file=sys.stderr)
        sys.exit(2)
    sys.stdout.buffer.write(wire)
    sys.exit(code)
