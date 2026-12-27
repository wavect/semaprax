"""Reconcile frozen #903 owners with the non-test-layout observation (#3387).

Read only the two complete measure_opt903 transcripts. Source authentication
and the inverse of the disposable instrumentation belong to the caller.
"""
from collections import deque
import json
import re

from measure_opt903 import CASES, LIMIT

CAP = 64 * 1024 * 1024
CAT = "Catalog23"
CLI = "Normalizer"
MODULES = {CAT: 18, CLI: 12}
OWNER = "tests/project/standard_library/application_json/owned/catalog_scoped_records.rs:100:6"
REFUSED = "refused at 64 MiB (unqualified)"
ROW = "OPT3387 "
ERROR = ('called `Result::unwrap()` on an `Err` value: [Diagnostic { code: "SPX-G171", '
         f'severity: Error, message: "{LIMIT}", path: None, span: None, help: Some("')
LIVE = re.compile(
    r"live graph construction, not the static admission pre-charge, exceeded the budget: "
    r"the pre-charge forecast ([1-9][0-9]*) bytes for ([1-9][0-9]*) module\(s\) and fit within "
    r"67108864, with `([a-zA-Z0-9_./-]+\.spx)` the largest at ([1-9][0-9]*) bytes\. "
    r"Reducing reachable source is the only lever; the forecast itself was not the refusing bound\. "
    r"resolved-core phase first sticky ledger refusal: requested ([1-9][0-9]*) bytes "
    r"with (0|[1-9][0-9]*) remaining and (0|[1-9][0-9]*) reserved floor\. "
    r"Authenticated internal stage: ([a-zA-Z0-9 -]+)\. These are cumulative reservation bytes, "
    r"not a retained-memory forecast or process RSS; the exact inner operation is unknown\.")
# ReservationStage::label, excluding the placeholder for a missing stage.
STAGES = frozenset("""\
resolved core construction
compact validation inventory construction
uncached synthetic AST peak reservation
authored module signature validation
frontend checked module lookup
frontend selective function resolution
frontend resolved module retention
imported Vec instance inventory
resolved-core prebound
expected workspace edges
resolved call edges
workspace stub signatures
workspace declaration facts
retained workspace facts
resolved module directories
workspace edge proof
synthetic module construction
cached HIR validation
fresh HIR resolution
HIR expression and type lowering
HIR function loan plans
HIR instance loan plans
HIR function cleanup inventories
HIR instance cleanup inventories
HIR canonical cleanup plans
HIR yield profile validation
HIR final validation
canonical shared-loan storage preparation
loan candidate inventory
loan CFG expression discovery
loan CFG point directory construction
loan CFG edge construction
canonical loan directory append
loan ordered directory node allocation
loan vector backing allocation
resolved module retention
loan identity inventory
retained loan scratch allocation
retained loan sidecar capacity
""".splitlines())


def require(ok, label):
    if not ok:
        raise ValueError(f"OPT3387 invalid {label}")


def unique(pairs):
    result = dict(pairs)
    require(len(pairs) == len(result), "duplicate JSON key")
    return result


def positive(n):
    return type(n) is int and 0 < n < 2**64


def observation(line, mapped_site):
    row = json.loads(line[len(ROW):], object_pairs_hook=unique)
    require(type(row) is dict and row.keys() == {"initial", "consumed", "first"}
            and type(row["initial"]) is int and row["initial"] == CAP
            and positive(row["consumed"]) and row["consumed"] <= CAP, "scope")
    f = row["first"]
    if f is None:
        return row, None
    require(type(f) is dict and f.keys() == {
        "file", "line", "column", "requested", "remaining", "floor", "stage"
    }, "first refusal fields")
    require(type(f["file"]) is str and re.fullmatch(r"src/(?:[A-Za-z0-9_-]+/)*[A-Za-z0-9_-]+\.rs", f["file"])
            and positive(f["line"]) and positive(f["column"])
            and type(f["stage"]) is str and f["stage"] in STAGES, "refusal site")
    require(positive(f["requested"]) and type(f["remaining"]) is int and type(f["floor"]) is int
            and 0 <= f["floor"] <= f["remaining"] == CAP - row["consumed"]
            and f["requested"] > f["remaining"] - f["floor"], "first refusal arithmetic")
    site = mapped_site(dict(f))
    require(type(site) is dict and site.keys() == {"file", "line", "column", "text"}
            and site["file"] == f["file"] and positive(site["line"]) and site["line"] <= f["line"]
            and positive(site["column"]) and site["column"] == f["column"]
            and type(site["text"]) is str and site["text"].strip()
            and "\n" not in site["text"] and "\r" not in site["text"], "mapped site")
    return row, {**f, **site}


def take(lines, expected=None):
    require(lines, "truncated transcript")
    line = lines.popleft()
    require(expected is None or line == expected, "owner framing")
    return line


