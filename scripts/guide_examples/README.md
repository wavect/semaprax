# Compiler-bound guide examples

Search only the quick-reference examples embedded in a caller-selected trusted
compiler. This is not a full example corpus or evidence of execution on any
backend. Use an existing SSD scratch directory:

```sh
python3 -I -B scripts/guide_examples/search.py --compiler "$SPX" --scratch "$SSD_TMP" --query recursion --full > "$SSD_TMP/examples.json"
python3 -I -B scripts/guide_examples/search.py --compiler "$SPX" --scratch "$SSD_TMP" --query recursion --verify "$SSD_TMP/examples.json" --max-bytes 8192
SPX="$SPX" python3 -I -B -m unittest discover -s scripts/guide_examples -p test_search.py
```

The literal case-insensitive query matches a heading or complete source block.
Unmarked examples are checked for validity and canonical formatting by the same live compiler
before release. `--mode diagnostic` instead selects marked expected-error
examples and requires their exact compiler diagnostic; they are not valid
programs. A request exceeding the 32-match cap refuses; narrow the query.

The full receipt binds compiler, guide, query and exact sources. Each bounded
page contains complete rows, full count, offset and a `next` cursor bound to
that receipt's digest. Pass the cursor with `--after`; stale, out-of-range, malformed
or too-small requests refuse. The byte limit includes LF. `--verify` accepts
only the exact full receipt and compares it with a fresh recomputation before
either output form. No receipt supplies a path or command. Exit 0 means the
read-only discovery completed, 1 means refusal, and 2 means invalid CLI use.
The compiler and filesystem are trusted; no example is executed and no
capability, build, modification or deployment authority is granted.

## Runnable local supplement

`--catalog` opts in to three locally maintained canonical examples in
`examples/`: floating-point records and precision, unsigned `usize`
arithmetic with a bounded ring-buffer index, and consuming iterator
map/filter/fold to sum doubled positive readings. These adapt patterns from
`examples/floats.spx`, `examples/useful_data_usize_v1.spx` and
`examples/iterator-operations.spx` into independent runnable lessons. They supplement the
compiler-embedded guide; the default guide-only interface is unchanged.

```sh
python3 -I -B scripts/guide_examples/search.py --compiler "$SPX" --scratch "$SSD_TMP" --catalog --query 'Floating-point records and precision' --max-bytes 8192
SEMAPRAX_EDITOR_BUFFER_TMP="$SSD_TMP" SPX="$SPX" python3 -I -B -m unittest discover -s scripts/guide_examples -p test_search.py
```

The opt-in receipt and each page bind a digest over the full fixed supplement,
including headings and source bytes. Each selected example is freshly checked
and formatting-checked with the selected compiler; the entire supplement is
read again before publication to detect drift. Receipt verification rejects a
changed supplement, including a change in a row outside the current query.
The focused live test independently runs each exact catalog source and checks
its expected output (`7`, `0`, and `10` respectively); search itself never
executes examples. This is local source evidence, not a compiler-embedded
catalog or a claim about other backends.
