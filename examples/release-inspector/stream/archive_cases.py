"""Synthetic TAR.GZ regressions for the native streaming inspector.

This driver makes archives, carries bytes over stdin and compares reports. The
program does all inflating, TAR validation, hashing and reporting itself. zlib
is used only to write fixtures and to confirm that an honest fixture is valid
GZIP before it is sent.

    python3 examples/release-inspector/stream/archive_cases.py /absolute/path/to/binary

Each case runs `BINARY SHA256 SIZE tar.gz` with a correct SIZE. An accepted
archive exits 0 with one report on stdout. Every refusal exits 3 with the report
on stderr. Fixtures stay below 1 MiB, so the 536,870,912-byte expansion limit is
exercised only through a declared member size, never through real output.
"""

import hashlib
import itertools
import json
import os
import random
import struct
import subprocess
import sys
import time
import zlib
from pathlib import Path
from tempfile import TemporaryDirectory, TemporaryFile

SCHEMA = "semaprax.stream-archive.v1"
KEYS = ("schema", "status", "bytes", "sha256", "gzip_fault", "tar_fault", "entries", "file_bytes")
CHUNK = 4096
TIMEOUT = 300
END = bytes(1024)
POSIX = b"ustar\x0000"
GNU = b"ustar  \x00"
SOURCE = random.Random(4199)
WORDS = [bytes(SOURCE.choice(b"abcdefghijklmnopqrstuvwxyz") for _ in range(SOURCE.randrange(2, 10))) for _ in range(300)]


def sha(data):
    return hashlib.sha256(data).hexdigest()


def need(holds, text):
    """A fixture that lost its purpose is a driver defect, not a program one."""
    if not holds:
        raise RuntimeError("fixture: " + text)


def noise(size):
    return SOURCE.randbytes(size)


def prose(size):
    out = bytearray()
    while len(out) < size:
        out += SOURCE.choice(WORDS) + b" "
    return bytes(out[:size])


# TAR fixtures.

def octal(value, width):
    return ("%0*o" % (width - 1, value)).encode() + b"\x00"


def header(name, size=0, kind=b"0", *, prefix=b"", magic=POSIX, link=b"", size_field=None, checksum=None):
    need(len(name) <= 100 and len(prefix) <= 155 and len(link) <= 100, "header field too long")
    block = bytearray(512)
    block[0:len(name)] = name
    block[100:108] = octal(0o755 if kind == b"5" else 0o644, 8)
    block[108:116] = octal(0, 8)
    block[116:124] = octal(0, 8)
    block[124:136] = octal(size, 12) if size_field is None else size_field
    block[136:148] = octal(0, 12)
    block[156:157] = kind
    block[157:157 + len(link)] = link
    block[257:265] = magic
    block[345:345 + len(prefix)] = prefix
    total = sum(block) + 256 if checksum is None else checksum
    block[148:156] = ("%06o" % total).encode() + b"\x00 "
    need(len(block) == 512, "header block size")
    return bytes(block)


def member(name, data=b"", kind=b"0", **fields):
    return header(name, len(data), kind, **fields) + data + bytes(-len(data) % 512)


def folder(name, **fields):
    return header(name, 0, b"5", **fields)


class Tar:
    """An admitted archive with the totals the program must report."""

    def __init__(self):
        self.parts = []
        self.entries = 0
        self.total = 0

    def file(self, name, data=b"", kind=b"0", **fields):
        self.parts.append(member(name, data, kind, **fields))
        self.entries += 1
        self.total += len(data)
        return self

    def dir(self, name, **fields):
        self.parts.append(folder(name, **fields))
        self.entries += 1
        return self

    def bytes(self, zero_blocks=2):
        return b"".join(self.parts) + bytes(512 * zero_blocks)


def tar(*members):
    return b"".join(members) + END


# DEFLATE and GZIP fixtures.

