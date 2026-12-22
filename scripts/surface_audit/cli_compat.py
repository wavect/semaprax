"""Check the identity and live diagnostic behavior of one trusted local CLI."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import resource
import stat
import subprocess
import sys
import tempfile

MAX_WIRE = 1 << 16
MAX_REPORT = 1 << 18
GOOD = 'module demo;\n@id("app.main") fn main() -> i64 { 0 }\n'
BAD = "module ?"
REVISION = "sha256:3f2b3b9e0363bdd0f4e5cc41931cf6578e116571aee0addc072e92a54afcdd28"
ERROR = dict(
    code="SPX-P105",
    severity="error",
    message="expected module name",
    path="probe.spx",
    location=dict(line=1, column=8, start=7, end=8),
    help=None,
)
USAGE = (
    "--batch-json",
    "--verdict-json",
    "--brief-json",
    "--triage-json",
    "--session-json [--verdict-json|--triage-json|--editor-json]",
)


def require(ok, code):
    if not ok:
        raise ValueError(code)


def digest(data):
    return "sha256:" + hashlib.sha256(data).hexdigest()


def regular(path):
    require(path.is_absolute() and stat.S_ISREG(path.lstat().st_mode), "invalid_file")


def file_digest(path):
    regular(path)
    with path.open("rb") as stream:
        return "sha256:" + hashlib.file_digest(stream, "sha256").hexdigest()


def read_receipt(path):
    regular(path)
    with path.open("rb") as stream:
        data = stream.read(MAX_REPORT + 1)
    require(0 < len(data) <= MAX_REPORT, "receipt_limit")
    return data


def encode(value):
    return (
        json.dumps(
            value, ensure_ascii=False, separators=(",", ":"), allow_nan=False
        ).encode()
        + b"\n"
    )


def invoke(compiler, args, stdin, work):
    def limit_file():
        # Leave one sentinel byte so a truncated oversized reply cannot pass.
        resource.setrlimit(resource.RLIMIT_FSIZE, (MAX_WIRE + 1, MAX_WIRE + 1))

    with (
        tempfile.TemporaryFile(dir=work) as out,
        tempfile.TemporaryFile(dir=work) as err,
    ):
        proc = subprocess.run(
            [compiler, *args],
            input=stdin,
            stdout=out,
            stderr=err,
            cwd=work,
            timeout=30,
            preexec_fn=limit_file,
            env={"HOME": str(work), "TMPDIR": str(work), "LC_ALL": "C"},
        )
        result = []
        for f in (out, err):
            f.seek(0)
            data = f.read(MAX_WIRE + 1)
            require(len(data) <= MAX_WIRE, "wire_limit")
            result.append(data)
        return proc.returncode, *result


def identify(human, machine, expected):
    match = re.fullmatch(
        rb"semaprax ([0-9.]+) \((commit unknown|[a-f0-9]{40})\)\n", human
    )
    require(match and match[1].decode() == expected, "version_drift")
    commit = None if match[2] == b"commit unknown" else match[2].decode()
    # Check the complete v1 machine envelope, including duplicate or extra fields.
    require(
        machine
        == encode(
            dict(
                schema="semaprax.version.v1",
                version=expected,
                commit=commit,
                maturity="beta",
                rust_min="1.88",
            )
        ),
        "identity_drift",
    )
    return commit


def check_help(wire):
    require(wire.startswith(b"Usage:\n") and wire.endswith(b"\n"), "help_format")
    rows = wire.split(b"\n")[1:-1]
    require(
        all(re.fullmatch(rb"  semaprax check [ -~]+", row) for row in rows),
        "help_format",
    )
    for mode in USAGE:
        require(rows.count(b"  semaprax check " + mode.encode()) == 1, "help_drift")


def cases():
    sources = [BAD, BAD, GOOD]
    request = encode(sources)[:-1]
    batch = []
    verdict = []
    for i, source in enumerate(sources):
        status = int(source == BAD)
        rows = (
            [ERROR]
            if status
            else [dict(status="verified", path="probe.spx", revision=REVISION)]
        )
        batch.append(
            dict(index=i, source=digest(source.encode()), rows=rows, exit=status)
        )
        verdict.append([1, ERROR] if status else [0])
    yield (
        "batch",
        ["--batch-json"],
        request,
        1,
        encode(dict(schema="semaprax.check-batch.v1", items=batch)),
        b"",
    )
    yield (
        "verdict",
        ["--verdict-json"],
        request,
        1,
        encode(
            dict(
                schema="semaprax.check-verdict.v1",
                request=digest(request),
                items=verdict,
            )
        ),
        b"",
    )
    yield (
        "brief-error",
        ["--brief-json"],
        BAD.encode(),
        1,
        encode([1, ["error", "SPX-P105", [7, 8], "expected module name"]]),
        b"",
    )
    yield "brief-ok", ["--brief-json"], GOOD.encode(), 0, b"[0]\n", b""

    def triage(frame, runs):
        return encode(
            dict(schema="semaprax.check-triage.v1", request=digest(frame), runs=runs)
        )

    clean = encode([GOOD])[:-1]
    mixed = triage(request, [[2, 1, 0, "SPX-P105", [7, 8]], [1]])
    yield "triage", ["--triage-json"], request, 1, mixed, b""
    yield "triage-ok", ["--triage-json"], clean, 0, triage(clean, [[1]]), b""
    # Change insignificant JSON whitespace to check exact request association.
    frame = b" " + request
    yield (
        "session",
        ["--session-json", "--triage-json"],
        frame + b"\n" + clean + b"\n",
        1,
        (triage(frame, [[2, 1, 0, "SPX-P105", [7, 8]], [1]]) + triage(clean, [[1]])),
        b"",
    )
    yield (
        "refusal",
        ["--triage-json"],
        b"[]",
        2,
        b"",
        b"check --triage-json expects only a bounded array of 1..32 source strings on stdin\nhint: run `semaprax check --help` for usage\n",
    )


def probe(compiler, scratch, expected_version, expected_sha256=None):
    require(
        re.fullmatch(
            r"(?:0|[1-9][0-9]{0,8})(?:\.(?:0|[1-9][0-9]{0,8})){2}", expected_version
        ),
        "invalid_version",
    )
    require(scratch.is_absolute() and scratch.is_dir(), "invalid_scratch")
    binary = file_digest(compiler)
    require(expected_sha256 is None or expected_sha256 == binary, "binary_drift")
    driver = Path(__file__).resolve()
    script = file_digest(driver)
    observations = []
    with tempfile.TemporaryDirectory(dir=scratch) as root:

        def observe(label, args, stdin=b"", status=0, stderr=b""):
            code, out, err = invoke(compiler, args, stdin, root)
            require(code == status and err == stderr, label + "_status")
            observations.append(
                dict(
                    probe=label,
                    argv=args,
                    status=code,
                    stdin=digest(stdin),
                    stdout=digest(out),
                    stderr=digest(err),
                    bytes=len(out),
                )
            )
            return out

        human = observe("version", ["--version"])
        machine = observe("machine", ["version", "--json"])
        commit = identify(human, machine, expected_version)
        check_help(observe("help", ["help", "check"]))
        for label, flags, stdin, status, expected, stderr in cases():
            output = observe(label, ["check", *flags], stdin, status, stderr)
            require(output == expected, label + "_wire")
    require(
        file_digest(compiler) == binary and file_digest(driver) == script,
        "tool_changed",
    )
    result = encode(
        dict(
            schema="semaprax.cli-compat.v1",
            authority="none",
            version=expected_version,
            commit=commit,
            compiler=binary,
            driver=script,
            observations=digest(encode(observations)),
            probes=observations,
        )
    )
    require(len(result) <= MAX_REPORT, "report_limit")
    return result


def compact(full):
    data = json.loads(full)
    return encode(
        dict(
            schema="semaprax.cli-compat-summary.v1",
            authority="none",
            version=data["version"],
            compiler=data["compiler"],
            probes=len(data["probes"]),
            observations=data["observations"],
            receipt=digest(full),
        )
    )


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--scratch", type=Path, required=True)
    parser.add_argument("--expect-version", required=True)
    parser.add_argument("--expect-sha256")
    parser.add_argument("--verify", type=Path)
    parser.add_argument("--full", action="store_true")
    parser.add_argument("--max-bytes", type=int, default=MAX_REPORT)
    args = parser.parse_args(argv)
    try:
        require(0 < args.max_bytes <= MAX_REPORT, "invalid_budget")
        prior = read_receipt(args.verify) if args.verify else None
        result = probe(
            args.compiler, args.scratch, args.expect_version, args.expect_sha256
        )
        if prior is not None:
            require(result == prior == read_receipt(args.verify), "receipt_drift")
        data = result if args.full else compact(result)
        require(len(data) <= args.max_bytes, "output_limit")
        sys.stdout.buffer.write(data)
        return 0
    except (ValueError, OSError, subprocess.SubprocessError) as error:
        reason = (
            "probe_timeout"
            if isinstance(error, subprocess.TimeoutExpired)
            else (str(error) if isinstance(error, ValueError) else "probe_io")
        )
        print("CLI compatibility refused: " + reason, file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
