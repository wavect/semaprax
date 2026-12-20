"""Measure one retained overlay cache against independent invocations on the same project."""

import incremental as inc

ORDER = ["same", "body", "repeat", "broken", "stale", "retained", "restored"]
CORE = "src/core.spx"
FILES = ["semaprax.toml", CORE, "src/app.spx", "src/tests.spx"]
FRESH = ("check", "semaprax.toml", "--overlay", "--compare-cold", "--json")
RESIDENT = ("check", "semaprax.toml", "--overlay-session", "--compare-cold", "--json")
require = inc.require


def _sources():
    root = inc.c.ROOT / "examples/calculator-project"
    return {path: inc.read(root / path, 4096) for path in FILES}


def _requests(core, base, edited):
    """Use the independently observed revisions, including for the stale controls."""
    body = core.replace("left + right", "left - right")
    broken = core.replace("calculator.add", "calculator.sum")
    require(len({core, body, broken}) == 3, "provider fixture drift")
    fresh, resident = {}, {}
    for step in ORDER:
        text = {
            "same": core,
            "broken": broken,
            "stale": core,
            "restored": core,
        }.get(step, body)
        rows = [{"path": CORE, "source": text}]
        fresh[step] = {
            "schema": "semaprax.project-overlay.v1",
            "base_revision": edited if step == "stale" else base,
            "overlays": rows,
        }
        resident[step] = {
            "schema": "semaprax.project-overlay-session.v1",
            "base_revision": base,
            "expected_revision": base if step in ("same", "body", "stale") else edited,
            "overlays": [] if step in ("retained", "restored") else rows,
            "close": [CORE] if step == "restored" else [],
        }
    return fresh, resident


def _cost(trace, command, enc):
    # Model-visible command once per process. Charge each LF-terminated message
    # separately, including cold evidence, stale controls and compiler errors.
    requests, replies = [], []
    for step in ORDER:
        request, response = trace[step]
        raw = inc.encode(request)
        if command == FRESH or step == ORDER[0]:
            raw = inc.tool.wire(command, raw)
        requests.append(raw)
        replies.append(inc.encode(response))
    return inc.f.totals(enc, (requests, replies))


def _counters(trace):
    # Only successful frames expose complete work. Exclude both failed requests,
    # disk authentication, and unreported work. Count independent cold checks apart.
    rows = [trace[k][1] for k in ORDER if trace[k][1]["status"] == "verified"]
    seeds = [row["seed_work"] for row in rows if "seed_work" in row]
    passes = seeds + [row["work"] for row in rows]
    return {
        "verified_steps": len(rows),
        "seed_passes": len(seeds),
        "cold_modules_parsed": sum(
            row["cold"]["work"]["modules_parsed"] for row in rows
        ),
        **{
            name: sum(item[name] for item in passes)
            for name in (
                "modules_parsed",
                "modules_reused",
                "modules_resolved",
                "checked_HIR_reused",
                "monomorphic_functions_resolved",
                "monomorphic_function_HIR_reused",
            )
        },
    }


def _collect(work, tools, baseline, source, enc):
    checks = baseline["checks"]
    base, edited = (checks[key][1]["revision"] for key in ("same", "body"))
    fresh, resident = _requests(source[CORE].decode(), base, edited)
    # The four earlier standalone checks already used exactly these inputs.
    # Run the additional independent probes, never copy a prior work report.
    for step in ("repeat", "stale", "retained"):
        raw = inc.tool.invoke(
            tools["compiler"],
            work,
            FRESH,
            inc.encode(fresh[step]),
            int(step == "stale"),
        )
        report = inc.live.check.parse_json(raw.decode())
        require(inc.encode(report) == raw, "noncanonical fresh reply")
        checks[step] = [fresh[step], report]
    wire = b"".join(inc.encode(resident[step]) for step in ORDER)
    output = inc.tool.invoke(tools["compiler"], work, RESIDENT, wire, 1)
    replies = output.splitlines(keepends=True)
    require(len(replies) == len(ORDER), "incomplete session")
    session = {}
    for step, raw in zip(ORDER, replies, strict=True):
        report = inc.live.check.parse_json(raw.decode())
        require(raw == inc.encode(report), "noncanonical session reply")
        session[step] = [resident[step], report]
    return {
        "sources": baseline["sources"],
        "order": ORDER.copy(),
        "fresh": checks,
        "resident": session,
        "counters": {"fresh": _counters(checks), "resident": _counters(session)},
        "costs": {
            "fresh": _cost(checks, FRESH, enc),
            "resident": _cost(session, RESIDENT, enc),
        },
    }


def run(work, tools, enc):
    require(not list(work.iterdir()), "resident probe requires empty scratch")
    source = _sources()
    try:
        baseline = inc.project(work, tools)
        (work / "src").mkdir()
        for path, data in source.items():
            (work / path).write_bytes(data)
        result = _collect(work, tools, baseline, source, enc)
        for path, data in source.items():
            require(inc.read(work / path, 4096) == data, "overlay modified project")
    finally:
        for path in FILES:
            (work / path).unlink(missing_ok=True)
        if (work / "src").exists():
            (work / "src").rmdir()
    require(not list(work.iterdir()), "unexpected project artifacts")
    _verify(result, enc)
    return result


