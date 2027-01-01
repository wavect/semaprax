"""Strict TZif (RFC 9636) reader that yields exact offset changes for a window.

Works only on bytes supplied by the caller. It never consults the host zone,
a search path or the clock, and it never samples: every change is a recorded
transition or an exact evaluation of the POSIX footer rule.
"""

from dataclasses import dataclass
import re
import struct

DAY = 86400
MAX_BYTES = 1 << 20
MAX_TRANSITIONS = 256


class ZoneError(ValueError):
    """Zone data or a request that must be refused."""


@dataclass(frozen=True)
class Window:
    """Offset in force at the window start, then (instant, new offset) changes."""

    initial: int
    changes: tuple


def leap_year(year):
    return year % 4 == 0 and (year % 100 != 0 or year % 400 == 0)


def epoch_day(year, month, day):
    """Days since 1970-01-01, for any integer year."""
    march_year = year - (month <= 2)
    march_month = (month + 9) % 12
    days = march_year * 365 + march_year // 4 - march_year // 100 + march_year // 400
    return days + (153 * march_month + 2) // 5 + day - 1 - 719468


def year_of(seconds):
    """Gregorian year containing signed Unix seconds."""
    day = seconds // DAY
    year = 1970 + day * 400 // 146097
    while epoch_day(year, 1, 1) > day:
        year -= 1
    while epoch_day(year + 1, 1, 1) <= day:
        year += 1
    return year


_NAME = r"(?:[A-Za-z]{3,}|<[A-Za-z0-9+-]{3,}>)"
_TIME = r"[+-]?\d{1,3}(?::\d{2}(?::\d{2})?)?"
_DATE = r"(?:J\d{1,3}|\d{1,3}|M\d{1,2}\.\d\.\d)"
_FOOTER = re.compile(
    rf"(?P<std_name>{_NAME})(?P<std>{_TIME})"
    rf"(?:(?P<name>{_NAME})(?P<dst>{_TIME})?"
    rf"(?:,(?P<sd>{_DATE})(?:/(?P<st>{_TIME}))?,(?P<ed>{_DATE})(?:/(?P<et>{_TIME}))?)?)?",
    re.ASCII,
)
# Names that are safe to embed in generated text tables.
_DESIGNATION = re.compile(r"[A-Za-z0-9+-]{1,16}")


def _clock(text, max_hours):
    sign = -1 if text[0] == "-" else 1
    parts = [int(part) for part in text.lstrip("+-").split(":")] + [0, 0]
    hours, minutes, seconds = parts[:3]
    total = hours * 3600 + minutes * 60 + seconds
    if minutes > 59 or seconds > 59 or total > max_hours * 3600:
        raise ZoneError("footer time is out of range")
    return sign * total


def _rule_date(text):
    if text[0] == "M":
        month, week, weekday = map(int, text[1:].split("."))
        if not (1 <= month <= 12 and 1 <= week <= 5 and weekday <= 6):
            raise ZoneError("footer month rule is out of range")
        return ("M", month, week, weekday)
    day = int(text.lstrip("J"))
    if day > 365 or text[0] == "J" and day == 0:
        raise ZoneError("footer day rule is out of range")
    return ("J" if text[0] == "J" else "N", day)


