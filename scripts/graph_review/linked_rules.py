"""Bounded label rules over linked flow sweeps; comparisons are proof data only.

Delta rows: widened = [kind, index, mode, label], where kind is
classification_dropped (source index, null mode) or allowance_added (sink
index). changes = [sink, source, mode, label, old_count, new_count,
old_allowed, new_allowed]; absent routes use count 0 and null permission.
visits = [sink, old_count, new_count] for changed counts. Caller must verify
that the selector axes are identical before comparing the two evaluations.
"""

import json
import re

MAX_SOURCES = 16
MAX_SINKS = 64
MAX_LABELS = 64
MAX_FINDINGS = 100_000
MAX_ROUTES = 100_000
MAX_BYTES = 8_000_000
LABEL = re.compile(r"[A-Za-z0-9][A-Za-z0-9_.-]{0,63}\Z", re.ASCII)
MODES = ("data", "control")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def names(value):
    require(type(value) is list and len(value) <= MAX_LABELS, "invalid labels")
    require(all(type(x) is str and LABEL.fullmatch(x) for x in value), "invalid label")
    require(value == sorted(set(value)), "labels must be sorted and unique")


def policy(labels, allow, nsource, nsink):
    require(type(labels) is list and len(labels) == nsource, "classification count")
    require(type(allow) is list and len(allow) == nsink, "allowance count")
    for row in labels:
        names(row)
    for row in allow:
        require(type(row) is dict and set(row) == set(MODES), "invalid allowance")
        for mode in MODES:
            names(row[mode])


def bounded(result):
    require(
        len(json.dumps(result, ensure_ascii=True, separators=(",", ":"))) <= MAX_BYTES,
        "output size limit",
    )
    return result


def evaluate(sweep, labels, allow):
    require(
        type(sweep) is dict and {"sources", "sinks", "rows"} <= sweep.keys(),
        "invalid sweep",
    )
    sources, sinks, rows = sweep["sources"], sweep["sinks"], sweep["rows"]
    require(
        type(sources) is list
        and 0 < len(sources) <= MAX_SOURCES
        and all(type(x) is dict for x in sources),
        "invalid sources",
    )
    require(
        type(sinks) is list
        and 0 < len(sinks) <= MAX_SINKS
        and all(type(x) is dict for x in sinks),
        "invalid sinks",
    )
    require(type(rows) is list and len(rows) == len(sinks), "invalid rows")
    policy(labels, allow, len(sources), len(sinks))
    counts = {}
    visits = []
    work = 0
    for sink, row in enumerate(rows):
        require(
            type(row) is dict and set(row) == {"boundaries", "findings"}, "invalid row"
        )
        boundaries, findings = row["boundaries"], row["findings"]
        require(
            type(boundaries) is int and 0 <= boundaries <= MAX_FINDINGS,
            "invalid boundaries",
        )
        require(type(findings) is list, "invalid findings")
        work += len(findings)
        require(work <= MAX_FINDINGS, "finding limit")
        visits.append(boundaries)
        seen = {}
        for finding in findings:
            require(
                type(finding) is dict
                and set(finding) == {"source", "mode", "call", "path"},
                "invalid finding",
            )
            call, path = finding["call"], finding["path"]
            require(
                call is None or (type(call) is int and 0 <= call < 1024), "invalid call"
            )
            require(
                type(path) is list
                and len(path) <= 100_000
                and all(
                    type(x) is str and 0 < len(x.encode("utf-8")) <= 1024 for x in path
                ),
                "invalid path",
            )
            source, mode = finding["source"], finding["mode"]
            require(
                type(source) is int and 0 <= source < len(sources) and mode in MODES,
                "invalid flow",
            )
            seen[source, mode] = seen.get((source, mode), 0) + 1
            require(seen[source, mode] <= boundaries, "finding count exceeds visits")
            for label in labels[source]:
                key = (sink, source, mode, label)
                counts[key] = counts.get(key, 0) + 1
                require(len(counts) <= MAX_ROUTES, "route limit")
    routes = [
        [*key, count, key[3] in allow[key[0]][key[2]]]
        for key, count in sorted(counts.items())
    ]
    return bounded(
        dict(
            decision="deny" if any(not r[5] for r in routes) else "no_violation",
            visits=visits,
            routes=routes,
        )
    )


def _checked(result, labels, allow):
    require(
        type(result) is dict and set(result) == {"decision", "visits", "routes"},
        "invalid evaluation",
    )
    visits, routes = result["visits"], result["routes"]
    require(
        type(visits) is list
        and 0 < len(visits) <= MAX_SINKS
        and all(type(x) is int and 0 <= x <= MAX_FINDINGS for x in visits),
        "invalid visits",
    )
    require(
        type(labels) is list and 0 < len(labels) <= MAX_SOURCES,
        "invalid classifications",
    )
    policy(labels, allow, len(labels), len(visits))
    require(type(routes) is list and len(routes) <= MAX_ROUTES, "invalid routes")
    mapping = {}
    for r in routes:
        require(type(r) is list and len(r) == 6, "invalid route")
        sink, source, mode, label, count, allowed = r
        require(
            type(sink) is int
            and 0 <= sink < len(visits)
            and type(source) is int
            and 0 <= source < len(labels)
            and mode in MODES
            and type(label) is str
            and label in labels[source]
            and type(count) is int
            and 0 < count <= visits[sink]
            and type(allowed) is bool
            and allowed == (label in allow[sink][mode]),
            "invalid route",
        )
        key = (sink, source, mode, label)
        require(key not in mapping, "duplicate route")
        mapping[key] = (count, allowed)
    require(list(mapping) == sorted(mapping), "unsorted routes")
    require(
        result["decision"]
        == ("deny" if any(not x[1] for x in mapping.values()) else "no_violation"),
        "invalid decision",
    )
    bounded(result)
    return mapping


def delta(before, after, before_labels, before_allow, after_labels, after_allow):
    left = _checked(before, before_labels, before_allow)
    right = _checked(after, after_labels, after_allow)
    require(
        len(before_labels) == len(after_labels)
        and len(before_allow) == len(after_allow),
        "axis count changed",
    )
    widened = []
    for i, (old, new) in enumerate(zip(before_labels, after_labels)):
        widened.extend(
            ["classification_dropped", i, None, label]
            for label in sorted(set(old) - set(new))
        )
    for i, (old, new) in enumerate(zip(before_allow, after_allow)):
        for mode in MODES:
            widened.extend(
                ["allowance_added", i, mode, label]
                for label in sorted(set(new[mode]) - set(old[mode]))
            )
    changes = []
    for key in sorted(left.keys() | right.keys()):
        old, new = left.get(key, (0, None)), right.get(key, (0, None))
        if old != new:
            changes.append([*key, old[0], new[0], old[1], new[1]])
    visits = [
        [i, a, b]
        for i, (a, b) in enumerate(zip(before["visits"], after["visits"]))
        if a != b
    ]
    require(len(widened) + len(changes) + len(visits) <= MAX_ROUTES, "delta limit")
    return bounded(
        dict(
            widened=sorted(widened, key=lambda x: (x[0], x[1], x[2] or "", x[3])),
            changes=changes,
            visits=visits,
        )
    )
