"""Price source plus reply for all common successes in the width/depth ladder."""

import argparse
import importlib.util
import json
from pathlib import Path
import re
import tempfile

HERE = Path(__file__).resolve().parent
spec = importlib.util.spec_from_file_location("session_bench", HERE / "measure.py")
m = importlib.util.module_from_spec(spec)
spec.loader.exec_module(m)

GUIDE = b"Compact source is a checked view of the original file. Preserve identifiers, strings, comments and semantics; use the original source for edits.\n"


def ailang_view(source, shape, size):
    # This small corpus has no comments, numbers, unary operators or strings.
    # Fail on any new token instead of silently consuming unknown syntax.
    m.require(
        source == m.ladder.sources(shape, size)["ailang"], "outside generated corpus"
    )
    token = re.compile(rb"[A-Za-z_][A-Za-z_0-9]*|->|&&|[:(),{}<]")

    def tokens(data):
        pieces = token.findall(data)
        m.require(
            b"".join(pieces) == data.replace(b" ", b"").replace(b"\n", b""),
            "unknown fixture syntax",
        )
        return pieces

    before = tokens(source)
    parts = []
    previous_word = False
    for part in before:
        word = part[:1].isalpha()
        if word and previous_word:
            parts.append(b" ")
        parts.append(part)
        previous_word = word
    view = b"".join(parts)
    m.require(before == tokens(view), "token drift")
    return view


def verify_pair(raw, original, view):
    doc = m.decode(raw)
    m.require(
        doc["schema"] == "semaprax.check-batch.v1" and len(doc["items"]) == 2,
        "pair envelope",
    )
    revisions = []
    for i, src in enumerate([original, view]):
        item = doc["items"][i]
        m.require(
            type(item["index"]) is int
            and item["index"] == i
            and item["source"] == m.sha(src)
            and type(item["exit"]) is int
            and item["exit"] == 0
            and len(item["rows"]) == 1,
            "source or outcome",
        )
        footer = item["rows"][0]
        m.require(
            footer.get("status") == "verified"
            and footer.get("path") == "probe.spx"
            and re.fullmatch(r"sha256:[0-9a-f]{64}", footer.get("revision", "")),
            "invalid revision",
        )
        revisions.append(footer["revision"])
    m.require(revisions[0] == revisions[1], "semantic revision changed")
    return revisions[0]


def executable(ail, compact=False):
    # Both programs convert the Boolean result of the same (1, 2) call to
    # an integer. The original paired check-only AILANG file stays intact.
    entry = (
        b"export pure func main()->int{if compare(1,2)then 1 else 0}"
        if compact
        else b"export pure func main() -> int { if compare(1,2) then 1 else 0 }"
    )
    return ail + (b"" if compact else b"\n") + entry + (b"" if compact else b"\n")


def execution(compiler, ailang, work, env, ail, spx, expected):
    a = work / "probe.ail"
    s = work / "probe.spx"
    a.write_bytes(ail)
    s.write_bytes(spx)
    rc, checked, _ = m.cold([ailang, "check", "--json", a.name], work, env)
    m.ladder.classify("ailang", rc, checked, b"", ail)
    answers = []
    for args in [[ailang, "run", "--entry", "main", a.name], [compiler, "run", s.name]]:
        rc, actual, _ = m.cold(args, work, env)
        m.require(rc == 0 and actual == expected, "incorrect executable result")
        answers.append(actual)
    m.require(
        answers[0] == answers[1] and a.read_bytes() == ail and s.read_bytes() == spx,
        "execution drift",
    )
    a.unlink()
    s.unlink()
    return checked, answers[0]