def _work(item, parsed, semantic):
    require(
        item["modules_parsed"] == item["canonicalizer_calls"] == parsed
        and item["modules_reused"] == 3 - parsed
        and item["modules_resolved"] + item["checked_HIR_reused"] == 3
        and item["selective_function_HIR_resolution"] is semantic
        and all(
            item[field] is True
            for field in (
                "full_source_verification",
                "full_cross_file_checks",
                "full_HIR_validation",
                "full_link_and_profile_admission",
            )
        ),
        "invalid work or skipped compiler gate",
    )


def _verify(result, enc):
    source = _sources()
    require(
        len(inc.encode(result)) < 65000 and result["order"] == ORDER, "receipt shape"
    )
    require(
        result["sources"] == {p: inc.c.digest(raw) for p, raw in source.items()},
        "source drift",
    )
    fresh, session = result["fresh"], result["resident"]
    require(set(fresh) == set(session) == set(ORDER), "unexpected steps")
    base, edited = (fresh[key][1]["revision"] for key in ("same", "body"))
    require(
        base != edited
        and fresh["same"] == fresh["restored"]
        and fresh["body"] == fresh["repeat"] == fresh["retained"],
        "independent outcomes changed",
    )
    controls, deltas = _requests(source[CORE].decode(), base, edited)
    current = base
    for frame, step in enumerate(ORDER, 1):
        a, b = fresh[step][1], session[step][1]
        require(
            fresh[step][0] == controls[step]
            and session[step][0] == deltas[step]
            and a["schema"] == "semaprax.project-overlay-report.v1"
            and b["schema"] == "semaprax.project-overlay-session-report.v1"
            and b["frame"] == frame
            and b["base_revision"] == base
            and b["previous_revision"] == current
            and ("seed_work" in b) == (frame == 1),
            f"wrong frame {step}",
        )
        if frame == 1:
            require(b["seed_work"] == a["seed_work"], "seed mismatch")
        if step == "stale":
            require(
                a["status"] == b["status"] == "refused"
                and a["reason"] == "stale_base"
                and b["reason"] == "stale_revision",
                "stale candidate accepted",
            )
        else:
            require(
                a["base_revision"] == base
                and a["cold"] == b["cold"]
                and b["cold"]["matched"] is True,
                f"cold disagreement {step}",
            )
        if step == "broken":
            require(
                a["status"] == b["status"] == "rejected"
                and a["total"] == b["total"] == b["cold"]["diagnostics"] == 1
                and a["diagnostics"] == b["diagnostics"]
                and a["diagnostics"][0]["code"] == "SPX-G172",
                "missing API rejection",
            )
        if step in ("broken", "stale"):
            require(
                b["revision"] == current == edited
                and b["active"] == [CORE]
                and "revision" not in a
                and all("graph" not in row and "work" not in row for row in (a, b)),
                "failed frame published a candidate",
            )
            continue
        current = base if step in ("same", "restored") else edited
        require(
            a["status"] == b["status"] == "verified"
            and a["revision"] == b["revision"] == current
            and a["graph"] == b["graph"]
            and b["active"] == ([] if current == base else [CORE]),
            f"candidate mismatch {step}",
        )
        _work(a["seed_work"], 3, True)
        _work(a["cold"]["work"], 3, False)
        for row, change in [(a, current != base), (b, step in ("body", "restored"))]:
            affected = [CORE] if change else []
            deps = row["dependencies"]
            require(
                row["changed"] == row["invalidated_sources"] == affected
                and deps["base"] == deps["candidate"]
                and deps["base"]["direct"] == (FILES[2:] if change else [])
                and not deps["base"]["transitive"]
                and not deps["added"]
                and not deps["removed"],
                "wrong provider impact",
            )
            _work(row["work"], int(change), True)
            if not change:
                require(row["work"]["checked_HIR_reused"] == 3, "lost retained HIR")
    for mode, command in (("fresh", FRESH), ("resident", RESIDENT)):
        require(
            result["counters"][mode] == _counters(result[mode])
            and result["costs"][mode] == _cost(result[mode], command, enc),
            f"incorrect totals {mode}",
        )
    old, new = (result["counters"][mode] for mode in ("fresh", "resident"))
    require(
        old["verified_steps"] == new["verified_steps"] == 5
        and old["cold_modules_parsed"] == new["cold_modules_parsed"] == 15
        and old["seed_passes"] == 5
        and new["seed_passes"] == 1
        and 2 * new["modules_parsed"] < old["modules_parsed"]
        and 2 * new["modules_resolved"] < old["modules_resolved"],
        "no material frontend work savings",
    )


def verify(result):
    """Reconstruct both input streams and their charges without executing a compiler."""
    _verify(result, inc.c.encoders())
