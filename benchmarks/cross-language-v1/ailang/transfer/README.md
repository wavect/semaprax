# Initial transfer and rename replay

Use the [local setup](../README.md#local-setup) including a host sandbox
and the two pinned offline vocabularies. Run one command at a time.

```sh
python3 -I -B -m unittest discover -s scripts/source_lines
python3 -I -B -m unittest discover -s benchmarks/cross-language-v1/ailang/transfer -p test_measure.py
python3 -I -B benchmarks/cross-language-v1/ailang/transfer/measure.py \
  --compiler "$SPX" --ailang "$AILANG" --scratch "$SSD_TMP" > "$SSD_TMP/transfer.json"
```

The [receipt](local.json) records the exact tools. Different local builds
will have different executable hashes. The four ordered rows match the
[previous histories](../rename/local.json) on each raw source, compiler
edit frame, resident plan, diagnostic response and SEMAPRAX full reply.
Each case checks a base, a simultaneous rename of three sites, a type error
and a repair. The driver requires exact candidate reconstruction and replays
each available raw, line-template and dictionary transport with the actual
checkers. SEMAPRAX checks both response modes, including the old local-file
client. AILANG receives reconstructed files through `check --json`. This
models the same external adapter for both languages.

Each tokenizer selects the cheapest complete [request](../../../../scripts/source_lines/README.md)
including the plan, LF, tag, digest and any packet metadata. Add the separate
reply token counts to obtain the total. The previous measure charged the raw
base and resident plan separately. The comparison uses SEMAPRAX brief replies
and AILANG JSON. The full replies remain in the receipt for inspection. Neither
local compiler IPC, tokenizer CPU time, vocabulary provisioning, chat wrappers
nor an explanation of the protocol enters the model-facing count.

The [manifest](examples.json) pins all 34 top-level `examples/*.spx` files at
the start of the review. The separate `examples` results compare standalone
raw file bytes with complete packets, without plans, client tags or replies.
Each candidate must decode to the exact original bytes. These are source
transport observations only. They make no claim about compiling these examples
or about model comprehension of encoded text.

## Contracts and output grants (#3182)

For these five short programs the cheapest request carries **raw source**.
The [measured exchanges](contracts.json) use the compiler at `dae13ad59`
and [sources pinned at 9ae2e95f5](contract_inputs.py). Each task supplies
an initial source and a plan. The four control histories add a comment.
The fifth deliberately breaks a function and then restores its exact bytes.

| Five histories | Bytes | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Raw | 3,067 | 1,094 | 1,098 |
| Line templates | 3,722 | 1,470 | 1,473 |
| Literal dictionary | 3,345 | 1,361 | 1,357 |
| Lowest cost per request | 3,067 | 1,094 | 1,098 |

The [driver](contracts.py) counts one normalized receiver command, the
entire digest-bound request and the brief reply separately for each
history. The request includes the plan, mode, headers and body. Totals
use whole frames because token boundaries can cross the component cuts.
Local compiler messages, graph queries and independent interpreter
observations are outside that exchange. There were no model prompts or
interactive retries. The sender chose raw in all ten decisions across
the two vocabularies. Each alternative decoded to identical bytes and
compiler frames before sharing a single check session per history.

All 11 static checks succeeded. In `nested.next`, changing `n + 1` to
`n` kept the ID, precondition, postcondition and output grant intact.
It violated `ensures result > n` at runtime. The command returned
contract code 2 with no published output. Restoring the original bytes
added 20 request bytes and four reply bytes, or 11 and three tokens in
each vocabulary. This is the marginal cost of a planned repair.
The [execution check](contract_execution.py) inspected each distinct
input once, reusing the original observation for the restored state.

| Input | Observed command behavior |
| --- | --- |
| nested | Returns 9 before the edit. The edited body fails its postcondition. |
| broken | A postcondition fails in both versions. Both output streams are empty. |
| exits | Returns 7 with two lines on stdout and one on stderr. |
| tail | SPX-F116 rejects 45,150 as an exit status. No stream envelope is returned. |
| twice | Returns 2 and prints `fib = 5`. |

Replay with the [local tokenizer setup](../README.md#local-setup) and
absolute paths. The five histories use the SEMAPRAX CLI only.

```sh
python3 -IB benchmarks/cross-language-v1/ailang/transfer/contracts.py \
  --compiler "$SPX" --scratch "$SSD_TMP" > "$SSD_TMP/contracts.json"
```

## Fixed syntax substitutions (#3183)

For compatible receivers, [the sender](../../../../scripts/source_lines/README.md)
can now try a fixed table with `--syntax-v1`. The table has 27 entries
for common syntax and type spellings. Both ends must have the same
version. No per-file table or second digest travels with the base.
Raw, line-template and dictionary candidates remain available. On a
tie, the previous choice wins.

The [comparison](syntax_cost.json) used the scripts at `87eaec735`
and compiler at `dae13ad59`. It includes the five histories above and
a [separate set of 34 examples](syntax_examples.json), each with an
appended comment. We retained every name in the original manifest.
Only `strings.spx` had different bytes at the new baseline `0e42c37d3`.
The historical manifest remains unchanged.

| Complete exchanges | Bytes before → after | o200k_base | cl100k_base |
| --- | ---: | ---: | ---: |
| Five histories with contracts | 3,067 → 2,276 | 1,094 → 949 | 1,098 → 951 |
| All 34 examples | 59,301 → 53,298 | 19,598 → 18,064 | 19,601 → 18,069 |
| Same five, charging the local sender too | 3,487 → 2,756 | 1,199 → 1,079 | 1,198 → 1,076 |
| Same 34, charging the local sender too | 62,157 → 56,562 | 20,312 → 18,948 | 20,281 → 18,919 |

The first two rows charge the receiver command, complete request and
brief response as above. The last two also charge the sender command
per history. For both vocabularies, 38 of 39 exchanges improved. On
`http_app_routing.spx` both selectors chose the dynamic dictionary,
so the wire cost was unchanged. Entering the new flag cost five extra
tokens on that example. The syntax candidate alone would have cost
6,954 o200k_base request tokens against 5,286 for the dictionary.

The [driver](syntax_cost.py) verifies the exact base, edits and compiler
frames for each candidate. It checked the archived command, compiler,
requests and response hashes before reusing the five previous sessions.
It issued one new check session per remaining history. All 79 brief
statuses were successful. Only the earlier contract study measured
program execution. These counts exclude tokenizer setup, CPU time,
instructions for humans or models, and any extra wrapping required by
a channel that cannot carry control bytes.

```sh
python3 -IB benchmarks/cross-language-v1/ailang/transfer/syntax_cost.py \
  --compiler "$SPX" --scratch "$SSD_TMP" > "$SSD_TMP/syntax_cost.json"
```
