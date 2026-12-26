#!/usr/bin/env python3
"""Does decoding under `semaprax.gbnf` give text the parser reads (#3009)?

  decode.py SEMAPRAX LLAMA_COMPLETION MODEL.gguf KEEP_DIR [COUNT [TOKENS]] [--task-index N]

Use --task-index 2 to repeat only the pair for seed 3011 in a fresh KEEP_DIR.
The zero-based index selects one of the original twelve tasks, overriding COUNT.
Elapsed seconds cover generation through finding the end of main. A timeout counts as an unclosed output.

One local model writes a program for each of COUNT tasks twice, from the same
prompt and seed: free, and with llama.cpp holding it to the grammar. Counted
for both: the outputs that close a `fn main` before the limit of TOKENS, those
of them that SEMAPRAX reads without a parse error, and those that pass
`check`. The outputs stay in KEEP_DIR. An output ends with the
`}` that closes its `fn main`: the model goes on writing after it either way.

The grammar admits any run of blanks and comments between two tokens, and a
small model then writes blank lines without end. For decoding, the copy here
admits one blank, or one or two line ends and up to five levels of four
blanks, and no comment: a subset of what `semaprax.gbnf` admits.
"""

import argparse
import pathlib
import re
import subprocess
import time

import check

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
    path.write_text("\n".join(kept + BLANKS) + "\n")
    return path


def main_end(text):
    """Stop at the matching brace, even on one line or after a nested block."""
    tokens = re.compile(
        r"//[^\n]*|" + check.NAMED["STRING"] + "|" + check.NAMED["CHAR"]
        + r"|(?P<main>^[ \t]*fn\s+main\s*\()|[{}]", re.M,
    )
    started, depth = False, 0
    for part in tokens.finditer(text):
        if part.lastgroup == "main":
            started = True
        elif started and part[0] == "{":
            depth += 1
        elif started and part[0] == "}" and depth:
            depth -= 1
            if depth == 0:
                return part.end()
    return None


def written(llama, model, task, seed, tokens, grammar):
    """The text the model adds, and whether it ended by itself."""
    command = [llama, "-m", model, "-p", prompt(task), "-n", str(tokens), "-s", str(seed)]
    command += ["--temp", "0.7", "-no-cnv", "--no-display-prompt"]
    if grammar:
        command += ["--grammar-file", str(grammar)]
    run = subprocess.run(command, capture_output=True, text=True, timeout=SECONDS)
    run.check_returncode()
    text = run.stdout.replace("[end of text]", "")
    end = main_end(text)
    return text[:end].strip() + "\n", end is not None


def refusal(compiler, command):
    """The code of the first error that `command` reports, or None."""
    run = subprocess.run([compiler, *command], capture_output=True, text=True, timeout=60)
    found = re.search(r'error\[(SPX-[A-Z]\d+)\]|"code":\s*"(SPX-P\d+)"', run.stdout + run.stderr)
    if not found and (run.returncode < 0 or (command[0] == "check" and run.returncode)):
        run.check_returncode()
    return (found[1] or found[2]) if found else None


def main(compiler, llama, model, keep, count=12, tokens=120, task_index=None):
    keep = pathlib.Path(keep).resolve()
    keep.mkdir(parents=True, exist_ok=True)
    indices = range(int(count)) if task_index is None else [task_index]
    if task_index is not None and model != "-":
        outputs = ("decode.gbnf", f"free-{task_index}.spx", f"grammar-{task_index}.spx")
        if any((keep / name).exists() for name in outputs):
            raise SystemExit("use a fresh KEEP_DIR to preserve earlier trials")
    constrained = decoding_grammar(keep) if model != "-" else None
    for kind, grammar in (("free", None), ("grammar", constrained)):
        ended = parsed = checked = 0
        codes = {}
        for index in indices:
            path = keep / f"{kind}-{index}.spx"
            # Replay old outputs without assuming an empty file was a timeout.
            if model == "-":
                closed = main_end(path.read_text()) is not None
            else:
                seed, task = 3009 + index, TASKS[index % len(TASKS)]
                start = time.monotonic()
                try:
                    text, closed = written(llama, model, task, seed, int(tokens), grammar)
                    timed_out = False
                except subprocess.TimeoutExpired:
                    text, closed, timed_out = "\n", False, True
                elapsed = time.monotonic() - start
                path.write_text(text)
                print(
                    f"{kind} seed={seed} elapsed_seconds={elapsed:.3f} "
                    f"timeout={timed_out} closed={closed}",
                    flush=True,
                )
            if not closed:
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
            f"{label}: {len(indices)} outputs, {ended} close a main, {parsed} read by the parser, "
            f"{checked} pass check, parse refusals {codes}"
        )


def cli(argv=None):
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    for name in ("compiler", "llama", "model", "keep"):
        parser.add_argument(name)
    parser.add_argument("count", nargs="?", type=int, default=12)
    parser.add_argument("tokens", nargs="?", type=int, default=120)
    parser.add_argument("--task-index", type=int, choices=range(len(TASKS)))
    main(**vars(parser.parse_args(argv)))


if __name__ == "__main__":
    cli()