def stored(data, block=65535, final=True):
    out = bytearray()
    for at in range(0, len(data), block) if data else [0]:
        piece = data[at:at + block]
        last = final and at + block >= len(data)
        out += bytes([1 if last else 0]) + struct.pack("<HH", len(piece), len(piece) ^ 0xFFFF) + piece
    return bytes(out)


def packed(data, level=9, strategy=zlib.Z_DEFAULT_STRATEGY, cuts=(), final=True):
    """One history window. Each cut ends a block with a sync marker."""
    coder = zlib.compressobj(level, zlib.DEFLATED, -15, 9, strategy)
    out, at = bytearray(), 0
    for cut in cuts:
        out += coder.compress(data[at:cut]) + coder.flush(zlib.Z_SYNC_FLUSH)
        at = cut
    out += coder.compress(data[at:])
    out += coder.flush(zlib.Z_FINISH if final else zlib.Z_FULL_FLUSH)
    return bytes(out)


def fixed(data):
    return packed(data, 9, zlib.Z_FIXED)


def mixed(data, span):
    """Stored, fixed, dynamic and literal-only blocks in turn, then an empty final block."""
    out = bytearray()
    for turn, at in enumerate(range(0, len(data), span)):
        piece = data[at:at + span]
        if turn % 4 == 0:
            out += stored(piece, 700, final=False)
        elif turn % 4 == 1:
            out += packed(piece, 9, zlib.Z_FIXED, final=False)
        elif turn % 4 == 2:
            out += packed(piece, 9, final=False)
        else:
            out += packed(piece, 1, zlib.Z_HUFFMAN_ONLY, final=False)
    return bytes(out) + b"\x01\x00\x00\xff\xff"


def wrap(raw, plain, *, name=None, flags=None, method=8, magic=b"\x1f\x8b", crc=None, size=None, mtime=0, checked=True):
    honest = checked and flags is None and method == 8 and magic == b"\x1f\x8b" and crc is None and size is None
    flag = (8 if name is not None else 0) if flags is None else flags
    head = magic + bytes([method, flag]) + struct.pack("<I", mtime) + b"\x00\xff"
    if name is not None:
        head += name + b"\x00"
    tail = struct.pack("<II", zlib.crc32(plain) if crc is None else crc, len(plain) % 2**32 if size is None else size)
    blob = head + raw + tail
    if honest:
        need(zlib.decompress(blob, 31) == plain, "an honest member must be valid GZIP")
    return blob


def tuned(plain, encode, residue):
    """A valid member whose length leaves exactly `residue` bytes in the last 4096-byte chunk."""
    for extra in range(32):
        body = plain + bytes(512 * extra)
        raw = encode(body)
        fill = (residue - len(raw) - 19) % CHUNK
        if fill <= 4000:
            blob = wrap(raw, body, name=b"n" * fill)
            need(len(blob) % CHUNK == residue and len(blob) > CHUNK, "tuned length")
            return blob
    raise RuntimeError("fixture: no name length gives the wanted final chunk")


def flip(blob, at, mask=1):
    return blob[:at] + bytes([blob[at] ^ mask]) + blob[at + 1:]


# Running and judging.