def observations(lines, mapped_site):
    last = None
    while lines and lines[0].startswith(ROW):
        last = observation(take(lines), mapped_site)
    require(last is not None, "missing observation")
    return last


def harness(lines, name, mapped_site):
    case = CASES[name]
    take(lines, "running 1 test")
    result = take(lines)
    passed = result == f"test {case} ... ok"
    require(passed or result == f"test {case} ... FAILED", "exact selector")
    help_text = record = None
    if mapped_site:
        take(lines, "successes:")
        if passed:
            take(lines, f"---- {case} stdout ----")
            record = observations(lines, mapped_site)
        take(lines, "successes:")
        if passed:
            take(lines, f"    {case}")
    if not passed:
        take(lines, "failures:")
        take(lines, f"---- {case} stdout ----")
        if mapped_site:
            record = observations(lines, mapped_site)
        panic = take(lines)
        location = re.escape(OWNER) if name == CAT else r"tests/[a-zA-Z0-9_./-]+\.rs:[0-9]+:[0-9]+"
        require(re.fullmatch(rf"thread '{re.escape(case)}' (?:\([0-9]+\) )?panicked at {location}:", panic),
                "owner panic")
        diagnostic = take(lines)
        require(diagnostic.startswith(ERROR) and diagnostic.endswith('") }]'), "owner diagnostic")
        help_text = diagnostic[len(ERROR):-len('") }]')]
        require(help_text and '"' not in help_text, "single owner diagnostic")
        take(lines, "note: run with `RUST_BACKTRACE=1` environment variable to display a backtrace")
        take(lines, "failures:")
        take(lines, f"    {case}")
    counts = "ok. 1 passed; 0 failed" if passed else "FAILED. 0 passed; 1 failed"
    require(re.fullmatch(re.escape(f"test result: {counts}; 0 ignored; 0 measured; ")
                         + r"[0-9]+ filtered out; finished in [0-9]+\.[0-9]+s", take(lines)), "test summary")
    return help_text, record


def transcript(text, mapped_site=None):
    require(type(text) is str and text.endswith("\n"), "complete transcript")
    lines = deque(line for line in text.split("\n") if line)
    catalog = harness(lines, CAT, mapped_site)
    statuses = {CAT: REFUSED if catalog[0] else "passed"}
    if not mapped_site:
        for name in ("ShiftSim15", "LogLens49"):
            help_text, _ = harness(lines, name, None)
            statuses[name] = REFUSED if help_text else "passed"
    record = observations(lines, mapped_site) if mapped_site else None
    terminal = take(lines)
    if terminal == f"error[SPX-G171]: {LIMIT}":
        line = take(lines)
        require(line.startswith("  help: "), "CLI help")
        help_text = line[len("  help: "):]
        statuses[CLI] = REFUSED
    else:
        require(re.fullmatch(r"verified project catalog-normalizer \(sha256:[0-9a-f]{64}\)", terminal),
                "verified project")
        help_text = None
        statuses[CLI] = "check passed"
    take(lines, "## Original 64 MiB diagnostic image")
    for name, result in statuses.items():
        take(lines, f"- {name} — {result}")
    require(not lines, "trailing output")
    return {CAT: catalog, CLI: (help_text, record, terminal)}


def caller(f):
    return f" Reservation caller: {f['file']}:{f['line']}:{f['column']}."


def read(unmodified: str, shipping: str, mapped_site) -> dict:
    require(callable(mapped_site), "caller mapping")
    frozen = transcript(unmodified)
    observed = transcript(shipping, mapped_site)
    result = {}
    for name, modules in MODULES.items():
        help_text = frozen[name][0]
        other, (row, first), *_ = observed[name]
        data = dict(help=help_text, first=first, consumed=row["consumed"])
        if help_text is None:
            require(other is None and first is None and frozen[name][2:] == observed[name][2:],
                    "matching success")
            result[name] = dict(data, forecast=None, modules=None, outcome="passed")
            continue
        require(first is not None, "missing refusal")
        suffix = caller(first) if name == CLI else ""
        require(help_text.endswith(suffix), "original caller")
        body = help_text.removesuffix(suffix)
        require(other == body + (caller(row["first"]) if name == CLI else ""), "matching owner help")
        m = LIVE.fullmatch(body)
        require(m and int(m[2]) == modules and 0 < int(m[4]) <= int(m[1]) <= CAP
                and all(part not in ("", ".", "..") for part in m[3].split("/")), "live forecast")
        require((int(m[5]), int(m[6]), int(m[7]), m[8]) ==
                tuple(first[k] for k in ("requested", "remaining", "floor", "stage")), "owner refusal")
        result[name] = dict(data, forecast=int(m[1]), modules=modules, outcome="live_refused")
    return result
