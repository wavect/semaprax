"""Drive inspect.spx over release inputs made by the repository's own builder.

This driver makes inputs, carries bytes and compares results with an inventory
it knows independently. It holds no inspection logic for the program to borrow.

    SPX=/path/to/semaprax python3 examples/release-inspector/verify.py [--native]
"""

import hashlib
import importlib.util
import io
import json
import os
import shutil
import struct
import subprocess
import sys
import tarfile
import zipfile
from pathlib import Path
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
SPX = Path(os.environ["SPX"]).resolve()
NATIVE = "--native" in sys.argv[1:]
WINDOWS = "x86_64-pc-windows-msvc"
LINUX = "x86_64-unknown-linux-gnu"

spec = importlib.util.spec_from_file_location(
    "release_manifest", REPO / "scripts/release-manifest.py"
)
builder = importlib.util.module_from_spec(spec)
spec.loader.exec_module(builder)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def make_zip(names):
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as archive:
        for name in names:
            archive.writestr(name, (REPO / "LICENSE").read_bytes())
    return out.getvalue()


def make_tar(label):
    out = io.BytesIO()
    with tarfile.open(fileobj=out, mode="w:gz") as archive:
        archive.add(REPO / "LICENSE", arcname=f"{label}/LICENSE")
    return out.getvalue()


def seal(root, version, commit):
    """SHA256SUMS and the aggregate manifest for the archives in `root`."""
    archives = sorted(p for p in root.iterdir() if p.name.startswith("semaprax-"))
    sums = "".join(f"{sha(p.read_bytes())}  {p.name}\n" for p in archives)
    (root / "SHA256SUMS").write_bytes(sums.encode())
    manifest = builder.build_manifest(
        version,
        f"v{version}",
        commit,
        False,
        (REPO / ".github/workflows/ci.yml").read_text(encoding="utf-8"),
        (REPO / "CHANGELOG.md").read_text(encoding="utf-8"),
        root,
    )
    (root / "release-manifest.json").write_bytes(
        (json.dumps(manifest, indent=2) + "\n").encode()
    )
    return manifest


def make_release(root, version, commit):
    root.mkdir()
    for target, extension in builder.ARCHIVE_TARGETS:
        label = f"semaprax-v{version}-{target}"
        data = make_zip([f"{label}/LICENSE"]) if extension == "zip" else make_tar(label)
        (root / f"{label}.{extension}").write_bytes(data)
    return seal(root, version, commit)


class Inspector:
    def __init__(self, work):
        self.work = work
        self.report = work / "out/report"
        if NATIVE:
            binary = work / "release-inspector"
            subprocess.run(
                [SPX, "build", "inspect.spx", "--target", "native", "-o", binary],
                cwd=work, check=True, timeout=300,
            )
            self.command = [binary]
        else:
            self.command = [SPX, "run", "inspect.spx"]

    def run(self, *args, stdin=b""):
        return subprocess.run(
            [*self.command, "--allow-write", "out", "--", *args],
            cwd=self.work,
            input=stdin,
            capture_output=True,
            timeout=300,
        )

    def accept(self, *args, stdin=b""):
        done = self.run(*args, "out/report", stdin=stdin)
        assert done.returncode == 0, (args, done)
        assert done.stdout == self.report.read_bytes(), args
        return done.stdout.decode()

    def refuse(self, status, message, *args, stdin=b""):
        """A failure prints no report and leaves the previous one in place."""
        previous = self.report.read_bytes()
        done = self.run(*args, "out/report", stdin=stdin)
        assert done.returncode == status, (args, done)
        assert message in done.stderr.decode(), (args, done)
        assert done.stdout == b"", (args, done)
        assert self.report.read_bytes() == previous, args
        assert [p.name for p in self.report.parent.iterdir()] == ["report"], args


def release_args(root, target, form, pin=None):
    """Arguments and archive bytes, pinned to the manifest unless told."""
    manifest = (root / "release-manifest.json").read_bytes()
    name = next(
        a["name"] for a in json.loads(manifest)["artifacts"] if a["platform"] == target
    )
    args = [
        "release",
        "base/release-manifest.json",
        f"{root.name}/release-manifest.json",
        f"{root.name}/SHA256SUMS",
        pin or sha(manifest),
        name,
        form,
    ]
    return args, (root / name).read_bytes()