class Driver:
    def __init__(self, binary, scratch):
        self.binary = binary
        self.scratch = scratch
        self.failures = []
        self.count = 0

    def args(self, blob, pin):
        return [self.binary, pin, str(len(blob)), "tar.gz"]

    def run(self, blob, pin):
        """A regular file gives full 4096-byte reads and one short final chunk."""
        path = self.scratch / "input.tar.gz"
        path.write_bytes(blob)
        with path.open("rb") as source:
            return subprocess.run(self.args(blob, pin), stdin=source, capture_output=True, timeout=TIMEOUT)

    def feed(self, blob, pin, sizes):
        """Short pipe writes. The kernel may join them, so this adds coverage and pins no boundary."""
        args = self.args(blob, pin)
        with TemporaryFile(dir=self.scratch) as out, TemporaryFile(dir=self.scratch) as err:
            with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=out, stderr=err, bufsize=0) as child:
                try:
                    at = 0
                    for size in itertools.cycle(sizes):
                        if at >= len(blob):
                            break
                        try:
                            at += os.write(child.stdin.fileno(), blob[at:at + size])
                        except BrokenPipeError:
                            break
                        time.sleep(0.0005)
                    try:
                        child.stdin.close()
                    except BrokenPipeError:
                        pass
                    child.wait(timeout=TIMEOUT)
                except BaseException:
                    child.kill()
                    child.wait()
                    raise
            out.seek(0)
            err.seek(0)
            return subprocess.CompletedProcess(args, child.returncode, out.read(65536), err.read(65536))

    def expect(self, label, blob, *, entries=0, total=0, gzip_bad=False, tar_bad=False, pin=None, pieces=None):
        digest = sha(blob)
        pin = pin or digest
        done = self.feed(blob, pin, pieces) if pieces else self.run(blob, pin)
        self.count += 1
        reason = problem(done, blob, pin == digest, entries, total, gzip_bad, tar_bad)
        if reason:
            self.failures.append(label)
            print(f"FAIL {label}: {reason}\n  exit {done.returncode}\n  stdout {done.stdout[:400]!r}\n  stderr {done.stderr[:400]!r}")
        return done

    def good(self, label, blob, entries, total, **options):
        return self.expect(label, blob, entries=entries, total=total, **options)

    def bad_gzip(self, label, blob, **options):
        return self.expect(label, blob, gzip_bad=True, **options)

    def bad_tar(self, label, plain, encode=packed, **options):
        return self.expect(label, wrap(encode(plain), plain), tar_bad=True, **options)


def problem(done, blob, matched, entries, total, gzip_bad, tar_bad):
    """Why this result is wrong, or None."""
    accepted = matched and not gzip_bad and not tar_bad
    if accepted:
        code, report, silent = 0, done.stdout, done.stderr
    else:
        code, report, silent = 3, done.stderr, done.stdout
    if done.returncode != code:
        return f"expected exit {code}"
    if silent:
        return "the other stream must stay empty"
    try:
        doc = json.loads(report)
    except ValueError:
        return "the report is not one JSON document"
    if not isinstance(doc, dict) or sorted(doc) != sorted(KEYS):
        return "the report keys differ"
    for key in ("bytes", "gzip_fault", "tar_fault", "entries", "file_bytes"):
        if type(doc[key]) is not int or doc[key] < 0:
            return f"{key} is not a non-negative integer"
    wanted = {"schema": SCHEMA, "status": "verified" if matched else "digest-mismatch", "bytes": len(blob), "sha256": sha(blob)}
    for key, value in wanted.items():
        if doc[key] != value:
            return f"{key} should be {value!r}"
    if gzip_bad:
        return None if doc["gzip_fault"] > 0 else "a malformed GZIP member needs a positive gzip_fault"
    # A sound member around a refused archive is a structure finding only.
    if doc["gzip_fault"] != 0:
        return "a sound GZIP member must report gzip_fault 0"
    if tar_bad:
        return None if doc["tar_fault"] > 0 else "a refused archive needs a positive tar_fault"
    if doc["tar_fault"] != 0:
        return "an admitted archive must report tar_fault 0"
    if doc["entries"] != entries or doc["file_bytes"] != total:
        return f"totals should be {entries} entries and {total} file bytes"
    return None


# Cases.

def basic():
    return (
        Tar()
        .dir(b"pkg/")
        .file(b"pkg/README.md", prose(700))
        .file(b"pkg/empty")
        .file(b"pkg/bin/tool", noise(1500), kind=b"\x00")
        .file(b"leaf.txt", prose(100), prefix=b"deep/tree")
        .file(b"gnu.txt", b"gnu", magic=GNU)
        .file(b"caf\xc3\xa9.txt", b"utf-8")
        .file(b"Case.txt", b"upper")
        .file(b"case.txt", b"lower")
        .file(b"...", b"three dots are a name")
    )


