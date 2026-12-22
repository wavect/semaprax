# Direct file and packet trial

Both models completed all four projects in all three formats. The
SEMAPRAX packet used 156 fewer provider tokens than AILANG files
(2.6%) and 1,711 fewer than SEMAPRAX files (22.7%). The packet
reduced provider totals on both models. Haiku's packet answer was two
bytes longer than its AILANG answer. Sonnet's was 45 bytes shorter.

| Format | Projects | Accepted batches | Input | Output | Total | Answer bytes |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| [SEMAPRAX files](file.json) | 8/8 | 2/2 | 2,795 | 4,730 | 7,525 | 2,079 |
| [AILANG files](ailang.json) | 8/8 | 2/2 | 2,465 | 3,505 | 5,970 | 1,492 |
| [SEMAPRAX packets](packet.json) | 8/8 | 2/2 | 2,355 | 3,459 | 5,814 | 1,449 |

## Observations by model

Claude Code 2.1.354 resolved `haiku` to `claude-haiku-5-5` and
`sonnet` to `claude-sonnet-5-6` across all three formats. Each
request used two uncached input tokens, zero cache reads and the
cache creation count shown below. The final two columns count only
the answer text with local tokenizers.

| Model | Format | Cache creation | Output | Provider total | Bytes | cl100k_base | o200k_base |
| --- | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Haiku | SEMAPRAX files | 1,406 | 3,670 | 5,078 | 1,071 | 391 | 391 |
| Haiku | AILANG files | 1,241 | 2,810 | 4,053 | 746 | 252 | 252 |
| Haiku | SEMAPRAX packets | 1,186 | 2,768 | 3,956 | 748 | 253 | 254 |
| Sonnet | SEMAPRAX packets | 1,165 | 691 | 1,858 | 701 | 226 | 227 |
| Sonnet | AILANG files | 1,220 | 695 | 1,917 | 746 | 252 | 252 |
| Sonnet | SEMAPRAX files | 1,385 | 1,060 | 2,447 | 1,008 | 360 | 360 |

The aggregate packet advantage over AILANG was 110 input and 46
output tokens. The [historical AILANG run](../../README.md) used 5,597
provider tokens on a different client and Sonnet version. Its result
does not enter this comparison. With one answer per model and format,
order, sampling, instructions and reasoning length can all affect these
differences. The packet preserves full source declarations in an
alternate representation restricted to this scalar profile. Ordinary
SEMAPRAX files still required more tokens than AILANG in this trial.

## Collection

The [collection plan](https://github.com/wavect/semaprax/issues/2850)
records the order, hashes and scoring rule before the first completed
generation. The [file](file.txt) and [packet](packet.txt) prompts have
identical task and operator text. They differ in response instructions
and template. The [AILANG prompt](ailang.txt) keeps the same task order
with that language's syntax. It is the unchanged prompt from the
[earlier trial](../../README.md).

Each fresh CLI session received the system prompt in
[collection.json](collection.json), one user prompt, no tools and a
one-turn limit. Haiku saw file, AILANG, packet. Sonnet saw packet,
AILANG, file. Every answer is stored verbatim as a JSON string.
The scorer never retries, trims, repairs or formats an answer.

Four earlier SEMAPRAX requests hit the subscription limit before a model
ran. All four carried an error flag, zero input, cache, output and cost,
and no resolved model. The CLI's subtype alone said `success`.
[Extraction](extract.py) checks these conditions and retains a redacted
record per attempt. It keeps session identifiers and other private
envelope data out of the public banks. The six measured responses are
separate. Provider tokens include cache creation, cache reads and output
thinking. Local counts encode each complete answer independently with
`encode_ordinary`, with no prompt, wrapper or added newline.

## Scoring and replay

Each answer contains residue, interval, quotient and compose. A valid
envelope must contain all four task keys. The SEMAPRAX file and packet
paths call their public preparation commands and compare the recovered
files with independent project checks. Each project must pass three
public, five held-out and 32 stress inputs. The AILANG evaluator and
strict bytecode VM must both pass, under the paired harness's existing
admission and sandbox rules. AILANG has no SEMAPRAX formatting
requirement. Its public bundle flag summarizes the two runtime checks.

For each task and language a reference must pass all phases and a
mutant must pass public examples but fail both private sets with a wrong
result. A control failure invalidates the run. The [receipt](results.json)
binds both executables, the host, harness, prompts, collection and banks.
Hashes identify the committed inputs. They cannot authenticate the
provider independently.

From this directory use the [paired environment](../../../README.md),
the pinned Python environment with `tiktoken` and both tokenizer tables
already cached. Use absolute paths and a private scratch directory.
Neither command calls a model.

```sh
python3 -I -B test_replay.py -v
python3 -I -B replay.py --compiler "$SPX" --ailang "$AILANG" \
  --scratch "$SCRATCH" --verify results.json
```

Omit `--verify results.json` to record a local receipt with a different
SEMAPRAX build. AILANG must match the pinned executable. A tokenizer
cache miss fails offline. The optional `extract.py` reads private CLI
captures in `limited/` and `answers/`, each with a `version` file and
`MODEL-FORMAT.txt` and `MODEL-FORMAT.json` per attempt. It prints a
single object with the three banks and collection metadata. The
committed banks are sufficient for replay.
