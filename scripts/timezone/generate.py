#!/usr/bin/env python3
"""Generate a pure SEMAPRAX named-zone module from pinned local TZif files."""

import argparse
from datetime import datetime
import hashlib
import json
from pathlib import Path
import re
import sys

sys.path.insert(0, str(Path(__file__).resolve().parent))

from tzif import DAY, MAX_BYTES, ZoneError, epoch_day, parse  # noqa: E402

TEMPLATE = Path(__file__).resolve().with_name("runtime.spx.in")
PINS_SCHEMA = "semaprax.timezone.pins.v1"
MANIFEST_SCHEMA = "semaprax.timezone.manifest.v1"
CASES_SCHEMA = "semaprax.timezone.cases.v1"
MAX_ZONES = 64
MAX_YEARS = 100
MAX_CASES = 64
NAME = re.compile(r"[A-Za-z][A-Za-z0-9_+-]*(?:/[A-Za-z0-9_+-]+)*", re.ASCII)
MODULE = re.compile(r"[a-z][a-z0-9_]*(?:\.[a-z][a-z0-9_]*)*", re.ASCII)
VERSION = re.compile(r"[0-9]{4}[a-z]{1,2}", re.ASCII)
DIGEST = re.compile(r"[0-9a-f]{64}", re.ASCII)


def sha256(data):
    return hashlib.sha256(data).hexdigest()


def canonical(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":")).encode()


def zone_key(name):
    """Stable 52-bit key. Adding or removing other zones never changes it."""
    return int(sha256(name.encode())[:13], 16)


def slug(name):
    text = re.sub(r"-(?=\d)", "_minus_", name).replace("+", "_plus_")
    return re.sub(r"[^a-z0-9]+", "_", text.lower()).strip("_")


def load_json(path, schema, fields):
    def unique(pairs):
        found = dict(pairs)
        if len(found) != len(pairs):
            raise ZoneError(f"{path}: duplicate JSON key")
        return found

    try:
        value = json.loads(Path(path).read_bytes(), object_pairs_hook=unique)
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise ZoneError(f"{path}: invalid JSON") from error
    if not isinstance(value, dict) or set(value) != {"schema", *fields}:
        raise ZoneError(f"{path}: expected fields schema, {', '.join(fields)}")
    if value["schema"] != schema:
        raise ZoneError(f"{path}: expected schema {schema}")
    return value


def read_zones(arguments):
    """Read explicit NAME=PATH operands. No search path is ever consulted."""
    found = {}
    for argument in arguments:
        name, separator, path = argument.partition("=")
        if not separator or not path or NAME.fullmatch(name) is None:
            raise ZoneError(f"expected NAME=PATH, got {argument!r}")
        if name in found:
            raise ZoneError(f"zone {name} is given twice")
        if not Path(path).is_file():
            raise ZoneError(f"zone {name}: no regular file at {path}")
        with open(path, "rb") as file:
            found[name] = file.read(MAX_BYTES + 1)
    validate_names(found)
    return dict(sorted(found.items()))


def validate_names(zones):
    """Validate all names before including them in generated source."""
    if any(not NAME.fullmatch(name) for name in zones):
        raise ZoneError("invalid zone name")
    if len(zones) > MAX_ZONES:
        raise ZoneError(f"more than {MAX_ZONES} zones")
    keys = {zone_key(name) for name in zones}
    if len(keys) != len(zones) or 0 in keys:
        raise ZoneError("zone keys collide")
    if len({slug(name) for name in zones}) != len(zones):
        raise ZoneError("zone helper names collide")


def make_pins(version, zones):
    if VERSION.fullmatch(version) is None:
        raise ZoneError("tzdb version must look like 2026a")
    for name, data in zones.items():
        try:
            parse(data)
        except ZoneError as error:
            raise ZoneError(f"zone {name}: {error}") from error
    return {
        "schema": PINS_SCHEMA,
        "tzdb_version": version,
        "zones": {
            name: {"key": zone_key(name), "sha256": sha256(data)}
            for name, data in zones.items()
        },
    }