def medium():
    return (
        Tar()
        .dir(b"m/")
        .file(b"m/noise", noise(9000))
        .file(b"m/prose", prose(40000))
        .file(b"m/zeros", bytes(5000))
        .file(b"m/tail", b"t")
    )


def large():
    again = noise(30000)
    return (
        Tar()
        .dir(b"big/")
        .file(b"big/noise.bin", noise(200_000))
        .file(b"big/prose.txt", prose(150_000))
        .file(b"big/again.bin", again * 5)
        .file(b"big/zeros.bin", bytes(100_000))
        .dir(b"big/empty/")
        .file(b"big/last", b"end")
    )


def crowd(files):
    """Sixteen directories and `files` small members."""
    box = Tar()
    for index in range(16):
        box.dir(b"d%02d/" % index)
    for index in range(files):
        box.file(b"d%02d/f%03d" % (index % 16, index), bytes([index % 251]) * (index % 7))
    return box


def accepted_cases(driver):
    box = basic()
    plain = box.bytes()
    totals = (box.entries, box.total)

    dynamic = packed(plain)
    need(dynamic[0] >> 1 & 3 == 2, "level 9 should open with a dynamic block")
    need(fixed(plain)[0] >> 1 & 3 == 1, "Z_FIXED should open with a fixed block")
    cut_stored = wrap(stored(plain, 4079), plain)
    need(len(cut_stored) > 2 * CHUNK, "a stored block header must cross the first chunk boundary")
    encodings = {
        "stored": wrap(stored(plain), plain),
        "stored one-byte blocks": wrap(stored(plain, 1), plain),
        "stored block header across 4096": cut_stored,
        "fixed": wrap(fixed(plain), plain),
        "dynamic": wrap(dynamic, plain),
        "level 1": wrap(packed(plain, 1), plain),
        "sync flush every 100 bytes": wrap(packed(plain, 9, cuts=range(100, len(plain), 100)), plain),
        "mixed block kinds": wrap(mixed(plain, 900), plain),
        "named member": wrap(dynamic, plain, name=b"semaprax.tar"),
        "empty name": wrap(dynamic, plain, name=b""),
        "4000-byte name": wrap(dynamic, plain, name=b"n" * 4000),
        "nonzero mtime": wrap(dynamic, plain, mtime=1_700_000_000),
    }
    for label, blob in encodings.items():
        driver.good("basic " + label, blob, *totals)
    driver.good("basic dynamic in one-byte writes", encodings["dynamic"], *totals, pieces=[1])
    driver.good("basic stored in ragged writes", encodings["stored"], *totals, pieces=[1, 2, 3, 7, 500, 64])
    padded = box.bytes(20)
    driver.good("record padding of zero blocks", wrap(packed(padded), padded), *totals)

    empty = tar()
    driver.good("empty archive stored", wrap(stored(empty), empty), 0, 0)
    driver.good("empty archive dynamic", wrap(packed(empty), empty), 0, 0)
    driver.good("empty archive fixed in one-byte writes", wrap(fixed(empty), empty), 0, 0, pieces=[1])
    only = Tar().file(b"only")
    driver.good("one empty file", wrap(packed(only.bytes()), only.bytes()), 1, 0)
    lone = Tar().dir(b"lone/")
    driver.good("one directory", wrap(stored(lone.bytes()), lone.bytes()), 1, 0)

    # The second header occupies 3599..4111 of the stored member.
    split = Tar().file(b"first.bin", noise(3072)).file(b"second.txt", b"x")
    driver.good("header across the first chunk", wrap(stored(split.bytes()), split.bytes()), split.entries, split.total)
    # The second header is TAR block 127, so the 65535-byte stored block ends inside it.
    edge = Tar().file(b"first.bin", noise(126 * 512 - 7)).file(b"second.txt", b"x")
    driver.good("header across a stored block", wrap(stored(edge.bytes()), edge.bytes()), edge.entries, edge.total)
    driver.good("header across a dynamic block", wrap(packed(edge.bytes(), 9, cuts=[127 * 512 + 200]), edge.bytes()), edge.entries, edge.total)

    box = medium()
    plain = box.bytes()
    for residue in (1, 0, 4, 7, 8, 9, 4095):
        for name, encode in (("dynamic", packed), ("stored", stored)):
            driver.good(f"{name} with a final chunk of {residue} bytes", tuned(plain, encode, residue), box.entries, box.total)
    blob = wrap(packed(plain), plain)
    driver.good("medium in writes above and below 4096", blob, box.entries, box.total, pieces=[6000, 1, 4095, 4097, 13])

    box = large()
    plain = box.bytes()
    need(len(plain) < 1_000_000, "fixtures stay below 1 MB")
    first = driver.good("large dynamic", wrap(packed(plain), plain), box.entries, box.total)
    again = driver.good("large dynamic in pipe writes", wrap(packed(plain), plain), box.entries, box.total, pieces=[4096, 1, 9000])
    if first.stdout != again.stdout:
        driver.failures.append("deterministic report")
        print("FAIL deterministic report: equal input gave different stdout")
    driver.good("large level 1", wrap(packed(plain, 1), plain), box.entries, box.total)
    driver.good("large stored", wrap(stored(plain), plain), box.entries, box.total)
    driver.good("large mixed", wrap(mixed(plain, 50_000), plain), box.entries, box.total)
    driver.good("large with sync flushes", wrap(packed(plain, 6, cuts=range(33_333, len(plain), 33_333)), plain), box.entries, box.total)

    box = crowd(240)
    need(box.entries == 256, "the member limit")
    driver.good("256 members", wrap(packed(box.bytes()), box.bytes()), box.entries, box.total)
    driver.good("256 members stored", wrap(stored(box.bytes()), box.bytes()), box.entries, box.total)


