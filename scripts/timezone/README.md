# Named time zones from pinned rules

Status: beta source generator. Names, encodings and file schemas may change
without a compatibility path.

`generate.py` turns TZif files that you supply into one pure `.spx` module. The
module converts between Unix seconds and local time in named zones. It has no
effects and reads no host zone, clock, file or network. The generator uses only
the Python standard library and never searches for zone data.

## Generate a module

First review your zone files and record their digests:

```sh
python3 -I -B scripts/timezone/generate.py pin --tzdb-version 2026a \
  --zone America/New_York=/path/to/America/New_York \
  --zone Asia/Kathmandu=/path/to/Asia/Kathmandu \
  --output pins.json
```

`pin` trusts the files you name, so commit `pins.json` after review. Later runs
refuse any other bytes:

```sh
python3 -I -B scripts/timezone/generate.py generate --pins pins.json \
  --years 2016..2026 --module app.zones \
  --zone America/New_York=/path/to/America/New_York \
  --zone Asia/Kathmandu=/path/to/Asia/Kathmandu \
  --output zones.spx --manifest zones.json
```

Both years are included. Output paths must be new. The supplied zones must be
exactly the pinned ones. Run `semaprax fmt` on the module before you add it to a
Project.

## Use it

Import by stable ID from a Project source:

```spx
use function from app.zones { "app.zones.key_america_new_york" as new_york, "app.zones.local_time" as local_time, "app.zones.policy_compatible" as compatible, "app.zones.resolve" as resolve };

@id("app.meeting")
fn meeting() -> i64
{
    resolve(new_york(), local_time(2026, 3, 8, 9, 30, 0), compatible())
}
```

For a single file, append your functions and `fn main() -> i64` to the generated
module.

| Function | Result |
| --- | --- |
| `key_<zone>()` | Numeric zone key, such as `key_america_new_york()` |
| `zone_known(zone)` | Whether the module contains that key |
| `local_time(year, month, day, hour, minute, second)` | Local time value |
| `local_date(local)`, `local_clock(local)` | `YYYYMMDD` and `HHMMSS` as integers |
| `to_local(zone, instant)`, `offset_at(zone, instant)` | Local time, and seconds east of UTC |
| `classify(zone, local)` | `0` nonexistent, `1` unique, `2` ambiguous |
| `resolve(zone, local, policy)` | Unix seconds |
| `resolvable(zone, local, policy)` | Whether `resolve` accepts the arguments |
| `local_supported(local)`, `instant_supported(zone, instant)` | Range checks |
| `rules_identity()` | Identity of the version, years, zones and digests |

A local time is the number of seconds from 1970-01-01 00:00:00 on the local
calendar. It is not an instant. It matches `std.time.unix_seconds` for the same
date and clock fields.

A key is the first 52 bits of the SHA-256 of the zone name, so adding a zone
does not change the others. The manifest maps names to keys.

### Policies

| Policy | Repeated time | Skipped time |
| --- | --- | --- |
| `policy_reject()` | refused | refused |
| `policy_earlier()` | first pass | moves back by the gap |
| `policy_later()` | second pass | moves forward by the gap |
| `policy_compatible()` | first pass | moves forward by the gap |

An unknown key, unsupported date or refused policy fails a `requires` clause.
Call `resolvable` first when the input is not trusted.

## Appointment text and runtime zone names

Add `--text` to `generate` to accept a zone name and appointment text from a
form. The generated module still has no effects. It contains only the zones in
the pins. For example, with the two-zone pins and files above, use fresh paths
and append the [scheduling example](schedule.spx.in) before formatting.

```sh
python3 -I -B scripts/timezone/generate.py generate --text --pins pins.json \
  --years 2016..2026 --module app.zones \
  --zone America/New_York=/path/to/America/New_York \
  --zone Asia/Kathmandu=/path/to/Asia/Kathmandu \
  --output schedule.spx --manifest schedule.json
cat scripts/timezone/schedule.spx.in >> schedule.spx
semaprax fmt schedule.spx
semaprax run schedule.spx
```

The example saves the second occurrence of 01:30 in New York on 3 November
2024. The submitted value `2024-11-03T01:30:00.007-0500 EST` maps to
1,730,615,400,007 Unix milliseconds. The example checks the zone key and rule
identity again before displaying the saved meeting. Keep the name and the full
manifest digest with durable data. The short numeric identity helps detect
drift but does not authenticate a saved record.