def releases(spx, work):
    base = make_release(work / "base", "0.9.0", "9" * 40)
    good = work / "good"
    candidate = make_release(good, "0.10.1", "a" * 40)

    for target in (LINUX, WINDOWS):
        args, data = release_args(good, target, "json")
        text = spx.accept(*args, stdin=data)
        assert text == spx.accept(*args, stdin=data), "reports are deterministic"
        report = json.loads(text)
        changed = {
            key: {"from": base[key], "to": candidate[key]}
            for key in ("version", "commit", "changelog_section_digest")
        }
        assert report == {
            "schema": "semaprax.release-inspection.v1",
            **changed,
            "required_checks_changed": False,
            "archive": {
                "name": args[5],
                "integrity": "verified",
                "entry_names_checked": target == WINDOWS,
            },
            "artifacts": [
                {"platform": target, "status": "changed"}
                for target in sorted(t for t, _ in builder.ARCHIVE_TARGETS)
            ],
        }, report
    args, data = release_args(good, LINUX, "human")
    assert "version: 0.9.0 -> 0.10.1\n" in spx.accept(*args, stdin=data)

    wrong, _ = release_args(good, LINUX, "json", pin="0" * 64)
    spx.refuse(3, "trust pin", *wrong, stdin=data)
    flipped = data[:-9] + bytes([data[-9] ^ 1]) + data[-8:]
    spx.refuse(3, "digest differs", *args, stdin=flipped)
    spx.refuse(3, "size differs", *args, stdin=data[:-1])
    unlisted = args[:5] + ["semaprax-other.zip"] + args[6:]
    spx.refuse(3, "does not list", *unlisted, stdin=data)
    absent = args[:3] + ["good/absent"] + args[4:]
    spx.refuse(2, "cannot read", *absent, stdin=data)

    sums = good / "SHA256SUMS"
    kept = sums.read_bytes()
    for bad in (b"", kept + kept, kept.replace(b"  ", b" *"), b"0" * 64 + kept[64:]):
        sums.write_bytes(bad)
        spx.refuse(3, "disagree", *args, stdin=data)
    sums.write_bytes(kept)

    # Pin malformed manifests as deliberately as valid ones. No report may move.
    manifest_path = good / "release-manifest.json"
    original_manifest = manifest_path.read_bytes()
    for key, value in [("version", "01.0.1"), ("commit", "z" * 40), ("changelog_section_digest", "sha256:" + "z" * 64),
                       ("required_checks", "not-an-array"), ("required_checks", []),
                       ("prerelease", "false")]:
        altered = json.loads(original_manifest)
        altered[key] = value
        bad_manifest = (json.dumps(altered, indent=2) + "\n").encode()
        manifest_path.write_bytes(bad_manifest)
        bad_args, _ = release_args(good, LINUX, "json")
        spx.refuse(2, "malformed", *bad_args, stdin=data)
    manifest_path.write_bytes(original_manifest)

    # The publication itself fails: the target is a directory.
    blocked = work / "out/report"
    previous = blocked.read_bytes()
    (work / "out/taken").mkdir()
    done = spx.run(*args, "out/taken", stdin=data)
    assert done.returncode == 1 and done.stdout == b"", done
    assert blocked.read_bytes() == previous
    (work / "out/taken").rmdir()
    assert [p.name for p in (work / "out").iterdir()] == ["report"]


def hostile_archives(spx, work):
    """Archives whose hashes, sums and pin all agree, so only structure is left."""

    def zip_size(data):
        at = data.rindex(b"PK\x01\x02") + 24
        return data[:at] + struct.pack("<I", 0x30000000) + data[at + 4 :]

    def compressed_size(data):
        at = data.rindex(b"PK\x01\x02") + 20
        return data[:at] + struct.pack("<I", 0x7FFFFFFF) + data[at + 4 :]

    plain = make_zip(["a/LICENSE"])
    renamed = plain.replace(b"a/LICENSE", b"b/LICENSE", 1)
    cases = [
        (WINDOWS, make_zip(["a/../../escape"]), "unsafe entry name"),
        (WINDOWS, make_zip(["/absolute"]), "unsafe entry name"),
        (WINDOWS, make_zip(["C:/drive"]), "unsafe entry name"),
        (WINDOWS, zip_size(plain), "excessive expansion"),
        (WINDOWS, compressed_size(plain), "malformed"),
        (WINDOWS, plain + b"x", "malformed"),
        (WINDOWS, renamed, "malformed"),
        (WINDOWS, b"not a zip archive", "malformed"),
        (LINUX, make_tar("a")[:-4] + struct.pack("<I", 0x30000000), "excessive expansion"),
        (LINUX, b"not a gzip archive, but long enough", "malformed"),
    ]
    for number, (target, data, message) in enumerate(cases):
        root = work / f"hostile{number}"
        make_release(root, "0.10.1", "a" * 40)
        args, _ = release_args(root, target, "json")
        (root / args[5]).write_bytes(data)
        seal(root, "0.10.1", "a" * 40)
        args, data = release_args(root, target, "json")
        spx.refuse(3, message, *args, stdin=data)


