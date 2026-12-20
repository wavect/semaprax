# Explain impossible scalar preconditions

`contradiction.py` examines one persistent function in an independently
checked source. It uses the bounded, pure scalar body profile and requires
that the ordinary body proof first establish an impossible input domain.
It reports checked clause IDs and zero-based requirement indices.

```sh
explain() {
  "$PYTHON" -I -B scripts/graph_review/contradiction.py \
    --compiler "$SPX" --source "$SOURCE" --scratch "$SCRATCH" \
    --root "$STABLE_ID" "$@"
}
explain > "$SCRATCH/contradiction.json"
explain --verify "$SCRATCH/contradiction.json" --compact --max-bytes 4096
```

Use absolute trusted tool and source paths and private scratch. `explained`
(exit 0) identifies a deterministic subset-minimal core. Other cores may be smaller. For each member, `necessity` gives an argument model for
the remaining core after that member is removed. `satisfiable` (exit 0) means
the ordinary proof found an admitted input. `inconclusive` (exit 4) includes
unsupported terms, safety failures, and solver unknown. Invalid inputs,
drift, stale receipts and output limits refuse with no report (exit 2).

The deletion pass examines requirements left to right. Every trial rechecks
that each retained requirement evaluates safely under its retained prefix;
it does not silently retain a removed guard. After reduction, a separate pass
rechecks that the core is unsatisfiable and each single deletion is satisfiable
and safe, recording each model. Any unanswered or unsafe trial gives no core.
At most eight requirements are considered. Each solver query uses the body
proof timeout and resource limits. A different limit or model can affect
results and exact replay.

The call-profile [core attribution](call_proof.py) already implements a
left-to-right deletion pass for expanded call-tree premises. This opt-in scalar
body profile adds retained-prefix safety checks and explicit models for every
single deletion. It does not change call-profile results.

The full receipt embeds the independently regenerated body proof and its
source, checked graph, compiler and tool bindings. `--verify` regenerates and
compares the complete receipt byte for byte. Compact output includes its full
receipt digest but cannot itself be replayed as evidence. Both forms have a
4 MiB ceiling and honor the selected byte budget without truncation. This local analysis grants no publication authority.