def check_pins(pins, zones):
    version, pinned = pins["tzdb_version"], pins["zones"]
    if not isinstance(version, str) or VERSION.fullmatch(version) is None:
        raise ZoneError("pins: invalid tzdb_version")
    if not isinstance(pinned, dict) or set(pinned) != set(zones):
        raise ZoneError("pinned zones and supplied zones differ")
    for name, pin in pinned.items():
        if not isinstance(pin, dict) or set(pin) != {"key", "sha256"}:
            raise ZoneError(f"zone {name}: pin needs key and sha256")
        if type(pin["key"]) is not int or pin["key"] != zone_key(name):
            raise ZoneError(f"zone {name}: key mismatch")
        digest = pin["sha256"]
        if not isinstance(digest, str) or DIGEST.fullmatch(digest) is None:
            raise ZoneError(f"zone {name}: invalid sha256 pin")
        if digest != sha256(zones[name]):
            raise ZoneError(f"zone {name}: SHA-256 mismatch")


def parse_years(text):
    match = re.fullmatch(r"(\d{4})\.\.(\d{4})", text, re.ASCII)
    if match is None:
        raise ZoneError("years must look like 2016..2026 (both included)")
    first, last = int(match[1]), int(match[2])
    if not 1 <= first <= last or last - first >= MAX_YEARS:
        raise ZoneError(f"years must ascend and span at most {MAX_YEARS}")
    return first, last


def search(thresholds, values):
    """Balanced decision tree: values[i] applies from thresholds[i - 1]."""
    if not thresholds:
        return str(values[0])
    middle = len(thresholds) // 2
    low = search(thresholds[:middle], values[: middle + 1])
    high = search(thresholds[middle + 1 :], values[middle + 1 :])
    return f"if value < {thresholds[middle]} {{ {low} }} else {{ {high} }}"


def tables(window):
    """Offset trees by instant, and by local time before and after a change.

    A change from b to a at T repeats or skips local times from T + min(b, a)
    up to T + max(b, a). Only there do the two local trees disagree.
    """
    offsets = [window.initial, *(offset for _, offset in window.changes)]
    instants = [instant for instant, _ in window.changes]
    pairs = list(zip(instants, offsets, offsets[1:]))
    starts = [instant + min(pair) for instant, *pair in pairs]
    ends = [instant + max(pair) for instant, *pair in pairs]
    if any(end > start for end, start in zip(ends, starts[1:])):
        raise ZoneError("transitions are too close to resolve local times")
    return {
        "rules_at": search(instants, offsets),
        "rules_before": search(ends, offsets),
        "rules_after": search(starts, offsets),
    }


def function(module, name, signature, body):
    return f'@id("{module}.{name}")\nfn {name}{signature}\n{{\n    {body}\n}}\n'


def dispatch(module, name, parameters, arms, otherwise, result):
    body = f"match zone {{ {' '.join(arms)} _ => {otherwise}, }}"
    return function(module, name, f"({parameters}) -> {result}", body)


def stamp(text, instant=False):
    """Seconds from 1970-01-01 00:00:00 for YYYY-MM-DDTHH:MM:SS, Z for instants."""
    layout = "%Y-%m-%dT%H:%M:%S" + ("Z" if instant else "")
    try:
        when = datetime.strptime(text, layout)
    except (TypeError, ValueError) as error:
        raise ZoneError(f"case time {text!r} must match {layout}") from error
    clock = when.hour * 3600 + when.minute * 60 + when.second
    return epoch_day(when.year, when.month, when.day) * DAY + clock, when