| Call | Result |
| --- | --- |
| `zone_named(name)` | Key for an exact, case-sensitive name or 0 |
| `parse_appointment(name, text, layout, policy)` | `Appointment` with `fault`, `milliseconds`, `zone` and `identity` |
| `format_fault(name, milliseconds, layout)` | Check before display |
| `format_appointment(name, milliseconds, layout)` | Owned string, empty on refusal |

All text arguments are `borrow str`. The time, policy, key, identity and fault
fields use `i64`. Always check the fault. The epoch and the placeholder on
failure both use zero milliseconds. The parser reports the rule identity even
on failure.

Use the literal layout `%Y-%m-%dT%H:%M:%S` followed by any combination of the
following suffixes, in this order. These eight layouts are the whole grammar.

| Suffix | Meaning |
| --- | --- |
| `.%L` | Decimal point and exactly three millisecond digits |
| `%z` | Sign and four digits for hours and minutes east of UTC, such as `+0545` |
| ` %Z` | One space and the designation in force at the resolved instant |

Year has four digits. Other date and clock fields have two. No trimming,
leap seconds or trailing input is allowed. Without `.%L`, parsing uses zero
milliseconds and formatting rounds down to the containing second, including
before 1970. The sign of a written zero offset has no effect. Historical
offsets with seconds cannot be represented by `%z`.

The caller's policy selects the instant **before** the parser compares the
offset and designation. The abbreviation alone cannot choose a zone or the
pass of a repeated hour. An empty zone with `%Z` is refused even when the
pinned set happens to contain only one match. A skipped time can display as a
different local time under the shifting policies.

| Fault | Meaning |
| ---: | --- |
| 0 | Success |
| 1 | Unknown zone |
| 2 | Unsupported layout |
| 3 | Malformed, overlong or unconsumed input |
| 4 | Invalid date or clock time, or outside the pinned range |
| 5 | Invalid policy or unresolved gap or fold |
| 6 | Ambiguous zone selection from an unscoped abbreviation |
| 7 | Numeric offset conflict or unrepresentable offset |
| 8 | Abbreviation differs from the selected zone at that instant |

Text mode accepts at most 128 ASCII bytes per zone name and 64 input bytes
per appointment. Output is at most 45 bytes. The generator separately tracks
up to 256 designation changes per zone, even when the offset stays the same.
Designations must contain 1 to 16 ASCII letters, digits or signs. A conflicting
footer designation is refused. The manifest adds digests for the three text
templates. `source_sha256` excludes appended application code.

### Local appointment measurements

[Raw samples and input digests](appointments-macos.json) cover years
1969 through 2026 on an Apple Silicon Mac with tzdb 2026f, the existing
debug compiler and Node 24.15.0. All rows use the same runtime New York
input. Names are grouped by length before exact comparison, so the number
of equal-length candidates matters. A lookup is linear within that group.

| Zones | Generated source bytes | Web Wasm bytes | Control µs | Lookup µs | Submit and reopen µs | Peak Node RSS KiB |
| ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 1 | 37,795 | 127,514 | 0.313 | 0.906 | 88.39 | 91,008 |
| 4 | 59,483 | 165,345 | 0.317 | 0.902 | 87.78 | 91,008 |
| 8 | 133,929 | 336,288 | 0.313 | 1.477 | 90.69 | 90,832 |

Source size counts the generated module alone. Wasm includes the probe.
Reported times are medians of five warm batches after one warm-up batch,
10,000 calls for the control and lookup and 500 for the form. Each call reads
three arguments and checks its result. The control checks lengths. The form
parses, checks the saved identity, formats and compares the output.
Times exclude compilation and instantiation. Exported linear memory measured
655,360 bytes after every batch group. Peak RSS covers the whole fresh Node
process for each zone set, including compilation and all three modes.

To repeat, use Python 3.11 or newer. Supply the eight `NAME=PATH` operands
listed in the sample's `order` array with repeated `--zone` flags.
Use the sample's `pins` object as `pins.json` for exactly the same data, or
review and pin your own data first. Run
`python3 -I -B scripts/timezone/measure.py --compiler /path/to/semaprax --node /path/to/node --pins pins.json`
with those flags. The only effect in the probe is reading supplied arguments.

