# Plan a bounded filesystem test set

Use this opt-in review tool to choose which candidate roots to investigate
when the budget cannot accommodate every root. It analyzes retained static
calls, including contract calls and potentially dead branches. It never
executes a test, opens a path from the program, grants permissions or
authorizes skipping a gate. A selected site has a static witness only.

## Try it

Use Python 3.11+, an absolute trusted SEMAPRAX compiler path in `SPX` and
an empty private scratch directory in `SCRATCH`. From the repository root,
copy the source literal used in the [live regression](test_capability_paths.py)
and give each candidate an explicit allowance.

```sh
python3 -I -B - "$SCRATCH/module.spx" <<'PY'
from pathlib import Path
import sys
sys.path.insert(0, str(Path("scripts/graph_review").resolve()))
from test_capability_paths import SOURCE
Path(sys.argv[1]).write_text(SOURCE)
PY
printf '%s\n' '{"filesystem.run":["fs.read","fs.write"],"filesystem.leaf":["fs.read"]}' > "$SCRATCH/allow.json"
set -- --compiler "$SPX" --source "$SCRATCH/module.spx" --policy "$SCRATCH/allow.json" --scratch "$SCRATCH" --budget 1
python3 -I -B scripts/graph_review/fs_test_plan.py "$@" > "$SCRATCH/full.json"
python3 -I -B scripts/graph_review/fs_test_plan.py "$@" --compact > "$SCRATCH/brief.json"
python3 -I -B scripts/graph_review/fs_test_plan.py "$@" --compact --verify "$SCRATCH/brief.json" --max-bytes 512
```

In this example both roots reach one read and one write through
`filesystem.leaf`. The leaf as an entry point lacks the write allowance.
The plan excludes that whole candidate and chooses `filesystem.run`.
Each policy entry applies independently to the entire call slice of that
entry point. A local Darwin arm64 run produced 2,118 bytes in full and
377 bytes in compact form, including LF.

## How to read the plan

The policy is a JSON object mapping unique persistent function IDs to
arrays of distinct allowed tokens. Candidates must take no arguments and
return `bool`. The caller supplies the IDs. The tool does not discover
Project tests. Module permits, declarations and allowances must stay
within `fs.read` and `fs.write`. For each candidate, `required` combines
the effects declared throughout its reachable slice with all operations
in that slice. Any `excess` excludes the entire candidate.

The optimizer examines at most 65,536 subsets of up to 16 candidates.
It maximizes the number of distinct reachable sites within the requested
budget. Ties favor fewer allowed root and effect pairs, then fewer roots,
then the lexicographically first list of IDs. A candidate adding no new
site cannot improve these objectives. The score counts each listed
allowance once per chosen root, even if the corresponding operation does
not occur. This is a finite selection criterion, independent of runtime
cost and actual branch coverage.

Each full plan assigns a state to every compiler-emitted filesystem site.

| State | Interpretation |
| --- | --- |
| `selected` | At least one chosen root reaches it. |
| `budget` | An eligible root reaches it, but the chosen set misses it. |
| `policy` | Only excluded roots reach it. |
| `unreachable` | No supplied candidate reaches it. |

Each root's `sites` array indexes the full site's table from zero.
Follow its `parent` links from the site's owner to the root to recover
a shortest static call witness. Sorted breadth-first traversal breaks
ties and terminates on cycles. Site indices and expression IDs belong
to the checked revision only.

Exit 0 means every site in a nonempty inventory has a planned witness.
Exit 4 emits the plan with outstanding omissions or an empty site inventory.
An empty policy can never give exit 0. Exit 1 indicates refusal and
exit 2 indicates invalid syntax. No exit status certifies passing tests.

## Replay and limits

The [checked capability paths](CAPABILITY-PATHS.md) graph profile applies.
Source and policy are each bounded to 1 MiB, the checked graph to 16 MiB,
the full report to 4 MiB and function and filesystem expression IDs to
256 UTF-8 bytes. The budget is 0 through 16. The checker allows at most
4,096 graph nodes, 4,096 sites and one million total node and outgoing
edge visits across candidate traversals. Unsupported shapes and exceeded
bounds refuse. The byte budget applies to the selected output including LF.

Both modes generate two fresh matching compiler graphs and recheck input
and tool bytes. The full report binds the compiler, source, policy, graph,
revision, budget and local tool digests. The compact summary includes the
digest of that report. Supply a receipt in the same mode for `--verify`.
The tool compares exact bytes and never takes paths or authority from a
receipt. It assumes a trusted compiler and stable files during analysis.
It cannot rule out edit-and-restore races.

For the focused suite, set `TMPDIR` to a private scratch directory.

```sh
SPX="$SPX" TMPDIR="$SCRATCH" python3 -I -B -m unittest discover -s scripts/graph_review -p test_fs_test_plan.py -v
```
