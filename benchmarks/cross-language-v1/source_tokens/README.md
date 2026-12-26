# Source tokens of the short and the explicit spelling

Status: local measurement on one macOS arm64 host.

Audience: language designers and agent authors who compare source size.

Each task is written once in the shortest spelling the compiler accepts
([`short/`](short)). `semaprax fmt` turns it into the explicit spelling. Both
run on the interpreter, as a native executable and as a Web package, and must
give the expected value on each before anything is counted.

- **Method.** The complete UTF-8 file is counted, including its last line feed,
  with tiktoken 0.12.0 and the pinned `cl100k_base` and `o200k_base`
  vocabularies of the earlier studies. Tables show `o200k_base`;
  [`local.json`](local.json) has both and the byte counts.
- **Competitors.** Their counts are copied from the earlier receipts and belong
  to the revision in the table. They are not their current numbers. No
  competitor was run again here.
- **Programs.** The Kōdo tasks keep their matched inputs, one program per input.
  Short programs may also use a shorter algorithm than the earlier SEMAPRAX
  fixtures, such as recursion for the factorial, so the change from "before"
  is not spelling alone. Lines are laid out by hand; `short_tight` in the receipt
  removes the choice. Contracts accept and promise the same as before. The
  list length is no longer a parameter in v011 and v012, as in Kōdo.

## Totals

| Set | Programs | SEMAPRAX before | Explicit | Short | Short without `@id` | Competitor | Measured at |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| 20 Kōdo tasks | 80 | 11,407 | 10,125 | 7,569 | 6,924 | 13,325 | rfunix/kodo `a39961b47` |
| 6 Thera functions | 6 | 430 | 419 | 320 | 280 | 366 | thera-lang/thera `f2e29dbda` |
| 14 AiLangCore programs | 14 | 1,603 | 987 | 648 | 642 | 1,866 | AiLangCore/AiLang `4d7b14311` |
| AILANG calendar | 1 | 202 | 190 | 175 | 162 | 185 | sunholo-data/ailang `154bc3aa5` |
| Kōdo tasks, functions only | 20 | – | 1,797 | 1,443 | 1,282 | 1,653 | rfunix/kodo `a39961b47` |

A complete Kōdo file carries a `meta` block, so the last row compares the
functions with their contracts alone. Ten of its Kōdo counts come from the
receipt; the ten collection counts were made here from the same revision, as was the AILANG
count from the committed `calendar.ail`.

Without spaces that separate no words, the six Thera functions take
288 tokens and the short SEMAPRAX programs 258. `fmt --compact` prints the
explicit form in 323.

The short programs now leave out the header and the `@id` of `main` and write
`int` ([rules](../../../docs/DECLARATION-SUGAR-V1.md)). Before that, at
`d26dfd47b`, they took 8,840, 395, 802 and 189 tokens, and the Kōdo functions
1,497. A few explicit counts differ from that measurement because `fmt` now
derives the module name `app` from the file.

The other functions keep an `@id`. Without it a program runs with the warning
`SPX-S103`: the identity then changes when the function is renamed.

## Per task

Kōdo rows add up the tokens of all inputs of the task; "function" is one
function with its contracts.

| Task | Explicit | Short | Competitor | Function: short | Function: Kōdo |
| --- | ---: | ---: | ---: | ---: | ---: |
| Kōdo v001 | 326 | 274 | 436 | 54 | 43 |
| Kōdo v002 | 392 | 324 | 543 | 63 | 69 |
| Kōdo v003 | 304 | 248 | 452 | 46 | 46 |
| Kōdo v004 | 398 | 342 | 478 | 68 | 53 |
| Kōdo v005 | 364 | 308 | 410 | 61 | 33 |
| Kōdo v006 | 336 | 284 | 492 | 59 | 60 |
| Kōdo v007 | 516 | 368 | 548 | 80 | 74 |
| Kōdo v008 | 532 | 380 | 652 | 80 | 97 |
| Kōdo v009 | 412 | 356 | 520 | 74 | 66 |
| Kōdo v010 | 562 | 514 | 722 | 115 | 117 |
| Kōdo v011 | 434 | 301 | 607 | 51 | 56 |
| Kōdo v012 | 482 | 329 | 783 | 58 | 99 |
| Kōdo v013 | 482 | 329 | 783 | 58 | 99 |
| Kōdo v014 | 512 | 363 | 716 | 63 | 82 |
| Kōdo v015 | 438 | 335 | 639 | 59 | 63 |
| Kōdo v016 | 300 | 244 | 446 | 45 | 45 |
| Kōdo v017 | 280 | 198 | 435 | 37 | 43 |
| Kōdo v018 | 789 | 608 | 960 | 122 | 138 |
| Kōdo v019 | 1090 | 764 | 1321 | 120 | 157 |
| Kōdo v020 | 1176 | 700 | 1382 | 130 | 213 |
| Thera bucket | 69 | 53 | 61 | – | – |
| Thera clip | 62 | 47 | 54 | – | – |
| Thera factorial | 64 | 50 | 55 | – | – |
| Thera gcd | 70 | 55 | 60 | – | – |
| Thera guarded | 73 | 58 | 64 | – | – |
| Thera squares | 81 | 57 | 72 | – | – |
| AiLangCore sum | 70 | 57 | 134 | – | – |
| AiLangCore map_absent | 101 | 63 | 223 | – | – |
| AiLangCore map_empty_count | 38 | 25 | 90 | – | – |
| AiLangCore map_member | 101 | 63 | 223 | – | – |
| AiLangCore map_missing | 95 | 57 | 208 | – | – |
| AiLangCore map_negative | 61 | 41 | 140 | – | – |
| AiLangCore map_replace_count | 93 | 53 | 195 | – | – |
| AiLangCore map_replace_get | 95 | 57 | 208 | – | – |
| AiLangCore map_utf8 | 81 | 52 | 177 | – | – |
| AiLangCore text_count | 30 | 19 | 46 | – | – |
| AiLangCore text_octet | 33 | 22 | 57 | – | – |
| AiLangCore text_prefix | 83 | 64 | 62 | – | – |
| AiLangCore text_repeat | 77 | 57 | 55 | – | – |
| AiLangCore text_width | 29 | 18 | 48 | – | – |
| AILANG calendar | 190 | 175 | 185 | – | – |

