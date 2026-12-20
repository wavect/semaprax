# Checked graph effect-site review

This standalone, opt-in audit asks the selected compiler for a graph of one
exact saved module. It reports declared effects on reachable functions,
individual recognized operation-expression IDs and shortest static call paths.
Its call graph comes from expression occurrences. It does not count the
compiler's deduplicated `calls` set as occurrences. An explicitly unreachable
function is outside the root's inventory. Static sites include dead branches
and are not observations that the operation was executed.

The separately reported upper bound is for **entries to modeled SEMAPRAX host
operations**, by declared effect, in the closed graph and expression profile
implemented by `effects.py`. The profile covers scalar/byte-array operations,
straight-line code, conditionals and acyclic direct calls, and recognizes only
the listed stdout/stderr operations. Both operands of a short-circuit expression
are counted, and each branch is bounded by the maximum of its alternatives.
Argument expressions and contract expressions participate in the bound.
Repeated calls to the same helper multiply its bound. These choices may
conservatively overcount, including for failure or unreachable paths.

Loops, recursion, unsupported graph or expression shapes, unknown operations,
imports, effectful ownership or cleanup and count-limit overflow yield
`unknown` or a refusal. Import sites distinguish `required_authority` from
the declared `effects`. This analysis counts possible operation entries.
Bytes, syscalls, time, finalizers and runtime traces fall outside the model.
The review cannot enforce AILANG-style dynamic budgets or grant authority.
An `above_static_limit` verdict means the conservative bound exceeds the
policy. A runtime violation may never occur.

The limits file is a nonempty JSON object of effect names to nonnegative
integer maxima (maximum 256 entries, each at most one million). Missing effect
names impose no policy. Every requested name receives either
`within_static_limit`, `above_static_limit`, or `unknown`. Only `process.stdout.write`
and `process.stderr.write` can receive numeric bounds. Other keys, including
misspellings, return `unknown`. An absent modeled effect receives zero only
for a complete analysis. The model/compiler, graph, source, effect limits and analysis tools are
bound to digests and rechecked. The compiler and filesystem are trusted.

This example models one stdout call using private scratch files.

```sh
export SPX=/absolute/path/to/semaprax
export SEMAPRAX_EFFECTS_SCRATCH='/Volumes/Extreme SSD/path/to/existing/scratch'
cat > "$SEMAPRAX_EFFECTS_SCRATCH/effect-demo.spx" <<'SPX'
module test.stdout_transcript;
permit { process.stdout.write }
@id("app.main")
fn main() -> i64 uses { process.stdout.write } {
    let data = [65u8, 0u8, 66u8];
    let view = array_as_slice(data);
    let written = stdout_write(view);
    if written == 3usize { 7 } else { 0 }
}
SPX
printf '%s\n' '{"process.stdout.write":1}' > "$SEMAPRAX_EFFECTS_SCRATCH/effect-limits.json"
python3 -I -B scripts/graph_effects/effects.py --compiler "$SPX" \
  --source "$SEMAPRAX_EFFECTS_SCRATCH/effect-demo.spx" --root app.main \
  --limits "$SEMAPRAX_EFFECTS_SCRATCH/effect-limits.json" \
  --scratch "$SEMAPRAX_EFFECTS_SCRATCH" > "$SEMAPRAX_EFFECTS_SCRATCH/effect-receipt.json"
python3 -I -B scripts/graph_effects/effects.py --compiler "$SPX" \
  --source "$SEMAPRAX_EFFECTS_SCRATCH/effect-demo.spx" --root app.main \
  --limits "$SEMAPRAX_EFFECTS_SCRATCH/effect-limits.json" \
  --scratch "$SEMAPRAX_EFFECTS_SCRATCH" --verify "$SEMAPRAX_EFFECTS_SCRATCH/effect-receipt.json" --brief 4096
SPX="$SPX" SEMAPRAX_EFFECTS_SCRATCH="$SEMAPRAX_EFFECTS_SCRATCH" \
  python3 -I -B -m unittest discover -s scripts/graph_effects -p 'test_*.py'
```

The compiler is invoked directly in the requested scratch directory with a
60-second timeout and bounded stdout/stderr. Only graph generation occurs.
`--verify` recomputes from live inputs and compares the exact full receipt. Briefs are output projections and never replay inputs. The brief keeps policy,
all unknown reasons, the full-report digest, and site and omission counts.
Exit 0 means every requested limit is within the known static bound. Exit 3 means
at least one above-limit/unknown outcome. Exit 1 means refusal (e.g. unsupported
graph schema, malformed inputs, compiler failure, timeout, drift or stale
receipt). Exit 2 means invalid CLI syntax. No output authorizes a gate skip.

## Minimum entries on normal return

Supply `--minimums /absolute/min.json` alone or alongside `--limits`.
The files use the same nonempty JSON object format, for example
`{"process.stdout.write":1}`. At least one policy is required.
A minimum greater than the corresponding maximum is a request error.
The full receipt binds each supplied file separately. Use the same flags
on replay. The brief keeps both decision lists.

`bound.normal_return_lower` only concerns evaluations of the selected
root that return normally under the admitted source semantics. It counts
a modeled host operation when reached, independently of any policy file.
Consecutive expressions and argument evaluations add. A call adds its
callee's bound on each occurrence. A conditional contributes its condition
and the smaller per-effect bound from its branches. A short-circuit right
operand or a contract expression may contribute to the upper bound only.
Unsupported constructs make both bounds unknown. No lower bound here
establishes termination, successful I/O or a minimum along failing paths.

| Minimum decision | Meaning |
| --- | --- |
| `meets_static_minimum` | Every normal evaluation in the model enters at least this many operations |
| `impossible_static_minimum` | Even the upper bound falls short |
| `inconclusive` | The minimum lies above the lower bound and at or below the upper bound |
| `unknown` | The selected model or requested effect lacks a bound |

Only the first decision can pass. The other three exit 3, as does a
maximum that cannot be discharged. The [paired budget trial](../../benchmarks/cross-language-v1/ailang/budgets/README.md)
exercises minimum-only and combined policies against a checked source.

## Separate file-read site inventory

`fs_sites.py` is a separate `semaprax.fs-read-sites.v1` receipt. It does not
change the existing effect-budget receipt or its modeled operations. It walks
the checked reachable call graph and recognizes only the exact compiler-owned
`core.host.file-read-text` call with its owned String result, one borrowed str
argument and exact declared `fs.read` effect. It reports static expression IDs
and shortest checked call paths. Near-prefixes and `filesystem.read` do not
match or grant `fs.read`. Unrecognized expressions, calls, loops or unexamined
graph declarations are explicitly listed as unknown. Even when the inventory
is complete, the numeric bound remains `unknown`. The report cannot establish call counts,
syscalls, actual file reads, grants, or runtime budget enforcement.

```sh
SPX="$CARGO_TARGET_DIR/debug/semaprax"
python3 -I -B scripts/graph_effects/fs_sites.py --compiler "$SPX" --source "$SOURCE" \
  --root app.main --scratch "$SSD_TMP" > "$SSD_TMP/fs-sites.json"
python3 -I -B scripts/graph_effects/fs_sites.py --compiler "$SPX" --source "$SOURCE" \
  --root app.main --scratch "$SSD_TMP" --verify "$SSD_TMP/fs-sites.json"
SPX="$SPX" python3 -I -B -m unittest discover -s scripts/graph_effects -p test_fs_sites.py
```

The compiler is invoked only to generate the checked graph. No user program is
executed. Source, compiler, graph and receipt are bound and freshly checked.
Unknown operations cannot turn absence of sites into proof of zero reads.
