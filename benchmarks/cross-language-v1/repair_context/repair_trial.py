"""One preregistered local, multiple-choice repair experiment. No free-form execution."""

import argparse
import hashlib
import http.client
import json
from pathlib import Path
import random
import sys
import tempfile

ROOT = Path(__file__).resolve().parent
sys.path.insert(0, str(ROOT))
import example_help as help_api  # noqa: E402
from common import TokenCounter, run  # noqa: E402

MODEL = "qwen2.5:0.5b"
MODEL_DIGEST = "a8b0c51577010a279d933d14c2a8ab4b268079d44c5c8830c0a93900f1827c67"
ARMS = ["short", "topic", "example"]
SEED = 1007


def require(ok, reason):
    if not ok:
        raise ValueError(reason)


def api(path, body=None):
    # Fixed local endpoint, no redirects, model pulls, tools, or credentials.
    conn = http.client.HTTPConnection("127.0.0.1", 11434, timeout=60)
    try:
        conn.request(
            "GET" if body is None else "POST",
            "/api/" + path,
            None if body is None else json.dumps(body),
            {"Content-Type": "application/json"},
        )
        response = conn.getresponse()
        require(response.status == 200, "local model unavailable")
        return json.loads(response.read(65536))
    finally:
        conn.close()


def sha(data):
    return hashlib.sha256(data).hexdigest()


def cases():
    # The protected driver and the answer key stay outside the model's editable slot.
    header = 'module trial.casefile;\n@id("trial.main") fn main() -> i64 {\n'
    yield (
        "stride",
        "SPX-T208",
        "operand_types=usize,i64",
        header + "let cursor = 4usize; let finish = SLOT;\nif finish == 7usize { 0 } else { 1 }\n}",
        ["cursor + 3", "cursor + 3usize", "cursor + 1usize", "cursor + 4usize"],
        b"",
    )
    yield (
        "counter",
        "SPX-U101",
        "binding=immutable-let",
        header + "SLOT\nwhile score < 10 { score = score + 2; 0 }\nscore - 10\n}",
        ["let score = 2;", "let mut score = 2;", "let mut score = 11;", "let score = 10;"],
        b"",
    )
    yield (
        "loan",
        "SPX-H006",
        "ownership=borrow-str-then-owning-read",
        'module trial.loan;\n@id("trial.take") fn take(s: borrow str, n: i64) -> i64 {\n'
        "let raw = str_as_bytes(s); if byte_len(raw) == 5usize { n } else { -1 } }\n"
        '@id("trial.main") fn main() -> i64 { let word = string_concat("ki", "te!");\nSLOT\nanswer - 5 }',
        [
            "let answer = take(string_as_str(word), string_len(word));",
            "let n = string_len(word); let answer = take(string_as_str(word), n);",
            "let answer = take(string_as_str(word), 4);",
            "let answer = take(word, 5);",
        ],
        b"",
    )
    yield (
        "write",
        "SPX-T263",
        "operand_types=string",
        'module trial.write;\npermit { process.stdout.write }\n@id("trial.main") fn main() -> i64 '
        'uses { process.stdout.write } { let label = "pearl"; let n = stdout_write(SLOT); '
        "if n == 5usize { 0 } else { 1 } }",
        [
            "str_as_bytes(label)",
            "str_as_bytes(string_as_str(label))",
            "label",
            "string_as_str(label)",
        ],
        b"pearl",
    )
    yield (
        "contract",
        "semaprax.status.v1/semaprax.contract.v1/1",
        "law=requires",
        'module trial.law;\n@id("trial.sub") fn sub(n: i64) -> i64 requires n >= 6 { n - 6 }\n'
        '@id("trial.main") fn main() -> i64 { sub(SLOT) }',
        ["4", "6", "5", "7"],
        b"",
    )


