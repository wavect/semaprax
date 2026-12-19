# rattle-list: proved accumulator reversal and routine proof-step generation

This opt-in experiment leaves the LAW-08 proof module, compiler and defaults
unchanged. The CLI asks an explicitly named compiler for a graph over an
exact source snapshot before proving or replaying. It checks all four
declaration IDs. The independent translator and Lean kernel check the list
model. Their conclusions depend on that translation.

## Local decision for #1020

All 44 static, kernel and backend tests passed with Lean 4.34.0, clang and
Node. The routine grammar established the five protected goals. The first
unresolved goal required generalization of the accumulator. One stored step
unblocked the remaining goals, and all ten passed full replay. Attempts to
cite a circular lemma or remove an axiom report failed.

Across three paired runs the median kernel times were 2.472 s with search and
0.219 s for the hand module. The search tried 32 candidates representing 813
lexical tokens, kept 158 generated tokens and consumed 30 supplied tokens.
The hand module used 50 authored tokens for the new goals. The harness made
zero model requests in both arms. External authoring effort is unknown.
These lexical counts cannot establish a provider saving. Search exceeded the
time threshold in every pair. Keep automation experimental.

The [local measurements](comparison.json) separate common setup from kernel
and wall time. Every proof module remains unapproved. The fixed theorem names
identify facts within this experiment. They have no strict-law evidence role.

## What is added

`source/rattle-list.spx` is generated from a fixed template. It holds:

- the LAW-08 reference `list.append` and `list.reverse`, copied byte for byte
  from `tests/fixtures/law08-immutable-list.spx`;
- `list.reverse_onto(input, acc)`, which recurses on the visibly smaller tail
  with `list_cons(head, acc)`;
- `list.reverse_fast(input) = reverse_onto(input, list_nil())`.

All four use the existing immutable `List<i64>` carrier. The new closed proof
profile `semaprax.rattle-list-accumulator-i64.v1` (`spxlist.py`) is separate
from LAW-08's profiles. It accepts only explicit-ID, pure, all-`List<i64>`
declarations. Each body must be either one terminal `list_uncons` match or a
call. Self-calls are allowed only in the Cons arm, with the tail binder in the
matched position. Callees must be declared earlier. Anything else is refused
before Lean runs. The compiler's `semaprax check` remains the admissibility
authority; this profile can only refuse more.

## Static evidence (kernel)

- **Definitions are generated, not hand-written.** Lean `List Int` definitions
  come from the authenticated parse. The generated `append`/`reverse` text
  must equal the immutable-profile text in `src/proof_export/list_induction.rs`
  byte for byte (`reference_definition_drift` otherwise).
- **Statements are fixed.** `proof/statements.json` fixes ten statements, pinned
  in `pins.json`. The five protected LAW-08 statements must appear verbatim in
  the Rust exporter. The new statements are:
  - `reverse_onto_eq : reverse_onto input acc = reverse input ++ acc` (the
    helper against the reference);
  - `reverse_fast_eq : reverse_fast input = reverse input`;
  - `reverse_fast_spec`, `reverse_fast_length` and `reverse_fast_involution`,
    which reuse the protected laws.
- **Hand mode** combines the five pinned LAW-08 tactics with
  `proof/hand-module.json`. One Lean document is checked, and every theorem
  needs its own `#print axioms` line with standard axioms only.
- **Certificate** (`semaprax.rattle-list-certificate.v1`): binds the source,
  the reference fixture, the protected module, the statements, the
  definitions, the proof module, the Lean document, the theorem-to-law IDs and
  the coverage. It is marked `review: unreviewed_candidate`. Replay rechecks
  every byte before a fresh kernel run. A different current module is refused
  before Lean starts (`module_differs_from_certificate`), so approval cannot
  transfer between modules.

### Proof-step automation (`auto.py`)

The routine grammar has at most 6 candidates per goal: `simp` over checked
predecessors, `simp` that also unfolds the definitions the goal uses, and
plain structural induction on each list binder.

