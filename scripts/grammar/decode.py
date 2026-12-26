#!/usr/bin/env python3
"""Does decoding under `semaprax.gbnf` give text the parser reads (#3009)?

  decode.py SEMAPRAX LLAMA_COMPLETION MODEL.gguf KEEP_DIR [COUNT [TOKENS]] [--task-index N]

Use --task-index 2 to repeat only the pair for seed 3011 in a fresh KEEP_DIR.
The zero-based index selects one of the original twelve tasks, overriding COUNT.
Elapsed seconds cover generation through finding the end of main. A timeout counts as an unclosed output.
Use - as MODEL to replay the same selection, or add --legacy-replay for pre-log outputs.

One local model writes a program for each of COUNT tasks twice, from the same
prompt and seed: free, and with llama.cpp holding it to the grammar. Counted
for both: the outputs that close a `fn main` before the limit of TOKENS, those
of them with an accepted formatter result, and those that pass
`check`. The outputs stay in KEEP_DIR. An output ends with the
closing delimiter of its top-level `fn main`: the model goes on writing after it either way.

The grammar admits any run of blanks and comments between two tokens, and a
small model then writes blank lines without end. For decoding, the copy here
admits one blank, or one or two line ends and up to five levels of four
blanks, and no comment: a subset of what `semaprax.gbnf` admits.
"""

import argparse
import pathlib
import subprocess
import time

import check
from boundary import candidate, main_end
import trials
from verdict import refusal

EXAMPLE = """fn double(n: i64) -> i64
{
    n * 2
}

fn main()
{
    let values = [1, 2, 3];
    let mut total = 0;
    for value in values {
        total += double(value);
    }
    if total > 10 {
        println("large {total}");
    } else {
        println("small {total}");
    }
}
"""
TASKS = [
    "print the numbers from 1 to 5, one on each line",
    "print the sum of the list [4, 8, 15]",
    "print the larger of two numbers with a function `larger`",
    "count how many numbers in a list are even and print the count",
    "print the factorial of 6 with a loop",
    "print `fizz` for every multiple of 3 below 20",
    "print the squares of 1 to 4",
    "print the length of a list of four numbers",
    "print the product of the list [2, 3, 7]",
    "print `big` if 12 is over 10 and `small` otherwise",
    "print the first number in a list that is over 5",
    "print every second number from 0 to 10",
]


def prompt(task):
    return (
        "SEMAPRAX programs. Each program is one file with a `fn main()`.\n\n"
        "Task: print whether the doubled sum of 1, 2, 3 is large\nProgram:\n"
        f"{EXAMPLE}\nTask: {task}\nProgram:\n"
    )


# The time one output may take.
SECONDS = 150

BLANKS = [
    'ws ::= " "? | ws1',
    'ws1 ::= " " | "\\n" "\\n"? indent',
    'indent ::= ("    " ("    " ("    " ("    " ("    ")?)?)?)?)?',
]


def decoding_grammar(directory):
    lines = (check.HERE / "semaprax.gbnf").read_text().splitlines()
    kept = [line for line in lines if not line.startswith(("ws ::=", "ws1 ::="))]
    assert len(kept) == len(lines) - 2
    # The unrestricted grammar also allows an unterminated final line comment.
    kept = [line.removesuffix(r' ("//" [^\n]*)?') if line.startswith("root ::=") else line
            for line in kept]
    path = pathlib.Path(directory) / "decode.gbnf"
    with path.open("xb") as output:
        output.write(("\n".join(kept + BLANKS) + "\n").encode())
    return path


def written(llama, model, task, seed, tokens, grammar):
    """Return the exact entry prefix and lexical closure, before checking."""
    command = [llama, "-m", model, "-p", prompt(task), "-n", str(tokens), "-s", str(seed)]
    command += ["--temp", "0.7", "-no-cnv", "--no-display-prompt"]
    if grammar:
        command += ["--grammar-file", str(grammar)]
    run = subprocess.run(command, capture_output=True, timeout=SECONDS)
    run.check_returncode()
    return candidate(run.stdout.decode("utf-8"))


def generate(llama, model, keep, prompts, tokens):
    with trials.reserve(keep, prompts) as log:
        grammar = decoding_grammar(keep)
        trials.append(log, trials.header(keep, prompts, tokens, SECONDS, trials.model_digest(model)))
        for kind in trials.KINDS:
            for index in prompts:
                seed = 3009 + index
                start = time.monotonic_ns()
                try:
                    text, closed = written(
                        llama, model, TASKS[index % len(TASKS)], seed, tokens,
                        grammar if kind == "grammar" else None,
                    )
                    timed_out = False
                except subprocess.TimeoutExpired:
                    text, closed, timed_out = "", False, True
                elapsed = time.monotonic_ns() - start
                data = text.encode("utf-8")
                with (keep / trials.filename(kind, index)).open("xb") as output:
                    output.write(data)
                trials.append(log, trials.attempt(kind, index, data, timed_out, elapsed))
                print(
                    f"{kind} seed={seed} elapsed_seconds={elapsed / 1e9:.3f} "
                    f"timeout={timed_out} closed={closed}",
                    flush=True,
                )


def main(compiler, llama, model, keep, count=12, tokens=120, task_index=None, legacy_replay=False):
    keep = pathlib.Path(keep).resolve()
    if count < 1 or tokens < 1:
        raise SystemExit("count and tokens must be positive")
    indices = range(count) if task_index is None else [task_index]
    prompts = {i: prompt(TASKS[i % len(TASKS)]) for i in indices}
    if model != "-":
        if legacy_replay:
            raise SystemExit("--legacy-replay requires - instead of a model")
        generate(llama, model, keep, prompts, tokens)
    records = trials.replay(keep, prompts, tokens, SECONDS, legacy_replay)
    for kind in trials.KINDS:
        ended = parsed = checked = timeouts = 0
        codes = {}
        for index in indices:
            path = keep / trials.filename(kind, index)
            if records and records[kind, index]["timed_out"]:
                timeouts += 1
                continue
            if main_end(path.read_bytes().decode("utf-8")) is None:
                continue
            ended += 1
            code = refusal(compiler, ["fmt", str(path), "--check", "--json"])
            if code:
                codes[code] = codes.get(code, 0) + 1
                continue
            parsed += 1
            checked += refusal(compiler, ["check", str(path)]) is None
        label = "under the grammar" if kind == "grammar" else "free"
        print(
            f"{label}: {len(indices)} outputs, {ended} close a main, {parsed} accepted by fmt, "
            f"{checked} pass check, formatter refusals {codes}, "
            f"timeouts {timeouts if records else 'unknown'}"
        )


def cli(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "llama", "model", "keep"):
        parser.add_argument(name)
    parser.add_argument("count", nargs="?", type=int, default=12)
    parser.add_argument("tokens", nargs="?", type=int, default=120)
    parser.add_argument("--task-index", type=int, choices=range(len(TASKS)))
    parser.add_argument("--legacy-replay", action="store_true")
    main(**vars(parser.parse_args(argv)))


if __name__ == "__main__":
    cli()
