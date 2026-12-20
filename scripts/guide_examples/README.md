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

## Diagnostic-bound lessons and complete sections

`context.py` offers two opt-in projections. A diagnostic request copies the
explicit source into SSD scratch, runs the selected compiler's structured
check, and requires the requested error code. It selects all marked guide
examples for that exact code and any positive examples under the same heading,
then rechecks them. The source hash, compiler and complete guide are bound to
the receipt; the original source is re-read before output. An example is
illustrative and is not a proposed repair to the supplied source.

```sh
python3 -I -B scripts/guide_examples/context.py --compiler "$SPX" --scratch "$SSD_TMP" --source "$ABSOLUTE_SOURCE" --code SPX-P220 --max-bytes 65536 > "$SSD_TMP/lesson.json"
python3 -I -B scripts/guide_examples/context.py --compiler "$SPX" --scratch "$SSD_TMP" --source "$ABSOLUTE_SOURCE" --code SPX-P220 --max-bytes 65536 --verify "$SSD_TMP/lesson.json"
python3 -I -B scripts/guide_examples/context.py --compiler "$SPX" --scratch "$SSD_TMP" --section 'Bounded recursion' --max-bytes 65536
```

A section includes its whole narrative and nested subsections until the next
heading of the same or higher level. Its code blocks are freshly checked;
narrative is bound to the embedded guide but is not semantically verified.
An error code appearing under more than one heading, or under a repeated heading,
refuses as ambiguous. Duplicate headings, malformed or duplicate diagnostic
responses, malformed examples, missing errors, drift and a byte budget
that cannot hold the entire result refuse. These receipts are complete and do
not provide paginated partial sections. `--verify` requires exact byte equality
after a fresh check. As with search, the trusted compiler and stable filesystem
are assumptions; edit-and-restore races are not prevented.

## Compare a historical search receipt

```sh
python3 -I -B scripts/guide_examples/compare.py --compiler "$SPX" --scratch "$SSD_TMP" --historical "$SSD_TMP/examples.json" --max-bytes 65536
```

The comparison accepts a structurally valid canonical v1 full search receipt,
replays its query with the selected compiler, and reports changed rows by
position. Reordering therefore appears as changed rows, not inferred identity.
Historical content and compiler hashes are untrusted claims: the comparator checks
canonical structure, query/row consistency and digest syntax and recomputes
source digests, but cannot prove that an old compiler produced the receipt. A
current guide with no examples still reports removal of all historical rows. Current examples are freshly checked.
The report is read-only and refuses rather than truncating an oversized result.

Run the focused controls and optional installed-compiler cases using SSD scratch:

```sh
TMPDIR="$SSD_TMP" SEMAPRAX_EDITOR_BUFFER_TMP="$SSD_TMP" SPX="$SPX" \\
  python3 -I -B -m unittest discover -s scripts/guide_examples -p 'test_*.py'
```

Diagnostic lessons include the live matching compiler messages and help
under `diagnostics`. The separate `related_rules` list preserves matching
rows from the installed diagnostic index, including multiple alternatives
for a single code. These are possible explanations. Only a fresh check
can tell whether a particular source edit works.

Use `--section "Bounded recursion" --compact` for
`semaprax.guide-context-compact.v1`. The entire section and validation
metadata remain in the receipt. Each example's source occurs in the
section and is omitted from the corresponding metadata row. Re-extract
the code blocks in order and compare their digests, or use `--verify`
with the same options. Full and compact receipts cannot replace each other.