- **One Lean process per goal.** Each candidate is a distinct theorem, and a
  candidate counts only if its lines have no error or `sorry` and its axiom
  report is standard.
- **Residuals.** Unsolved goals become residuals. Each one lists the exact
  available lemma IDs and types, the attempts made, and a triage verdict:
  - `refuted` with a concrete witness from a fixed small-list `#eval`;
  - `exhausted_search` when no counterexample was found;
  - `unknown` otherwise.

  Triage never proves anything.
- **Supplied steps.** `proof/supplied-steps.json` may only supply residual
  goals. A step for a goal the search solved is refused, and so is any
  citation of a non-predecessor theorem (`circular_lemma`). The policy also
  rejects `#`, `sorry`, `axiom`, `set_option`, imports, `native_decide`, tabs
  and non-ASCII.
- **Replay before certification.** A complete generated module still goes
  through the full certificate replay.
- **Caps.** Candidates, kernel processes (48), wall time (300 s per process)
  and output bytes (1 MiB) are all capped.

The routine grammar has no generalization step,
so `reverse_onto_eq` remains a genuine `exhausted_search` residual until
the supplied `induction input generalizing acc` step is added.

`prove --mode compare` measures:

- generated, supplied and attempted proof tokens;
- supplied steps and harness model requests (always 0; the supplied file is the
  only agent input);
- kernel seconds, proof bytes and wall time, against the hand module.

Fixed rule: automation "saves" only if its supplied tokens are fewer than the
hand tokens for the new goals **and** its kernel time is at most 3x the hand
replay. Otherwise the verdict is `retain_as_experiment`. Defaults never
change.

## Dynamic evidence (backends)

`bench.py` builds each program from the authenticated fixture declarations,
plus a chunked input builder and an order-sensitive `i64` fingerprint. Chunks
hold 32 elements, which keeps nesting under the 128-level limit and `cat`
recursion depth at 32 or less. It runs:

- **Interpreter:** `semaprax run --json --max-steps`; records real fuel steps.
- **Native C at O0 and O2:** `semaprax build --target native` through an
  explicit clang shim. The CLI hardcodes `-O2`; the shim substitutes the level,
  keeps `-Werror`, records the C source digest, and execs the caller's clang.
- **Closed Core Wasm:** `semaprax build --target wasm`, then
  `wasm_runner.mjs` in the caller's Node. It times in-engine calls and refuses
  any host import outside the existing gate's scalar set.

Each program is checked against a Python `reversed(values)` oracle.
`bench-plan.json` freezes these before any measurement:

- the size ladder, including 0, the region where the 256-frame call depth
  should refuse, 8192, and 8193 (the first spine refusal);
- the repeated and extreme (`i64` min/max) distributions;
- the held-out `lcg` input (seed 1017, size 197).

A `control` program (build plus fingerprint only) attributes refusals and
interpreter steps to the implementation.

The report records:

- results, refusals and their kinds;
- bisected first-refusal sizes per implementation and backend, and the
  largest common size;
- model `cons`/`uncons` counts;
- log-log slopes of interpreter steps;
- elapsed distributions, native peak RSS, Wasm linear-memory bytes and Node
  RSS;
- mutant outcomes.

Physical regressions are reported, not hidden. `fast_default_eligible` is
always `false` here: no default changes from this directory.

## Commands

Run from the repository root. All tool paths must be absolute. Pass the Lean
4.34.0 toolchain binary itself, not an elan proxy.

