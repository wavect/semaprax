# Incremental scalar body previews

Use the [local session](SESSION.md) with `--profile body --incremental` to
reuse individually proved scalar functions across edits. The wire protocol,
version rules, byte budgets and exit codes stay the same. The option is off
by default. Other profiles continue to use their existing session behavior.

In a trusted Python process with the [body solver](BODY_PROOF.md) installed,
use absolute `Path` objects for the compiler, saved source and private scratch
directory. Import from this directory.

```python
import edit_packet
from preview_session import Session

session = Session(compiler, before, "body", scratch, incremental=True)
packet = edit_packet.pack(before.read_bytes(), candidate_bytes)
code, full = session.preview(packet, 1)
print(dict(session.stats))
code, compact = session.preview(packet, 2, compact=True, max_bytes=4096)
code, verified = session.preview(packet, 3, prior=full)
```

## What runs for each edit

The compiler receives the restored candidate bytes on every request.
The proof engine and obligation comparison share one freshly checked graph.
The engine validates the complete function and obligation inventories and
binds the source, compiler, graph, revision and proof tools. The session
checks the baseline and tool identities before and after each request and
rechecks the candidate bytes. A refutation must still reproduce through the
interpreter and a fresh trace caller, including a separate graph check.
Each edit recomputes the module verdict and proof delta. A separate cache
holds up to 128 compatible contract rows and 1 MiB of serialized keys and
values. It hashes both checked nodes excluding only their bodies, the
persistent identity, uniqueness mode, work limits and incoming valuation
budget position. A hit restores the exact ending budget position. A caller
cannot free budget by reusing the first rows. Module metadata drift bypasses
this cache. Breaking, inconclusive, added and removed rows are recomputed.
Both caches live inside the same tool-pinned session and commit together.
A contract hit never decides whether a changed body proves.

Only a persistent, pure, call-free function with a proved row and every
obligation proved can enter the cache. Its key hashes the stable ID and
complete canonical checked node, including expression identities, contracts,
bindings and body. It also binds the compiler digest, body engine tool digests
(including Python and Z3) and checked module context. The latter covers
graph metadata other than the revision and the full set of non-function
declarations. An unrelated function edit can preserve a hit. Changes to
the module context invalidate reuse even for an unchanged function.
Missing guarantees, solver uncertainty, unsupported bodies and refutations
are checked again. A whole baseline snapshot is retained only when proved.

The function proof cache holds at most 128 entries and 1 MiB of serialized keys and rows,
excluding Python container overhead. It evicts the least recently used entry
first and skips oversized rows. It retains no solver state. Failed requests
discard pending updates. Closing the session discards the cache. There is no
import or persistence mechanism.

`session.stats` returns a read-only snapshot of local counters. These values
stay out of receipts. Counts include initialization and successful incremental
requests, including responses with a review or refutation decision.

| Field | Meaning |
| --- | --- |
| `contract_hits`, `contract_bytes` | Compatible comparisons reused and retained serialized size |
| `graphs` | Fresh body snapshots, excluding extra trace caller graphs |
| `proofs` | Calls to the scalar function prover, including unsupported functions |
| `hits` | Function proofs reused from this session |
| `evictions` | Rows dropped to meet either cache bound |
| `entries`, `bytes` | Current retained row count and serialized key plus row bytes |

A non-null `prior` always runs the ordinary cold preview on both sides,
including the independent second graph checks. It compares every byte of the
full report and leaves these counters and cache untouched. Keep the same
trusted toolchain and stable filesystem throughout the session. Solver
resource limits can still cause inconclusive results on independent runs.
Local preview evidence grants no edit or publication authority.

## Focused regression

From this directory, set `SPX` to an absolute compiler path and `TMPDIR` to
private SSD scratch. Use the Python environment described in the body guide.

```sh
"$PYTHON" -B -m unittest test_incremental
```

The live cases compare full and compact bytes and decisions against cold
previews. They count actual graph, function proof and replay calls separately
from the session counters. Missing compiler or solver prerequisites cause
skips.

For an ordinary incremental request, the candidate graph invocation hashes the
compiler and checks it against the session identity before execution. The final
session check hashes it again after proof and replay work. The initial session
check still verifies the baseline and analysis tools. Explicit receipt replay
and independent proof generation retain their cold checks. A failed request
never commits pending proof rows. These checks detect persistent tool drift but
do not authenticate the toolchain or eliminate transient filesystem races.

