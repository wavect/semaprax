# Local review coordination

`coordinate.py` gives two workers an explicit division of a module comparison.
First one checks the before graph and the other checks the after graph. Once
both are available, a worker can compare the selected interface and another
can calculate caller impact. Each task reads snapshots and writes only a
receipt to stdout. Workers can run on separate hosts with identical compiler,
sources and tools. One invocation always runs its compiler children serially.

For the supplied pair, run these steps in order from the repository root.
Set `SPX` and `SSD_TMP` to absolute paths. Use a private, empty scratch folder.
The example deliberately changes a precondition without changing the body.

```sh
dir="$PWD/scripts/graph_review"
review_pair() {
  python3 -I -B "$dir/coordinate.py" --compiler "$SPX" --scratch "$SSD_TMP" \
    --before "$dir/smt_old.spx" --after "$dir/smt_new.spx" \
    --target rates.rate --root rates.rate "$@"
}
review_pair --step before > "$SSD_TMP/old.json" || test "$?" = 3
review_pair --step after > "$SSD_TMP/new.json" || test "$?" = 3
review_pair --resume "$SSD_TMP/old.json" --resume "$SSD_TMP/new.json" \
  --step interface > "$SSD_TMP/api.json" || test "$?" = 3
review_pair --resume "$SSD_TMP/old.json" --resume "$SSD_TMP/new.json" \
  --step impact > "$SSD_TMP/calls.json" || test "$?" = 3
review_pair --resume "$SSD_TMP/api.json" --resume "$SSD_TMP/calls.json"
review_pair --drain
```

The last two commands must yield byte-identical receipts. A completed review
can identify changes. Completion never means the change is compatible. Inspect
the detailed [API](API_DIFF.md) and [caller](IMPACT.md) reports for judgments.
No job text becomes a command. No source, secret, network or model provider
is selected by a receipt.

Without an action the command reports the plan or replays up to two receipts.
Exit 0 means complete, 3 pending, 4 a failed task, and 1 a refused receipt
or invocation. Any failed prerequisite blocks its dependents. To retry a
failed job once, pass `--resume FILE --retry NAME`. Only that job's failure
marker can stand in for its previous observation. A fresh check must produce
the replacement result. Successes always replay and carry no attempt history.
A repeated failure is terminal within that receipt. The coordinator cannot
enforce a global retry budget across new invocations with discarded receipts.

Receipts are capped at 16 KiB. For each receipt the coordinator regenerates
the requested successes with the current tools, validates canonical bytes
and rejects conflicting joins. It checks all input digests again before
returning. This trades compute for a stateless handoff. No long-running
worker, hosted messaging, persistent queue or source publication is involved.

The [local replay](local-coordination.json) finished all four tasks. Both
comparisons selected `rates.rate` and counted one change. The focused live
test regenerated the same bytes via independent task receipts, rejected a
changed root and rejected a forged task state.
