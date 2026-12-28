"""Reconcile frozen #903 owners with the non-test-layout observation (#3387).

Read the original and observed transcripts. Source authentication
and the inverse of the disposable instrumentation belong to the caller.
"""
from collections import deque
import json
import re

from measure_opt903 import CASES, LIMIT
import opt3372_catalog as catalog

CAP = 64 * 1024 * 1024
CAT = "Catalog23"
CLI = "Normalizer"
SHIFT = "ShiftSim15"
MODULES = {CAT: 18, SHIFT: 16, CLI: 12}
SHIFT_OWNER = "tests/project/standard_library/application_json/owned/shiftsim_typed_records.rs:218:6"
SHIFT_ROW = "OPT3401 "
STATIC = "the static admission pre-charge refused before the graph builder ran, in its final "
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
STAGES = catalog.STAGES


def require(ok, label):
    if not ok:
        raise ValueError(f"OPT3387 invalid {label}")


def unique(pairs):
    result = dict(pairs)
    require(len(pairs) == len(result), "duplicate JSON key")
    return result


def positive(n):
    return type(n) is int and 0 < n < 2**64


def observation(line, mapped_site, prefix=ROW):
    require(line.startswith(prefix), "application tag")
    row = json.loads(line[len(prefix):], object_pairs_hook=unique)
    keys = {"initial", "consumed", "first"}
    if prefix == SHIFT_ROW:
        keys.update(("mode", "modules", "forecast"))
        require(type(row) is dict and row.keys() == keys
                and type(row["mode"]) is int and 0 <= row["mode"] <= 7
                and positive(row["modules"]) and 2 <= row["modules"] <= 32
                and positive(row["forecast"]) and row["forecast"] <= CAP, "ShiftSim15 scope")
    require(type(row) is dict and row.keys() == keys
            and type(row["initial"]) is int and row["initial"] == CAP
            and positive(row["consumed"]) and row["consumed"] <= CAP, "scope")
    f = row["first"]
    if f is None:
        return row, None
    external = catalog.external_frame(f)
    require(f["remaining"] == CAP - row["consumed"], "first refusal arithmetic")
    site = mapped_site(dict(f))
    if external is not None:
        require(type(site) is dict and site == external
                and all(type(site[k]) is type(v) for k, v in external.items()), "external mapping")
        return row, {**f, **external}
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


def observations(lines, mapped_site, name=CLI):
    last = None
    prefix = SHIFT_ROW if name == SHIFT else ROW
    while lines and lines[0].startswith(prefix):
        if name == SHIFT:
            require(last is None or last[1] is None, "nonterminal ShiftSim15 refusal")
        last = observation(take(lines), mapped_site, prefix)
    # A static refusal can occur before any core settlement.
    require(last is not None or name == SHIFT, "missing observation")
    return last


def harness(lines, name, mapped_site, *, strict_shift=False):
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
            record = observations(lines, mapped_site, name)
        take(lines, "successes:")
        if passed:
            take(lines, f"    {case}")
    if not passed:
        take(lines, "failures:")
        take(lines, f"---- {case} stdout ----")
        if mapped_site:
            record = observations(lines, mapped_site, name)
        panic = take(lines)
        location = re.escape(OWNER) if name == CAT else r"tests/[a-zA-Z0-9_./-]+\.rs:[0-9]+:[0-9]+"
        if name == SHIFT and strict_shift:
            location = re.escape(SHIFT_OWNER)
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


def transcript(text, mapped_site=None, *, include_shift=False):
    require(type(text) is str and text.endswith("\n"), "complete transcript")
    lines = deque(line for line in text.split("\n") if line)
    catalog = harness(lines, CAT, mapped_site)
    statuses = {CAT: REFUSED if catalog[0] else "passed"}
    owners = {CAT: catalog}
    if not mapped_site or include_shift:
        owners[SHIFT] = harness(lines, SHIFT, mapped_site, strict_shift=include_shift)
        statuses[SHIFT] = REFUSED if owners[SHIFT][0] else "passed"
    if not mapped_site:
        help_text, _ = harness(lines, "LogLens49", None)
        statuses["LogLens49"] = REFUSED if help_text else "passed"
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
    return {**owners, CLI: (help_text, record, terminal)}


def caller(f):
    return f" Reservation caller: {f['file']}:{f['line']}:{f['column']}."


def same_toolchain(owners, *library_sites):
    # External frames are already individually authenticated. An image
    # cannot combine valid terminal locations from different rustc builds.
    sites = [row["first"] for row in owners.values()] + list(library_sites)
    require(len({site["file"] for site in sites if site and site.get("external")}) <= 1,
            "mixed Rust sources")


def read(unmodified: str, shipping: str, mapped_site, *, require_shift=False) -> dict:
    require(callable(mapped_site), "caller mapping")
    # The image report always requires three owners. Two-owner archives
    # predate live ShiftSim evidence and cannot authenticate such a denial.
    include_shift = require_shift or shipping.count("running 1 test\n") > 1
    frozen = transcript(unmodified, include_shift=include_shift)
    observed = transcript(shipping, mapped_site, include_shift=include_shift)
    result = {}
    for name, modules in MODULES.items():
        help_text = frozen[name][0]
        if name == SHIFT and not include_shift:
            require(help_text and help_text.startswith("the static admission pre-charge refused"),
                    "missing ShiftSim15 evidence")
            continue
        other, record, *_ = observed[name]
        if name == SHIFT and help_text and help_text.startswith(STATIC):
            # A prior successful graph belongs to the source before codec
            # generation. It supplies no live ledger for a static denial.
            require(other == help_text and (record is None or record[1] is None)
                    and help_text.startswith((STATIC + "sequential uncached forecast: ",
                                              STATIC + "retained-validation forecast: "))
                    and f"exceeds the {CAP}-byte budget." in help_text, "static ShiftSim15")
            result[name] = dict(help=help_text, first=None, consumed=None,
                                forecast=None, modules=None, outcome="static_refused")
            continue
        require(record is not None, "missing owner ledger")
        row, first = record
        data = dict(help=help_text, first=first, consumed=row["consumed"])
        if help_text is None:
            require(other is None and first is None and frozen[name][2:] == observed[name][2:],
                    "matching success")
            # ShiftSim reopens its sources. A successful intermediate graph
            # alone cannot identify the terminal ledger of a successful run.
            if name == SHIFT:
                data["consumed"] = None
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
        if name == SHIFT:
            require(row["mode"] == 6 and row["modules"] == modules
                    and row["forecast"] == int(m[1]), "ShiftSim15 projection")
        result[name] = dict(data, forecast=int(m[1]), modules=modules, outcome="live_refused")
    same_toolchain(result)
    return result