def run(compiler, ailang, scratch, long_chains=False):
    m.require(scratch.is_absolute() and scratch.is_dir(), "absolute scratch required")
    files = dict(
        compiler=compiler,
        ailang=ailang,
        script=Path(__file__).resolve(),
        driver=Path(m.__file__),
        fixtures=m.LADDER / "measure.py",
        reference=m.LADDER / "local.json",
    )
    pins = {k: m.ladder.file_sha(v) for k, v in files.items()}
    reference = json.loads(
        files["reference"].read_bytes(), object_pairs_hook=m.ladder.unique
    )
    m.require(
        reference["tools"]["ailang"] == pins["ailang"]
        and reference["tools"]["script"] == pins["fixtures"],
        "reference drift",
    )
    counter = m.TokenCounter()
    identities = [counter.identity(t) for t in m.PINNED_TOKENIZERS]
    m.require(
        all(t["package_version"] == "0.12.0" for t in identities), "tokenizer version"
    )

    def pair(src, reply):
        return dict(source=m.cost(counter, src), reply=m.cost(counter, reply))

    rows = []
    for ref in reference["rows"]:
        if ref["checks"]["compiler"]["outcome"] != "accepted" and not long_chains:
            continue
        shape, size = ref["shape"], ref["n"]
        sources = m.ladder.sources(shape, size)
        original, ail = sources["compiler"], sources["ailang"]
        with tempfile.TemporaryDirectory(dir=scratch) as root:
            env = {"HOME": root, "TMPDIR": root, "LC_ALL": "C", "GOMAXPROCS": "1"}
            path = Path(root) / "probe.ail"
            path.write_bytes(ail)
            rc, answer, _ = m.cold([ailang, "check", "--json", path.name], root, env)
            m.ladder.classify("ailang", rc, answer, b"", ail)
            m.require(
                ail == path.read_bytes()
                and m.sha(answer) == ref["checks"]["ailang"]["response"],
                "AILANG drift",
            )
            small = ailang_view(ail, shape, size)
            path.write_bytes(small)
            rc, again, _ = m.cold([ailang, "check", "--json", path.name], root, env)
            m.ladder.classify("ailang", rc, again, b"", small)
            m.require(
                again == answer and path.read_bytes() == small, "AILANG compact drift"
            )
            path.unlink()
            rc, view, duration = m.cold(
                [compiler, "editor-buffer", "compact-source-text", "262144"],
                root,
                env,
                original,
            )
            m.require(rc == 0 and view, "compaction refusal")
            rc, full, _ = m.cold(
                [compiler, "check", "--batch-json"],
                root,
                env,
                m.wire([original.decode(), view.decode()]),
            )
            m.require(rc == 0, "verification failed")
            revision = verify_pair(full, original, view)
            item = m.decode(full)["items"][0]
            m.check_reference(item, ref, long_chains)
            if long_chains and ref["checks"]["compiler"]["outcome"] == "SPX-P207":
                m.current_standalone(compiler, root, env, original, item)
            for src in [original, view]:
                rc, reply, _ = m.cold(
                    [compiler, "check", "--brief-json"], root, env, src
                )
                m.require(rc == 0 and reply == b"[0]\n", "clean reply required")
            with_main = executable(ail)
            with_main_small = executable(small, True)
            m.require(
                re.sub(rb"\s+", b"", with_main)
                == re.sub(rb"\s+", b"", with_main_small),
                "entry drift",
            )
            run_answer, result = execution(
                compiler, ailang, Path(root), env, with_main, original, b"1\n"
            )
            run_small, result_small = execution(
                compiler, ailang, Path(root), env, with_main_small, view, b"1\n"
            )
            m.require(
                run_small == run_answer and result == result_small,
                "executable reply drift",
            )
            inverted = None
            if size == 4:
                wrong_ail = (
                    with_main.replace(b"compare(1,2)", b"compare(2,1)")
                    if shape == "width"
                    else with_main.replace(b"true", b"false", 1)
                )
                wrong_spx = (
                    original.replace(b"test(1,2)", b"test(2,1)")
                    if shape == "width"
                    else original.replace(b"true", b"false", 1)
                )
                _, inverse = execution(
                    compiler, ailang, Path(root), env, wrong_ail, wrong_spx, b"0\n"
                )
                inverted = dict(
                    ailang=m.sha(wrong_ail),
                    semaprax=m.sha(wrong_spx),
                    result=inverse.decode().strip(),
                )
            rows.append(
                dict(
                    case=shape + str(size),
                    revision=revision,
                    preprocessing_ns=duration,
                    executable_ailang=pair(with_main, run_answer),
                    executable_ailang_compact=pair(with_main_small, run_small),
                    run_reply=m.cost(counter, result),
                    result=result.decode().strip(),
                    inverted_control=inverted,
                    ailang=pair(ail, answer),
                    ailang_compact=pair(small, again),
                    original=pair(original, reply),
                    compact=pair(view, reply),
                )
            )
    m.require(
        [r["case"] for r in rows]
        == [
            s + str(n)
            for s in ("width", "depth")
            for n in m.ladder.SIZES
            if long_chains or s == "width" or n < 128
        ],
        "common set drift",
    )
    m.require(pins == {k: m.ladder.file_sha(v) for k, v in files.items()}, "tool drift")
    return dict(
        **({"mode": "long-chains"} if long_chains else {}),
        schema="semaprax.source-exchange.v1",
        rows=rows,
        tools=pins,
        tokenizers=identities,
        guide=m.cost(counter, GUIDE),
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ["compiler", "ailang", "scratch"]:
        parser.add_argument("--" + name, required=True, type=Path)
    parser.add_argument("--long-chains", action="store_true")
    args = parser.parse_args()
    print(
        json.dumps(
            run(args.compiler, args.ailang, args.scratch, args.long_chains),
            sort_keys=True,
            indent=2,
        )
    )
