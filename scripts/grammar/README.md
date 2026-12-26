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
