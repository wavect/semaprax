"""Regressions for the manifest-backed archive receipt of the streaming verifier.

    python3 examples/release-inspector/stream/archive_receipt_cases.py /absolute/path/to/binary

Each case runs `BINARY MANIFEST_SHA256 MANIFEST_TEXT SUMS_TEXT NAME archive-receipt`.
The program validates the release, hashes, inflates and checks TAR structure
itself. This driver only makes fixtures, carries bytes and compares output.
Preflight cases keep the stdin pipe open and empty, so a refusal that arrives
within the deadline cannot have waited for input. Those cases and the segmented
ones need a POSIX pipe and write their captures beside the binary.
"""

import json
import subprocess
import sys
import zlib
from pathlib import Path
from tempfile import TemporaryDirectory

import archive_cases as fixtures
import verify

MODE = "archive-receipt"
SCHEMA = "semaprax.release-archive-receipt.v1"
OLD_SCHEMA = "semaprax.release-receipt.v1"
NAME = "semaprax-v1.2.3-x86_64.tar.gz"
OTHER = {"name": "other.zip", "platform": "other", "size": 1, "digest": "sha256:" + verify.sha(b"x")}
DOCUMENT = {
    "schema": "semaprax.release-manifest.v1", "version": "1.2.3", "tag": "v1.2.3",
    "commit": "0123456789abcdef" * 2 + "01234567", "prerelease": False,
    "required_checks": ["test"], "changelog_section_digest": "sha256:" + verify.sha(b"changes"),
}


def arguments(blob, mode=MODE, *, name=NAME, **changes):
    """A release whose selected row pins exactly `blob`."""
    digest = verify.sha(blob)
    row = {"name": name, "platform": "x86_64-linux", "size": len(blob), "digest": "sha256:" + digest}
    manifest = json.dumps({**DOCUMENT, "artifacts": [OTHER, row], **changes}, indent=2) + "\n"
    sums = f"{verify.sha(b'x')}  other.zip\n{digest}  {name}\n"
    return [verify.sha(manifest.encode()), manifest, sums, name, *([mode] if mode else [])]


def receipt(args, blob, schema, totals=None):
    fields = {
        "schema": schema, "status": "release-verified", "manifest_sha256": args[0],
        "archive": args[3], "platform": "x86_64-linux", "tag": DOCUMENT["tag"],
        "version": DOCUMENT["version"], "commit": DOCUMENT["commit"],
        "changelog_section_digest": DOCUMENT["changelog_section_digest"],
        "bytes": len(blob), "sha256": verify.sha(blob),
    }
    if totals is not None:
        fields["entries"], fields["file_bytes"] = totals
    return (json.dumps(fields, separators=(",", ":")) + "\n").encode()


class Cases:
    def __init__(self, binary, scratch):
        self.binary = binary
        self.scratch = scratch
        self.count = 0

    def run(self, args, data):
        """A regular file gives full 4096-byte reads and one short final chunk."""
        self.count += 1
        path = self.scratch / "input.tar.gz"
        path.write_bytes(data)
        with path.open("rb") as source:
            return subprocess.run([self.binary, *args], stdin=source, capture_output=True, timeout=300)

    def pieces(self, args, data, sizes):
        self.count += 1
        return verify.run_pieces(self.binary, data, sizes, args=args)

    def preflight(self, args, codes, message):
        """Refused with stdin open and empty: nothing was read and no receipt exists."""
        self.count += 1
        done = verify.run_pieces(self.binary, b"", [], args=args, hold_open=True)
        assert done.returncode in codes and done.stdout == b"", (message, done)
        assert done.stderr and message in done.stderr, (message, done)

    def refused(self, label, args, data, *, status=None, gzip_bad=False, tar_bad=False):
        """Exit 3, empty stdout and one JSON diagnostic that is no receipt."""
        done = self.run(args, data)
        assert done.returncode == 3 and done.stdout == b"", (label, done)
        doc = json.loads(done.stderr)
        assert isinstance(doc, dict) and doc.get("schema") not in (SCHEMA, OLD_SCHEMA), (label, done)
        if status:
            assert doc["status"] == status, (label, done)
            assert doc["bytes"] == len(data) and doc["sha256"] == verify.sha(data), (label, done)
        if gzip_bad:
            assert doc["gzip_fault"] > 0, (label, done)
        if tar_bad:
            assert doc["gzip_fault"] == 0 and doc["tar_fault"] > 0, (label, done)
        if gzip_bad or tar_bad:
            assert doc["entries"] == 0 and doc["file_bytes"] == 0, (label, done)


def success_cases(cases):
    box = fixtures.basic()
    plain = box.bytes()
    blob = fixtures.wrap(fixtures.packed(plain), plain)
    args = arguments(blob)
    wire = receipt(args, blob, SCHEMA, (box.entries, box.total))
    for done in (cases.run(args, blob), cases.pieces(args, blob, [1, 3, 500, len(blob)])):
        assert done.returncode == 0 and done.stderr == b"" and done.stdout == wire, done

    # The second header occupies 3599..4111 of the stored member, across the first chunk.
    split = fixtures.Tar().file(b"first.bin", fixtures.noise(3072)).file(b"second.txt", b"x")
    plain = split.bytes()
    blob = fixtures.wrap(fixtures.stored(plain), plain)
    fixtures.need(len(blob) > fixtures.CHUNK and (split.entries, split.total) == (2, 3073), "split member")
    args = arguments(blob)
    wire = receipt(args, blob, SCHEMA, (2, 3073))
    for done in (cases.run(args, blob), cases.pieces(args, blob, [1] * 64 + [4096, 7, len(blob)])):
        assert done.returncode == 0 and done.stderr == b"" and done.stdout == wire, done
    return blob