def dependency_locks(spx, work):
    lock = (REPO / "Cargo.lock").read_text(encoding="utf-8")
    block = 'name = "adler2"\nversion = "2.0.1"\n'
    assert lock.count(block) == 1, "the lock moved on; pick another package"
    (work / "base.lock").write_text(lock, encoding="utf-8")
    (work / "next.lock").write_text(
        lock.replace(block, block.replace("2.0.1", "2.0.99")), encoding="utf-8"
    )
    (work / "missing.lock").write_text(
        lock.replace('name = "memchr"\n', 'name = "memchr-gone"\n'), encoding="utf-8"
    )
    (work / "empty.lock").write_text("version = 4\n", encoding="utf-8")
    (work / "broken.lock").write_text(lock.replace('name = "adler2"', 'name = "adler2', 1), encoding="utf-8")

    same = json.loads(spx.accept("locks", "base.lock", "base.lock", "json"))
    assert same == {"schema": "semaprax.lock-inspection.v1", "changes": []}
    moved = json.loads(spx.accept("locks", "base.lock", "next.lock", "json"))
    assert moved["changes"] == [
        {"package": "adler2 2.0.1", "status": "removed"},
        {"package": "adler2 2.0.99", "status": "added"},
    ]
    spx.refuse(3, "unresolved", "locks", "base.lock", "missing.lock", "json")
    spx.refuse(2, "no packages", "locks", "base.lock", "empty.lock", "json")
    spx.refuse(2, "malformed", "locks", "base.lock", "broken.lock", "json")
    spx.refuse(3, "unresolved", "locks", "missing.lock", "base.lock", "json")
    spx.refuse(2, "usage", "locks", "base.lock", "next.lock", "xml")

    # Declared provenance of a package that both locks hold.
    start = lock.index(block)
    entry = lock[start : lock.index("\n\n", start) + 1]
    source, checksum = entry[len(block) :].splitlines(keepends=True)
    assert source.startswith('source = "registry+https://'), source
    assert checksum.startswith('checksum = "'), checksum
    digest = checksum.split('"')[1]
    assert len(digest) == 64, checksum
    other_digest = ("0" if digest[0] != "0" else "1") + digest[1:]
    other_checksum = f'checksum = "{other_digest}"\n'
    mirror = 'source = "registry+https://user:hidden-token@mirror.invalid/index"\n'
    sparse = 'source = "sparse+https://index.crates.io/"\n'
    git = 'source = "git+https://user:hidden-token@git.invalid/adler2?rev=1#' + "a" * 40 + '"\n'
    other_git = git.replace("a" * 40, "b" * 40)

    def put(name, fields, text=lock):
        """The real lock with only adler2's provenance lines replaced."""
        (work / name).write_text(text.replace(entry, block + fields), encoding="utf-8")

    def compare(before, after, *statuses):
        """Both formats repeat exactly, name the fields and leak no value."""
        machine = spx.accept("locks", before, after, "json")
        assert machine == spx.accept("locks", before, after, "json"), (before, after)
        assert json.loads(machine) == {
            "schema": "semaprax.lock-inspection.v1",
            "changes": [{"package": "adler2 2.0.1", "status": s} for s in statuses],
        }, (before, after, machine)
        human = spx.accept("locks", before, after, "human")
        assert human == spx.accept("locks", before, after, "human"), (before, after)
        assert human == "lock inspection\n" + "".join(
            f"package adler2 2.0.1: {s}\n" for s in statuses
        ), (before, after, human)
        for secret in ("://", "hidden-token", ".invalid", digest, other_digest, "a" * 40, "b" * 40):
            assert secret not in machine + human, (before, after, secret)

    put("checksum.lock", source + other_checksum)
    put("source.lock", mirror + checksum)
    put("both.lock", mirror + other_checksum)
    put("local.lock", "")
    put("git.lock", git)
    put("other-git.lock", other_git)
    compare("base.lock", "base.lock")
    compare("local.lock", "local.lock")
    compare("git.lock", "git.lock")
    compare("base.lock", "checksum.lock", "checksum changed")
    compare("base.lock", "source.lock", "source changed")
    compare("git.lock", "other-git.lock", "source changed")
    # An absent field differs from a present one, in either direction.
    compare("local.lock", "git.lock", "source changed")
    compare("git.lock", "local.lock", "source changed")
    compare("base.lock", "git.lock", "source changed", "checksum changed")
    compare("local.lock", "base.lock", "source changed", "checksum changed")
    compare("base.lock", "local.lock", "source changed", "checksum changed")

    # A provenance change does not hide an added or a removed package.
    second = 'name = "aho-corasick"\nversion = "1.1.5"\n'
    assert lock.count(second) == 1, "the lock moved on; pick another package"
    put("mixed.lock", source + other_checksum, lock.replace(second, second.replace("1.1.5", "1.1.99")))
    mixed = json.loads(spx.accept("locks", "base.lock", "mixed.lock", "json"))["changes"]
    assert sorted(mixed, key=lambda change: change["package"]) == [
        {"package": "adler2 2.0.1", "status": "checksum changed"},
        {"package": "aho-corasick 1.1.5", "status": "removed"},
        {"package": "aho-corasick 1.1.99", "status": "added"},
    ], mixed

    # Every refusal below must preserve this last, nonempty report.
    compare("base.lock", "both.lock", "source changed", "checksum changed")

    def refuse_either_side(status, message):
        spx.refuse(status, message, "locks", "base.lock", "bad.lock", "json")
        spx.refuse(status, message, "locks", "bad.lock", "base.lock", "human")

    for fields in (
        source + source + checksum,
        source + checksum + checksum,
        source + checksum + other_checksum,
        source[:-2] + "\n" + checksum,
        source + checksum[:-2] + "\n",
        'source = ""\n' + checksum,
        source + 'checksum = ""\n',
        "source = 7\n" + checksum,
        source + "checksum = 7\n",
        source[:-1] + " junk\n" + checksum,
        source + checksum[:-1] + " junk\n",
        source + f'checksum = "{digest[:-1]}"\n',
        source + f'checksum = "{digest}0"\n',
        source + 'checksum = "' + "z" * 64 + '"\n',
    ):
        put("bad.lock", fields)
        refuse_either_side(2, "malformed")
    for fields in (source, sparse):
        put("bad.lock", fields)
        refuse_either_side(3, "checksum")
    # One name and version twice, from the same source and from two sources.
    for twin in (entry, block + git):
        put("bad.lock", source + checksum + "\n[[package]]\n" + twin)
        refuse_either_side(3, "ambiguous")