def case_sources(module, cases, names, local_start, local_end):
    """Checks whose expected values come only from the case file."""
    if not all(isinstance(cases[field], list) for field in ("local", "instants")):
        raise ZoneError("cases: local and instants must be arrays")
    kinds = {"nonexistent": 0, "unique": 1, "ambiguous": 2}
    bodies = []
    for case in [*cases["local"], *cases["instants"]]:
        if not isinstance(case, dict) or case.get("zone") not in names:
            raise ZoneError("cases: unknown zone")
        key = f"key_{slug(case['zone'])}()"
        local, when = stamp(case.get("local"))
        call = (
            f"local_time({when.year}, {when.month}, {when.day}, "
            f"{when.hour}, {when.minute}, {when.second})"
        )
        prefix = f"let zone = {key};\n    let local = {call};\n    "
        if set(case) == {"zone", "instant", "local"}:
            instant, _ = stamp(case["instant"], True)
            checks = [
                f"to_local(zone, {instant}) == local",
                f"(resolve(zone, local, 1) == {instant} || resolve(zone, local, 2) == {instant})",
                f"offset_at(zone, {instant}) == {local - instant}",
            ]
        elif set(case) == {"zone", "local", "kind", "earlier", "later"}:
            kind = kinds.get(case["kind"])
            if kind is None:
                raise ZoneError("cases: unknown kind")
            earlier, _ = stamp(case["earlier"], True)
            later, _ = stamp(case["later"], True)
            if (earlier == later) != (kind == 1) or earlier > later:
                raise ZoneError("cases: earlier and later do not fit the kind")
            checks = [
                f"classify(zone, local) == {kind}",
                f"resolve(zone, local, 1) == {earlier}",
                f"resolve(zone, local, 2) == {later}",
                f"resolve(zone, local, 3) == {later if kind == 0 else earlier}",
                f"resolve(zone, local, 0) == {earlier}"
                if kind == 1
                else "!resolvable(zone, local, 0)",
            ]
            if kind != 0:
                checks += [
                    f"to_local(zone, {earlier}) == local",
                    f"to_local(zone, {later}) == local",
                ]
        else:
            raise ZoneError("cases: unexpected case fields")
        bodies.append(prefix + " && ".join(checks))
    if not 1 <= len(bodies) <= MAX_CASES:
        raise ZoneError(f"cases: expected 1 to {MAX_CASES} cases")
    bodies.append(
        f"let zone = key_{slug(names[0])}();\n    "
        + " && ".join(
            [
                "!zone_known(0)",
                f"!resolvable(0, {local_start}, 3)",
                f"!local_supported({local_start - 1})",
                f"!resolvable(zone, {local_end}, 3)",
                f"!resolvable(zone, {local_start}, 4)",
                "!instant_supported(zone, 9223372036854775807)",
            ]
        )
    )
    sources = [
        function(module, f"case_{number}", "() -> bool", body)
        for number, body in enumerate(bodies, 1)
    ]
    steps = [
        f"failed = if failed == 0 && !case_{number}() {{ {number} }} else {{ failed }};"
        for number in range(1, len(bodies) + 1)
    ]
    body = "\n    ".join(["let mut failed = 0;", *steps, "failed"])
    sources.append(
        "// 0 when every case passes, otherwise the number of the first failure.\n"
        + function(module, "verify_cases", "() -> i64", body)
    )
    sources.append(function(module, "main", "() -> i64", "verify_cases()"))
    return sources


def named_keys(module, function_name, keys, fallback):
    """Match exact ASCII names, comparing only those of the same byte length."""
    groups = {}
    for name, key in keys.items():
        groups.setdefault(len(name), []).append((name, key))
    arms = []
    for length, choices in sorted(groups.items()):
        body = str(fallback)
        for name, key in reversed(choices):
            body = (
                f'if str_starts_with(name, str"{name}") {{ {key} }} else {{ {body} }}'
            )
        arms.append(f"{length} => {body},")
    return function(
        module,
        function_name,
        "(name: borrow str) -> i64",
        f"match str_len_bytes(name) {{ {' '.join(arms)} _ => {fallback}, }}",
    )


