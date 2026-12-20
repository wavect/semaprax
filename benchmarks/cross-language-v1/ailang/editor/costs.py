"""Audit exact LSP wire bytes and verify local projections against standalone results."""

import importlib.util
import json
from pathlib import Path
import sys

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location(
    "interactive", HERE.parent / "feedback/measure.py"
)
f = importlib.util.module_from_spec(spec)
spec.loader.exec_module(f)
m = f.m
require = m.require
sys.path.insert(0, str(HERE.parents[3] / "scripts/editor_lsp"))
import projection  # noqa: E402


def charge(counter, packets):
    return dict(
        bytes=sum(map(len, packets)),
        messages=len(packets),
        **{
            token: sum(counter.count(data, token) for data in packets)
            for token in m.PINNED_TOKENIZERS
        },
    )


def bodies(frames, messages):
    result = []
    for frame, expected in zip(frames, messages, strict=True):
        head, body = frame.split(b"\r\n\r\n", 1)
        require(head == f"Content-Length: {len(body)}".encode(), "header drift")
        require(
            json.loads(body, object_pairs_hook=m.ladder.unique) == expected,
            "body drift",
        )
        result.append(body)
    return result


def short_body(body, work):
    # Sensitivity control only. Replace every spelling of the temporary
    # directory in serialized UTF-8. Never rewrite a measured frame.
    for prefix in (work.as_uri(), str(work), str(work).lstrip("/")):
        body = body.replace(
            (prefix + "/").encode(),
            b"file:///"
            if prefix.startswith("file:")
            else b"/"
            if prefix.startswith("/")
            else b"",
        )
    return body


def measure(streams, compiler, scratch):
    counter = m.TokenCounter()
    tokens = [counter.identity(t) for t in m.PINNED_TOKENIZERS]
    prior = json.loads((HERE.parent / "transfer/local.json").read_bytes())
    require(tokens == prior["tokenizers"], "tokenizer drift")
    states, _ = f.history("semaprax")
    env = dict(HOME=str(scratch), TMPDIR=str(scratch), LC_ALL="C", GOMAXPROCS="1")
    full, brief = f.baseline(compiler, scratch, env, states)
    previous = json.loads((HERE.parent / "feedback/local.json").read_bytes())
    for name, replies in [("brief", brief), ("full", full)]:
        require(
            [m.sha(r) for r in replies] == previous["reply_sha256"][name],
            "standalone drift",
        )
    require(
        streams["semaprax"]["received_wire"] == streams["incremental"]["received_wire"],
        "incremental diagnostic drift",
    )
    results = {}
    for lane, stream in streams.items():
        sent = stream["sent_wire"]
        received = stream["received_wire"]
        require(
            len(sent) == (67 if lane in ("ailang", "save_cached") else 36)
            and len(received) == 34,
            "transcript length",
        )
        outgoing = bodies(sent, stream["sent"])
        incoming = bodies(received, stream["received"])
        publications = stream["received"][1:-1]
        before = sent[:2] + received[:1]
        after = sent[-2:] + received[-1:]
        values = dict(
            sent=charge(counter, sent),
            received=charge(counter, received),
            sent_bodies=charge(counter, outgoing),
            received_bodies=charge(counter, incoming),
            total=charge(counter, sent + received),
            short_path_control=charge(
                counter, [short_body(b, scratch) for b in outgoing + incoming]
            ),
            initialize=charge(counter, before),
            shutdown=charge(counter, after),
            diagnostics=charge(counter, received[1:-1]),
            server_stderr_sha256=m.sha(stream["stderr"]),
            server_stderr_bytes=len(stream["stderr"]),
            server=stream["received"][0]["result"]["serverInfo"],
        )
        if lane not in ("ailang", "save_cached"):
            projected = []
            for i, (publication, state) in enumerate(
                zip(publications, states, strict=True)
            ):
                uri = (scratch / "probe.spx").as_uri()
                actual = projection.brief(publication, uri, i + 1, state)
                require(actual == brief[i], "lossy diagnostic projection")
                projected.append(actual)
                rows = m.decode(full[i])["items"][0]["rows"]
                if not i % 2:
                    rows = rows[:-1]
                require(
                    publication
                    == projection.publish(uri, i + 1, state, rows, "utf-16"),
                    "published diagnostics drift",
                )
            values["compact"] = charge(counter, projected)
            values["compact_sha256"] = m.sha(b"".join(projected))
        else:
            for i, publication in enumerate(publications):
                diagnostics = publication["params"]["diagnostics"]
                require(len(diagnostics) == i % 2, "AILANG unexpected diagnostic count")
                if diagnostics:
                    row = diagnostics[0]
                    require(
                        row["source"] == "ailang"
                        and "type error" in row["message"].lower()
                        and f"score{i} " in row["message"]
                        and "int vs bool" in row["message"],
                        "AILANG diagnostic drift",
                    )
        values["first_error_range"] = publications[1]["params"]["diagnostics"][0][
            "range"
        ]
        values["version_count"] = sum("version" in p["params"] for p in publications)
        results[lane] = values
    return dict(tokenizers=tokens, lanes=results)
