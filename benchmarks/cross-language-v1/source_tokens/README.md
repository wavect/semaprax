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
| 20 Kōdo tasks | 80 | 11,407 | 10,365 | 8,840 | 7,715 | 13,325 | rfunix/kodo `a39961b47` |
| 6 Thera functions | 6 | 430 | 419 | 395 | 319 | 366 | thera-lang/thera `f2e29dbda` |
| 14 AiLangCore programs | 14 | 1,603 | 997 | 802 | 707 | 1,866 | AiLangCore/AiLang `4d7b14311` |
| AILANG calendar | 1 | 202 | 190 | 189 | 170 | 185 | sunholo-data/ailang `154bc3aa5` |
| Kōdo tasks, functions only | 20 | – | 1,797 | 1,497 | 1,336 | 1,653 | rfunix/kodo `a39961b47` |

A complete Kōdo file carries a `meta` block, so the last row compares the
functions with their contracts alone. Ten of its Kōdo counts come from the
receipt; the ten collection counts were made here from the same revision, as was the AILANG
count from the committed `calendar.ail`.

Without spaces that separate no words, the six Thera functions take
288 tokens and the short SEMAPRAX programs 333. `fmt --compact` prints the
explicit form in 323.

A program without `@id` runs with the warning `SPX-S103`: its identity then
changes when the function is renamed.

## Per task

Kōdo rows add up the tokens of all inputs of the task; "function" is one
function with its contracts.

| Task | Explicit | Short | Competitor | Function: short | Function: Kōdo |
| --- | ---: | ---: | ---: | ---: | ---: |
| Kōdo v001 | 338 | 334 | 436 | 56 | 43 |
| Kōdo v002 | 404 | 392 | 543 | 67 | 69 |
| Kōdo v003 | 316 | 312 | 452 | 49 | 46 |
| Kōdo v004 | 410 | 406 | 478 | 71 | 53 |
| Kōdo v005 | 376 | 372 | 410 | 64 | 33 |
| Kōdo v006 | 348 | 344 | 492 | 61 | 60 |
| Kōdo v007 | 528 | 428 | 548 | 82 | 74 |
| Kōdo v008 | 544 | 444 | 652 | 83 | 97 |
| Kōdo v009 | 424 | 420 | 520 | 77 | 66 |
| Kōdo v010 | 574 | 574 | 722 | 117 | 117 |
| Kōdo v011 | 446 | 361 | 607 | 53 | 56 |
| Kōdo v012 | 494 | 389 | 783 | 60 | 99 |
| Kōdo v013 | 494 | 389 | 783 | 60 | 99 |
| Kōdo v014 | 524 | 432 | 716 | 67 | 82 |
| Kōdo v015 | 450 | 396 | 639 | 61 | 63 |
| Kōdo v016 | 312 | 308 | 446 | 48 | 45 |
| Kōdo v017 | 289 | 243 | 435 | 39 | 43 |
| Kōdo v018 | 801 | 677 | 960 | 126 | 138 |
| Kōdo v019 | 1105 | 845 | 1321 | 122 | 157 |
| Kōdo v020 | 1188 | 774 | 1382 | 134 | 213 |
| Thera bucket | 69 | 65 | 61 | – | – |
| Thera clip | 62 | 60 | 54 | – | – |
| Thera factorial | 64 | 62 | 55 | – | – |
| Thera gcd | 70 | 68 | 60 | – | – |
| Thera guarded | 73 | 71 | 64 | – | – |
| Thera squares | 81 | 69 | 72 | – | – |
| AiLangCore sum | 70 | 69 | 134 | – | – |
| AiLangCore map_absent | 101 | 73 | 223 | – | – |
| AiLangCore map_empty_count | 38 | 36 | 90 | – | – |
| AiLangCore map_member | 101 | 73 | 223 | – | – |
| AiLangCore map_missing | 95 | 67 | 208 | – | – |
| AiLangCore map_negative | 61 | 51 | 140 | – | – |
| AiLangCore map_replace_count | 93 | 64 | 195 | – | – |
| AiLangCore map_replace_get | 95 | 67 | 208 | – | – |
| AiLangCore map_utf8 | 81 | 62 | 177 | – | – |
| AiLangCore text_count | 32 | 31 | 46 | – | – |
| AiLangCore text_octet | 35 | 34 | 57 | – | – |
| AiLangCore text_prefix | 85 | 76 | 62 | – | – |
| AiLangCore text_repeat | 79 | 69 | 55 | – | – |
| AiLangCore text_width | 31 | 30 | 48 | – | – |
| AILANG calendar | 190 | 189 | 185 | – | – |

Two recorded AiLangCore text programs, `astral` and `past`, are left out: they
do not build at that revision. SEMAPRAX needs an imported module for them.

## What the remaining tokens are

Each row removes one construct from the 41 short programs (one input per task)
and counts the difference. The shortened texts are hypothetical and were not
compiled.

| Construct | Programs | Tokens | Do the competitors pay it? |
| --- | ---: | ---: | --- |
| `@id` line of `main` | 41 | 251 | no |
| `@id` lines of other functions | 28 | 220 | no |
| `module` header | 41 | 188 | Thera no; Kōdo and AILANG yes |
| `-> i64` on `main` | 41 | 123 | yes, except AiLangCore |
| `i64` is two tokens, `Int` or `int` one | 41 | 120 | no |
| result type of other functions | 26 | 98 | yes, except AiLangCore |
| contract clauses that exclude overflow | 5 | 58 | no, Kōdo omits the bounds |
| a name for an argument that is only borrowed | 8 | 54 | Kōdo names its lists too |
| capacity of a new vector or map | 9 | 36 | no |
| `as i64` on a length or index | 6 | 22 | no |
| `usize` suffix on literals | 13 | 21 | no |
| mutable copy of a parameter | 2 | 18 | Kōdo partly |
| semicolons | 41 | 14 | Kōdo no; Thera yes |
| `borrow` and `own` on parameters | 9 | 10 | no |
| length passed beside an owned vector | 1 | 10 | no |
| type annotations of locals | 0 | 0 | none left in these programs |

The empty-list inputs of five tasks still need `let values: Vec<i64> = [];`;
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