def text_sources(module, windows):
    """Generate local designation rules separately from numeric offset changes."""
    labels = sorted(
        {
            label
            for initial, changes in windows.values()
            for label in [initial, *(v for _, v in changes)]
        }
    )
    codes = {label: n for n, label in enumerate(labels, 1)}
    layouts = {
        "%Y-%m-%dT%H:%M:%S"
        + (".%L" if n & 1 else "")
        + ("%z" if n & 2 else "")
        + (" %Z" if n & 4 else ""): n
        for n in range(8)
    }
    parts = [
        named_keys(module, "zone_named", {z: zone_key(z) for z in windows}, 0),
        named_keys(module, "text_layout", layouts, -1),
    ]
    arms = []
    for name, (initial, changes) in windows.items():
        lookup = "label_at_" + slug(name)
        tree = search(
            [t for t, _ in changes],
            [codes[initial], *(codes[value] for _, value in changes)],
        )
        parts.append(function(module, lookup, "(value: i64) -> i64", tree))
        arms.append(f"{zone_key(name)} => {lookup}(value),")
    parts.append(
        dispatch(module, "abbreviation_at", "zone: i64, value: i64", arms, "0", "i64")
    )
    texts = " ".join(f'{code} => "{value}",' for value, code in codes.items())
    matches = " ".join(
        f'{code} => text_suffix(text, start, str"{value}"),'
        for value, code in codes.items()
    )
    parts.append(
        function(
            module,
            "abbreviation_text",
            "(code: i64) -> string",
            f'match code {{ {texts} _ => "", }}',
        )
    )
    parts.append(
        function(
            module,
            "abbreviation_matches",
            "(code: i64, text: borrow str, start: i64) -> bool",
            f"match code {{ {matches} _ => false, }}",
        )
    )
    return parts


def generate(module, years, pins, zones, cases=None, *, text=False):
    """Return (source text, manifest) for validated pins and zone bytes."""
    if MODULE.fullmatch(module) is None:
        raise ZoneError("module must be a lowercase dotted name")
    first, last = parse_years(years)
    check_pins(pins, zones)
    validate_names(zones)
    if not zones:
        raise ZoneError("no zones given")
    zones = dict(sorted(zones.items()))
    local_start = epoch_day(first, 1, 1) * DAY
    local_end = epoch_day(last + 1, 1, 1) * DAY
    # Offsets stay below one day, so a day on each side covers every instant.
    start, end = local_start - DAY, local_end + DAY
    rules = {
        "first_year": first,
        "last_year": last,
        "tzdb_version": pins["tzdb_version"],
        "zones": {name: sha256(data) for name, data in zones.items()},
    }
    rules_sha256 = sha256(canonical(rules))
    template = TEMPLATE.read_bytes()
    runtime = template.decode()
    for name, value in {
        "MODULE": module,
        "IDENTITY": int(rules_sha256[:13], 16),
        "FIRST_YEAR": first,
        "LAST_YEAR": last,
        "LOCAL_START": local_start,
        "LOCAL_END": local_end,
        "INSTANT_START": start,
        "INSTANT_END": end,
    }.items():
        runtime = runtime.replace("{{" + name + "}}", str(value))
    header = (
        f"module {module};\n\n"
        "// Generated by scripts/timezone/generate.py. Regenerate, do not edit.\n"
        f"// tzdb {pins['tzdb_version']} (declared), years {first} through {last}.\n"
        f"// Rules SHA-256 {rules_sha256}\n"
    )
    parts = [header + runtime]
    arms = {"rules_at": [], "rules_before": [], "rules_after": []}
    known = []
    described = {}
    windows = {}
    for name, data in zones.items():
        try:
            zone = parse(data)
            window = zone.window(start, end)
            if text:
                if len(name) > 128:
                    raise ZoneError("zone name exceeds 128 bytes")
                windows[name] = zone.designations(start, end)
            trees = tables(window)
        except ZoneError as error:
            raise ZoneError(f"zone {name}: {error}") from error
        key, short = zone_key(name), slug(name)
        parts.append(
            f"// {name}\n" + function(module, f"key_{short}", "() -> i64", key)
        )
        known.append(f"{key} => true,")
        for table, tree in trees.items():
            parts.append(
                function(module, f"{table}_{short}", "(value: i64) -> i64", tree)
            )
            arms[table].append(f"{key} => {table}_{short}(value),")
        described[name] = {
            "key": key,
            "key_function": f"{module}.key_{short}",
            "sha256": rules["zones"][name],
            "transitions": len(window.changes),
        }
    parts.append(dispatch(module, "zone_known", "zone: i64", known, "false", "bool"))
    for table, lookup in (
        ("rules_at", "offset_lookup"),
        ("rules_before", "before_lookup"),
        ("rules_after", "after_lookup"),
    ):
        parts.append(
            dispatch(module, lookup, "zone: i64, value: i64", arms[table], "0", "i64")
        )
    templates = {}
    if text:
        parts += text_sources(module, windows)
        for file in ("text.spx.in", "parse.spx.in", "format.spx.in"):
            data = TEMPLATE.with_name(file).read_bytes()
            templates[file] = sha256(data)
            parts.append(data.decode().replace("{{MODULE}}", module))
    if cases is not None:
        parts += case_sources(module, cases, list(zones), local_start, local_end)
    source = "\n".join(parts)
    encoded = source.encode()
    return source, {
        "schema": MANIFEST_SCHEMA,
        "module": module,
        "tzdb_version": pins["tzdb_version"],
        "first_year": first,
        "last_year": last,
        "rules_sha256": rules_sha256,
        "rules_identity": int(rules_sha256[:13], 16),
        "template_sha256": sha256(template),
        **({"text_templates": templates} if text else {}),
        "source_sha256": sha256(encoded),
        "source_bytes": len(encoded),
        "has_verification_main": cases is not None,
        "zones": described,
    }


