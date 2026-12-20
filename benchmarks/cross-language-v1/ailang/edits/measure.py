"""Measure source resubmission and digest-bound UTF-8 edits on paired checks."""

import argparse
import importlib.util
import json
import os
from pathlib import Path
import select
import subprocess
import tempfile
import time

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "session_measure", HERE.parent / "sessions" / "measure.py"
)
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)
spec = importlib.util.spec_from_file_location("check_client", HERE / "client.py")
client = importlib.util.module_from_spec(spec)
spec.loader.exec_module(client)
TIMEOUT = 15
LIMIT = 262144


def cases():
    pairs = []
    for name, count in (("tiny", 0), ("longer", 32)):
        spx_pad = "".join(
            f'@id("pad.{i}") fn pad{i}() -> i64 {{ {i} }}\n' for i in range(count)
        )
        ail_pad = "".join(
            f"pure func pad{i}() -> int {{ {i} }}\n" for i in range(count)
        )
        pairs.append(
            (
                name,
                (
                    "module edits;\n"
                    + spx_pad
                    + '@id("app.main") fn main() -> i64 { 1 }\n'
                ).encode(),
                (
                    "module probe\n"
                    + ail_pad
                    + "export pure func main() -> int { 1 }\n"
                ).encode(),
            )
        )
    return pairs


def states(source):
    marker = b"{ 1 }\n"
    m.require(
        source.endswith(marker)
        and source.count(b"func main()") + source.count(b"fn main()") == 1,
        "ambiguous editable marker",
    )
    start = len(source) - len(marker) + 2
    outputs = [source]
    patches = []
    for replacement in (b"true", b"1", b"2"):
        old = outputs[-1]
        end = start + (4 if old[start : start + 4] == b"true" else 1)
        frame = [m.sha(old), start, end, replacement.decode()]
        new = apply(old, frame)
        patches.append(frame)
        outputs.append(new)
    m.require(
        len(set(outputs)) == 3 and outputs[0] == outputs[2], "invalid recovery sequence"
    )
    validate_history(source, outputs, patches)
    return outputs, patches


def validate_history(source, outputs, patches):
    marker = b"{ 1 }\n"
    m.require(source.endswith(marker), "invalid initial state")
    prefix = source[: -len(marker)]
    expected = [prefix + b"{ " + v + b" }\n" for v in (b"1", b"true", b"1", b"2")]
    m.require(outputs == expected and len(patches) == 3, "unexpected edit history")
    for before, after, patch in zip(outputs[:-1], outputs[1:], patches, strict=True):
        m.require(apply(before, patch) == after, "reconstruction drift")


def apply(source, patch):
    m.require(type(patch) is list and len(patch) == 4, "invalid patch")
    digest, start, end, replacement = patch
    m.require(
        digest == m.sha(source)
        and type(start) is int
        and type(end) is int
        and 0 <= start <= end <= len(source)
        and type(replacement) is str,
        "stale or malformed patch",
    )
    try:
        source[:start].decode("utf-8")
        source[end:].decode("utf-8")
        data = source[:start] + replacement.encode("utf-8") + source[end:]
        data.decode("utf-8")
    except UnicodeError as exc:
        raise ValueError("patch splits UTF-8") from exc
    return data


def cold(args, work, env, source=None):
    with (
        tempfile.TemporaryFile(dir=work) as out,
        tempfile.TemporaryFile(dir=work) as err,
    ):
        proc = subprocess.run(
            args,
            cwd=work,
            env=env,
            input=source,
            stdin=subprocess.DEVNULL if source is None else None,
            stdout=out,
            stderr=err,
            timeout=TIMEOUT,
        )
        m.require(
            out.tell() <= LIMIT and err.tell() == 0, "checker output limit or stderr"
        )
        out.seek(0)
        return proc.returncode, out.read()


def ailang_check(tool, work, env, source, success):
    path = Path(work) / "probe.ail"
    path.write_bytes(source)
    rc, raw = cold([tool, "check", "--json", path.name], work, env)
    doc = json.loads(raw.decode("utf-8"), object_pairs_hook=m.ladder.unique)
    m.require(
        type(doc) is dict
        and doc.get("file") == "probe.ail"
        and doc.get("passed") is success
        and type(doc.get("error_count")) is int
        and type(doc.get("errors")) is list
        and doc["error_count"] == len(doc["errors"])
        and rc == int(not success)
        and bool(doc["errors"]) is (not success)
        and all(
            type(row) is dict
            and type(row.get("code")) is str
            and not row["code"].startswith("PAR")
            and type(row.get("message")) is str
            and bool(row["message"])
            and "type error" in row["message"].lower()
            for row in doc["errors"]
        )
        and path.read_bytes() == source,
        "AILANG outcome or source drift",
    )
    path.unlink()
    return raw


def brief_check(tool, work, env, source, success):
    rc, raw = cold([tool, "check", "--brief-json"], work, env, source)
    doc = m.decode(raw)
    m.require(
        type(doc) is list
        and doc
        and type(doc[0]) is int
        and doc[0] == (0 if success else 1)
        and rc == doc[0]
        and (
            success
            or any(
                type(row) is list
                and len(row) >= 2
                and row[0] == "error"
                and type(row[1]) is str
                and row[1].startswith("SPX-T")
                for row in doc[1:]
            )
        ),
        "brief outcome drift",
    )
    return raw


