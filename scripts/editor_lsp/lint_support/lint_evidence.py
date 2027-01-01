"""Checked standalone lint over one opaque editor snapshot."""

from collections import Counter
from pathlib import Path
import re
import subprocess
import tempfile

from actions import _resident
from positions import Index
from projection import digest
from wire import decode, require


_LIMIT = 1 << 20
_SKIPS = {
    "unresolved_function",
    "unsupported_signature",
    "unsupported_parameter",
    "unsupported_body",
    "unsupported_binding",
}
_MESSAGES = {
    "SPX-LINT001": "Discarded scalar value. Use it or remove the statement.",
    "SPX-LINT002": "An underscore-prefixed local is read. Review its name and uses.",
    "SPX-LINT003": "Unused local. Use it or mark the name with an underscore.",
    "SPX-LINT004": "Unused parameter. Check callers before changing the signature.",
    "SPX-LINT005": "This parameter is read only by a contract. Check its role in the API.",
    "SPX-LINT006": "No reassignment found. Consider an immutable binding.",
    "SPX-LINT007": "No contracts declared. Consider specifying the expected result.",
    "SPX-LINT008": "Preconditions alone leave the result unspecified. Consider an ensures clause.",
    "SPX-LINT009": "A literal true contract imposes no constraint. Review this clause.",
    "SPX-LINT010": "Environment text reaches an output. Check whether the value may be shown.",
    "SPX-LINT011": "A loop copies one text in every pass. Copy it once before the loop.",
    "SPX-LINT012": "This contract clause holds for every value. State what it should promise or remove it.",
    "SPX-LINT013": "Input text names a path, host, URL or command. Check it first.",
    "SPX-LINT014": "A computed value is never read. Use it, remove it, or start its name with an underscore.",
    "SPX-LINT015": "The arms above this one leave it nothing to match. Remove, move or correct it.",
    "SPX-LINT016": "This condition has only one possible value. Compare with the intended value.",
    "SPX-LINT017": "This contract clause promises nothing or no call meets it. Correct the clause.",
    "SPX-LINT018": "Nothing here brings this loop or recursion to its end. Change a value it tests.",
    "SPX-LINT019": "Nothing in this function needs a declared effect. Remove it from `uses`.",
    "SPX-LINT020": "A `requires` clause refuses this argument, so the call fails. Pass another value.",
    "SPX-LINT021": "This code repeats or replaces other code. Correct one of the two places.",
    "SPX-LINT-INCOMPLETE": "Lint coverage is incomplete. Check skipped functions and implicit IDs.",
    "SPX-LINT-UNAVAILABLE": "Checked lint unavailable. Review this snapshot with the standalone compiler.",
}


def _row(code, location=None):
    return dict(
        severity="warning",
        code=code,
        message=_MESSAGES[code],
        location=location,
        help=None,
    )


def _fields(obj, names):
    require(type(obj) is dict and obj.keys() == set(names.split()))


def _functions(doc):
    records = doc["functions"]
    require(type(records) is list and len(records) <= 1024)
    functions = {}
    for entry in records:
        _fields(entry, "id persistent skipped")
        key = entry["id"]
        require(type(key) is str and key and key not in functions)
        require(type(entry["persistent"]) is bool)
        require(entry["skipped"] is None or entry["skipped"] in _SKIPS)
        functions[key] = entry
    complete = all(f["persistent"] and f["skipped"] is None for f in records)
    require(doc["complete"] is complete)
    return functions