Incremental sessions hash their tool inventory before analysis and again after
comparison, covering graph generation, proof, replay, and contract comparison.
The nested body operation uses the session's checked identity. Independent
proofs and explicit receipt replay retain their own cold checks. Pending cache
transactions copy their LRU containers and counters while sharing immutable
serialized rows. Failed requests discard those pending changes.

## Batch previews

An in-process caller can submit several independent alternatives together.
Use a body session with incremental checks enabled and a proved baseline.
Each packet must be relative to that original baseline. The batch has no
intermediate response. Use ordinary previews for a sequence in which the next
edit depends on the previous answer.

```python
alternatives = [old, candidate_a, candidate_b, candidate_a]
edits = [(edit_packet.pack(old, source), version)
         for version, source in enumerate(alternatives, session.version + 1)]
results = session.preview_batch(edits, compact=True, max_bytes=16384)
for (_, version), (code, wire) in zip(edits, results, strict=True):
    print(version, code, len(wire))
```

Supply a list or tuple of 1–16 pairs. Versions strictly increase across all
batch and ordinary calls. A batch that fits the count limits consumes one
request per item even if it later fails. The combined packet bytes and the
combined restored source bytes have separate 8 MiB limits. Each packet and
restored source also obeys its ordinary limit. The `max_bytes` budget applies
to the **sum** of returned report lengths, counting repeated answers, and
defaults to 4 MiB. Full reports must each fit 4 MiB even in compact mode.

One batch is one local request. It checks baseline, compiler and analysis
tools at both ends. The trusted toolchain and filesystem must remain stable
throughout the batch, since a change restored between checks can escape
detection. An alternative byte-identical to the saved source can reuse the
retained proved graph and proof. Each other new candidate runs its own
compiler graph check and verifies the compiler digest before execution.
The session rechecks staged candidate bytes before releasing any results.
Only exact repeats of a clear candidate can reuse its encoded answer in this
batch. Review and refutation decisions run again, including required witness
replays. No whole candidate reply survives for reuse in a later request.

The session publishes the last version and staged function and contract
cache state only after the entire batch succeeds. Invalid packets, a late
compiler failure, drift or a combined response overflow yield no results or
cache changes. A well-formed response requesting review or showing a
refutation counts as a successful computation. Receipt verification remains
a separate ordinary `preview(..., prior=full)` call that recomputes both
sides. Run `"$PYTHON" -B -m unittest test_preview_batch` in the focused test
environment above.

## One compiler invocation for candidate graphs

Use `session.preview_batch(edits, graph_batch=True)` to submit the distinct
non-baseline alternatives to one `graph --batch-json` process. The default
keeps separate compiler invocations. A batch that only repeats the saved
baseline needs no new graph in either mode.

The process receives a UTF-8 array of source strings, preserving first
occurrence order. The extra framing limits are 10 MiB for the JSON request,
16 MiB per graph including its trailing LF, and 32 MiB for the entire
response. The compiler invocation has a 60-second timeout. The adapter checks
the compiler digest immediately before launching the process, checks file
identity and timestamps across execution, validates the exact request
digest, item count, positions and source hashes, and retains exact graph
bytes only for this batch. The compiler is trusted to compute the correct
graph for each source. As in the separate route, the session checks the
compiler, analysis tools and original file at both ends of the transaction.

Graph reuse applies only to byte-identical sources. A repeated non-clear
proposal goes through proof and comparison again. Each refuted obligation
still needs its independent interpreter and trace replay. The `graphs`
counter tracks body snapshots processed, so it can exceed the number of
distinct graphs sent to this process. No caller-supplied graph is accepted.
An invalid response aborts the transaction. To compare the aggregate path
with separate execution and cold replay, use
`"$PYTHON" -B -m unittest test_graph_batch` in the focused test environment.

## Recheck tool bytes in a warm batch session

A process that already has an incremental body session with a proved
baseline can opt into a bounded accelerator. For example, collect work
counters for a group of already available edit packets.

```python
with session.accelerated() as reads:
    replies = session.preview_batch(edits, graph_batch=True)
print(reads.stats())
```

The same context supports separate compiler calls with the default
`graph_batch=False`. Entry recomputes the original tool inventory and
compares its SHA-256 identities with the session. While reading that
inventory it keeps immutable byte strings for large files, including the
compiler and solver when they fit. The minimum size is 1 MiB per file,
the chunk size is 512 KiB and the total retained payload is at most 256 MiB.
Complete buffered file blocks share one additional 512 KiB comparison
buffer within the scope. Read length is checked before every comparison.
A truncated read cannot reuse stale bytes from the previous block.
Smaller or excess files continue through streaming SHA-256.

