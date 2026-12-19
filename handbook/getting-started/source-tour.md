# Follow one edit through the compiler

Imagine changing a function that promises to return 42. How do you know
which function you changed, whether the file checks and what it returns?
Try the three questions separately.

## Start with the same compiler

Use Git and Rust 1.88 or newer. From a directory where you want a new clone,
run these commands. If you already have this revision, start at the first
Cargo command in the repository root. Cargo may download dependencies.

```sh
git clone https://github.com/wavect/semaprax.git
cd semaprax
git switch --detach f76d70a561c95028a336f20f7c83df85c88710b2
cargo run --locked -p semaprax -- query examples/meaning.spx
cargo run --locked -p semaprax -- check examples/meaning.spx
cargo run --locked -p semaprax -- run examples/meaning.spx
```

This is the 0.11.0 development snapshot on `codex/rattle-opt`. A release
installer gives you a different build. In later examples, replace the word
`semaprax` with `cargo run --locked -p semaprax --` to keep using this checkout.

| Question | What to look for |
| --- | --- |
| Which function? | In the query results, find `math.add` and `app.main`. These IDs let tools follow declarations through renames. |
| Does the file check? | A successful check includes a revision. It identifies the version you inspected. |
| What happens when it runs? | `main` calls `add(19, 23)`. Both inputs meet the nonnegative input rules. The sum is 42, as promised. |

## Break a promise on purpose

Copy `examples/meaning.spx` to a new file named `trial.spx`. In the copy,
change only `add(19, 23)` to `add(19, 24)`. Leave `ensures result == 42` alone.
That line is a **postcondition**, a rule about the value a function returns.

```sh
cargo run --locked -p semaprax -- fmt trial.spx --check --edits
cargo run --locked -p semaprax -- check trial.spx
cargo run --locked -p semaprax -- run trial.spx
```

The formatter previews layout changes. The call still takes two integers,
so a type check alone cannot tell you that the sum is wrong. At runtime,
43 violates the promise. Restore 23 and run again to get 42. If you have
many errors, [filter the report](../practices/debugging.md).

## How an agent reviews a larger change

A **law** is a rule the project asks the checker to establish. In the
experimental strict workflow, the local tool keeps a full report for each
revision. The agent can ask what changed without receiving every detail.

```text
Edit source → Run strict checks → Compare saved reports
                                      │
                  ┌───────────────────┴────────────────────┐
            Same policy, valid pair                Stale or mismatched
                  ↓                                        ↓
       Read verdict and counts                    Stop and capture again
                  ↓
       Inspect the changed rules
```

Suppose one rule already failed yesterday and still fails today. A list
of changes can be empty while the overall verdict is still a failure.
Read that verdict first. Then ask for the failing rule and its inputs.
Comparing reports cannot approve or publish an edit.

Open the [interactive Archify walkthrough](../assets/law-review.html)
in a browser to follow each step. On GitHub, download the HTML file first.
To rebuild the diagram with [Archify 3.4.0](https://github.com/tt-a1i/archify/tree/7b8bf79125ce839b775cb5d538976f041ebaa3e2),
run the following from `handbook/assets` with the Archify CLI on your path.

```sh
archify finalize workflow law-review.json law-review.html --quality standard --browser-check
```

The [strict comparison specification](https://github.com/wavect/semaprax/blob/f76d70a561c95028a336f20f7c83df85c88710b2/docs/LAW-SET-V1.md#experimental-strict-comparison)
documents the local example and its required inputs. This experiment runs
separately from ordinary `check`.

## See a compiler written in Semaprax

In [the postfix example](https://github.com/wavect/semaprax/tree/f76d70a561c95028a336f20f7c83df85c88710b2/proofs/postfix),
the operator comes **after** its inputs. Keep a stack, a list where you
take the most recent value first. Read `1 2 + 7 * ~` from left to right.

| Input | What happens | Stack afterward |
| --- | --- | --- |
| `1 2` | Put both numbers on the stack. | 1, 2 |
| `+` | Replace the last two numbers with their sum. | 3 |
| `7 *` | Put 7 on the stack and multiply. | 21 |
| `~` | Negate the top number. | −21 |

Now read `sample.spx`. The translator names each intermediate value.
You can trace the multiplication back to `v2` and `v3` even after the
stack is gone. The rejected input `9 -` needs two values and has just one.
The Lean files check mathematical models. The separate replay compares
generated programs with an independent evaluator on selected inputs.

**Would a smaller view help here?** The [Linux replay record](https://github.com/wavect/semaprax/blob/f76d70a561c95028a336f20f7c83df85c88710b2/proofs/postfix/linux-observations.json)
includes nine expressions tested on three engines with compiler 0.10.1.
For this sample, the full graph took 2,968 o200k tokens, the focused
reply took 97 and the generated source took just 79. If you only need
to read this short program, start with the source. Ask for the trace
when you need to connect an input position to a generated value.

**Can the receiver rebuild the trace?** A [follow-up experiment](https://github.com/wavect/semaprax/blob/02c7b526fb1e0104355693fe452b0e751ddc6bcd/benchmarks/cross-language-v1/repair_context/postfix_recipe.py)
sends the original expression and a value that ties it to the generated
code. The reader reconstructs the assignments and their dependencies.
For example, changing the order of the inputs to subtraction can change
the result. The reader must check which value came first. The [register
model](https://github.com/wavect/semaprax/blob/02c7b526fb1e0104355693fe452b0e751ddc6bcd/proofs/postfix/Bindings.lean)
also covers missing operands. This later experiment is separate from the
nine measurements above.

## Choose your next question

- **Can I build for this target?** [Check the project’s allowed targets](../projects/targets.md) before choosing an output.
- **Are shorter replies cheaper?** [Compare three ways of sending results](../practices/context-performance.md).
- **What did the experiments establish?** [Read the evidence and limits](https://github.com/wavect/semaprax/blob/f76d70a561c95028a336f20f7c83df85c88710b2/docs/RATTLE-OPT-V1.md). No matched trial ranks Semaprax against Rattle.