def hostile_tars():
    text = b"hello"
    good = member(b"a", text)
    cases = [
        ("257 members", crowd(241).bytes()),
        ("no end blocks", good),
        ("one end block", good + bytes(512)),
        ("empty payload", b""),
        ("cut inside a header", good[:300]),
        ("cut inside content", member(b"a", noise(2000))[:1200]),
        ("cut after a header", header(b"a", 700)),
        ("ragged zero tail", tar(good) + bytes(100)),
        ("data after the end", tar(good) + b"\x01" + bytes(511)),
        ("member after the end", tar(good) + member(b"b", text) + END),
        ("declared size above the content", header(b"short", 1000) + b"x" * 512 + END),
        ("declared size below the content", header(b"long", 5) + text + bytes(507) + noise(512) + END),
        ("declared size above the expansion limit", header(b"huge", 536_870_913) + END),
        ("nonzero content padding", header(b"a", 5) + text + bytes(506) + b"\x01" + END),
        ("bytes after the name", tar(member(b"a\x00b", text))),
        ("bytes after the prefix", tar(member(b"a", text, prefix=b"p\x00q"))),
        ("empty name", tar(member(b"", text))),
        ("wrong checksum", tar(header(b"a", 0, checksum=1))),
        ("checksum off by one", tar(flip(member(b"a", text), 0))),
        ("base-256 size", tar(header(b"a", 0, size_field=b"\x80" + bytes(10) + b"\x05") + text + bytes(507))),
        ("size that is not octal", tar(header(b"a", 0, size_field=b"0000000000x\x00"))),
        ("directory with a size", tar(header(b"d/", 5, b"5") + text + bytes(507))),
        ("regular file with a link name", tar(member(b"a", text, link=b"target"))),
        ("pre-POSIX header", tar(member(b"a", text, magic=bytes(8)))),
        ("unknown magic", tar(member(b"a", text, magic=b"ustar\x0001"))),
    ]
    kinds = {
        "hard link": b"1", "symbolic link": b"2", "character device": b"3", "block device": b"4",
        "fifo": b"6", "contiguous file": b"7", "pax header": b"x", "pax global header": b"g",
        "GNU long name": b"L", "GNU long link": b"K", "GNU sparse": b"S", "volume label": b"V",
    }
    for label, kind in kinds.items():
        cases.append((label, tar(member(b"entry", b"", kind, link=b"a" if kind in b"12" else b""))))
    cases.append(("pax header with a body", tar(member(b"PaxHeaders/a", b"13 path=evil\n", b"x"), good)))
    cases.append(("symbolic link after its target", tar(good, header(b"b", 0, b"2", link=b"a"))))

    paths = [
        b"../evil", b"a/../evil", b"a/..", b"..", b".", b"./a", b"a/./b", b"/abs", b"a//b",
        b"a\\b", b"a\nb", b"a\x01b", b"caf\xe9", b"a\xc3", b"\xed\xa0\x80", b"file/",
    ]
    for path in paths:
        cases.append((f"file path {path!r}", tar(member(path, text))))
    for path in (b"../", b"a/../", b"/abs/", b"d//", b"./"):
        cases.append((f"directory path {path!r}", tar(folder(path))))
    for prefix in (b"..", b"/abs", b"ok/", b"a/../b", b"a\\b", b"."):
        cases.append((f"prefix {prefix!r}", tar(member(b"x", text, prefix=prefix))))
    cases.append(("unsafe path after sound members", tar(good, folder(b"d/"), member(b"d/../../evil", text))))

    filler = [member(b"fill/%03d" % index, b"") for index in range(200)]
    clashes = {
        "file twice": (member(b"a", text), member(b"a", b"other")),
        "file then directory": (member(b"a", text), folder(b"a/")),
        "directory then file": (folder(b"a/"), member(b"a", text)),
        "directory twice": (folder(b"d/"), folder(b"d/")),
        "directory with and without a slash": (folder(b"d"), folder(b"d/")),
        "file that is a parent": (member(b"a", text), member(b"a/b", text)),
        "parent that is a file": (member(b"a/b", text), member(b"a", text)),
        "file under a deeper file": (member(b"a/b", text), member(b"a/b/c/d", text)),
        "prefix alias of a name": (member(b"q", text, prefix=b"p"), member(b"p/q", text)),
        "name alias of a prefix": (member(b"p/q/r", text), member(b"r", text, prefix=b"p/q")),
        "both regular file kinds": (member(b"a", text), member(b"a", text, kind=b"\x00")),
        "POSIX and GNU header": (member(b"a", text), member(b"a", text, magic=GNU)),
        "duplicate 200 members apart": (member(b"a", text), *filler, member(b"a", text)),
    }
    for label, members in clashes.items():
        cases.append((label, tar(*members)))
    return cases