During a batch every check on a retained tool opens the file again, reads
each chunk, compares its full contents and checks for trailing bytes. A
short read or change refuses the batch. The previous SHA-256 identity can
be returned only on equality. File size helps allocate the byte budget.
Neither size nor timestamps establish identity. Keep the trusted files
steady throughout the operation as even complete endpoint reads can miss
a change restored between checks.

The scope is private to this logical context and this session's batch
operation. Nesting scopes is refused. A failed batch drops retained bytes
immediately. Leave the failed scope before retrying. Normal exit also
drops all retained bytes. The session keeps the existing transactional
rules for proof rows and versions. Refuted obligations still run the
interpreter and trace. Individual edits and full receipt replay use the
ordinary independent file checks.

The `files` and `bytes` counters record how much was pinned at entry.
`hits` counts successful complete comparisons and `compared_bytes` totals
their payload. `fallbacks` counts streaming hashes on unpinned tools during
accelerated checks. Counters survive exit while `reads.active` becomes
false. None of these counters enters a proof receipt. Use
`"$PYTHON" -B -m unittest test_accelerated` in the focused test environment
above to exercise drift, scope cleanup and live witness replay.

## Keep the comparison compiler resident

The experimental Unix comparison executable provides an explicit
`--preview-worker` protocol. Use that same executable as the session's
trusted compiler for the baseline, the worker and any cold receipt replay.

```python
with session.resident() as reads:
    replies = session.preview_batch(edits)
print(reads.stats())
```

This scope includes the tool-byte checks above. Only the owning session's
fresh batches use the worker. They send one graph request per new
candidate and retain all required interpreter, wrapper-graph and contract
trace checks. A receipt replay still uses separate ordinary invocations.
Combining the worker with `graph_batch=True` is refused. Unsupported
executables fail at startup. No failed request is retried on another path.

The worker starts with a private temporary directory and a minimal
environment. Startup requires an exact `ready` line. The synchronous pipe
protocol accepts up to 4096 requests in increasing sequence starting at one.
Each LF-terminated JSON request carries `seq`, `op`, `source`, `function`
and `args`. The client sends only `graph`, `interpret` or `trace`. An
interpreter call uses a fixed private `probe.spx` copy, rechecked before
removal. Every response includes the sequence, SHA-256 `request` digest
over the original frame including LF, exit `code` and exact output `data`.
Request and response frames have limits of 8 and 32 MiB respectively.
Existing per-command output limits still apply. Startup and each full
write/read exchange have separate 60-second deadlines.

Frame errors, worker death, unsolicited output, changed inputs and
interpreter disagreement abort the batch before session state commits.
The client closes the pipes and removes temporary storage on exit. Counters
`worker_graph`, `worker_interpret` and `worker_trace` count accepted replies
for the respective operations. These measurements cover the private
comparison executable only. Set `SPX_PREVIEW_WORKER` to its absolute path
and run `"$PYTHON" -B -m unittest test_resident` for the focused checks.

### Start the worker before checking the baseline

To include the first graph in the same process, use the scoped constructor
with absolute paths to the comparison compiler, baseline and private scratch
directory.

```python
with Session.open_resident(compiler, before, scratch) as (session, reads):
    replies = session.preview_batch(edits)
```

This checks the compiler bytes before and after the single launch. While
the worker initializes its compiler, the parent reads the baseline,
inventories the solver and checks tool identities. The startup deadline
includes that work. The first request waits for the ready line, rechecks
the executable and rejects unsolicited output before sending source.
Before readiness, up to four scoped threads format fixed character, string,
unary and Boolean expressions as the launching thread builds a fixed
integer graph. Independent renderer caches still perform their ordinary
derivation and replay. A rejected thread allocation runs that check inline.
All started threads join and the worker checks all results before it sends
the readiness line. User proposals still run in order on one thread.
The [startup experiment](../../benchmarks/cross-language-v1/vera/PARALLEL.md)
uses `--preview-worker-serial` to run the same checks sequentially.
The ordinary incremental body constructor proves the baseline through the
live worker. An unproved baseline refuses entry and releases the worker.
On entry the graph counter includes one baseline request. Later batches
use the same process and the same byte inventory. Only the constructor
and the owning session's fresh batches activate the worker route. Calls
between batches and independent receipt verification use ordinary file
reads and compiler invocations. Leaving the scope clears acceleration and
closes the worker.