def interrupted_publication(spx, work):
    """Kill only the native writer after a partial staging write."""
    import resource
    import signal

    args = ("locks", "base.lock", "next.lock", "json")
    expected = spx.accept(*args).encode()
    prior = spx.accept("locks", "base.lock", "base.lock", "json").encode()
    limit = 64
    assert len(prior) < limit < len(expected)

    def limit_writer():
        signal.signal(signal.SIGXFSZ, signal.SIG_DFL)
        resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
        resource.setrlimit(resource.RLIMIT_FSIZE, (limit, limit))

    report = spx.report
    abandoned = set()
    for replacing in (True, False):
        if not replacing:
            report.unlink()  # Only our successful retry's destination.
        before = set(report.parent.iterdir())
        done = subprocess.run(
            [*spx.command, "--allow-write", "out", "--", *args, "out/report"],
            cwd=work, input=b"", capture_output=True, timeout=300,
            preexec_fn=limit_writer,
        )
        assert done.returncode == -signal.SIGXFSZ, done
        assert done.stdout == b"", done
        if replacing:
            assert report.read_bytes() == prior
        else:
            assert not os.path.lexists(report)

        # Leave each orphan in place until the private scratch tree is retired.
        staged, = set(report.parent.iterdir()) - before
        assert staged.read_bytes() == expected[:limit]
        abandoned.add(staged)
        assert spx.accept(*args).encode() == expected
        assert set(report.parent.iterdir()) == abandoned | {report}
        for path in abandoned:
            assert path.read_bytes() == expected[:limit]


def main():
    with TemporaryDirectory() as scratch:
        work = Path(scratch)
        (work / "out").mkdir()
        shutil.copyfile(HERE / "inspect.spx", work / "inspect.spx")
        spx = Inspector(work)
        releases(spx, work)
        hostile_archives(spx, work)
        dependency_locks(spx, work)
        if NATIVE and os.name == "posix":
            interrupted_publication(spx, work)
    print(f"release inspector passed on {'native C' if NATIVE else 'the interpreter'}")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run this verifier with Python assertions enabled")
    main()