```sh
# Verify the reviewed pins before every replay
python3 -I proofs/rattle-list/rl.py pins
python3 -I proofs/rattle-list/rl.py fixtures            # byte-exact fixture check

# Static tests (no tools)
python3 -I -m unittest discover -s proofs/rattle-list/tests -p 'test_static.py' -v

# Kernel tests
RATTLE_LIST_LEAN=/abs/path/to/lean RATTLE_LIST_REQUIRE_TOOLS=1 \
  python3 -I -m unittest discover -s proofs/rattle-list/tests -p 'test_kernel.py' -v

# Dynamic tests (quick ladder; clang and node optional but named when absent)
cargo build --locked -p semaprax
RATTLE_LIST_SEMAPRAX="$PWD/target/debug/semaprax" RATTLE_LIST_CLANG=/usr/bin/clang \
RATTLE_LIST_NODE=/abs/path/to/node RATTLE_LIST_REQUIRE_TOOLS=1 \
  python3 -I -m unittest discover -s proofs/rattle-list/tests -p 'test_dynamic.py' -v

# Evidence runs (each --out must be a new directory)
python3 -I proofs/rattle-list/rl.py prove --semaprax "$PWD/target/debug/semaprax" --lean /abs/lean --mode compare \
  --supplied proofs/rattle-list/proof/supplied-steps.json --out /tmp/rl-prove
python3 -I proofs/rattle-list/rl.py prove --semaprax "$PWD/target/debug/semaprax" --lean /abs/lean --mode auto --out /tmp/rl-residual   # exits 1, writes residuals.json
python3 -I proofs/rattle-list/rl.py replay --semaprax "$PWD/target/debug/semaprax" --lean /abs/lean --certificate /tmp/rl-prove/hand-certificate.json
python3 -I proofs/rattle-list/rl.py mutants --lean /abs/lean --out /tmp/rl-mutants
python3 -I proofs/rattle-list/rl.py bench --semaprax "$PWD/target/debug/semaprax" \
  --clang /usr/bin/clang --node /abs/node --out /tmp/rl-bench
```

## Gate mapping

| Requirement | Where |
|---|---|
| Dropped, duplicated, reordered elements; Nil drops `acc` | Kernel: hand module refused, `reverse_onto_eq` refuted with a witness; dynamic: fingerprint mismatch (`mutants`, tests) |
| Wrong recursive argument | Host profile `non_structural_recursion` before Lean; the compiler still accepts it (`test_dynamic`) |
| Length-only implementation | `wrong_order_length_preserving`: `reverse_fast_length` not refuted, `reverse_fast_spec` refuted |
| Changed theorem or proof binding | Pins; `certificate_drift` on statements, law IDs, source or module; `module_differs_from_certificate` |
| Missing axiom report | Real Lean run with one `#print axioms` removed gives `missing_theorem` |
| Circular lemma | `circular_lemma` before any kernel run |
| Linear versus quadratic | Model counts (`n` versus `n(n+1)/2` cons) and interpreter step slopes (dynamic) |
| Domain not shrunk | Bisected `largest_success` per backend: fast must be at least the reference |

## Limitations

- The kernel theorem is over mathematical lists, and the claim covers
  successful execution only. It does not prove lowering, ABI, termination
  under the 256-frame call depth, or the 8192-node spine bound. Mathematical
  equivalence is kept separate from execution and from #1013.
- No tail-call elimination is assumed. `reverse_onto` still uses one frame per
  element, so its admitted domain is expected to match the reference's, not to
  exceed it.
- Backend results cross the scalar boundary as one `i64` fingerprint, not the
  full vector. The fingerprint is order- and length-sensitive, but it is a
  hash.
- Logical `cons`/`uncons` counts come from the Python model of the
  authenticated definitions, not from backend counters. Interpreter steps are
  the only real dynamic logical-work measure.
- Physical memory measures are coarse: native child `ru_maxrss` and Wasm
  linear-memory bytes. Per-node live and total allocation counts are not
  observable without compiler edits.
- The O0 native leg depends on the PATH shim. The CLI itself only builds at
  `-O2`.
- The interpreter's `run` route may refuse these List programs. If so, the
  refusal is recorded and mutant scoring falls back to native or Wasm.
- Triage witnesses are a fixed small set. `exhausted_search` means only that
  no small counterexample was found.
- Generated certificates are unreviewed candidates and carry no approval.