def preserved_cases(cases, blob):
    """The earlier release forms keep their bytes, also where the new form refuses."""
    args = arguments(blob, "receipt")
    done = cases.run(args, blob)
    assert done.returncode == 0 and done.stderr == b"" and done.stdout == receipt(args, blob, OLD_SCHEMA), done
    verify.accepted(cases.run(arguments(blob, None), blob), "release-verified", len(blob), verify.sha(blob))

    # The old receipt attests bytes only. Its evidence stays distinct from a structure check.
    evil = fixtures.tar(fixtures.member(b"../evil", b"x"))
    unsafe = fixtures.wrap(fixtures.packed(evil), evil)
    args = arguments(unsafe, "receipt")
    done = cases.run(args, unsafe)
    assert done.returncode == 0 and done.stderr == b"" and done.stdout == receipt(args, unsafe, OLD_SCHEMA), done
    cases.refused("unsafe member with a matching pin", arguments(unsafe), unsafe, tar_bad=True)


def preflight_cases(cases, blob):
    args = arguments(blob)
    cases.preflight(["0" * 64, *args[1:]], {3}, b"trust pin")
    cases.preflight([args[0], args[1].rstrip(), *args[2:]], {3}, b"trust pin")
    cases.preflight([*args[:2], args[2].replace("  " + NAME, "  x" + NAME), *args[3:]], {3}, b"disagree")
    cases.preflight([*args[:3], "absent.tar.gz", MODE], {3}, b"does not list")
    cases.preflight(arguments(blob, tag="v1.2.4"), {2}, b"malformed")
    cases.preflight(arguments(blob, commit="A" * 40), {2}, b"malformed")
    cases.preflight(arguments(blob, changelog_section_digest="0" * 64), {2}, b"malformed")
    cases.preflight(arguments(blob, name="a..b.tar.gz"), {2}, b"malformed")
    for mode in ("archive-receipt!", "archive-receip", "Archive-receipt", "tar.gz"):
        cases.preflight(arguments(blob, mode), {2}, b"usage")
    cases.preflight([*args, "extra"], {2}, b"usage")
    # A listed and otherwise valid name without the suffix is refused unread.
    for name in ("semaprax-v1.2.3-x86_64.zip", "semaprax-v1.2.3-x86_64.tar", "semaprax-v1.2.3-x86_64.tgz",
                 "semaprax-v1.2.3-x86_64.tar.gz.sig", "semaprax-v1.2.3-x86_64-tar.gz", "tar.gz"):
        cases.preflight(arguments(blob, name=name), {2}, b"malformed")


def integrity_cases(cases, blob):
    args = arguments(blob)
    cases.refused("short input", args, blob[:-1], status="size-mismatch", gzip_bad=True)
    cases.refused("empty input", args, b"", status="size-mismatch", gzip_bad=True)
    # GZIP does not protect the timestamp, so only the manifest digest notices.
    cases.refused("digest mismatch", args, fixtures.flip(blob, 4, 0xFF), status="digest-mismatch")
    for pieces in ((blob + b"!",), (blob, b"!")):
        cases.count += 1
        verify.refused_open(cases.binary, args, len(blob), *pieces)


def structure_cases(cases):
    """The manifest pins these exact bytes, so only the structure check can refuse."""
    good = fixtures.member(b"a", b"hello")
    plains = {
        "symbolic link": fixtures.tar(good, fixtures.header(b"b", 0, b"2", link=b"a")),
        "pax header": fixtures.tar(fixtures.member(b"PaxHeaders/a", b"13 path=evil\n", b"x"), good),
        "duplicate": fixtures.tar(good, good),
        "absolute path": fixtures.tar(fixtures.member(b"/abs", b"x")),
        "no end blocks": good,
        "257 members": fixtures.crowd(241).bytes(),
    }
    for turn, (label, plain) in enumerate(plains.items()):
        encode = (fixtures.packed, fixtures.stored)[turn % 2]
        blob = fixtures.wrap(encode(plain), plain)
        cases.refused(label, arguments(blob), blob, tar_bad=True)

    box = fixtures.medium()
    plain = box.bytes()
    raw = fixtures.packed(plain)
    crc = zlib.crc32(plain)
    members = {
        "content CRC": fixtures.wrap(raw, plain, crc=crc ^ 1),
        "declared size": fixtures.wrap(raw, plain, size=len(plain) + 1),
        "trailing byte": fixtures.wrap(raw, plain) + b"x",
        "cut member": fixtures.wrap(raw, plain)[:-9],
        "plain TAR bytes": plain[:8192],
    }
    for label, blob in members.items():
        cases.refused("GZIP " + label, arguments(blob), blob, gzip_bad=True)


def main():
    if len(sys.argv) != 2 or not Path(sys.argv[1]).is_absolute() or not Path(sys.argv[1]).is_file():
        raise SystemExit("usage: python3 archive_receipt_cases.py ABSOLUTE_BINARY")
    with TemporaryDirectory(prefix="archive-receipt-cases-") as scratch:
        cases = Cases(Path(sys.argv[1]), Path(scratch))
        blob = success_cases(cases)
        preserved_cases(cases, blob)
        preflight_cases(cases, blob)
        integrity_cases(cases, blob)
        structure_cases(cases)
    print(f"release archive receipt passed {cases.count} cases")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run these cases with Python assertions enabled")
    main()