def verify_reply(actual, expected):
    m.require(actual == expected, "edit reply differs from independent brief check")


def stream(tool, work, env, frames, expected):
    m.require(frames and len(frames) == len(expected), "empty or incomplete workload")
    with subprocess.Popen(
        [tool, "check", "--edits-json"],
        cwd=work,
        env=env,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        bufsize=0,
    ) as proc:
        try:
            for frame, reply in zip(frames, expected, strict=True):
                m.require(len(frame) < 8192, "frame pipe limit")
                m.require(proc.stdin.write(frame) == len(frame), "short frame")
                deadline = time.monotonic() + TIMEOUT
                data = bytearray()
                while not data.endswith(b"\n"):
                    remaining = deadline - time.monotonic()
                    m.require(
                        remaining > 0
                        and select.select([proc.stdout], [], [], remaining)[0],
                        "reply timeout",
                    )
                    part = os.read(proc.stdout.fileno(), 65536)
                    m.require(
                        part and len(data) + len(part) <= LIMIT, "reply limit or EOF"
                    )
                    data.extend(part)
                verify_reply(bytes(data), reply)
            proc.stdin.close()
            rc = proc.wait(timeout=TIMEOUT)
            m.require(
                rc == 1 and not proc.stderr.read() and not proc.stdout.read(),
                "stream final status",
            )
        finally:
            if proc.poll() is None:
                proc.kill()
                proc.wait()


def run(compiler, ailang, scratch):
    m.require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = dict(
        compiler=compiler,
        ailang=ailang,
        script=Path(__file__).resolve(),
        client=Path(client.__file__),
        session_driver=Path(m.__file__),
        fixtures=m.LADDER / "measure.py",
    )
    pins = {k: m.ladder.file_sha(v) for k, v in files.items()}
    counter = m.TokenCounter()
    identities = [counter.identity(t) for t in m.PINNED_TOKENIZERS]
    m.require(
        all(t["package_version"] == "0.12.0" for t in identities), "tokenizer version"
    )
    rows = []
    workload = cases()
    m.require([name for name, *_ in workload] == ["tiny", "longer"], "invalid workload")
    for name, spx, ail in workload:
        spx_states, spx_patches = states(spx)
        ail_states, ail_patches = states(ail)
        expected = [True, False, True, True]
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
            spx_replies = [
                brief_check(compiler, root, env, s, ok)
                for s, ok in zip(spx_states, expected, strict=True)
            ]
            ail_replies = [
                ailang_check(ailang, root, env, s, ok)
                for s, ok in zip(ail_states, expected, strict=True)
            ]

            def frames(states_, patches):
                return [m.wire([states_[0].decode()]) + b"\n"] + [
                    m.wire(p) + b"\n" for p in patches
                ]

            spx_edits = frames(spx_states, spx_patches)
            ail_edits = frames(ail_states, ail_patches)
            stream(compiler, root, env, spx_edits, spx_replies)
            # AILANG has no edit endpoint here: reconstruct every source client-side,
            # then submit each reconstructed file to the actual AILANG checker.
            reconstructed = ail_states[0]
            for patch, source in zip(ail_patches, ail_states[1:], strict=True):
                reconstructed = apply(reconstructed, patch)
                m.require(reconstructed == source, "AILANG reconstruction drift")

            def costs(states_, edit_frames, replies):
                selected = {}
                for tokenizer in m.PINNED_TOKENIZERS:
                    mode, requests, total = client.choose(states_, counter, tokenizer)
                    m.require(
                        requests == (states_ if mode == "brief" else edit_frames),
                        "adaptive request drift",
                    )
                    if states_ is spx_states:
                        status, raw = client.execute(compiler, root, mode, requests)
                        m.require(
                            status == 1 and raw == b"".join(replies),
                            "adaptive reply drift",
                        )
                    selected[tokenizer] = dict(mode=mode, request_tokens=total)
                return dict(
                    selected=selected,
                    full=[m.cost(counter, s) for s in states_],
                    edit=[m.cost(counter, f) for f in edit_frames],
                    replies=[m.cost(counter, r) for r in replies],
                    source_sha256=[m.sha(s) for s in states_],
                )

            rows.append(
                dict(
                    case=name,
                    semaprax=costs(spx_states, spx_edits, spx_replies),
                    ailang=costs(ail_states, ail_edits, ail_replies),
                )
            )
    m.require(pins == {k: m.ladder.file_sha(v) for k, v in files.items()}, "tool drift")
    return dict(
        schema="semaprax.check-edits-measure.v1",
        tools=pins,
        tokenizers=identities,
        rows=rows,
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "ailang", "scratch"):
        parser.add_argument("--" + name, required=True, type=Path)
    args = parser.parse_args()
    print(
        json.dumps(
            run(args.compiler, args.ailang, args.scratch), indent=2, sort_keys=True
        )
    )