The table excludes `astral` and `past`. The two AiLangCore programs
failed to build at that revision. At the time SEMAPRAX used an imported
module for those tasks.

## Single-file Unicode operations (#3194)

The [follow-up](ordinals.json) keeps the historical table intact.
On `Aé🙂éé`, the fourth scalar starts at byte 7. The first `é` at or
after scalar 2 is at scalar 5. The methods `.byte_offset(3)` and
`.find_scalar('é', 2)` return those results directly. Counts cover
the complete two source files, including the entry points.

| Source revision | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| SEMAPRAX short at `cc42490d9` | 320 | 123 | 121 |
| AiLangCore/AiLang at `4d7b14311` | 386 | 119 | 117 |
| SEMAPRAX at `95ff47da4` | 116 | 47 | 45 |

The [driver](ordinals.py) ran the four new programs in the interpreter.
It also checked that `.scalar_at(2)` returned 128578 and
`.scalar_at(6)` returned −1. Those two cases remain outside the
matched totals. The driver recounts the historical sources against
pinned records. No peer compiler ran again. These measurements cover
source tokens only. They exclude helper expansion, graph size, runtime
and any messages needed to write or repair the program.

With tiktoken 0.12.0 and both vocabularies cached locally, use absolute
paths to the compiler and a private scratch directory.

```sh
python3 -IB benchmarks/cross-language-v1/source_tokens/ordinals.py \
  --compiler "$SPX" --scratch "$SCRATCH" > "$SCRATCH/ordinals.json"
```

## What the remaining tokens are

Each row removes one construct from the 41 short programs (one input per task)
and counts the difference. The shortened texts are hypothetical and were not
compiled.

| Construct | Programs | Tokens | Do the competitors pay it? |
| --- | ---: | ---: | --- |
| `@id` lines of other functions | 28 | 220 | no |
| `-> i64` on `main` | 41 | 82 | yes, except AiLangCore |
| result type of other functions | 26 | 72 | yes, except AiLangCore |
| contract clauses that exclude overflow | 5 | 58 | no, Kōdo omits the bounds |
| a name for an argument that is only borrowed | 8 | 54 | Kōdo names its lists too |
| capacity of a new vector or map | 9 | 35 | no |
| `usize` suffix on literals | 13 | 21 | no |
| mutable copy of a parameter | 2 | 18 | Kōdo partly |
| `as i64` on a length or index | 6 | 16 | no |
| semicolons | 23 | 14 | Kōdo no; Thera yes |
| `borrow` and `own` on parameters | 9 | 10 | no |
| length passed beside an owned vector | 1 | 10 | no |
| `@id` line of `main` | 0 | 0 | no |
| `module` header | 0 | 0 | Thera no; Kōdo and AILANG yes |
| `i64` is two tokens, `Int` or `int` one | 0 | 0 | no |
| type annotations of locals | 0 | 0 | none left in these programs |

The empty-list inputs of five tasks still need `let values: Vec<int> = [];`;
the table counts only the first input of each task, which has elements.

## Reproduce

Keep `SCRATCH` on a volume that may run executables. `KODO` is a checkout with
the objects of the revision above, `NODE` the Node executable. All paths are
absolute. The tokenizer cache must exist already; sockets are refused.

```sh
export TIKTOKEN_CACHE_DIR=/absolute/cache
t=benchmarks/cross-language-v1/source_tokens
python3 -B "$t/forms.py" --compiler "$SPX" --kodo "$KODO" --node "$NODE" \
  --scratch "$SCRATCH" --source-commit "$(git rev-parse HEAD)" > local.json
python3 -B "$t/test_forms.py"
```

`--source-commit` is recorded as given; the executable is identified by its
SHA-256.