def prepare(exe, work):
    catalog = ROOT / "examples.json"
    qualified = help_api.qualify(argparse.Namespace(semaprax=exe, catalog=catalog, timeout=30))
    require(all(x["status"] == "qualified" for x in qualified["entries"]), "catalog drift")
    qual = work / "qualification.json"
    qual.write_bytes(help_api.dumps(qualified))
    counter = TokenCounter()
    rng = random.Random(SEED)
    prepared = []
    for key, code, fact, template, patches, stdout in cases():
        src = work / (key + ".spx")

        def candidate(index):
            return template.replace("SLOT", patches[index]) + "\n"

        stage = "check" if code.startswith("SPX-") else "run"
        observations = []
        for i in range(len(patches)):
            src.write_text(candidate(i))
            status, diagnostic = help_api.observe([str(exe)], src, stage, 30)
            passed = False
            if not status:
                done = run([str(exe), "run", str(src)], work, timeout=30)
                passed = done.status == 0 and done.stdout == stdout + b"0\n"
            observations.append(
                dict(accepted=passed, repeated=(diagnostic or {}).get("code") == code)
            )
        require(
            [i for i, v in enumerate(observations) if v["accepted"]] == [1],
            f"{key} nonunique oracle: {observations}",
        )
        src.write_text(candidate(0))
        opts = help_api.parser().parse_args(
            [
                "select",
                "--semaprax",
                str(exe),
                "--source",
                str(src),
                "--stage",
                stage,
                "--qualification",
                str(qual),
                "--fact",
                fact,
            ]
        )
        result = help_api.select(opts, counter=counter)
        require(
            result.get("outcome") == "example" and result["diagnostic"]["code"] == code,
            f"{key} wrong profile or code: {result.get('outcome')}",
        )
        opts.target = "incompatible"
        negative = help_api.select(opts, counter=counter)
        require(
            negative["outcome"] == "no_compatible_example" and "example" not in negative,
            "incompatible suggestion",
        )
        opts.target = "interpreter"
        opts.budget = 1
        require(
            help_api.select(opts, counter=counter).get("example_omitted") == "over_budget",
            "omission control",
        )
        route = (
            ["help", "diagnostic", code]
            if stage == "check"
            else ["help", "language", "author:contract-owners"]
        )
        topic = run([str(exe), *route], work, timeout=30)
        require(topic.status == 0 and topic.stdout, "topic route")
        order = list(range(4))
        rng.shuffle(order)
        diagnostic = dict(result["diagnostic"])
        if diagnostic.get("path"):
            diagnostic["path"] = src.name
        base = (
            "Choose a single SEMAPRAX patch. Replace SLOT to compile and run with result 0. "
            "Keep the contract and exact output. Answer only A, B, C or D.\n"
            + template
            + "\nBad replacement: "
            + patches[0]
            + "\n"
            + json.dumps(diagnostic, sort_keys=True).replace(str(work) + "/", "")
            + "\nOptions:\n"
            + "\n".join(f"{letter}: {patches[i]}" for letter, i in zip("ABCD", order))
        )
        for arm in ARMS:
            extra = {
                "short": "",
                "topic": topic.stdout.decode(),
                "example": json.dumps(result.get("example", {}), sort_keys=True),
            }[arm]
            prepared.append(
                dict(
                    task=key,
                    arm=arm,
                    prompt=base + "\n" + extra + "\nAnswer:",
                    omitted=arm == "example" and "example" not in result,
                    oracle={letter: observations[i] for letter, i in zip("ABCD", order)},
                )
            )
    rng.shuffle(prepared)
    return qualified["compiler"], prepared


def run_trial(exe, execute):
    with tempfile.TemporaryDirectory() as work:
        identity, plan = prepare(exe, Path(work))
    if not execute:
        return {"eligible": len(plan), "compiler": identity}
    require(
        any(m["name"] == MODEL and m["digest"] == MODEL_DIGEST for m in api("tags")["models"]),
        "model drift",
    )
    require(not api("ps")["models"], "local model server busy")
    rows = []
    for task in plan:
        body = {
            "model": MODEL,
            "messages": [{"role": "user", "content": task["prompt"]}],
            "stream": False,
            "keep_alive": 0,
            "options": {
                "temperature": 0,
                "seed": SEED,
                "num_thread": 1,
                "num_gpu": 0,
                "num_ctx": 2048,
                "num_predict": 8,
            },
        }
        answer = api("chat", body)
        text = answer["message"]["content"].strip()
        choice = text if text in list("ABCD") else None
        require(
            answer["done"] and 0 < answer["prompt_eval_count"] < 2040, "missing or truncated usage"
        )
        rows.append(
            {
                "task": task["task"],
                "arm": task["arm"],
                "omitted": task["omitted"],
                "prompt_sha256": sha(task["prompt"].encode()),
                "choice": choice,
                "input": answer["prompt_eval_count"],
                "output": answer["eval_count"],
                "ns": answer["total_duration"],
                "correct": next(k for k, v in task["oracle"].items() if v["accepted"]),
                **task["oracle"].get(choice, dict(accepted=False, repeated=False)),
            }
        )
        print(json.dumps(rows[-1], sort_keys=True), file=sys.stderr, flush=True)
    report = {
        "schema": "semaprax.local-repair-trial.v1",
        "model": MODEL,
        "digest": MODEL_DIGEST,
        "compiler": identity,
        "order_seed": SEED,
        "negative_controls": 5,
        "budget_controls": 5,
        "wrong_profile_suggestions": 0,
        "trials": rows,
        "arms": {},
    }
    for arm in ARMS:
        subset = [r for r in rows if r["arm"] == arm]
        n = sum(r["accepted"] for r in subset)
        report["arms"][arm] = {
            "requests": len(subset),
            "first_fix": n,
            "repeated": sum(r["repeated"] for r in subset),
            "invalid": sum(r["choice"] is None for r in subset),
            "omissions": sum(r["omitted"] for r in subset),
            **{
                f"{k}_per_accepted": sum(r[k] for r in subset) / n if n else None
                for k in ("input", "output")
            },
        }
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--compiler", type=Path, required=True)
    parser.add_argument("--execute-local", action="store_true")
    args = parser.parse_args()
    print(
        json.dumps(
            run_trial(args.compiler.resolve(strict=True), args.execute_local),
            indent=2,
            sort_keys=True,
        )
    )