def _rule_day(rule, year):
    """Epoch day selected by a footer date in one year."""
    first = epoch_day(year, 1, 1)
    if rule[0] == "N":
        return first + rule[1]
    if rule[0] == "J":
        return first + rule[1] - 1 + (leap_year(year) and rule[1] >= 60)
    _, month, week, weekday = rule
    start = epoch_day(year, month, 1)
    end = epoch_day(year + month // 12, month % 12 + 1, 1)
    # 1970-01-01 was a Thursday (4, counting Sunday as 0).
    day = start + (weekday - (start + 4)) % 7 + 7 * (week - 1)
    return day if day < end else day - 7


class Footer:
    """The POSIX TZ rule that governs every instant after the last transition."""

    def __init__(self, text, version):
        match = _FOOTER.fullmatch(text)
        if match is None:
            raise ZoneError("footer is not a valid POSIX TZ rule")
        # "-00" marks local time that the data deliberately leaves unspecified.
        self.unspecified = "<-00>" in text
        # POSIX counts west as positive; offsets here count east as positive.
        self.std = -_clock(match["std"], 24)
        self.std_name = match["std_name"].strip("<>")
        self.rules = None
        if match["name"] is None:
            return
        self.dst_name = match["name"].strip("<>")
        if match["sd"] is None:
            raise ZoneError("insufficient rule coverage: footer has no DST dates")
        self.dst = -_clock(match["dst"], 24) if match["dst"] else self.std + 3600
        limit = 167 if version >= 3 else 24
        times = [match["st"] or "2", match["et"] or "2"]
        if version < 3 and any(time[0] in "+-" for time in times):
            raise ZoneError("signed footer times require TZif version 3")
        self.rules = [
            (_rule_date(date), _clock(time, limit))
            for date, time in zip((match["sd"], match["ed"]), times)
        ]

    def states(self, first_year, last_year):
        """Ordered (instant, (offset, designation)) changes for whole rule years."""
        if self.rules is None:
            return []
        (start, start_time), (end, end_time) = self.rules
        found = []
        for year in range(first_year, last_year + 1):
            begin = _rule_day(start, year) * DAY + start_time - self.std
            finish = _rule_day(end, year) * DAY + end_time - self.dst
            # On a tie DST wins, which encodes permanent DST.
            found += [
                (begin, 1, (self.dst, self.dst_name)),
                (finish, 0, (self.std, self.std_name)),
            ]
        return [(instant, state) for instant, _, state in sorted(found)]

    def changes(self, first_year, last_year):
        return [
            (instant, state[0]) for instant, state in self.states(first_year, last_year)
        ]

    def state_at(self, instant):
        """The (offset, designation) in force at one instant."""
        year = year_of(instant)
        state = (self.std, self.std_name)
        for change, value in self.states(year - 2, year + 2):
            if change <= instant:
                state = value
        return state

    def offset_at(self, instant):
        return self.state_at(instant)[0]


@dataclass(frozen=True)
class Zone:
    transitions: tuple  # (instant, type index)
    types: tuple  # (offset, designation)
    footer: object  # Footer or None

    def _timeline(self, start, end):
        """State at start, then unmerged (instant, (offset, designation)) changes."""
        last = self.transitions[-1][0] if self.transitions else None
        used = [0]
        initial = self.types[0]
        changes = []
        for instant, index in self.transitions:
            if instant <= start:
                initial, used = self.types[index], [index]
            elif instant < end:
                changes.append((instant, self.types[index]))
                used.append(index)
        if last is None or last < end:
            if self.footer is not None:
                if self.footer.unspecified:
                    raise ZoneError(
                        "insufficient rule coverage: footer leaves local time unspecified"
                    )
                governed = start if last is None else max(start, last)
                if last is None or last <= start:
                    initial, used = self.footer.state_at(start), []
                changes += [
                    change
                    for change in self.footer.states(
                        year_of(governed) - 2, year_of(end) + 2
                    )
                    if governed < change[0] < end
                ]
            elif last is not None:
                raise ZoneError(
                    "insufficient rule coverage: no footer after the last transition"
                )
        if any(self.types[index][1] == "-00" for index in used):
            raise ZoneError("insufficient rule coverage: local time is unspecified")
        return initial, changes

    def window(self, start, end):
        """Exact changes in [start, end), refusing anything the data leaves open."""
        (initial, _), changes = self._timeline(start, end)
        merged = _merge(initial, ((instant, state[0]) for instant, state in changes))
        if len(merged) > MAX_TRANSITIONS:
            raise ZoneError(f"more than {MAX_TRANSITIONS} transitions in the range")
        if any(abs(value) >= DAY for value in [initial, *(v for _, v in merged)]):
            raise ZoneError("offset of a day or more is not supported")
        return Window(initial, tuple(merged))

    def designations(self, start, end):
        """Abbreviation at start, then (instant, new abbreviation) in [start, end).

        Everything window() refuses is refused here too. Names change
        independently of offsets, so the two change lists need not align.
        """
        self.window(start, end)
        (_, initial), changes = self._timeline(start, end)
        if self.footer is not None and self.transitions:
            last, index = self.transitions[-1]
            # parse() already requires the offsets to agree at this instant.
            if last < end and self.footer.state_at(last)[1] != self.types[index][1]:
                raise ZoneError("footer designation contradicts the last transition")
        merged = _merge(initial, ((instant, state[1]) for instant, state in changes))
        if len(merged) > MAX_TRANSITIONS:
            raise ZoneError(
                f"more than {MAX_TRANSITIONS} designation changes in the range"
            )
        for name in [initial, *(name for _, name in merged)]:
            if _DESIGNATION.fullmatch(name) is None:
                raise ZoneError(f"unsafe time zone designation {name!r}")
        return initial, tuple(merged)


def _merge(initial, changes):
    """Drop changes without effect; the last change at one instant wins."""
    merged = []
    current = initial
    for instant, value in changes:
        if merged and merged[-1][0] == instant:
            merged.pop()
            current = merged[-1][1] if merged else initial
        if value != current:
            merged.append((instant, value))
            current = value
    return merged


def _header(data, at):
    if len(data) < at + 44 or data[at : at + 4] != b"TZif":
        raise ZoneError("not a TZif file")
    version = {0: 1, 0x32: 2, 0x33: 3, 0x34: 4}.get(data[at + 4])
    if version is None:
        raise ZoneError("unsupported TZif version")
    return version, struct.unpack_from(">6I", data, at + 20)


def _size(counts, width):
    isut, isstd, leap, times, types, chars = counts
    return times * (width + 1) + types * 6 + chars + leap * (width + 4) + isstd + isut


def _block(data, at, counts, width):
    isut, isstd, leap, times, types, chars = counts
    if leap:
        raise ZoneError("leap-second zone data is not supported")
    if not 1 <= types <= 256 or chars < 1 or isut not in (0, types):
        raise ZoneError("invalid TZif counts")
    if isstd not in (0, types):
        raise ZoneError("invalid TZif counts")
    end = at + _size(counts, width)
    if end > len(data):
        raise ZoneError("truncated TZif data")
    instants = struct.unpack_from(f">{times}{'q' if width == 8 else 'i'}", data, at)
    at += times * width
    indices = data[at : at + times]
    at += times
    if any(a >= b for a, b in zip(instants, instants[1:])):
        raise ZoneError("transitions are not strictly ascending")
    if any(index >= types for index in indices):
        raise ZoneError("transition names an unknown local time type")
    names = data[at + types * 6 : at + types * 6 + chars]
    decoded = []
    for index in range(types):
        offset, dst, name = struct.unpack_from(">iBB", data, at + index * 6)
        stop = names.find(b"\0", name)
        if dst > 1 or name >= chars or stop < 0:
            raise ZoneError("invalid local time type")
        decoded.append((offset, names[name:stop].decode("ascii", "replace")))
    if any(flag > 1 for flag in data[at + types * 6 + chars : end]):
        raise ZoneError("invalid TZif indicator")
    return tuple(zip(instants, indices)), tuple(decoded), end


def parse(data):
    """Decode and validate one complete TZif file."""
    if len(data) > MAX_BYTES:
        raise ZoneError("zone file is larger than 1 MiB")
    version, counts = _header(data, 0)
    if version == 1:
        transitions, types, end = _block(data, 44, counts, 4)
        if end != len(data):
            raise ZoneError("trailing bytes after TZif data")
        return Zone(transitions, types, None)
    # Readers of version 2+ skip the legacy 32-bit block.
    second = 44 + _size(counts, 4)
    repeated, counts = _header(data, second)
    if repeated != version:
        raise ZoneError("TZif headers disagree on the version")
    transitions, types, end = _block(data, second + 44, counts, 8)
    tail = data[end:]
    if len(tail) < 2 or tail[:1] != b"\n" or tail[-1:] != b"\n":
        raise ZoneError("missing or malformed TZif footer")
    try:
        text = tail[1:-1].decode("ascii")
    except UnicodeDecodeError as error:
        raise ZoneError("footer is not ASCII") from error
    footer = Footer(text, version) if text else None
    if footer is not None and transitions:
        instant, index = transitions[-1]
        if footer.offset_at(instant) != types[index][0]:
            raise ZoneError("footer contradicts the last transition")
    return Zone(transitions, types, footer)
