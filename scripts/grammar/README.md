# Constraining SEMAPRAX source

Run these commands from this directory. Use an absolute path for `SPX`.
The compiler is needed to verify that the four deliberately broken input
files still fail in the parser.

```sh
python3 -B check.py --gbnf
SEMAPRAX_GRAMMAR_COMPILER="$SPX" python3 -B -m unittest -v test_grammar
python3 -B decode.py "$SPX" "$LLAMA_COMPLETION" "$MODEL_GGUF" "$OUTPUT" 8 120
```

[derive.py](derive.py) reads punctuation, operators, test attributes,
quantifiers, refinement bases and native law vocabulary from the lexer,
parser and compiler tables. [semaprax.ebnf](semaprax.ebnf) supplies
the structural rules. The two readers independently check the token
grammar and the emitted character grammar against tracked `.spx` files
and documented spellings. The negative fixtures are pinned by digest.
A corpus pass does not prove equivalence to the recursive-descent parser.
The checker still has to verify names, types, capabilities and ownership.

## Eight paired prompts for #3009

At [a79336cf0](https://github.com/wavect/semaprax/commit/a79336cf0faef3149aa7d5cba892c3ab9c84f613)
both readers accepted 1,526 positive files and rejected the four pinned
negative fixtures. The compiler at `1339664d6` confirmed those four
parser refusals and evaluated the outputs below. The run used local
`qwen2.5:0.5b` (model SHA-256
`c5396e06af294bd101b30dce59131a76d2b773e76950acc870eda801d3ab0515`),
llama.cpp, the first eight tasks in [decode.py](decode.py), seeds
3009–3016, temperature 0.7 and 120 tokens per attempt. Each pair used
the same task, example and seed. The decoding copy restricts whitespace
and omits comments. The corpus uses the unrestricted grammar.

| Decoding | Attempts | Closed `main` | Parsed | Passed `check` | Timed out |
| --- | ---: | ---: | ---: | ---: | ---: |
| Free | 8 | 7 | 0 | 0 | 0 |
| Constrained | 8 | 4 | 3 | 1 | 4 |

Timeouts count as unsuccessful attempts. The constrained runs for seeds
3011, 3012, 3014 and 3015 hit the 150-second limit. One completed output
was refused with `SPX-P203`. The grammar helped the parser on this small
sample but was expensive to run (#3094). No generated program was scored
for solving its task.

## Separator placement and decoding cost (#3094)

The original generator branched at a word between a trailing separator
and no separator. The revised generator places whitespace before each
token and after the program. It requires a separator only when a word
follows another word. Empty productions preserve the incoming state.
When a mandatory punctuation mark follows a nested expression, the
grammar no longer needs to predict whether the expression ends in a
word. Common prefixes share one continuation until the first difference.

The unrestricted grammar went from 62,043 to 36,705 bytes. On the local
model and settings above, the request for the larger of two numbers
(seed 3011, task index 2) timed out after 150 seconds on the earlier
grammar. On `9e2c2e39f` the same call to `decode.written` including process
startup and model loading took 6.009 seconds. It closed `main` but the
compiler rejected the result with `SPX-P106`. This is a single timing
with a censored baseline. It measures the cost of obtaining a completion,
not a change in the model's success rate.

To repeat only that pair in an empty directory, run the following command.
The timing log includes one timeout flag per attempt. Substituting `-`
for the model rechecks saved outputs without regenerating the grammar.

```sh
python3 -B decode.py "$SPX" "$LLAMA_COMPLETION" "$MODEL_GGUF" "$FRESH_DIR" --task-index 2
```

At `322d521e8` both readers accepted 1,528 positive files and rejected
the four pinned negatives. Documented spellings, lexer whitespace and
map literals passed with the revised grammar.

## Replaying a pair and interpreting the score

New trials reserve their destination before running the model. A populated
attempt path, log or grammar is a refusal, even when running several pairs.
Use a fresh directory, keep the same count or task index and token limit,
and replace the model path with `-` to rescore. The compiler can change.
The replay reads both arms before scoring, never loads the model and never
runs a generated program.

`attempts.jsonl` starts with the exact prompts, seeds, token and time limits,
temperature, and SHA-256 digests of the grammar and model. Each subsequent
row binds one saved prefix and records elapsed nanoseconds and timeout status.
A timeout leaves an empty file. Its log distinguishes it from a completed
empty response. A partial log or changed input aborts replay. The log detects
drift against saved files. It cannot authenticate itself or identify the model
independently during replay.

For a capture from before this log existed, add `--legacy-replay` to the
replay command. This reports unknown timeout counts and refuses any directory
with a log. The historical table above used a text search for parser codes.
The revised scorer checks each JSON verdict and its exit status. It separates
lexical closure of the top-level entry, acceptance by `fmt` (including
formatting drift), and verification by `check`. None implies task correctness.

Replaying the saved eight pairs from #3009 with compiler `f61d89a9e` and
the revised scorer gave 0 free and 2 constrained formatter acceptances,
with 0 and 1 successful checks respectively. The old scorer counted a third
constrained file because the formatter rejected its fixed array with
`SPX-T268` instead of a parser code. Both refusal codes, `SPX-P203` and
`SPX-T268`, are now reported. This reuses the saved prefixes, so it cannot
recover any text that an earlier extractor had already discarded.

## Casts and literal boundaries

At `256a5709a` the generated grammar is 36,275 bytes. Both readers
accepted 1,528 positives and rejected the four pinned negatives. Separate
cases check cast targets, postfix grouping and literal boundaries against
the compiler. They do not validate the operand types in a generated cast.

A fresh task 2 pair used the same seed 3011, a 120-token cap and compiler
`f61d89a9e`. Free decoding took 1.461 s and constrained decoding took
4.108 s. Both closed the entry and both failed with SPX-P106. The latter
produced `a > b ? as bool`. The grammar allows the target `bool` but
cannot infer whether a postfix operation is meaningful in context.
Neither output was executed. Replay a saved logged pair from this directory
with the same selection and token cap.

```sh
python3 -B decode.py "$SPX" "$LLAMA_COMPLETION" - "$FRESH_DIR" --task-index 2
```