def publish(outputs):
    """Create new files only. Remove what this call created if one fails."""
    created = []
    try:
        for path, data in outputs:
            with open(path, "xb") as file:
                created.append(path)
                file.write(data)
    except OSError:
        for path in created:
            Path(path).unlink()
        raise


def encode(value):
    return (json.dumps(value, indent=2, sort_keys=True) + "\n").encode()


def main(arguments=None):
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    pin = commands.add_parser("pin", help="record digests for files you reviewed")
    pin.add_argument("--tzdb-version", required=True)
    pin.add_argument("--output", required=True)
    build = commands.add_parser("generate", help="write the module and manifest")
    build.add_argument("--pins", required=True)
    build.add_argument("--years", required=True, metavar="FIRST..LAST")
    build.add_argument("--module", default="app.zones")
    build.add_argument(
        "--text",
        action="store_true",
        help="include runtime name lookup and appointment text",
    )
    build.add_argument("--cases", help="add checks and a main that runs them")
    build.add_argument("--output", required=True)
    build.add_argument("--manifest", required=True)
    for command in (pin, build):
        command.add_argument(
            "--zone", action="append", required=True, metavar="NAME=PATH"
        )
    options = parser.parse_args(arguments)
    try:
        zones = read_zones(options.zone)
        if options.command == "pin":
            pins = make_pins(options.tzdb_version, zones)
            publish([(options.output, encode(pins))])
            return 0
        pins = load_json(options.pins, PINS_SCHEMA, ["tzdb_version", "zones"])
        cases = None
        if options.cases:
            cases = load_json(options.cases, CASES_SCHEMA, ["local", "instants"])
        source, manifest = generate(
            options.module, options.years, pins, zones, cases, text=options.text
        )
        publish(
            [(options.output, source.encode()), (options.manifest, encode(manifest))]
        )
    except (ZoneError, OSError) as error:
        print(f"timezone: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