def _subject(code, subject, raw, owner):
    # The parser retains surrounding parentheses in expression ranges.
    if code == "SPX-LINT001":
        require(subject == digest(raw))
    elif code == "SPX-LINT009":
        require(subject in ("requires", "ensures"))
        require(
            raw == b"true"
            or (raw.startswith(b"(") and raw.endswith(b")") and b"true" in raw)
        )
    elif code == "SPX-LINT010":
        require(
            re.fullmatch(
                r"env_(?:name|value)_utf8(?:\+env_value_utf8)? to [a-z_]+(?:\+[a-z_]+)*",
                subject,
            )
        )
    elif code == "SPX-LINT013":
        source = (
            "(?:arg_utf8|env_name_utf8|env_value_utf8|file_list(?:_checked)?|file_read|https_get(?:_redirect|_public)?"
            "|https_post|net_recv|process_run|stdin_read|stdin_stream_chunk)"
        )
        require(
            re.fullmatch(
                rf"{source}(?:\+{source})* to [a-z_]+(?:\+[a-z_]+)*", subject
            )
        )
    elif code in ("SPX-LINT012", "SPX-LINT017"):
        require(subject in ("requires", "ensures"))
    elif code == "SPX-LINT015":
        require(subject == "arm")
    elif code == "SPX-LINT016":
        require(subject in ("true", "false"))
    elif code == "SPX-LINT018":
        require(subject in ("loop", "recursion"))
    elif code == "SPX-LINT019":
        require(re.fullmatch(r"(?:clock|process|fs|network)\.[a-z0-9_.,-]+", subject))
    elif code == "SPX-LINT020":
        require(re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", subject))
    elif code == "SPX-LINT021":
        require(subject in ("branches", "condition", "replaced"))
    elif code in ("SPX-LINT007", "SPX-LINT008"):
        require(owner["persistent"] and raw != b"main")
        require(subject == ("contract" if code == "SPX-LINT007" else "ensures"))
    elif code in ("SPX-LINT011", "SPX-LINT014"):
        require(re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", subject))
        require(subject.encode() in raw)
    else:
        require(subject.encode() == raw)
        if code in ("SPX-LINT004", "SPX-LINT005", "SPX-LINT006"):
            require(owner["skipped"] is None)
        if code == "SPX-LINT002":
            require(raw.startswith((b"_", b"(")))
        if code in ("SPX-LINT003", "SPX-LINT004", "SPX-LINT005"):
            require(not raw.startswith(b"_"))


def _validate(raw, source, index):
    require(len(raw) <= _LIMIT and raw.endswith(b"\n") and raw.count(b"\n") == 1)
    doc = decode(raw)
    accepted = doc.pop("accepted", None)
    _fields(
        doc,
        "schema authority source revision functions complete compiler_warnings total counts findings",
    )
    require(doc["schema"] == "semaprax.lint-review.v1" and doc["authority"] == "none")
    require(
        doc["source"] == digest(source)
        and re.fullmatch(r"sha256:[0-9a-f]{64}", doc["revision"])
    )
    require(type(doc["compiler_warnings"]) is int and doc["compiler_warnings"] >= 0)
    functions = _functions(doc)
    findings = doc["findings"]
    require(type(findings) is list and len(findings) <= 256)
    require(type(doc["total"]) is int and doc["total"] == len(findings))
    rows = []
    previous = None
    line, offset = 1, 0
    for finding in findings:
        _fields(finding, "code function subject start end line")
        code, key, subject = finding["code"], finding["function"], finding["subject"]
        require(type(code) is str and re.fullmatch(r"SPX-LINT0(?:0[1-9]|1[0-9]|2[01])", code))
        require(
            type(key) is str and key in functions and type(subject) is str and subject
        )
        start, end = finding["start"], finding["end"]
        index.range(start, end)
        order = start, end, code, key, subject
        require(start < end and (previous is None or previous < order))
        previous = order
        # Compiler lines count LF. LSP additionally treats bare CR as a break.
        line += source.count(b"\n", offset, start)
        offset = start
        require(type(finding["line"]) is int and finding["line"] == line)
        _subject(code, subject, source[start:end], functions[key])
        rows.append(_row(code, dict(start=start, end=end)))
    if accepted is not None:
        require(type(accepted) is list and accepted)
        for entry in accepted:
            _fields(entry, "function subject reason line start end")
            require(entry["function"] in functions)
            index.range(entry["start"], entry["end"])
            require(entry["subject"] is None or type(entry["subject"]) is str)
            require(type(entry["reason"]) is str and entry["reason"].strip())
        doc["accepted"] = accepted
    counts = doc["counts"]
    require(
        type(counts) is dict and all(type(n) is int and n > 0 for n in counts.values())
    )
    require(counts == Counter(f["code"] for f in findings))
    if not doc["complete"]:
        rows.append(_row("SPX-LINT-INCOMPLETE"))
    return doc, rows


def analyze(compiler: Path, scratch: Path, source: bytes) -> tuple[dict | None, list]:
    """Return additional warnings only. Never suppress the regular checker."""
    try:
        index = Index(source)
        _resident.regular(compiler)
        require(scratch.is_absolute() and scratch.is_dir())
        with tempfile.TemporaryDirectory(dir=scratch) as dest:
            work = Path(dest)
            probe = work / "probe.spx"
            probe.write_bytes(source)
            rc, raw = _resident.invoke(
                [str(compiler), "check", probe.name, "--lint", "--review", "--json"],
                b"",
                work,
                _LIMIT,
            )
            require(rc == 0 and _resident.read_base(probe) == source)
        return _validate(raw, source, index)
    except (
        ValueError,
        KeyError,
        TypeError,
        OSError,
        subprocess.SubprocessError,
        OverflowError,
    ):
        return None, [_row("SPX-LINT-UNAVAILABLE")]
