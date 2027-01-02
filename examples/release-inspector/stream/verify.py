"""Build the streaming verifier once and compare it with hashlib.

This driver makes inputs, carries bytes and compares results. The program does
all hashing, pin parsing and reporting itself.

    SPX=/path/to/semaprax python3 examples/release-inspector/stream/verify.py --scratch DIR \
        [--archive FILE --sha256 TRUSTED_DIGEST --size TRUSTED_SIZE [--tar-totals ENTRIES:FILE_BYTES]]
        [--release DIR --manifest-sha256 TRUSTED_MANIFEST_DIGEST [--receipt | --archive-receipt ENTRIES:FILE_BYTES]]
    SPX=/path/to/semaprax python3 examples/release-inspector/stream/verify.py --scratch DIR --consumer-only
"""

import argparse
import hashlib
import json
import os
import random
import selectors
import shutil
import subprocess
import sys
import time
from pathlib import Path
from tempfile import TemporaryDirectory, TemporaryFile

HERE = Path(__file__).resolve().parent
OLD_LIMIT = 16 * 1024 * 1024


def sha(data):
    return hashlib.sha256(data).hexdigest()


def package_policy(work, project, spx):
    """Build the same checked subject into a scalar client and a native stream."""
    def call(cwd, *args, refused=None):
        done = subprocess.run([spx, *args], cwd=cwd, capture_output=True, timeout=600)
        if refused:
            assert done.returncode == 1 and refused in done.stderr and not done.stdout, done
        else:
            assert done.returncode == 0, (args, done.stderr[:1200])
        return done.stdout

    def install(root, data):
        vendor = root / "vendor"
        vendor.mkdir()
        subject = vendor / "policy.subject.json"
        subject.write_bytes(data)
        call(root, "lock", ".", "--write")
        call(root, "lock", ".", "--verify")
        return subject

    call(project, "fmt", ".", "--check")
    call(project, "check", ".")
    policy = project / "src/policy.spx"
    # A local provider forbids main. Add the required report anchor only
    # to the isolated package input. It never enters the linked application.
    original = policy.read_text(encoding="utf-8") + '\n@id("release_policy.main")\nfn main() -> i64\n{\n    0\n}\n'
    provider = work / "provider.spx"
    provider.write_text(original, encoding="utf-8")
    data = call(work, "package", "subject", provider, "--version", "0.1.0")
    assert json.loads(data)["payload"]["capabilities"] == []
    client = work / "policy-check"
    shutil.copytree(HERE / "policy-check", client)
    (client / "semaprax.toml.in").rename(client / "semaprax.toml")
    install(client, data)
    call(client, "fmt", ".", "--check")
    call(client, "test", ".")
    assert call(client, "run", ".") == b"42\n"

    # No local copy can satisfy the imports. The native CLI must use the subject.
    policy.unlink()
    manifest = project / "semaprax.toml"
    text = manifest.read_text(encoding="utf-8")
    for old, new in (
        ('"src/policy.spx", ', ""),
        ("[dependencies]\n", '[dependencies]\nrelease.policy = "=0.1.0"\n'),
        ("[targets]\n", '[dependency-sources]\nrelease.policy = "vendor/policy.subject.json"\n\n[targets]\n'),
    ):
        assert text.count(old) == 1, old
        text = text.replace(old, new)
    for table in ('[rust-dependencies]\nsame-file = ["=1.0.6"]',
                  '[test-dependencies]\nother.lib = "=1.0.0"'):
        manifest.write_text(text + "\n" + table + "\n", encoding="utf-8")
        call(project, "check", ".", refused=b"SPX-J100")
    manifest.write_text(text, encoding="utf-8")
    held = install(project, data)
    lock = (project / "semaprax.lock").read_bytes()
    # A valid replacement at the same coordinate must fail explicit lock
    # verification. Ordinary check and build do not implicitly read the lock.
    alternate = work / "alternate.spx"
    alternate.write_text(original.replace("code - 87", "code - 86"), encoding="utf-8")
    replacement = call(work, "package", "subject", alternate, "--version", "0.1.0")
    assert replacement != data
    held.write_bytes(replacement)
    call(project, "lock", ".", "--verify", refused=b"SPX-J123")
    alternate.write_text(original.replace("module release.policy;", "module release.policy;\n\npermit { clock.read }"),
                         encoding="utf-8")
    for flags in ([], ["--minimum-compiler", "0.1.0"]):
        extra = call(work, "package", "subject", alternate, "--version", "0.1.0", *flags)
        assert json.loads(extra)["payload"]["capabilities"] == ["clock.read"]
        held.write_bytes(extra)
        call(project, "check", ".", refused=b"SPX-J123")
    held.write_bytes(data[:len(data) // 2])
    call(project, "lock", ".", "--verify", refused=b"SPX-J123")
    assert (project / "semaprax.lock").read_bytes() == lock
    held.write_bytes(data)
    call(project, "lock", ".", "--verify")
    print("release.policy 0.1.0 passed both locks, scalar boundaries and truncated subject refusal")


def build(work):
    spx = Path(os.environ["SPX"]).resolve()
    project = work / "project"
    shutil.copytree(HERE / "src", project / "src")
    shutil.copyfile(HERE / "semaprax.toml", project / "semaprax.toml")
    package_policy(work, project, spx)
    binary = work / "release-stream-verifier"
    for command in (
        ["check", "."],
        ["test", "."],
        ["build", "--manifest-path", "semaprax.toml", "--target", "native", "--output", binary],
    ):
        subprocess.run([spx, *command], cwd=project, check=True, timeout=600)
    return binary


def consumer_regression(work):
    """Run the second consumer, and pin why the shared modules are no package."""
    spx = Path(os.environ["SPX"]).resolve()
    project = work / "audit-project"
    shared = project / "stream/src"
    shared.mkdir(parents=True)
    shutil.copyfile(HERE.parent / "semaprax.toml", project / "semaprax.toml")
    shutil.copytree(HERE.parent / "audit", project / "audit")
    for name in ("manifest.spx", "policy.spx", "sha256.spx"):
        shutil.copyfile(HERE / "src" / name, shared / name)

    def call(*args, cwd=project):
        return subprocess.run([spx, *args], cwd=cwd, capture_output=True, timeout=600)

    for args in (["fmt", ".", "--check"], ["check", "."], ["test", "."]):
        done = call(*args)
        assert done.returncode == 0, (args, done)
    assert b"project tests passed (18 named cases)" in done.stdout, done
    done = call("run", ".")
    assert done.returncode == 0 and done.stdout == b"3\n", done

    # If either refusal below ends, replace the shared paths with a package.
    done = call("package", "subject", "stream/src/manifest.spx", "--version", "0.1.0")
    assert done.returncode == 1 and done.stdout == b"", done
    assert b"SPX-G172" in done.stderr, done

    # The owned-data API consumer still may not add external subjects.
    manifest = project / "semaprax.toml"
    text = manifest.read_text(encoding="utf-8").replace(
        "[dependencies]\n", '[dependencies]\nrelease.policy = "=0.1.0"\n')
    text += '\n[dependency-sources]\nrelease.policy = "vendor/policy.subject.json"\n'
    manifest.write_text(text, encoding="utf-8")
    done = call("check", ".")
    assert done.returncode == 1 and b"SPX-J100" in done.stderr, done


def run(binary, *args, data=b""):
    return subprocess.run(
        [binary, *args], input=data, capture_output=True, timeout=600
    )


def run_pieces(binary, data, sizes, *, args=(), hold_open=False):
    """Write short chunks with one deadline, including blocked pipe writes."""
    if os.name != "posix":
        raise ValueError("segmented-write regression requires a POSIX pipe")
    timeout = 60 if hold_open else 600
    deadline = time.monotonic() + timeout
    with TemporaryFile(dir=binary.parent) as out, TemporaryFile(dir=binary.parent) as err:
        with subprocess.Popen([binary, *args], stdin=subprocess.PIPE, stdout=out, stderr=err, bufsize=0) as child:
            try:
                os.set_blocking(child.stdin.fileno(), False)
                with selectors.DefaultSelector() as selector:
                    selector.register(child.stdin, selectors.EVENT_WRITE)
                    at = 0
                    for size in sizes:
                        if at == len(data):
                            break
                        end = min(at + size, len(data))
                        while at < end:
                            left = deadline - time.monotonic()
                            if left <= 0 or not selector.select(left):
                                raise subprocess.TimeoutExpired(child.args, timeout)
                            try:
                                written = os.write(child.stdin.fileno(), data[at:end])
                            except BlockingIOError:
                                continue
                            if written <= 0:
                                raise OSError("input pipe made no progress")
                            at += written
                        time.sleep(0.002)
                    assert at == len(data), "the pieces must cover the input"
                if not hold_open:
                    child.stdin.close()
                left = deadline - time.monotonic()
                if left <= 0:
                    raise subprocess.TimeoutExpired(child.args, timeout)
                child.wait(timeout=left)
                if hold_open:
                    assert not child.stdin.closed
            except BaseException:
                child.kill()
                child.wait()
                raise
            out.seek(0)
            err.seek(0)
            stdout, stderr = out.read(65537), err.read(65537)
            if len(stdout) > 65536 or len(stderr) > 65536:
                raise ValueError("program output exceeds the regression bound")
            return subprocess.CompletedProcess(child.args, child.returncode, stdout, stderr)


def report(status, size, digest):
    return {
        "schema": "semaprax.stream-verification.v1",
        "status": status,
        "bytes": size,
        "sha256": digest,
    }


def accepted(done, status, size, digest):
    assert done.returncode == 0 and done.stderr == b"", done
    assert json.loads(done.stdout) == report(status, size, digest), done


def refused(done, status, size, digest):
    assert done.returncode == 3 and done.stdout == b"", done
    assert json.loads(done.stderr) == report(status, size, digest), done


def refused_open(binary, args, declared, *pieces):
    """Keep stdin open through process exit, including when a write stalls."""
    done = run_pieces(
        binary, b"".join(pieces), [len(piece) for piece in pieces],
        args=args, hold_open=True,
    )
    assert done.returncode == 3 and done.stdout == b"", done
    stderr = done.stderr
    assert json.loads(stderr) == {
        "schema": "semaprax.stream-verification.v1",
        "status": "size-exceeded",
        "declared_bytes": declared,
    }, stderr


def regression(binary):
    source = random.Random(3991)
    for size in (0, 1, 64, 4095, 4096, 4097):
        data = source.randbytes(size)
        pin = [sha(data), str(size)]
        accepted(run(binary, *pin, data=data), "verified", size, sha(data))
        refused_open(binary, pin, size, data + b"x")
        if data:
            refused_open(binary, pin, size, data, b"x")

    for size in (0, 1, 3, 55, 56, 63, 64, 65, 119, 120, 4095, 4096, 4097, 70_000):
        data = source.randbytes(size)
        accepted(run(binary, data=data), "measured", size, sha(data))

    data = source.randbytes(200)
    accepted(run_pieces(binary, data, [1] * 200), "measured", 200, sha(data))
    data = source.randbytes(20_000)
    sizes = [source.randrange(1, 300) for _ in range(20_000)]
    accepted(run_pieces(binary, data, sizes), "measured", 20_000, sha(data))

    data = source.randbytes(OLD_LIMIT + 4097)
    digest, size = sha(data), len(data)
    accepted(run(binary, digest, str(size), data=data), "verified", size, digest)
    flipped = data[:-1] + bytes([data[-1] ^ 1])
    refused(run(binary, digest, str(size), data=flipped), "digest-mismatch", size, sha(flipped))
    short = data[:-1]
    refused(run(binary, digest, str(size), data=short), "size-mismatch", size - 1, sha(short))

    for args in (
        [digest], [digest, str(size), "x"], [digest, "{}", "", "x", "y"],[digest.upper(), "1"], [digest[:-1], "1"],
        ["g" * 64, "1"], [digest, ""], [digest, "-1"], [digest, "01"], [digest, "1x"],
        [digest, "1" * 16],
    ):
        done = run(binary, *args)
        assert done.returncode == 2 and done.stdout == b"", (args, done)
        assert done.stderr.startswith(b"usage: "), (args, done)

    if os.name == "posix":
        handle = os.open(HERE, os.O_RDONLY)
        try:
            done = subprocess.run([binary], stdin=handle, capture_output=True, timeout=60)
        finally:
            os.close(handle)
        assert done.returncode == 2 and done.stdout == b"", done


def release_regression(binary):
    """Join a pinned manifest and SHA256SUMS to an archive over the old limit."""
    data = random.Random(3995).randbytes(OLD_LIMIT + 4097)
    name, digest = "semaprax-v1.2.3-test.tar.gz", sha(data)
    other = {"name": "semaprax-v1.2.3-other.zip", "platform": "other", "size": 1, "digest": "sha256:" + sha(b"x")}
    listed = {"name": name, "platform": "test", "size": len(data), "digest": f"sha256:{digest}"}
    document = {
        "schema": "semaprax.release-manifest.v1", "version": "1.2.3", "tag": "v1.2.3",
        "commit": "a" * 40, "prerelease": False, "required_checks": ["test"],
        "changelog_section_digest": "sha256:" + "0" * 64, "artifacts": [other, listed],
    }
    sums = f"{sha(b'x')}  {other['name']}\n{digest}  {name}\n"

    def text(**changes):
        return json.dumps({**document, **changes}, indent=2) + "\n"

    def release(manifest, sums=sums, name=name, pin=None, data=b""):
        return run(binary, pin or sha(manifest.encode()), manifest, sums, name, data=data)

    good = text()
    accepted(release(good, data=data), "release-verified", len(data), digest)
    flipped = data[:-1] + bytes([data[-1] ^ 1])
    refused(release(good, data=flipped), "digest-mismatch", len(data), sha(flipped))
    refused(release(good, data=data[:-1]), "size-mismatch", len(data) - 1, sha(data[:-1]))
    small = [sha(good.encode()), good, sums, other["name"]]
    accepted(run(binary, *small, data=b"x"), "release-verified", 1, sha(b"x"))
    refused_open(binary, small, 1, b"xy")
    refused_open(binary, small, 1, b"x", b"y")

    # Refusals before the stream: no input is supplied and no JSON is printed.
    cases = [
        (3, "trust pin", release(good, pin="0" * 64)),
        (3, "trust pin", release(good[:-1], pin=sha(good.encode()))),
        (3, "does not list", release(good, name="absent.tar.gz")),
    ]
    first, second = sums.splitlines(keepends=True)
    for bad in ("", first, sums + second, sums[:-1], sums.replace("  ", " *"), first + "0" * 64 + second[64:]):
        cases.append((3, "disagree", release(good, sums=bad)))
    for bad in (
        "{}\n", good[:-3], good.replace('"tag"', '"version"'), text(schema="other"),
        good.replace('"size":', '"size": 1, "size":', 1),
        good.replace('"digest":', '"digest": "sha256:' + '0' * 64 + '", "digest":', 1),
        good.replace('"name":', '"name": "duplicate", "name":', 1),
        text(version="1.2"), text(version="01.2.3", tag="v01.2.3"),
        text(tag="v1.2.4"), text(artifacts=[]), text(artifacts={}),
        text(artifacts=[listed, listed]), text(artifacts=[other, other, listed]),
        text(artifacts=[{**listed, "name": ""}]),
        text(artifacts=[{**listed, "name": "line\nname"}]),
        text(artifacts=[listed] * 65),
        text(artifacts=[{**listed, "size": 0}]), text(artifacts=[{**listed, "size": "1"}]),
        text(artifacts=[{**listed, "size": 1.0}]),
        text(artifacts=[{**listed, "digest": digest}]),
        text(artifacts=[{**listed, "digest": "sha256:" + "z" * 64}]),
    ):
        cases.append((2, "malformed", release(bad)))
    for status, message, done in cases:
        assert done.returncode == status and done.stdout == b"", (message, done)
        assert message in done.stderr.decode(), (message, done)

    # The adapter refuses arguments over 65,536 bytes in total.
    done = release(good + " " * 65536)
    assert done.returncode == 2 and done.stdout == b"", done


def receipt_regression(binary):
    """Bind the exact pinned bytes and selected row to a successful stream."""
    data = b"receipt fixture"
    digest = sha(data)
    other = {"name": "other.zip", "platform": "other", "size": 1, "digest": "sha256:" + sha(b"x")}
    selected = {
        "name": "semaprax-v1.2.3-x86_64.tar.gz", "platform": "x86_64-linux",
        "size": len(data), "digest": "sha256:" + digest,
    }
    document = {
        "schema": "semaprax.release-manifest.v1", "version": "1.2.3", "tag": "v1.2.3",
        "commit": "0123456789abcdef" * 2 + "01234567", "prerelease": False,
        "required_checks": ["test"], "changelog_section_digest": "sha256:" + sha(b"changes"),
        "artifacts": [other, selected],
    }

    def arguments(row=selected, **changes):
        manifest = json.dumps({**document, "artifacts": [other, row], **changes}, indent=2, ensure_ascii=False) + "\n"
        sums = f"{sha(b'x')}  other.zip\n{digest}  {row['name']}\n"
        return [sha(manifest.encode()), manifest, sums, row["name"], "receipt"]

    def success(row):
        args = arguments(row)
        expected = {
            "schema": "semaprax.release-receipt.v1", "status": "release-verified",
            "manifest_sha256": args[0], "archive": row["name"], "platform": row["platform"],
            "tag": document["tag"], "version": document["version"], "commit": document["commit"],
            "changelog_section_digest": document["changelog_section_digest"],
            "bytes": len(data), "sha256": digest,
        }
        wire = (json.dumps(expected, separators=(",", ":")) + "\n").encode()
        for done in (run(binary, *args, data=data), run_pieces(binary, data, [1, 3, len(data)], args=args)):
            assert done.returncode == 0 and done.stderr == b"" and done.stdout == wire, done

    success(selected)
    success({**selected, "name": "0" + "A" * 254, "platform": "9" + "B" * 95})

    def preflight(args, status=2, message=b"malformed"):
        done = run_pieces(binary, b"", [], args=args, hold_open=True)
        assert done.returncode == status and done.stdout == b"" and message in done.stderr, done

    args = arguments()
    preflight(["0" * 64, *args[1:]], 3, b"trust pin")
    preflight([*args[:-1], "receipt!"], 2, b"usage")
    preflight(arguments(tag="v1.2.4"))
    duplicate = args[1].replace('"commit":', '"commit": "' + "a" * 40 + '", "commit":')
    preflight([sha(duplicate.encode()), duplicate, *args[2:]])
    preflight([args[0], args[1].rstrip(), *args[2:]], 3, b"trust pin")
    for key, limit in (("name", 255), ("platform", 96)):
        for bad in ("", ".hidden", "-flag", "_a", "a..b", "a/b", "a b", "aé", 'a"b', "a" * (limit + 1)):
            preflight(arguments({**selected, key: bad}))
    for key in ("commit", "changelog_section_digest"):
        missing = json.dumps({k: v for k, v in document.items() if k != key}, indent=2) + "\n"
        preflight([sha(missing.encode()), missing, *args[2:]])
    preflight(arguments({k: v for k, v in selected.items() if k != "platform"}))
    for bad in ("a" * 39, "a" * 41, "A" * 40, "g" * 40):
        preflight(arguments(commit=bad))
    for bad in ("0" * 64, "SHA256:" + "0" * 64, "sha256:" + "A" * 64, "sha256:" + "0" * 63):
        preflight(arguments(changelog_section_digest=bad))
    # A JSON escape can decode to the same legal identifier. Pin the changed bytes.
    for value in (selected["name"], selected["platform"], document["commit"], document["changelog_section_digest"]):
        escaped = args[1].replace('"' + value + '"', f'"\\u{ord(value[0]):04x}{value[1:]}"')
        preflight([sha(escaped.encode()), escaped, *args[2:]])

    for payload, status in ((data[:-1], "size-mismatch"), (data.upper(), "digest-mismatch")):
        refused(run(binary, *args, data=payload), status, len(payload), sha(payload))
    refused_open(binary, args, len(data), data + b"!")


def tar_totals_pair(text):
    """Parse ENTRIES:FILE_BYTES as two canonical decimals. No archive is read."""
    parts = text.split(":")
    if len(parts) != 2 or not all(len(p) <= 9 and p.isascii() and p.isdigit() and str(int(p)) == p for p in parts):
        raise argparse.ArgumentTypeError("expected ENTRIES:FILE_BYTES in canonical decimal")
    entries, file_bytes = map(int, parts)
    if entries > 256 or file_bytes > 536870912:
        raise argparse.ArgumentTypeError("expected totals within the TAR profile")
    return entries, file_bytes


def real_archive(binary, path, digest, size, release=None, *, receipt=False, tar_totals=None):
    """Use the supplied pin. On macOS/Linux measure only the verifier process."""
    args = [binary, *(release or [digest, str(size)])]
    if tar_totals is not None:
        # Member totals come from an independent listing in both modes.
        entries, file_bytes = tar_totals
        assert not receipt
        args.append("archive-receipt" if release else "tar.gz")
    if receipt:
        assert release and release[3] == path.name
        args.append("receipt")
    peak = "unmeasured"
    with path.open("rb") as archive:
        started = time.monotonic()
        if sys.platform in ("darwin", "linux"):
            # Avoid reading or buffering the archive in the parent. Use files
            # for the two small reports so a stalled pipe cannot block wait4.
            with TemporaryFile(dir=binary.parent) as out, TemporaryFile(dir=binary.parent) as err:
                with subprocess.Popen(args, stdin=archive, stdout=out, stderr=err) as child:
                    while True:
                        pid, status, usage = os.wait4(child.pid, os.WNOHANG)
                        if pid:
                            child.returncode = os.waitstatus_to_exitcode(status)
                            break
                        if time.monotonic() - started > 1800:
                            child.kill()
                            raise subprocess.TimeoutExpired(args, 1800)
                        time.sleep(0.005)
                    elapsed = time.monotonic() - started
                    peak = str(usage.ru_maxrss * (1 if sys.platform == "darwin" else 1024))
                    out.seek(0)
                    err.seek(0)
                    done = subprocess.CompletedProcess(args, child.returncode, out.read(4097), err.read(4097))
        else:
            done = subprocess.run(args, stdin=archive, capture_output=True, timeout=1800)
            elapsed = time.monotonic() - started
    status = "release-verified" if release else "verified"
    if receipt or (release and tar_totals is not None):
        doc = json.loads(release[1])
        [entry] = [row for row in doc["artifacts"] if row["name"] == path.name]
        wanted = {
            "schema": "semaprax.release-receipt.v1", "status": status,
            "manifest_sha256": release[0], "archive": path.name, "platform": entry["platform"],
            "tag": doc["tag"], "version": doc["version"], "commit": doc["commit"],
            "changelog_section_digest": doc["changelog_section_digest"],
            "bytes": size, "sha256": digest,
        }
        if tar_totals is not None:
            wanted.update(schema="semaprax.release-archive-receipt.v1", entries=entries, file_bytes=file_bytes)
        wire = (json.dumps(wanted, separators=(",", ":")) + "\n").encode()
        assert done.returncode == 0 and not done.stderr and done.stdout == wire, done
        print(done.stdout.decode().rstrip())
    elif tar_totals is not None:
        wanted = {
            "schema": "semaprax.stream-archive.v1", "status": status, "bytes": size, "sha256": digest,
            "gzip_fault": 0, "tar_fault": 0, "entries": entries, "file_bytes": file_bytes,
        }
        wire = (json.dumps(wanted, separators=(",", ":")) + "\n").encode()
        assert done.returncode == 0 and not done.stderr and done.stdout == wire, done
        print(f"structure {entries} entries, {file_bytes} member file bytes")
    else:
        accepted(done, status, size, digest)
    print(f"{status} {size} bytes in {elapsed:.3f} s, peak RSS bytes {peak}")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--archive", type=Path, action="append")
    parser.add_argument("--sha256", action="append")
    parser.add_argument("--size", type=int, action="append")
    parser.add_argument("--tar-totals", type=tar_totals_pair, action="append", metavar="ENTRIES:FILE_BYTES",
                        help="trusted member totals; inspect each --archive group as tar.gz")
    parser.add_argument("--release", type=Path, help="directory with release-manifest.json and SHA256SUMS")
    parser.add_argument("--archive-receipt", type=tar_totals_pair, action="append", metavar="ENTRIES:FILE_BYTES",
                        help="compare a manifest-backed structure receipt with independent totals")
    parser.add_argument("--receipt", action="store_true", help="compare a full receipt for each --release archive")
    parser.add_argument("--manifest-sha256", help="trusted manifest digest for --release")
    parser.add_argument("--scratch", required=True, type=Path, help="existing external scratch directory")
    parser.add_argument("--consumer-only", action="store_true", help="check only the second consumer, without a native build")
    options = parser.parse_args()
    if options.consumer_only and (options.archive or options.sha256 or options.size or options.release or options.manifest_sha256):
        parser.error("--consumer-only takes no archive or release")
    totals = options.tar_totals
    if totals is not None and (options.consumer_only or options.release or options.manifest_sha256 or options.receipt):
        parser.error("--tar-totals takes no --release, --receipt or --consumer-only")
    if options.archive_receipt is not None:
        if not options.release or options.receipt or options.consumer_only:
            parser.error("--archive-receipt requires --release without --receipt or --consumer-only")
        if len(options.archive_receipt) != len(options.archive or []):
            parser.error("--archive-receipt is given once for every --archive group")
        totals = options.archive_receipt
    if totals is not None and len(totals) != len(options.archive or []):
        parser.error("--tar-totals is given once for every --archive group")
    if options.receipt and not options.release:
        parser.error("--receipt needs --release")
    given = [options.archive, options.sha256, options.size]
    if len({len(v or []) for v in given}) != 1:
        parser.error("--archive, --sha256 and --size go together")
    if bool(options.release) != bool(options.manifest_sha256) or (options.release and not options.archive):
        parser.error("--release needs --manifest-sha256 and at least one --archive group")
    if not options.scratch.is_absolute() or not options.scratch.is_dir():
        parser.error("--scratch must be an existing absolute directory")
    with TemporaryDirectory(dir=options.scratch, prefix="release-stream-") as scratch:
        os.environ["TMPDIR"] = scratch
        consumer_regression(Path(scratch))
        if options.consumer_only:
            print("release audit consumer passed on the interpreter")
            return
        binary = build(Path(scratch))
        regression(binary)
        release_regression(binary)
        receipt_regression(binary)
        if options.archive is not None:
            for index, (archive, digest, size) in enumerate(zip(*given, strict=True)):
                release = None
                if options.release:
                    texts = [(options.release / name).read_bytes().decode() for name in ("release-manifest.json", "SHA256SUMS")]
                    release = [options.manifest_sha256, *texts, archive.name]
                real_archive(binary, archive, digest, size, release, receipt=options.receipt,
                             tar_totals=totals[index] if totals else None)
    print("release stream verifier passed on native C")


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Run this verifier with Python assertions enabled")
    main()