[The appointment regressions](test_appointments.py) compare against Python
`zoneinfo` on both sides of New York and Lord Howe transitions, Samoa's
skipped date and times before the Unix epoch. With the environment below,
also set `TZIF_APIA=/path/to/Pacific/Apia` and run
`python3 -I -B -m unittest discover -s scripts/timezone -p 'test_*.py' -v`.
The local appointment run passed 73 comparisons for pinned files and 76
for synthetic rules on each of the interpreter, native C11 and Web Wasm
in Node. The synthetic set adds a sub-minute offset. No browser UI or
hosted scheduling service was exercised.

## What is refused

The generator stops with exit status 1 and writes nothing for:

- a digest, key or zone set that differs from the pins
- corrupt, truncated or trailing TZif data, or a footer that contradicts the
  last transition
- leap-second (`right/`) data
- a range that the file does not define, including version 1 files that end
  early, empty footers and local time marked `-00`
- changes so close together that one local time could have three instants
- offsets of a day or more

## Evidence and limits

- Changes come from TZif transitions and exact evaluation of the POSIX footer.
  The generator does not sample days.
- The manifest records the declared tzdb version, years, zone digests, keys,
  transition counts, template digest, `rules_sha256` and source size.
  `rules_identity()` returns the first 52 bits of `rules_sha256`, which survives
  formatting. `source_sha256` covers the bytes before `semaprax fmt`.
- TZif files do not name their release. The version is your statement; the
  SHA-256 digests identify the data.
- Supported dates are local dates in the chosen years. Instants near either end
  are accepted when their local date is in range. A skipped time at the edge is
  refused if its resolved instant falls outside.
- Future dates follow the rules known to that release. Governments change them,
  so regenerate after an update and compare `rules_identity()` with the value
  stored beside saved appointments.
- One module holds up to 64 zones, 100 years and 256 offset changes per zone.
  Use `--text` for abbreviations and milliseconds. DST flags and leap seconds
  are omitted.
- A rule lookup uses a balanced tree, so its depth grows with the logarithm of
  the change count. Choosing the zone is a linear `match`. Contracts repeat some
  lookups. Source size grows with zones and changes. The compiler's own
  source and function limits may restrict large combinations further.

### Four-zone measurement without the text option

On macOS arm64 with the four 2026f zone files below and local years
2016 through 2026, the generator emitted 15,498 bytes for the rules and
24,451 bytes with the 21 example cases. The full rules SHA-256 was
`791e0acd01e9f733767eb56d5b0a5285f0948dbf8aa410c88b87129d241867a5`.
The verification module compiled to 14,191 bytes of Core Wasm. In Node
24.15.0, after 1,000 warm-up calls, the median of five groups of 10,000
calls was 4.14 microseconds per complete `semaprax_main()` run, checking
the zero return each time. This excludes loading and instantiation. The
example inputs are constants and the timing covers all their checks.
It does not predict the cost of a single lookup on arbitrary inputs.

## Verify

[demo_cases.json](demo_cases.json) holds fixed UTC results for 2016 through 2026:
a New York fold and gap, Lord Howe half-hour changes, São Paulo changes at
midnight and Kathmandu without DST. Pass `--cases
scripts/timezone/demo_cases.json` with those four zones to add `verify_cases()`
and a `main` that returns `0`, or the number of the first failing case. Then
compare engines:

```sh
semaprax run zones.spx
semaprax run zones.spx --native
semaprax build zones.spx --target web -o zones-web
```

The regression needs no zone files. It encodes synthetic TZif data with the same
rules and compares it with `zoneinfo.ZoneInfo.from_file`. With tools set, it also
runs the interpreter, native C11 and Core Wasm. `TZIF_FILES` repeats the checks
on real files:

```sh
SPX=/absolute/semaprax NODE=/absolute/node TMPDIR=/absolute/scratch \
TZDB_VERSION=2026a \
TZIF_FILES="America/New_York=/path/a;Australia/Lord_Howe=/path/b;America/Sao_Paulo=/path/c;Asia/Kathmandu=/path/d" \
python3 -I -B -m unittest discover -s scripts/timezone -p test_timezone.py -v
```

Tests that lack a tool or file are reported as skipped. A skipped target is not
evidence for that target.