def structure_cases(driver):
    for turn, (label, plain) in enumerate(hostile_tars()):
        driver.bad_tar(label, plain, (packed, stored, fixed)[turn % 3])
    plain = tar(member(b"../evil", b"x"))
    driver.bad_tar("traversal in one-byte writes", plain, stored, pieces=[1])
    # The refused header lies beyond the first window and the first stored block.
    late = Tar().file(b"first.bin", noise(126 * 512 - 7)).bytes(0) + tar(member(b"first.bin", b"again"))
    driver.bad_tar("late duplicate stored", late, stored)
    driver.bad_tar("late duplicate dynamic", late, packed)
    late = Tar().file(b"first.bin", noise(126 * 512 - 7)).bytes(0) + tar(member(b"up/../evil", b"x"))
    driver.bad_tar("late traversal stored", late, stored)
    box = large()
    driver.bad_tar("large archive without end blocks", box.bytes(0))
    driver.bad_tar("large archive cut inside content", box.bytes()[:400_000], stored)


def gzip_cases(driver):
    box = medium()
    plain = box.bytes()
    raw = packed(plain)
    good = wrap(raw, plain)
    plain_crc = zlib.crc32(plain)
    need(len(good) > 3 * CHUNK, "the member must span several chunks")

    for cut in (0, 1, 2, 3, 9, 10, 11, 12, 100, 4095, 4096, 4097, 8192, len(good) // 2,
                len(good) - 9, len(good) - 8, len(good) - 7, len(good) - 5, len(good) - 4, len(good) - 1):
        driver.bad_gzip(f"dynamic cut at {cut} of {len(good)}", good[:cut])
    flat = wrap(stored(plain, 5000), plain)
    for cut in (10, 12, 15, 16, 4096, 5015, 5017, len(flat) // 2, len(flat) - 8, len(flat) - 1):
        driver.bad_gzip(f"stored cut at {cut} of {len(flat)}", flat[:cut])
    exact = tuned(plain, packed, 0)
    driver.bad_gzip("cut to a one-byte final chunk", exact[:len(exact) - CHUNK + 1])
    driver.bad_gzip("cut at a chunk boundary inside the trailer", tuned(plain, stored, 4)[:-4])
    driver.bad_gzip("cut in one-byte writes", wrap(fixed(tar()), tar())[:-3], pieces=[1])

    driver.bad_gzip("content CRC", wrap(raw, plain, crc=plain_crc ^ 1))
    driver.bad_gzip("content CRC high bit", wrap(raw, plain, crc=plain_crc ^ 0x80000000))
    driver.bad_gzip("declared size above", wrap(raw, plain, size=len(plain) + 1))
    driver.bad_gzip("declared size below", wrap(raw, plain, size=len(plain) - 1))
    driver.bad_gzip("declared size zero", wrap(raw, plain, size=0))
    driver.bad_gzip("declared size over the limit", wrap(raw, plain, size=0xFFFFFFFF))
    driver.bad_gzip("CRC and size exchanged", wrap(raw, plain, crc=len(plain), size=plain_crc))
    driver.bad_gzip("stored content CRC", wrap(stored(plain), plain, crc=plain_crc ^ 0x100))

    driver.bad_gzip("trailing zero byte", good + b"\x00")
    driver.bad_gzip("trailing byte", good + b"x")
    driver.bad_gzip("trailing byte alone in the final chunk", exact + b"x")
    driver.bad_gzip("trailing chunk of zeros", good + bytes(CHUNK))
    driver.bad_gzip("second member", good + good)
    driver.bad_gzip("second empty member", good + wrap(stored(b""), b""))
    driver.bad_gzip("trailing byte in one-byte writes", wrap(fixed(tar()), tar()) + b"x", pieces=[1])

    driver.bad_gzip("wrong magic", wrap(raw, plain, magic=b"\x1f\x8c"))
    driver.bad_gzip("method 7", wrap(raw, plain, method=7))
    driver.bad_gzip("reserved flag", wrap(raw, plain, flags=0x20))
    driver.bad_gzip("plain TAR bytes", plain[:8192])
    driver.bad_gzip("zlib wrapper", zlib.compress(plain))
    driver.bad_gzip("name without an end", b"\x1f\x8b\x08\x08" + bytes(4) + b"\x00\xff" + b"n" * 300)
    driver.bad_gzip("name above the header limit", wrap(raw, plain, name=b"n" * 5000, checked=False))
    driver.bad_gzip("header alone", good[:10])

    driver.bad_gzip("reserved block type", wrap(b"\x07", b"", checked=False))
    driver.bad_gzip("no final block", wrap(stored(plain, final=False), plain, checked=False))
    driver.bad_gzip("stored length complement", flip(wrap(stored(plain), plain), 13))
    driver.bad_gzip("stored length beyond the input", wrap(b"\x01\xff\xff\x00\x00" + plain[:100], plain[:100], checked=False))
    driver.bad_gzip("deflate data after the final block", wrap(stored(plain) + stored(b"x"), plain, checked=False))
    driver.bad_gzip("dynamic block cut at its header", wrap(raw[:3], b"", checked=False))

    # A changed byte keeps the old pin: the digest and the member are both refused.
    pin = sha(good)
    # The last deflate byte may end in unused padding bits, so it is left alone.
    for at in (len(good) // 4, len(good) // 2, 3 * len(good) // 4):
        driver.bad_gzip(f"pinned dynamic byte {at} changed", flip(good, at, 0x10), pin=pin)
    flat = wrap(stored(plain), plain)
    pin = sha(flat)
    for at, label in ((15, "first header name"), (15 + 512 + 100, "first content"), (len(flat) - 600, "end blocks")):
        driver.bad_gzip(f"pinned stored {label} changed", flip(flat, at), pin=pin)
    quiet = wrap(fixed(plain), plain)
    pin = sha(quiet)
    driver.bad_gzip("pinned fixed body changed", flip(quiet, len(quiet) // 3, 0x04), pin=pin)
    # A different distance near the end can reproduce the same run of
    # zero bytes. Keep that pin mismatch alongside an actual broken code.
    # Check the fixture independently because zlib encodings can vary.
    for mask in (0x04, 0x80):
        changed = flip(quiet, len(quiet) - 10, mask)
        label = f"pinned fixed tail changed by {mask}"
        try:
            restored = zlib.decompress(changed, 31)
        except zlib.error:
            driver.bad_gzip(label, changed, pin=pin)
        else:
            need(restored == plain, "unexpected GZIP checksum collision")
            driver.expect(label, changed, pin=pin, entries=box.entries, total=box.total)


def digest_cases(driver):
    """Byte integrity alone fails: the structure findings stay clean and the totals stay exact."""
    box = medium()
    plain = box.bytes()
    named = wrap(packed(plain), plain, name=b"archive.tar")
    totals = {"entries": box.entries, "total": box.total}
    driver.expect("digest of other bytes", named, pin=sha(b"other"), **totals)
    driver.expect("digest of zeros", named, pin="0" * 64, **totals)
    # GZIP does not protect these fields, so only the pin notices the change.
    driver.expect("member name changed", flip(named, 12), pin=sha(named), **totals)
    driver.expect("timestamp changed", flip(named, 4, 0xFF), pin=sha(named), **totals)
    driver.expect("digest mismatch in pipe writes", named, pin="f" * 64, pieces=[4096, 3, 1], **totals)
    empty = wrap(stored(tar()), tar())
    driver.expect("digest mismatch on an empty archive", empty, pin=sha(b""))
    # Both findings at once: the old pin and a refused archive inside a sound member.
    evil = tar(member(b"../evil", b"x"))
    driver.expect("digest mismatch and traversal", wrap(packed(evil), evil), pin=sha(named), tar_bad=True)


def main():
    if len(sys.argv) != 2 or not Path(sys.argv[1]).is_absolute() or not Path(sys.argv[1]).is_file():
        raise SystemExit("usage: python3 archive_cases.py ABSOLUTE_BINARY")
    with TemporaryDirectory(prefix="archive-cases-") as scratch:
        driver = Driver(sys.argv[1], Path(scratch))
        accepted_cases(driver)
        structure_cases(driver)
        gzip_cases(driver)
        digest_cases(driver)
    if driver.failures:
        raise SystemExit(f"{len(driver.failures)} of {driver.count} archive cases failed")
    print(f"stream archive inspection passed {driver.count} synthetic cases")


if __name__ == "__main__":
    main()
