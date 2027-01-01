# Prove the first match

Status: standalone, opt-in local checker. It is not part of the embedded
`semaprax verify --contracts` command and grants no authority.

[first_match_law.py](first_match_law.py) reads one imported `Vec<i64>` search
from the checked joined graph of a Project. It proves that the returned position
is the first match, or replays an input with a wrong answer. The subject is
[examples/first-match](../../examples/first-match/README.md).

Use absolute paths for a trusted Python with `z3-solver==5.5.0.0`, the compiler
and an existing private scratch directory.

```sh
"$PYTHON" -I -B scripts/graph_review/first_match_law.py examples/first-match \
    --search first.search.find-index --compiler "$SPX" --scratch "$TMPDIR" > "$TMPDIR/first.json"
"$PYTHON" -I -B scripts/graph_review/first_match_law.py examples/first-match \
    --search first.search.find-index --compiler "$SPX" --scratch "$TMPDIR" --replay "$TMPDIR/first.json"
```

| Exit | Meaning |
| --- | --- |
| 0 | proved in the stated scope |
| 3 | refuted by a replayed input |
| 4 | incomplete: unsupported loop or predicate, or solver uncertainty |
| 2 | refused: bad input, tool failure, drift or stale receipt |

## What is proved

The checker ignores names and compares the whole checked body with one loop
shape. It reads two facts from it: the initial position, and whether the guard
stops after a match. Any other difference is unsupported.

The induction holds for every length from 0 through 16,777,216 and for an
arbitrary predicate. It covers entry, one iteration, exit, index bounds, 32-bit
`usize` arithmetic and a decreasing distance.

- Present: the position is in bounds, the predicate holds there, and it failed
  at every earlier position.
- Absent: the predicate failed at every position.
- No predicate call follows a match, and the position increases on every
  iteration, so each element is inspected at most once.

The report keeps three kinds of facts apart:

| Field | Content |
| --- | --- |
| `scope.success_path` | The laws above. They apply when every predicate call that the loop makes returns. |
| `predicates[].totality` | `total`, or `can_fail` with an input, over all `i64` values |
| `scope.resource_assumptions` | Allocation and execution fuel, which are assumed |

A predicate that can fail does not weaken the laws. If it fails before a match,
the search fails and returns neither a position nor absence.

## Receipts and replay

A report binds the manifest, every source file, the joined graph, the search, each
predicate passed to it and all call sites, together with the compiler, Python, Z3
and checker files. `--replay` regenerates it and compares every byte, so a changed
predicate or call site makes the receipt stale.

Each replay replaces the entry module in a private copy of the Project. The new
entry imports the same two functions, and the checker requires their graphs to be
unchanged, apart from names and the list of other possible callbacks. The
interpreter must then return the predicted position and input length.

Two wrong searches show why a failed obligation needs a run. Without `!found` in
the guard, two matches return the last position. Starting at 1 reports absence
for a single match.

## Limits

- Only the loop shape in the example, `i64` elements and direct calls that
  pass a named function. Closures and computed predicates are unsupported.
- A predicate has one `i64` parameter, no contracts and a scalar body without
  calls to other functions. At most eight predicates are checked.
- The search and its predicates must be declared outside the entry and test
  modules, and no other module may import the entry. Replay is refused otherwise.
- The Project has at most 15 sources directly in `src/`, no `profile`
  and no dependencies.
- For an input that makes the predicate fail, the replay checks that the
  checked program fails without a result. It does not compare the status code.
- The compiler's graph, ownership checks and `vec_len`, `vec_get` and callback
  semantics are trusted. Callers and backends are not proved. The test
  compares fixed inputs on the interpreter, native C11 and Core Wasm. It does
  not compare failing runs between engines.

## Test

```sh
SPX=/absolute/semaprax TMPDIR=/absolute/scratch \
    "$PYTHON" -B scripts/graph_review/test_first_match_law.py
```

Without `SPX` only the induction tests run. The engine comparison also needs
`node` on `PATH`.
