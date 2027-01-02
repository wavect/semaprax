# Compiler architecture

Status: living internal implementation and trust-boundary map.

Audience: compiler contributors and reviewers.

New contributors can [trace a single edit](../handbook/getting-started/source-tour.md) first.
For the branch that refuses stale evidence, see [strict comparison](LAW-SET-V1.md#experimental-strict-comparison).

Use this page to find the code that owns a behavior and to see where trust
checks happen. It is a contributor map, not a feature catalogue. For other
questions, start here:

- current status: [completion matrix](COMPLETION-MATRIX.md);
- exact protocols and ABIs: their versioned reference documents;
- required checks: [quality gates](QUALITY-GATES.md);
- history: [changelog](https://github.com/wavect/semaprax/blob/main/CHANGELOG.md).

The key rule is separation: readable source, checked meaning, agent reports,
write authority, and target execution are different things. Passing data
between them does not automatically transfer authority.

The test-only `source_reflows::front_pool` module owns the bounded edit-string pool
decoder shared by the source-front readers. Its Python counterpart lives in
`test_v12_view_labels.py`. They reconstruct existing source DATA without adding
source or archive authority; [the source contract](SOURCE-CUSTODY-OVERLAY-V2.md#source-front-edit-string-pool-v1)
owns the exact wire-derived expansion bound and opaque metadata rules.

For a first read, follow [System shape](#system-shape),
[Representations](#representations), and
[Trust boundaries](#trust-boundaries-and-invariants). If you are changing code,
jump to the [repository map](#repository-map),
[module-size rule](#module-size), or
[integration-test harnesses](#integration-test-harnesses). The detailed owner
notes below are for locating an implementation, not a prerequisite for writing
your first program.

`src/workflow_profile.rs` and its `enabled` submodule own the optional
[current-thread workflow observer](WORKFLOW-PROFILING-V1.md). Instrumentation
is absent without its Cargo feature; observations never enter canonical
products or acquire authority. `benches/workflow_observer.rs` and the performance
campaign runner own measurement, exact product comparisons, and host metadata.

The [schema generator](../scripts/json_schema/ANNOTATIONS.md) resolves
bundled identifiers in memory before generating pure SEMAPRAX. Its v4
planner tracks successful applicators at one instance location and
specializes guarded child recursion within the strict reader's depth bound.
Reports bind rule codes to schema locations and helper hashes. They confer
no execution authority.
The [v5 diagnostic profile](../scripts/json_schema/DIAGNOSTICS.md) threads
an ordinal through generated checks and isolates predicate calls. The
offline renderer derives pointers from original document bytes. The live
host command owns the private project and explicit compiler invocation.
The [batch host](../scripts/json_schema/BATCH.md) groups exact schema bytes
and rechecks the generated project through the authenticated emitter.
Its private C driver passes borrowed documents to the emitted diagnostic
function. Only the host interprets request framing and chooses tools.
Ready handles name existing validators within that process and grant no
file access or execution authority.
The [slot protocol](../scripts/json_schema/BATCH.md#send-compact-document-groups)
binds positions to the ordered handshake and sends the original document
bytes through the same admission and validation path.
The [v6 runtime](../scripts/json_schema/RUNTIME.md) moves authenticated
emission to installation. Only the trusted host lowers schemas into private
plans. It checks the pinned executable and helper identities and keeps a
bounded child process alive. Pure SEMAPRAX interprets the plan against
borrowed document bytes. Reports bind the plan and engine to the original
schema. A request cannot supply a raw plan or choose a compiler.
The host resolves bundled resources and serializes bounded pattern machines.
The runtime checks machine framing and replays successful branches to find
evaluated locations. [Offline expansion](../scripts/json_schema/replay_packet.py)
reconstructs the same plan and binding from retained input and trusted
source files. It grants no execution authority and cannot certify a verdict.
[Prepared replay](../scripts/json_schema/SLOT-REPLAY.md) checks the ordered
setup, ready and use messages, then reuses the live slot parser before
expanding a retained diagnostic packet.
[Whole-session replay](../scripts/json_schema/replay_session.py) shares
the prepared reports across frames. It checks both transcript digests
and the expected frame count before publishing any expanded reply.
The [optional v7 host](../scripts/json_schema/RE2.md) authenticates a
separate operator-selected Go pattern compiler. Only a pattern goes to
that tool. Both the host and the pure runtime validate its indexed tables.
The runtime matches the document. The compiler digest participates in v7
bindings and the tool is required for offline v7 table reconstruction.

[Graph review](../scripts/graph_review/README.md) consumes a freshly compiled
single-module graph outside the compiler. Supplied review packets are opaque
comparison bytes and cannot select a compiler, source or operation.
[Filesystem capability paths](../scripts/graph_review/CAPABILITY-PATHS.md)
compare static reachability and explicit per-root policy across two checked
snapshots. They confer no authority and do not predict runtime branches.
Module coverage accounts for disconnected ordinary functions separately from
root reachability. [Filesystem flow review](../scripts/graph_review/FS-FLOW.md)
traces data and control dependencies from one selected root through
nonrecursive local scalar helpers, including helpers with reads and writes.
It binds data and control dependencies to distinct read and write call
paths and checks helper inventories under shared limits. Its optional denial
policy requires complete live read and write inventories. A comparison relies
on caller-paired labels across snapshots. Neither route executes host operations.
[Filesystem egress review](../scripts/graph_review/FS-EGRESS.md) uses the
same complete inventory checks. `fs_egress_policy.py` counts witness rows
per explicit exception and compares policy limits independently of observed
dependencies. `fs_egress.py` binds source, selection, policy and tools to a
fresh local report. This grants no file capability or runtime authority.

[Linked scalar review](../scripts/graph_review/LINKED-REVIEW.md) uses a
separate trusted local adapter, `linked_hir.rs`, to project validated
single-module HIR or the authenticated Project entry program. The Project
graph supplies provenance. `linked_flow.py` follows parameter and control
dependencies through direct calls and private function values.
`linked_review.py` binds ordered policy decisions to fresh projections
and tool digests. No saved projection or brief can authorize an operation.
The [structured v2 route](../scripts/graph_review/STRUCTURED-REVIEW.md)
adds a checked type and field inventory in `linked_shapes.rs`.
`linked_structures.py` tracks nested Copy fields, possible cases and
case-specific guard fallthrough. `linked_scalar.py` follows scalar literal
tests, bindings and guards. Policy paths refer to stable IDs at each level.
The [matrix driver](../scripts/graph_review/LINKED-MATRIX.md) derives
ordered selectors from the same live inventory and replays the full batch
before comparing a compact receipt.
An optional visit requirement refuses an absent boundary before publication.
The [label reviewer](../scripts/graph_review/LINKED-LABELS.md) requests
exact endpoint signatures from the same trusted adapter. `linked_sweep.py`
shares a traversal across sink leaves. `linked_rules.py` applies supplied
classifications and permissions and compares changes. `linked_labels.py`
checks interface compatibility, binds both snapshots and validates replay.
The policy applies only to these local reviews.
The [wide reviewer](../scripts/graph_review/LINKED-WIDE.md) divides the
same checked interface into groups of 16 source leaves, checks call and
visit agreement and restores global source indexes before reporting.
`linked_wide_delta.py` compares two fresh wide reviews on identical
interfaces and counts each shared sink change once.
The [record match helper](../scripts/graph_review/transpose_record.rs)
projects a checked canonical module into separate field matches for a
bounded subset of flat constructors. It never edits source. Direct
record results are admitted by the source verifier in variant match
frames. Each backend uses `variant_guards::flat_record_result` on
resolved declarations before using the existing aggregate destination.

[Paired impact](../scripts/graph_review/IMPACT.md)
compares both checked call graphs against a caller-supplied root inventory.
Its separate interpreter runner requires full live replay and a checked
scalar postcondition on each executed root. [Regression replay](../scripts/graph_review/REGRESSION.md)
uses private temporary snapshots and caller-selected witness and interpreter
executables. A proposed repair is a second input with no write authority.
[Mutation attribution](../scripts/graph_review/MUTATION.md) reuses the
contract trace validator in `scripts/verification_audit/audit_coverage.py`
against the reachable candidate graph. The original observation determines
the verdict. Only complete matched traces can attach a failing clause.
The [mutation matrix](../scripts/graph_review/MUTATION_MATRIX.md) reuses
admission checks across argument vectors and selects a minimum cover
of attributed failures. The [resident grid driver](../scripts/graph_review/PAIR_CAMPAIGN.md#run-a-grid-with-one-compiler-process)
scopes the existing preview transport to one finite campaign.

[Local review coordination](../scripts/graph_review/COORDINATE.md) schedules
two snapshots and their interface and impact comparisons. Receipts carry
no command or write authority. [Bounded SMT comparison](../scripts/graph_review/SMT.md)
runs a caller-selected trusted solver and checks removed inputs against
both modules through the reference interpreter. Solver answers never enter
compiler admission.

[Module contract review](../scripts/graph_review/AGAINST.md) joins complete
checked inventories by persistent ID. `strength.py` evaluates feasibility,
clause necessity and output multiplicity over the scalar order fragment.
`against.py` compares each matched relation and binds the report to both
inputs. [Wrong-body trials](../scripts/graph_review/BREAK_BODY.md) use the
existing checked graph mutation comparison before interpreting private
copies. Neither tool decides compiler admission or authorizes edits.
The [concrete argument driver](../scripts/graph_review/MUTATION_ARGS.md)
compares direct execution with a private trace caller. The
[finite campaign](../scripts/graph_review/PAIR_CAMPAIGN.md) checks each
feasible boundary vector using the same interpreter envelope checks.

[Static scalar body verification](../scripts/graph_review/BODY_PROOF.md)
adds an optional local Z3 dependency. `body_terms.py` lowers checked
expressions to values and safety conditions. `body_proof.py` queries the
solver in evaluation order. `body_replay.py` requires matching original
interpreter failure and a separate trace with the same checked target.
`prove_body.py` binds the results and optional baseline comparison.
Only the analyzer consumes solver answers. No proof certificate or
runtime guard evidence enters the production compiler.

The [source contract command](../scripts/graph_review/VERIFY-CONTRACTS.md)
embeds the checker modules in the compiler. `semaprax verify --contracts`
runs the caller's trusted Python and pinned Z3 in a fresh directory under
the selected private scratch parent. It compiles one snapshot with the
invoking executable and selects the record checker for records and
quantified clauses, or the graph checker for scalar and variant modules.
The report binds the compiler, solver, Python, bundled modules, source and
graph. Replay compares the entire regenerated report before summarizing
it. This evidence has no authority over compiler admission or execution.

`src/cli/verify/solver_setup.rs` embeds `scripts/solver_setup.py` for
[offline solver setup](SOLVER-SETUP.md). It runs only the Python the caller
names and installs only a wheel that matches the caller's digest.

For [independent files](../scripts/graph_review/VERIFY-CONTRACTS.md#verify-independent-files-together),
`src/cli/verify/contracts.rs` bounds one worker and checks the ordered path
digests and aggregate status. The bundled `compiler_batch.py` pins the inputs,
calls the ordinary full verifier in a fresh Z3 context per module, and
rechecks the inventory and tool identities before returning a single
replayable receipt. In this serial worker, `compiler_reads.py` compares
the loaded library byte for byte against a bounded temporary file in
the worker’s private scratch directory.
The pinned Z3Py default context is scoped to the current proof.

For [repeated checks](../scripts/graph_review/VERIFY-CONTRACTS.md#recheck-edits-to-one-file),
`src/cli/verify/contract_session.rs` bounds request and receipt frames,
idle time, response time and worker lifetime. The embedded
`scripts/graph_review/compiler_session.py` pins the tool inventory and
checks the submitted source digest before and after each standalone proof.
A complete, well-formed request already waiting at startup pins the tools
through its own checks. A partial request does not defer the initial pin.
`compiler_reads.py` overlaps a bounded compiler snapshot with tool imports.
Graph creation also overlaps the tool inventory and joins before analysis.
On macOS `src/cli/verify/contracts.rs` stages a session copy for the
worker to open and unlink. Elsewhere the worker creates the scratch handle.
Every live read checks all
bytes through EOF, including the first read after joining the worker thread.
The caller selects the same file and trusted tools for the entire session.
Earlier receipts confer no authority on later edits.

For [map verification](../scripts/graph_review/VERIFY-CONTRACTS.md#verify-map-lookups-and-updates),
`map_contracts.py` enumerates the permitted input sizes and `map_terms.py`
checks the builtin identities and models live entries. `map_replay.py`
authenticates reconstructed arguments and the original declarations.
String parameters select the opt-in internal strings trace in
`src/interpreter/contract_trace.rs`. Both trace profiles use the resolved
evaluator and require explicit entry and callee identities.

[Arithmetic refinement](../scripts/graph_review/REFINEMENT.md) requires two
body proofs for one stable declaration. `refinement_terms.py` separates
the permitted answer from the computed return. `refinement_queries.py`
checks both directions of inclusion, overlap, ambiguity and actual returns.
`refinement_replay.py` evaluates each witness independently on both graphs.
`refinement.py` checks the original interpreter outcomes per distinct input
and binds the policy and evidence to the two snapshots.
For `--affine`, `refinement_calls.py` derives a separate set of reachable
loop summaries for each checked snapshot. The root proof and permission
queries share the module checker's `fold_contracts.Lowerer`.
`refinement_replay.py` uses direct iteration for concrete witnesses.
Replacing the target body with a proposed answer also removes that
target from the replay loop inventory.

[Single-source result audits](../scripts/graph_review/REFINEMENT.md#find-two-answers-in-one-source)
and paired comparisons with `--calls` share the call verification inventory
and expansion bounds. `refinement_calls.py` records reachable paths and
cycles. For an optional executable witness it proposes source insertions,
using the compiler's digest-bound outline for compact headers, and checks
the resulting callable inventory. `refinement.py` requires
fresh compilation, a second body proof, unchanged returns elsewhere and
an interpreter observation. The private candidate never edits user files.

For Rust hosts, `verify_contracts.inline_inputs` holds the host and tool
identities across SDK preview and proof. Both review routes require a
pure scalar graph for the entire admitted module. Refinement binds each
original projection to its host before publishing the report. A private
second body carries only its own SEMAPRAX snapshot.

For a [shared SEMAPRAX file](../crates/semaprax-inline/README.md#share-a-semaprax-file),
the Cargo helper reads the build script's explicit package-relative module.
The host supplies a marker with no path. Rust checks the selected bytes
again in the generated matcher. For proofs, `verify_contracts` passes a
private snapshot to the preview helper and checks its exact projection.
The source proof covers neither the build script nor the caller.

[Call verification](../scripts/graph_review/CALL_PROOF.md) is a separate
read-only graph consumer. `call_inventory.py` resolves direct targets and
concrete generic execution identities. `call_terms.py` composes symbolic
values and safety conditions. `call_proof.py` checks each root and isolates
contradictory premises. `call_eval.py` independently executes witnesses.
`call_replay.py` compares them with interpreter traces, using a private
typed caller for concrete specializations. `prove_calls.py` binds the
module inventory, tools and results to one receipt. This path grants no
compilation, publication or runtime authority.

[Scalar induction](../scripts/graph_review/INDUCTION.md) consumes ordinary
checked graphs. `induction_terms.py` substitutes the callee's proposed
result expression and derives a reachability condition for each call.
`induction.py` checks simultaneous induction over recursive components.
Only complete dependency closures earn a proof. `induction_replay.py`
bounds concrete evaluation before asking the interpreter to reproduce
a fault. `prove_induction.py` emits local evidence. This proof assumes
adequate resources. Runtime fuel and depth remain interpreter decisions.

[Parametric proofs](../scripts/graph_review/TEMPLATES.md) enumerate equality
partitions in `parametric.py`, independently of instance emission.
[Darwin countdown validation](../proofs/darwin-countdown/README.md) runs
after ordinary native linking. The local reader and A64 executor check
selected frames under explicit runtime and loader contracts. For the pinned
Darwin arm64 countdown, Lean also binds the entry, recursive helper,
status record publication and return continuations to words in the same
image. The model assumes correct extraction, block semantics, disjoint
storage, ABI and imported call behavior. These checks are local evidence
with no publication or compiler admission authority.

[Darwin summation validation](../proofs/darwin-sum/README.md) reuses the
Mach-O reader and frame model for a checked recursive addition. Lean owns
the mathematical recurrence and the Z3 driver validates paths in selected
linked images under call contracts. [Numeric review](../scripts/numeric_review/README.md)
compares independently expected outcomes with four local execution paths.
[Wasm surface review](../scripts/target_review/WASM_SURFACE.md) inspects
interfaces without instantiation. The separate [scalar batch host](../scripts/target_review/SCALAR_BATCH.md)
executes caller-selected, trusted binding code and checks the package
and request bytes. Neither a saved reply nor a Wasm inventory chooses
executable paths.

[Project debug](../scripts/project_debug/README.md) consumes authenticated
prepared-interpreter events and compares structural roles across revisions.
The [Unicode cursor](../examples/unicode-cursor-project/README.md) is a pure
example Project with a separate trusted local Node reader. [Signed distance
validation](../proofs/darwin-distance/README.md) links production-generated C
with a private harness and checks one arm64 function under explicit contracts.
[Signed division](../proofs/darwin-division/README.md) extends the same local
method to checked quotients. [Guarded division](../proofs/darwin-guarded/README.md)
models the linked short-circuit branch with the same runtime assumptions.
The [selection validator](../proofs/darwin-select/README.md) independently
lowers fresh checked expression graphs and decodes whole linked leaf wrappers
under its own restricted instruction and ABI model.
The [Lean replay](../proofs/darwin-select/SEQUENCE.md) decodes the captured
words again and checks the comparison model and returned X0 independently.
The [checked graph replay](../proofs/darwin-select/GRAPH-PROOF.md) generates
return theorems from a separate typed evaluator over a bounded expression
tree. Both routes rely on trusted source binding and ISA models.
The [Core Wasm replay](../proofs/wasm-select/README.md) binds the same
graph identities to fresh scalar exports. Python checks the module layout
and helper boundaries. Lean checks expression encoding and return equality
under the modeled wrapper. The decoder and host engine remain trusted.
The [reachable wrapper replay](../proofs/wasm-select/REACHABLE.md) also
decodes the extracted wrapper and helper instructions in Lean. It executes
the decoded programs with an expression evaluation step on the helper's
local arguments. Python still supplies module sections and function slices.
The [decoded expression replay](../proofs/wasm-select/STACK.md) additionally
executes the helper expression on a Lean operand stack, including both
the comparison instructions and the selected branches.
The [round-trip proof](../proofs/wasm-select/ROUNDTRIP.md) connects
the model encoder to that decoder and stack machine by structural
induction for arbitrary nested selector trees with one-byte nonnegative
literals. It assumes the fixed wrapper and helper layout.
The [module replay](../proofs/wasm-select/MODULE.md) decodes the complete
file in Lean, resolves the export and connects the two reachable bodies
to that stack model. Lean separately decodes the private entry's direct
call and checks its result and depth against the modeled helper.
[Status.lean](../proofs/wasm-select/Status.lean) distinguishes a decoded
guard event from a refusal and relates both frame paths to the result model.
[Translation.lean](../proofs/wasm-select/Translation.lean) checks exact
body bytes against the reference lowering of the reified graph.
[Source.lean](../proofs/wasm-select/Source.lean) additionally binds the
literal source bytes to that graph for the closed selector grammar. Node
observes copies with temporary exports of the entry and depth global.
The [host replay](../proofs/wasm-select/HOST.md) decodes both guard
blocks and checks the continuation after a host throws or returns.
Translation admission implies both guard decodes. The terminal theorem
needs only the combined source and module admission check.
Its model excludes re-entry and writes to the depth global by the host.

The [checked arithmetic profile](../proofs/wasm-arithmetic/README.md)
reuses the module decoder and scalar frame model. It relates actual
Kernel-0 steps to decoded arithmetic instructions and a checked import
model. Its validator binds the literal source and complete module before
applying the theorem. A separate Node observer compares the shipped
runtime with an independent Python oracle. The observer supplies finite
evidence for the host assumptions.

The [Kernel-0 stack proofs](../proofs/kernel-stack/README.md) connect
environment evaluation, existing small steps and symbolic stack
instructions for every finite derivation. The same compiled function
table feeds the executable machine and a reference Core Wasm encoder.
Lean binds complete emitted modules and canonical source bytes to that
table in a narrower replay profile. A separate decoder and the Node
runtime exercise the actual files. Engine behavior, general compiler
refinement and resource accounting remain outside the symbolic proof.
The [scalar Wasm model](../proofs/kernel-stack/core/README.md) reads
only the emitted bytes. It checks every branch and executes the reset
wrapper, frame guards, locals and imports. A separate Node instance
exposes the depth global for comparison. Instrumented bytes never
enter the certificate. The arithmetic model is shared across the
source and decoded import semantics.

[Decoded instruction simulation](../proofs/kernel-stack/core/SIMULATION.md)
relates a Kernel-0 table to actual instruction lists. The Python generator
proposes typed slot assignments and proof constructors. Lean infers the
operations and requires an independent decode of the file to agree,
including branches and functions outside the execution trace.
[Checked lowering](../proofs/kernel-stack/core/Build.lean) constructs
a second image directly from the indexed source table in Lean. The
validator requires both routes to agree with the decoded module.
Source admission and a checked call rank suffice to prove eventual
agreement for the constructed image. Rust emission and source graph
projection still require validation for each input.

The [scalar file writer](../proofs/kernel-stack/codec/README.md)
serializes the Lean image and proves that every successful result
round-trips through the independent reader. The writer and reader
share the static profile checks. The optional [single-file route](../proofs/kernel-stack/codec/verify.py)
requires the original replay, execution evidence and equality between
the constructed bytes and the fresh compiler output before returning
the file or a receipt. It runs the existing Node comparison on the
private build. It never gives evidence or user-supplied bytes execution
authority.

By default the execution evidence includes a checked call rank. The
explicit `--finite` mode instead checks a completed source derivation,
writer capacity, and an independent file observation below the depth
limit. Its separate receipt retains the ordinary source and runtime
checks and binds the full [recursive proof](../proofs/kernel-stack/total/Recursive.lean).

The [resource proof](../proofs/kernel-stack/total/README.md) derives
static acceptance and writer success for admitted scalar images under
explicit numeric bounds. Its byte projection computes capacity and
supplies no independent authority to publish a module.

The [joint replay](../proofs/darwin-select/JOINT.md) uses the source
projection and native word decoder together. The theorem shares one graph
between a linked arm64 function and a complete Wasm module.
The [literal comparison](../benchmarks/cross-language-v1/ailangcore/NUMBERS.md)
emits a verified internal Project entry through a private Rust helper and
executes Core Wasm with a static memory reader. These tools provide local
evidence without changing compiler admission.

The interpreter stores sorted maps in `VecDeque`. Both C map profiles use
`src/codegen/native_emit/map_ring.c`. The browser host owns the JavaScript
rank and relocation functions. The private text toolkit renderer embeds that
same section between checked markers. Each host retains its own handle,
byte accounting and settlement rules. The [scale study](AILANGCORE-SCALE-REVIEW.md)
checks these paths and links the [signed multiplication proof](../proofs/darwin-multiply/README.md).

[Signed remainder](../proofs/darwin-remainder/README.md) checks quotient
formation and multiply-subtract in one linked wrapper. The [collection
comparison](../benchmarks/cross-language-v1/ailangcore/MAP-PAIR.md) runs
private instrumented copies of generated JavaScript alongside the original
host. Only the original compiler chooses the source graph and Wasm bytes.

[Edit preview](../scripts/graph_review/PREVIEW.md) regenerates both proofs
and graphs before `proof_delta.py` aligns the obligations. Body previews
also compare the declared relations. [Generated trials](../scripts/graph_review/TRIALS.md)
supply solver-selected inputs to the interpreter. [Filesystem topology](../scripts/graph_review/TOPOLOGY.md)
compares reachable edges and operation counts without executing the program.
These local tools have no workspace write or publication authority.

The explicit [VS Code preview](VSCODE-SAVED-SOURCE-ADAPTER-V1.md#unsaved-proof-preview)
sends two bounded buffers to a machine-selected local proof driver. With
`proofReuse` enabled, `proof-worker.js` can keep a single private
[session](../scripts/graph_review/SESSION.md) for subsequent edits.
`prove_body.py` controls [function reuse](../scripts/graph_review/INCREMENTAL.md)
inside the session. `against.py` can reuse complete compatible contract rows
at the same valuation budget position. It always recomputes the module
decision. The editor still requests a compiler graph for every edit.
The [standalone graph batch](GRAPH-BATCH-V1.md) uses `cli_driver/graph_batch.rs`
to parse and verify each input independently. It stages the complete reply
before writing. The optional local adapter checks the executable, request,
order and source identities before passing graphs to the ordinary proof path.
A separate local [batch command](../scripts/graph_review/BATCH.md) reuses the
proved baseline on exact byte identity and can share clear results within a
bounded set of alternatives. Full receipt replay checks every pair cold.
[Conflict analysis](../scripts/graph_review/CONFLICT_SETS.md) checks proposed
relaxations on private graph projections. These projections do not edit
source or establish that a recompiled program will behave the same way.
[Behavior comparison](../scripts/graph_review/BEHAVIOR_PREVIEW.md)
searches for different results on shared inputs and verifies each witness
with two ordinary interpreter calls. [Local replay](../scripts/graph_review/LOCAL_REPLAY.md)
checks an explicitly supplied receipt against its expected digest.
Explicit receipt replay regenerates both sides. A separate
[strength preview](../scripts/graph_review/STRENGTH_PREVIEW.md) examines
the allowed results of every candidate contract. The [effect frontier](../scripts/graph_review/FRONTIER.md)
walks checked local callers and stops at matching declarations. None of these
reports can authorize an edit, effect or publication.

[Module shape](../scripts/graph_review/MODULE_SHAPE.md) reuses the checked
module policy inventory and strongly connected components. It compares
structural observations by persistent identity. [Premise explanations](../scripts/graph_review/CONTRADICTION.md)
recheck the ordered safety of a scalar contradiction and its single deletions.
[Repair checks](../scripts/graph_review/REPAIR_CHECK.md) send explicitly
supplied buffers to the compiler. They grant no edit authority.

For [host-selected strict-law projects](HOST-STRICT-LAW-POLICY-V1.md),
`src/project/host_policy.rs` exposes owned declaration results through
`ProjectInspection::query`. The editor snapshots the selected marker and
retained revision, requests explicit inspection and rejects stale results.
The compiler holds and authenticates Project inputs. Editor fingerprints
only detect observable drift and cannot replace that authentication.

[Command budgets](HOSTED-COMMAND-BUDGETS-V1.md) are local to an invocation.
The hosted interpreter also tracks nested function calls. The C emitter
places counts in command state. The Wasm emitter resets private counters
on entry under the existing non-reentrant wrapper contract.
`HostedPublicationPolicy` gates both transcripts after ordinary settlement
and operation minima. The hosted wrapper, generated C runner and Core Wasm
wrapper implement the same refusal order. The host can observe earlier
staging in its own memory. No authority follows from the policy.

The [dependency review](../scripts/project_dependency_review/README.md)
builds optional v2 impact paths from compiler-checked supplied subjects.
Its external report can select neither package content nor an upgrade.

The [installed language server](LANGUAGE-SERVER-V1.md) is `src/cli/lsp.rs`.
`lsp/wire.rs` bounds the frames, `lsp/text.rs` converts UTF-16 positions and
`file:` URIs, `lsp/project.rs` reads the listed sources of a project and
`lsp/features.rs` answers requests from the documentation model.
`src/editor_sites/reference.rs` resolves the name under a cursor from the
syntax tree. `lsp/names.rs` answers references and rename from
`src/project/references/editor.rs`, which checks a renamed copy. The server has
no write, process or network access.

The [external stdio language server](../scripts/editor_lsp/README.md)
owns private, versioned buffers. `session.py` treats URIs as
opaque keys. `positions.py` maps negotiated positions to UTF-8 bytes.
`session.py` merges workspace symbol progress results and checks the
complete response budget before sending the first chunk.
`worker.py` checks standalone snapshots independently through the bounded compiler
session and rotates before exceeding the session budgets. A dedicated editor
mode on that session also handles standalone outlines and call sites. On-demand handlers
use compiler editor-buffer projections to derive navigation and checked edits.
`completion.py` validates [checked arguments](EDITOR-COMPLETION-LSP.md)
for one cursor. `pull.py` assigns connection-local result IDs to synchronized
diagnostic publications and uses the ordered group snapshot to invalidate
dependent results. Refresh replies acknowledge a single outstanding server
request. Document URIs never grant filesystem access.
For negotiated `source.fixAll.semaprax`, `actions.py` matches the current
publication, reconstructs the general suggestion and compares a fresh
preview before releasing one versioned document change. The larger
[marker plan](CANONICAL-COMMENTS-V1.md#whole-line-marker-runs) stays on
the stdin interface. `editor_buffer/suggest/markers.rs` owns encoding
and replay. The [local verifier](../scripts/check_edits/README.md#whole-line-marker-preview)
rebuilds the candidate independently and checks it before output.

With [checked lint](../scripts/editor_lsp/LINT_REVIEW.md) enabled, the
`lint_support` modules validate the compiler's private snapshot, retain
one adjacent review for comparison, and project bounded pages or short
locations. The edit provider verifies the full regenerated preview against
the echoed publication before returning versioned edits to the client.
On rejected standalone buffers an explicit `--parse-advisory` helper may
report discarded literals using the compiler parser. The host checks the
trusted executable identity, source bytes and spans. These warnings do
not enter the checked review or authorize edits.
The optional [diagnostic hover](../scripts/editor_lsp/diagnostic_hover.py)
uses the validated publication for the current standalone document only
after ordinary hover providers return no result. It cannot issue an edit.
In [resident mode](../scripts/editor_lsp/INTERACTIVE.md),
`interactive/resident.py` checks the request digest and verdict before
passing the embedded review to the same evidence validator. When a delay
is configured, `interactive/bursts.py` owns stdin framing and deadlines.
`interactive/dispatch.py` applies edits to the latest pending bytes and
flushes the checked state before serving reads. No timer owns a worker
or publishes from a second thread.
With a [host-supplied project](EDITOR-PROJECT-LSP.md), `project.py`
requests a [compiler snapshot](EDITOR-PROJECT-V1.md) and validates the
paths, digests, membership and spans. `project_calls.py` serves direct
calls, hover and highlights. `project_reports.py` publishes diagnostics
and invalidates pull IDs when the disk revision, overlay or open member
generations change. A watcher event is only a refresh hint.
The optional [resident project connection](EDITOR-PROJECT-SESSION-V1.md)
in `project_session.py` owns a separate compiler process. Its Rust peer in
`src/cli_driver/project_overlay/editor/session.rs` retains bounded replies
and a private frontend cache within an authenticated project snapshot.
`project_rename.py` [plans versioned edits](EDITOR-PROJECT-RENAME.md)
and compares the predicted identity and call spans with a separately
checked candidate. Opt-in closed edits use `Project.authenticate_rename`
to verify the disk base again. Only the editor can apply an edit.
With [contract navigation](EDITOR-PROJECT-CONTRACTS.md), the compiler
attaches clause spans from the same checked functions to the editor
index. `project_contracts.py` validates the provider, ranges and source
boundaries before answering a hover or structured request. No solver
runs on this route. The separate [project goal review](REQUIREMENT-TRACEABILITY-V1.md#project-goals)
in `requirement_traceability/goals.rs` uses the held project's assurance
inventory and exact revision to resolve each link.
`src/cli/editor_buffer/outline.rs` binds the [declaration outline](EDITOR-CALL-SITES-V1.md)
to verified source and exact identifier tokens. `scripts/editor_lsp/outline.py`
validates that projection before `session.py` retains it on one live document
version. `compact.py` selects exact declaration subtrees from the same projection.
`launch.py` starts and reaps the private checker. `navigation.py` validates
the call inventory against the same snapshot's outline before read-only reuse.
`relations.py` derives highlights, call hierarchy and open-buffer symbol search.
`highlighting.py` encodes semantic tokens and deltas. `neighborhood.py` selects
direct edges for one agent request from a complete checked symbol response.
For an explicit [module group](EDITOR-CALL-SITES-V1.md#explicit-module-group-inventory),
`group.py` holds one complete snapshot and invalidates it on any member change.
`src/editor_sites/modules.rs` uses the workspace verifier on in-memory canonical
projections and maps resolved names back to the original tokens. Its sibling
`targets.rs` finds the functions that a callable local can hold. `modules.py`
checks the inventory and answers read-only requests. `module_context.py`
selects a direct neighborhood for a stable identity. `module_tokens.py`
computes group-bound semantic tokens and structural ranges. `module_rename.py`
rechecks candidate text and compares the shifted inventory before offering
versioned edits. `module_signatures.py` reads explicit scalar declarations
and balanced argument lists only after validating the checked inventory.
For project signature help and parameter hints it checks the project
snapshot, ordered source digests and projection seal separately.
For [checked project completions](EDITOR-PROJECT-LSP.md#checked-callee-completion),
`project_completion.py` selects visible callees through the shared
module planner. It rechecks each candidate overlay, shifted identities
and call targets, then checks the disk and buffer versions before delivery.
`project_arguments.py` tries scalar insertions in incomplete calls. The
project recheck authenticates the argument positions, callee identity,
disk revision and all open member versions before offering a result.
`project_completion.py` also completes a partial callee when the argument
list exists. It checks each whole candidate overlay and requires the call
at the cursor to resolve to the saved target identity.
`module_completion.py` rechecks individual alternatives against the same
profile. `call_context.py` shares a direct inventory across byte queries.
The opt-in `moduleReview` compiler frame also carries
function-value edges and mapped failures. A direct-only client requests
the original `modules` inventory at both ends of a rename.
Only the client may apply edits. No project provider, workspace index or
publication authority is involved.

`src/cli/editor_buffer.rs` owns the one-shot [stdin projections](CANONICAL-COMMENTS-V1.md#unsaved-standalone-editor-buffers).
Its [binding previews](EDITOR-LOCAL-RENAME.md) compare local HIR identities
or use the read-only member and case preflight in `src/patch.rs`.
`scripts/editor_lsp/navigation.py` validates the edit ranges and candidate
digest before attaching the document version.
Its read-only local queries reuse the compiler's checked binding inventory.
For project references and call hierarchy, `scripts/editor_lsp/project_reference_progress.py`
preflights the entire stream from one authenticated snapshot before dispatch.
`project_hierarchy_progress.py` requires a current item and keeps all call
ranges for the same peer in one group.
`src/cli/editor_buffer/compact_source.rs` generates [compact views](CANONICAL-COMMENTS-V1.md#compact-source-views)
and checks lexical and canonical agreement plus exact byte reconstruction.
`src/cli/fmt.rs` reuses these checks for the [compact formatter profile](CANONICAL-COMMENTS-V1.md#compact-formatter-profile).
`src/cli_driver/check_batch.rs` owns [independent checks](DIAGNOSTIC-WRITER-V1.md#independent-source-checks-in-one-process)
with bounded request and response bytes. Its [session loop](DIAGNOSTIC-WRITER-V1.md#interactive-source-checks)
shares standalone analysis across reply formats and flushes each independent
frame. The full route emits a canonical revision. The editor's
[`lintReview` request](DIAGNOSTIC-WRITER-V1.md#standalone-editor-requests)
shares the analysis with `src/cli_driver/lint/review.rs` to render the
checked report alongside the verdict.
[Batch triage](DIAGNOSTIC-WRITER-V1.md#batch-triage) summarizes independent
checks by adjacent outcomes. The [file reader](../scripts/target_review/TRIAGE.md)
binds the ordered request to explicit snapshots and verifies the selected
response before showing details. The [compatibility probe](../scripts/surface_audit/CLI_COMPAT.md)
tests the advertised batch interfaces against fixed cases without installing
a compiler. Three other read-only tools review [doctor observations](../scripts/target_review/README.md),
[adapter bindings](../scripts/capability_inventory/ADAPTERS.md) and
[local package handoffs](../scripts/project_dependency_review/HANDOFF.md).
These observations grant no tool, import or package authority.
[Interactive byte edits](DIAGNOSTIC-WRITER-V1.md#interactive-byte-edits)
retain one private source. Each replacement checks the prior raw source digest
and UTF-8 boundaries, then parses and analyzes the reconstructed buffer.
No resolved declarations cross frame boundaries.
`src/cli_driver/eval_session.rs` owns the [expression session](EVAL-SESSION-V1.md).
It keeps source text and a version, and composes a new module for each request.
`src/interpreter/source_entry/expression.rs` evaluates that checked module
without a file or an effect provider. With `--project`,
`src/cli_driver/eval_session/project.rs` composes the module from one source of
a Project. `src/project/program_link/session.rs` holds and digests the Project
inputs for each request, joins them and extracts what the expression reaches.
The session stores eight source snapshots for undo. Project edits affect
only listed sources after the held revision check. The inspection module
rechecks canonical exports and uses the linker's reachability rules for
dependency IDs. The controlled session reader can cancel the oldest
outstanding request. Only the evaluator can publish a candidate session,
after the deadline and cancellation checks. Interpreter evaluation threads
inherit the calling thread's deadline.
One edit frame can [replace disjoint ranges](DIAGNOSTIC-WRITER-V1.md#several-replacements-in-one-frame)
against a single base and request a full batch reply. The
[local client](../scripts/check_edits/README.md) owns the explicit file
read and withholds output until the base reread matches. The
[in-band client](../scripts/source_lines/README.md) validates and reconstructs
a supplied base before calling the same plan and response checks.
The [read-only checker](FILESYSTEM-IO-V1.md#standalone-read-only-policy-check)
in `src/cli_driver/check_batch.rs` inspects module declarations after successful
standalone analysis. None of these routes acquires a filesystem provider.
The external [condition composer](../scripts/conditions/README.md) uses the
local edit interface.
`src/cli/editor_buffer/suggest.rs` regenerates checked edits in memory and binds
preview to both source and candidate digests. It holds no write authority.
`check_with_diagnostics` returns the checked program and warnings from a
single verification. The [Quick Fix provider](../editors/vscode/TECHNICAL.md#checked-quick-fix)
independently reconstructs the candidate at byte and UTF-16 offsets before
offering an editor-owned edit.
`src/cli/editor_buffer/suggest/attach.rs` reuses those rules and offsets to
attach one checked fix per diagnostic in `check <file> --json`. `src/cli/fix.rs`
applies them through the formatter's staged writer after binding the source
digest. See [Diagnostic Edits v1](DIAGNOSTIC-EDITS-V1.md).
`src/editor_sites.rs` joins verified direct call identities to lexer spans for
[standalone call sites](EDITOR-CALL-SITES-V1.md). Free-function rename requires
semantic patch preflight. The independent method preview in
`src/editor_sites/methods.rs` re-resolves the edited buffer and compares
the ordered caller and callee identities. It cannot issue a patch. The VS Code client checks the digest and
live buffer before exposing results. The [bounded diagnostic projection](CANONICAL-COMMENTS-V1.md#bounded-diagnostic-pages)
in `src/cli/editor_buffer/explain.rs` preserves the whole input's status.
`src/cli/editor_buffer/explain_context.rs` uses the read-only
`Expr::visit_all_nodes` traversal to match unambiguous local declaration
spans in rejected buffers. This optional context cannot authorize an edit.
[Grouped diagnostics](CANONICAL-COMMENTS-V1.md#grouped-diagnostics) reuse the
same validated rows. A group offset refers to the original compiler order.

The [verification audit](../scripts/verification_audit/README.md) joins
fresh check, graph and optional concrete interpreter observations.
`src/interpreter/call_frame.rs` records actual clause outcomes on the
opt-in [contract trace](INTERPRETER-V1.md#optional-contract-trace) worker.
`src/interpreter/observation.rs` records a [bounded prefix of calls](INTERPRETER-V1.md#call-trace)
during an ordinary single-file interpretation. Its events include restarts
of a reused frame. For static [frame advice](LINT-V1.md#self-calls-that-keep-a-frame),
`src/cli_driver/lint/frames.rs` uses the same `src/hir/self_tail.rs`
classification as the engines. The frame report and
[prepend advice](LINT-V1.md#repeated-text-prepends) share the checked
source and Project loader in `src/cli_driver/lint/advice.rs`.
`lint/prepend_sites.rs` follows resolved binding identities through loops
and self calls. `lint/prepends.rs` maps findings to their original files
and limits output after duplicate generic sites have been removed.
[Failure locations](INTERPRETER-V1.md#locate-a-failed-contract) use that
same evaluator. `src/interpreter/failure_site.rs` checks the failing frame
against the observed status and converts the retained span to byte and
UTF-16 positions. `src/interpreter/failure_detail.rs` also keeps the innermost
expression and operands of [other faults](INTERPRETER-V1.md#locate-a-run-time-fault);
`src/cli_driver/source_execution/native_fault.rs` replays an effect-free
native failure for them. `src/depth_site.rs` owns the opt-in
[call-depth sites](CALL-DEPTH-SITES-V1.md) of native C and both Core Wasm
emitters. `src/backend_blockers.rs` records the refusals of those emitters for
[backend blockers](BACKEND-BLOCKERS-V1.md). For named Project profiles,
`src/project/profile_admission.rs` shares native admission and C generation
with the build. `src/project/npm/snapshot.rs` shares Web package preparation.
On a profile refusal, `src/backend_blockers/profile.rs` traces stable-ID
paths from published entries. `src/project/reporting.rs` can retain a
bounded explanation of a refused admission without constructing a snapshot.
The reporting path stops before reserving output or invoking external tools.
`src/interpreter/admission_explanation.rs` puts the interpreter's own admission
check to every reachable expression for [refused entries](INTERPRETER-V1.md#explain-a-refused-entry).
[Suite coverage](../scripts/verification_audit/SUITE.md)
counts complete, passing observations per root and computes the smallest
subset preserving those counts up to the requested threshold.

`src/project/execution/selection.rs` derives a [named case inventory](PROJECT-TEST-SELECTION-V1.md)
from a held project revision. The CLI can emit full evidence, digest-bound summaries,
case lines or aggregate counts. Exactly selected roots share the ordinary project evaluator
and per-case fuel. The selector never schedules the suite entry implicitly.

The separate [backend audit](../scripts/verification_audit/BACKENDS.md)
executes trusted local builds with operator-selected Clang and Node.
The [backend matrix](../scripts/verification_audit/MATRIX.md) exercises
the same execution paths with checked calls derived from guided property
domains. Boundary probes are separate from accepted inputs.
`interaction_plan.py` shares a deterministic boundary planner with the
interpreter audit. The matrix credits a projection only after all three
backends agree on a returned value.
The [portable suite](../scripts/verification_audit/PORTABLE.md) selects
named roots in a standalone module, checks a private wrapper per root
and retains each target observation. The [pair audit](../scripts/verification_audit/PAIRS.md)
uses guided domains and concrete interpreter receipts. It can project
boundary values onto one through four axes. A planned tuple earns
coverage only when the call returns.
The [paired boundary review](../scripts/verification_audit/BOUNDARY-DELTA.md)
replays the union of both revisions' plans and guided witnesses. The shared
guided reader checks search accounting. The failure reader checks the
selected frame against the graph and source, then the driver verifies
contract failures with the interpreter. Only fresh observations select
calls. A supplied receipt can check equality but cannot select either side.
The paired driver checks apparent repairs against the original postconditions
and optionally compares proposed results across revisions. It uses
`graph_review/call_eval.py` for scalar graph evaluation. Only the original
calls have interpreter evidence. A failed nested invocation or unsupported
substitution cannot establish a rejected alternative.
The [backend comparison](../scripts/verification_audit/BACKEND-DELTA.md)
executes the union of both revisions' selected inputs through the matrix
on each side and compares each observation with the direct call. It
shares the bounded example encoder with the paired interpreter review.
The
[interface diff](../scripts/graph_review/API_DIFF.md) and
[periodic model](../scripts/graph_review/PERIODIC.md) rely on the selected
compiler's checked graphs. Only a periodic counterexample invokes the
interpreter on that route. These reports grant no execution or edit rights.
The [Thera study](THERA-REVIEW.md) uses local opt-in tools.
[Draft expansion](../scripts/graph_review/NEW_MODULE.md) checks fresh
function identities and emits canonical source on stdout.
[Repair history](../scripts/graph_review/REPAIR_CHAIN.md) rechecks
standalone snapshots and reconstructed edits.
[Filesystem test planning](../scripts/graph_review/FS-TEST-PLAN.md)
ranks permitted roots by static reachability without executing them.
[Intent search](../scripts/surface_audit/LIBRARY_SEARCH.md) reads catalog
facts. The [example oracle](../scripts/guide_examples/ORACLE.md) runs only
selected pinned guide blocks through the interpreter. The separate
[comparison runner](../benchmarks/cross-language-v1/thera/README.md)
executes trusted local Thera and SEMAPRAX fixtures with operator permissions.

The [follow-up](THERA-INTEGRATED-REVIEW.md) exercises the installed CLI.
[Module creation](EDITOR-CREATE-V1.md) lives in `src/cli/editor_buffer/create.rs`.
It checks both the expanded draft and the formatted bytes in memory.
[Entry expressions and batches](EDITOR-SKETCH-V1.md) use that same path,
staging independent modules in order before returning any bytes.
[Local call navigation](EDITOR-CALL-SITES-V1.md#incoming-and-outgoing-calls-on-an-unsaved-buffer)
uses the existing checked index in `src/editor_sites.rs`. The pager in
`src/cli/editor_buffer/calls.rs` binds the query and source to an offset.
The caller still supplies a complete buffer for each request.
[Sketch review](EDITOR-SKETCH-V1.md#review-a-batch) projects diagnostics
through the entry wrapper and inserted IDs in the same creation module.
[Draft edits](EDITOR-SKETCH-V1.md#compact-json-and-proposed-repairs)
use that module's original byte ranges and recheck all candidates before
emitting any proposed local call replacement.
[Interactive repairs](EDITOR-SKETCH-V1.md#keep-a-batch-open) in
`src/cli/editor_buffer/session.rs` retain a single private generation,
consume framed input and validate each candidate. The opt-in incremental
path in `src/cli/editor_buffer/create.rs` reuses the checked frame size
only for a byte-identical independent member of the previous generation.
[Argument completion](EDITOR-COMPLETE-V1.md) in
`src/cli/editor_buffer/complete.rs` uses the parser to locate the gap,
then validates each candidate against the resolved call and case IDs.
[Range hints](EDITOR-HINTS-V1.md) in `src/cli/editor_buffer/hints.rs`
join authored spans with resolved bindings and call targets.
[Member spelling advice](MEMBER-HINTS.md) lives in
`src/source_verify/hints/members.rs` and has no effect on resolution.
[Markdown checks](DOC-EXAMPLES-V1.md) in `src/cli_driver/doc_examples.rs`
can invoke the in-memory embedding interpreter with fixed fuel only when
the operator supplies `--run` and a fence declares its expected value.
[Hierarchy](EDITOR-HIERARCHY-V1.md) in `src/cli/editor_buffer/hierarchy.rs`
reads the checked static protocol facts and the admitted class declarations.
The [optional lint](LINT-V1.md) in `src/cli_driver/lint.rs` visits source
and resolved functions only after ordinary admission. `lint/flow.rs` follows
environment text with one bounded summary per function (`lint/flow/summary.rs`),
field by field (`lint/flow/value.rs`). The operations it watches are tables in
`lint/flow/rules.rs`. `lint/project.rs` runs the pass on every source of a Project
through `src/project/checked_modules.rs`. For a joined program
`src/project/program_link/modules.rs` splits the checked form by source.
The CLI, SARIF reporter and language server share that view for diagnostics.
`src/project/program_link/overlay.rs` checks the editor's complete manifest
source list and joins it with the held package inputs. Only the Project's
own sources may be replaced by editor text.
`src/project/program_link/readable.rs` checks a Project saved in the
[readable layout](CANONICAL-COMMENTS-V1.md#check-the-readable-layout). The saved
files stay the held inputs; the build takes their canonical texts, and
diagnostics are carried back before any hint reads a file. The operation only
borrows the result, so this route cannot publish.
`src/cli_driver/lint/repair.rs` binds proposed edits to source bytes and
checks the shifted findings on the resulting module before preview.
Its `repair/rename.rs` submodule resolves coordinated reads before rechecking
a [local rename](LINT-RENAME-V1.md). In the same lint directory, `usage.rs`
joins authored spans to HIR identities and `review.rs` projects one bounded
inventory. The external [lint comparison](../scripts/verification_audit/LINT_DELTA.md)
rechecks two private snapshots. Neither component can publish changes.
[Documentation lookup](DOC-PROJECTION-V1.md#exact-lookup-and-checked-references)
in `src/doc/lookup.rs` indexes the loaded projection by ID. Comment text
cannot add source paths or expand the authenticated project inventory.
[Import guidance](PROJECT-IMPORT-HINTS.md) uses workspace inventory in
`src/workspace_graph/import_validation.rs` and a separate bounded advisory
scan in `src/project/source_hint.rs`.
[Library search](CLI-HELP-V7.md) in `src/cli/help/library.rs` uses only
the embedded catalog. [Call hints](../scripts/surface_audit/COMPILER_HINTS.md)
use the verifier for standalone programs and the existing bounded manifest
scan in `src/project/source_hint.rs` for project declarations. No hint
adds an import or changes the program.

[Example search](../scripts/guide_examples/README.md) reads one installed
guide and rechecks results. The opt-in [AILANG experiments](../benchmarks/cross-language-v1/ailang/README.md)
execute selected external programs and require separate scratch space.
[Dependency review](../scripts/project_dependency_review/README.md) replays
two checked locks and binds supplied subject bytes without editing projects.
`src/interpreter/hosted_budget.rs` meters the [hosted command API](HOSTED-COMMAND-BUDGETS-V1.md)
inside the reference interpreter. Its observations grant no capabilities.
`src/filesystem_provider/allowlist.rs` holds the directory handles, the budgets
and the refusal reason for file reads on that route.
`src/filesystem_provider/updates.rs` does so for the separate stat, listing and
single-write grants, and publishes the staged write after settlement.
`src/interpreter/command_journal.rs` records or replays its charged operations.
The CLI owns the recording file format.

The [graph contract checker](../scripts/graph_review/VERIFY-CONTRACTS.md)
selects bounded expansion or simultaneous induction over compiler graphs.
`variant_terms.py` translates local constructors and matches.
`variant_calls.py` handles monomorphic Copy variant parameters and returns
on acyclic call graphs and within bounded direct recursion. It reconstructs
witnesses for interpreter replay. A reachable frame cutoff leaves the proof
incomplete. [Owned variant verification](../scripts/graph_review/OWNED-VARIANTS.md)
checks every Boolean tuple at one selected entry using a graph evaluator
and the internal String interpreter. Copy variant evidence
depends on the translator and Z3 and cannot change code generation.
The [inductive variant lowerer](../scripts/graph_review/induct_variants.py)
shares the component and dependency checks in `induction.py`. It isolates
each symbolic return and checks payload descent before applying guarded
postconditions. Replay uses independent graph and interpreter evaluation.

[Contract comparison](../scripts/graph_review/CONTRACT_ORDER.md) partitions
checked scalar predicates by relative order. [Static operation bounds](../scripts/graph_effects/README.md)
walk expression occurrences and only provide a lower bound for normal returns.
[Surface audits](../scripts/surface_audit/README.md) compare live compiler
projections without executing the program. Only the [paired mutation workflow](../scripts/graph_review/paired/README.md)
among these four runs selected programs through the interpreter. It appends
a proposed regression to private snapshots and has no publishing authority.

[Multi-edit reconstruction](../scripts/graph_review/MULTI_EDIT.md) is shared
by cold preview and persistent proof sessions. Sessions pin both packet
decoders. Alignment changes only the wire encoding. Every candidate is
reconstructed against the original baseline before graph compilation.

The [Kōdo comparison](../benchmarks/cross-language-v1/kodo/README.md) reads
pinned upstream blobs as data for interpreter and source measurements.
Its explicit [native replay](../benchmarks/cross-language-v1/kodo/NATIVE.md)
and [property experiments](../benchmarks/cross-language-v1/kodo/property_comparison/README.md)
run selected compilers and generated programs. The
[policy experiment](../benchmarks/cross-language-v1/kodo/policy_comparison/README.md)
invokes the selected audit and graph tools on generated fixtures. The
source packet decoder returns named bytes without filesystem operations.
`examples/diagnostic_sarif.rs` projects one
checked source snapshot through the existing UTF-16 position index.

The [SPX validation bank](../benchmarks/cross-language-v1/ailang/model-bank/README.md)
separates provider collection from offline scoring. Its scorer runs trusted
fixtures with the supplied compiler and records raw and formatter-assisted
outcomes separately. It has no provider credentials or collection step.
The [paired scorer](../benchmarks/cross-language-v1/ailang/model-bank/suite/paired/README.md)
also runs restricted AILANG modules with a pinned external executable.
It accounts for the declaration supplied by the expression route separately
from whole-file answers.
The [validation bundle](../benchmarks/cross-language-v1/ailang/model-bank/suite/paired/transport/README.md)
retains exact decoded source by default. A separate mode formats candidates
in private projects. The CLI releases the four files only after every public
check passes. Hidden and boundary tests remain in the offline scorer.

`benchmarks/cross-language-v1/supported_scope.py` owns the read-only comparison
support projection. It reuses v3's no-follow source snapshot and fixed correction
admission, retains every task/adapter slot, and adds support/exclusion metadata.
It has no toolchain dispatch or scoring path and does not change v1/v2/v3
execution authority. [Runnable adapter v3](CROSS-LANGUAGE-RUNNABLE-ADAPTER-V3.md)
owns the actual official TypeScript admission and runtime evidence.

`benchmarks/cross-language-v1/agent/pilot_{protocol,run,score}.py` and
`claude_subscription.py` own the additive [live laboratory pilot](CROSS-LANGUAGE-LIVE-PILOT-V1.md).
The protocol binds all inventory rows; transport owns explicit subscription
and bounded process authority; the candidate session reuses independent v3
Darwin admission with a disjoint candidate overlay. It does not widen the
fixed-source v3 route. `agent/pilot_linux_host.py` and
`agent/pilot_linux_launcher.c` separately own the [Linux VM scoring profile](CROSS-LANGUAGE-PILOT-LINUX-HOST-V1.md):
explicit image/toolchain pins, Landlock/seccomp confinement, physical denial
probes and reuse of the same candidate/assertion bridge. The controller remains
Darwin; native guest model generation is a separate transport grant. Receipt
accounting grants no execution or independent-review authority.
`agent/pilot_linux_provider.py` and `agent/pilot_linux_runtime.py` own
[provider guest provisioning](CROSS-LANGUAGE-PILOT-LINUX-PROVIDER-V1.md): signed
native CLI admission, private interactive login, pinned isolated CPython and
credential-free committed source projection. They grant no model-dispatch
authority; the frozen native transport remains the sole dispatch route.

`benchmarks/cross-language-v1/agent/specialization_accounting.py` owns the
read-only [specialization cell accounting](../benchmarks/cross-language-v1/agent/README.md#issue-326-frozen-cell-accounting-blocked).
It authenticates retained original protocol/task metadata and selected current
source bytes with the existing bounded no-follow reader, then invokes the
unchanged specialization v1 plan builder. It neither imports a provider nor
reads task trees, executes an oracle, accepts approval or emits model results.
The original 81 cells and nine later additions remain distinct. Nonzero blocked
status and missing independent-review/custody records cannot confer authority.

`cleanup_plan/replay/skeleton_work.rs` ordinary construction uses the explicit-payer renewal, moving-string, condition and lexical-owner collectors. It prepares the held ReplayBudget refusal/census backing before any collector allocation; original collectors and the complete previous constructor remain independent test controls. No allocation-funding claim is inferred from a transfer optimization.

`cleanup_plan/replay/skeleton_work/merge_search.rs` owns the source-only retained
merge search candidate shared by borrowed path/call grouping and owned suffix
rows. It stores only local search scalars, eliminates callback/compound-result
transport and pays every surviving dynamic index/comparison payload. Complete
immediate and earlier producers remain independently compiled; no runtime gain
is established by this module map. See [the contract](RETAINED-MERGE-SEARCH-OWNER-V1.md).

`cleanup_plan/replay/ordinary_plan_history.rs` and its children own the private
ordinary ActiveBuilder PLAN history candidate. Immutable segments use backward
arena indices; child paths retain a segment index and a short owned tail.
`producer.rs` builds the complete plan set, and prepaid forward cursors compare
its observations and terminals with the unchanged flat HIR multiset. Its
fallible heapsort orders comparison-owned paths only. Canonical runtime cleanup
vectors retain their original order. `before.rs` independently compiles the
complete flat predecessor. Selected, Oracle, renewal and lexical/factored
replay remain outside this route. `source_reflows_merge/ordinary_plan_inputs.rs`
owns its bounded, sealed historical source acquisition. This ownership map does
not establish runtime qualification or application savings; see the
[candidate evidence](evidence/ordinary-plan-history-c8740045-v1/README.md).

`cleanup_plan/replay/skeleton_work/enumerated_prefix` owns the private ordinary
nonmerging HIR sequence-storage candidate and full-content cursor comparison.
Its dedicated Seq/Cat constructor uses ordinary free work and the existing
prepaid iterative destruction frontier. Both flat and immutable PLAN comparison
routes consume full HIR observation content; marker/pointer identity carries no
semantic authority. Existing path state and runtime cleanup order stay intact.
[The source contract](ORDINARY-ENUMERATED-HIR-PREFIX-V1.md) records pending
executable/physical/application qualification and the unchanged resource limits.

## System shape

```text
canonical .spx source or held Project inputs
                    |
              lexer + parser
                    |
                 AST
                    |
        resolver + semantic verifier
                    |
          validated stable-ID HIR
                    |
       canonical cleanup-plan builder
                    |
          independent plan replay
             /       |       \
 semantic graph   interpreter   target lowering
      |                         /            \
 context/impact/review      native C11    Wasm Core
      |                          |             |
 evidence + transactions      Clang       JS/Node host
```

`cleanup_plan/replay/path_array/sequence_minimum/optimized` owns the shipping
paid no-growth header at the original lexical first-output work frontier. It
pays before every new selected/iterator/arithmetic receiver, then declines a
proved unchanged capacity or pays the complete old query envelope. The useful
capacity predicate covers both paid frames. The complete immediate receiver,
old minimum helper, original tests and Main44 controls remain independent.

Every backend passes source verification and validated HIR. Cleanup-plan vectors
are canonical runtime order; projections and backends must never sort or repair them.

`cleanup_plan/replay/paid_type_facts/inventory_summary` owns the ordinary schema
caller's streaming inventory validation and retained summary. Its lifecycle,
shape and expression children preserve complete validation before publication;
`schema/paid_summary` selects it only with the existing builder-like ReplayBudget.
`cleanup/schema_summary` owns the ordinary compatibility receiver: the complete
ordinary validation walk retains summary flags and one last slot instead of
discarded inventory directories, without a replay budget or physical payer. Its
first profile failure is selected after the complete traversal, as before.
Complete original inventory and test-only schema materializer remain independent
executable parity controls. Other schema probes retain their existing owners.
`cleanup_plan/replay/expression_facts/receiving/directory/status_prefix` owns
ordinary status insertion and optional immutable membership lookup storage.
Its active builder holds paid mutable search scratch only during insertion;
each subsequent row resets it and performs the complete original comparison and updates.
After every current row and producer passes validation, an active-builder
receiver retains its paid bit index alongside the complete AVL keys. Each query
authenticates the exact function, replay budget, invocation and immutable key
backing before reading the index, then decides membership by full-key ordering.
Publication seals mutation; rejected owners stay rejected. Other payers retain
the original lookup. The index grants no verification or source authority.
The arena prefix certificate holds the actual mutable replay-budget loan and
consumes it into its querying session. Its immutable prefix view selects no
payer; each session funds and uses its own certified prefix.


`expression_facts/receiving/directory/held_invocation.rs` owns the invocation's
empty status backing and first receiver-error slot; `retained/held_status_invocation.rs`
owns its ordinary caller. The controller retains complete fresh validation;
the owner reauthenticates each full_program callback. Complete previous status owners and the whole program caller
remain test-only in `directory/invocation.rs`, `retained/ordinary_status_invocation.rs`
and `fact_preflight/before_status_receivers.rs`. The private transport contract and
pending executable qualification are in [retained fact lookup v1](RETAINED-EXPRESSION-FACT-LOOKUP-V1.md).
`hir/canonical_loan_storage/caller/shared` owns immutable lookup publication
inside the existing captured preparation owner. Active compatibility validators
and nested closures share exact-program storage; unobserved compatibility owns
explicit unobserved inventory custody. Original receivers remain independent.
`hir/validation/stdin_stream/paid` owns the active constructor's borrowed streaming
preflight and complete paid derivation. The original receiver remains separate.
`hir/function_directory/caller::prepare_shared` prepays immutable compatibility
lookup custody; nested validators retain the same exact-program directory and
repeat the original checks. Inline scratch is not a language limit, and other
constructor preflight allocations remain separate unproved owners.
`byte_data_capacity/witnesses.rs` owns optional bounded transcript-refusal help
reconstructed from the same checked flow after the primary refusal is selected.
It pays cursor, spill, visits and output through the existing invocation ledger;
insufficient optional capacity omits help without replacing a sticky refusal.
The hidden `reserve_transcript_witness_preserving` library facade exposes only
that reservation operation to the independently compiled model harness. It
creates no ledger, quota, credit or authority. Compiler-only witness controls
are registered in the library harness; the original standalone model controls
continue to compile against their complete receiver and the real payer bridge.

`cleanup_plan/renewal_history.rs` owns private path-local staged-epoch tracking
for authenticated owned-element Vec renewal. Builder and replay derive their
own transfer mappings and exact atomic call commits; staging never debits the
reserved history. This tracking retains no declaration index and changes no
serialized proof authority or physical cleanup operation.

`cleanup_plan/replay/lexical_replay/ordinary.rs` owns the paid ordinary lexical
caller. Its fallible return-operand index in
`expression_facts/receiving/return_operands.rs` borrows exact HIR identities and
uses the existing paid AVL directory. The index binds the held function, lexical
facts, ReplayBudget and current ledger, authenticating before exit membership
and certificate replay. It carries no certificate or source admission authority.
Selected/no-owner callers retain their preceding route; the full old ordinary
caller is retained as a complete independent test module in `lexical_replay/before_operands.rs`.
This is a source-only checkpoint with owning execution pending.

`cleanup_plan/replay/factored/strategy.rs` owns deferred lexical resource selection
and post-authentication Enumerated/LexicalFactored dispatch. Exact certificate and
ownership replay precede observation-automaton construction; terminal census alone
has no authority. Expression-scoped Copy discovery closes before caller-prefix
sequencing. The held automata, weighted proof and selected physical backing share
one cumulative ledger; the selected provider/type profile remains separate.
Fitting ordinary lexical replay retains the complete Enumerated admission
preflight and held upper, then consumes that same Candidate's weighted proof
without a second HIR/plan enumeration. Canonical work uses ordinary free work;
held enumeration units are not refunded or lent. The complete immediate-old
entry stays independently compiled in `strategy/before_fitting.rs`, and explicit
test forcing retains the old enumerator and its real over-limit refusals.

`hir/expr_nodes.rs` keeps complete Result/Option residual types in the funded
`ResolvedResidualType` box, reducing the common expression layout. Resolution
and generic materialization acquire the new backing and receiving controls
before construction. Retention censuses include each box; the authored pre-bound
conservatively includes its backing too. The private cache codec delegates to
the original Type codec without adding a wire tag, node or depth level. A
complete previous expression module remains compiled as the layout, full-field,
Debug and clone-backing control, and both source inventories inspect it.

`cleanup_plan/replay/compact_stage.rs` owns the private staged-result observation
representation: body fields stay inline and residuals retain the complete
canonical source behind prepaid backing. Canonical CleanupPlan data remains
the admission and replay input. Its test children retain the full original flat
plan producer, observation shape, header traits, and lexical marker producer;
the live producer and borrowed-key comparator retain all semantic work.

`factored/paired.rs` holds the synchronous weighted-language comparison. It is
compiled only for tests and no production comparison calls it: it ran only for
the ActiveBuilder payer and debited its own work instead of the canonical
comparator's, so observable work depended on the payer. Its
function/budget/current-ledger bound invocation acquires actual scratch and
primitive receiving frames; complete owning return carriers remain per-call.
It compares complete labels and checked multiplicities by value, retaining the
preceding canonical comparator for every inconclusive result. The proof grants
no source, publication or physical cleanup authority. [Paired weighted
comparison v1](PAIRED-WEIGHTED-COMPARISON-V1.md) owns its qualification boundary.

`factored/canonical_shared.rs` owns ordinary immutable weighted payload sharing
for both ordinary and selected lexical canonicalization. Moved vectors retain
full backing reservations; Rc headers, frame slots and map nodes acquire their
actual layouts before construction. Sharing keeps the original len-plus-one
copy work and zero-byte sticky payer authentication. The complete original
receiver remains in test-only `factored/canonical_before.rs`; source-custody
inverses join its full interior and the HIR authority scan includes both owners
and their receiving controls. `canonical_shared/ordered_alias.rs` owns the exact
non-sink/no-moves/single-epsilon immutable closure receiver; it retains every
original route/skeleton work request and authenticates the same held memo owner.
The complete a33 receiver and BTree alias helper remain test-only controls in
`canonical_shared/before_alias.rs` and `canonical_shared/epsilon_alias.rs`.
Qualification and application fit remain pending.

`canonical_shared/ordered_weights.rs` owns the numeric closure/closed-accumulator
AVL arena, with paid dense node backing and parent-linked ascending iteration.
Numeric keys never index directory capacity. Published closures are immutable;
a unit-singleton closed state borrows its authenticated closure, while general
weighted states retain a separate paid arena. The original weighted traversal,
checked arithmetic and exposed work requests remain unchanged. State/signature
dictionaries keep their preceding trees. Persistent singleton successor states
use `canonical_shared/inline_weighted.rs`: One and Many keys compare their exact
ordered contents. One keeps its paid tuple inline in the shared allocation;
moved roots and general successors retain their fully paid Vec backing. Enum
receivers and the actual shared layout are acquired before construction. The
complete immediate receiver is `before_inline_weighted.rs`; qualification and
any physical benefit remain pending.
The complete immediate BTree receiver is retained in `before_ordered.rs`; full
source inverses and allocation-free comparison adapters preserve older controls.
This source-only draft's focused qualification is pending.

`canonical_shared/paid_many.rs` owns the composed ephemeral label targets:
first/repeated One stays inline; a paid distinct-child promotion uses the
existing fallible flat-vector physical owner, bounded search and sorted shifts.
The unobserved route retains tree Many. Both actual successor families acquire
new helper/return/iterator layouts before formation; sorted output retains the
same immutable sharing, arenas, compact nodes and cold Memo. No budget ceiling
changes. Selected replay uses the owned outer label tree with inline One targets. The
Groups label transport is retained only as an independently compiled immediate
control: its additional receiving banks exceeded the removed tree cost in the
observed singleton case. Distinct children still use the paid flat producer;
empty and repeated-single-child routes retain the exact preceding tree producer.
`before_selected_route.rs` retains the whole immediate canonical receiver and
all its original Groups banks. This repair is source-only; renewed qualification
and physical comparisons remain pending.
`successor_targets.rs` remains the complete old One/tree-Many type for
independent controls. `before_paid_many.rs` and its terminal/comparison children
retain the complete immediate receiver and actual production comparison caller;
all old helpers/tests remain source-bound and all children join the three raw
inventories. Focused executable and application qualification remain pending.

The source-only #884 candidate keeps the actual ordinary canonical frame loop
in `canonical_shared/lexical_successors/frame_loop.rs`. Its two lexical
successor expansions retain separate primitive caller banks per activation;
fresh label/target/iterator/owning payloads remain paid per formation. The
complete immediate receiver and production comparison caller stay compiled in
`before_lexical_successors.rs` and its child. Fixed diagnostic counters and
focused controls do not grant authority or establish gain. See
[Lexical canonical successors v1](LEXICAL-CANONICAL-SUCCESSORS-V1.md); combined
source binding and runtime qualification remain pending.

`hir/resolve_program/initial_loan_plans.rs` owns the initial authored and
instantiated loan-plan attachment. Active construction captures one existing
CFG reservation and funds complete planner scratch. One caller-held staging
directory stores groups of at most 32 plans inline (roughly 20 KiB of bounded
stack storage); larger groups acquire an exact paid heap directory after the
first complete plan. The same directory is cleared between authored and
instantiated groups.
Each group installs only after its complete collection succeeds, with authored
attachment preceding instance planning. The later canonical caller still
rebuilds and compares every full plan independently; initial attachments grant
no admission or sizing authority. Unobserved construction keeps the legacy
planner. Linked-workspace metadata rebuilding uses the same current-member
attachment boundary. Linked byte-slice provenance borrows authored functions then
instances through the unchanged full derivation instead of cloning their HIR.
Declaration-index disposal sends only nominal children to its existing iterative
frontier, so scalar leaves and empty nominal arguments need no queue.
`loan_plan/canonical_sink.rs` owns the private independently derived borrowed
row Source for captured canonical validation; it grants no attachment authority.
`hir/canonical_loan_storage/caller/stream.rs` owns complete endpoint/edge
comparison and the existing final lookup tuple emission from those rows. The
original materializer, complete caller, ordered unions and late Deferred
frontier remain independently executable. This source candidate is unqualified.
`loan_plan/funded_flat.rs` owns the exact-current-member paid planner,
while `bounded_output/cfg_reservation.rs` owns its affine ledger and prepaid
physical-refusal carrier. `loan_plan/cfg_directory.rs` owns private mutable AVL
scratch for paid CFG identity, root, point and edge directories and endpoint
live sets. Private candidate/planner alias, binding, ownership, parent and
nonconsuming inventories use the same paid directories; `directory_access.rs`
keeps borrowed receiver dispatch separate from the saved BTree policy, and
`origin/funded.rs` retains the original projection constructor with a paid
borrowed-reference cycle set. `paid_live.rs` owns private seed/live/edge receivers;
the paid draft parameter leaves the public BTree draft unchanged. Predicate and
traversal active/allowed sets share those nodes. Borrowed cursors prepay two
references and use O(n log n) successor traversal; consuming drain remains linear.
Sticky removal moves existing nodes without allocation or refund. Missing nodes are prepaid before mutation; unique rotations and
ordered extraction allocate no additional nodes. The public BTree planner and
complete saved planner retain their independent storage policies.

`hir/validation/identity_directory.rs` owns the validator's private ordered
expression/value identity sets. Its sealed keys share immutable backing.
`transaction.rs` borrows the current root while paying and constructing a
shared or weak suffix, then mutates the unique prefix and rotates without
further fallible work. Each actual new Rc node acquires its owning carrier and
literal initializer before construction. Snapshots share a root; duplicate
priority precedes acquisition. `iter.rs` provides allocation-free ordered
cursors with an address-space bound derived from private AVL construction.
`identity_insert.rs` preserves caller order. The complete saved function,
iterative, recursive and closure receivers use independent original BTree
storage through test-only entry adapters; the original conservative BTree
receiver and full controls remain in `identity_insert/coarse.rs`. Whole-chain
and directory controls retain exact/short sticky refusals, complete identity
state and actual allocation through Drop. Requested allocation and cumulative
acquisition remain separate: shared path copies may allocate more than an
amortized BTree insertion. Qualification and application recovery are pending.

`hir/closure/paid.rs` and `paid/copy.rs` own the private validation product's
canonical identity/result backing and literal parameter/body constructors.
`hir/validation/closure.rs` routes all four direct identity insertion sites
through the existing constructor payer, retaining capture and merge diagnostic
priority. The copied root is a direct `ResolvedExpr`; child boxes retain their
actual constructors. Shared declaration/value/expression identities clone without
new backing. Complete shape validation and the three ordinary canonical plan
builders retain their order and work, and remain residual funding domains.
Recursive scalar and fixed affine/mutable/borrowed admission defines the copied
variant/statement inventory; a complete legacy fallback preserves future profile
behavior while explicitly remaining unpaid. Metadata types beyond the existing
bounded replay clone census likewise retain a complete unpaid clone rather than
introducing a shape refusal. The original public product and full
saved receiver/corpus stay independent; source-only controls make no allocation
or application recovery claim.

`hir/validation/scope_checkpoint.rs` owns private persistent ordered ownership
scopes. `hir/validation/function_scope.rs` seeds parameter bindings directly
into that paid scope, validates the body through the existing checkpoint-target
publication guard, inserts the full provisional result, and lends persistent
inputs to independent contract baselines. Parameter/result type payload clones
and tree insertion backing are prepaid before construction. A sealed paid owner
holds the mutable scope borrow through the one consuming insertion; dropping it
before insertion preserves the prior root. The complete prior
map function is retained in `function_scope/old.rs` beside the saved expression
and contract drivers; all children are joined into the validator source audit.
`hir/ordinary_scan.rs` owns private inline preflight scratch and paid spill backing.
`iterator_loop/paid.rs`, `iterator_loop/renewal/paid_scan.rs` and
`validation/unsafe_scan/paid.rs` retain distinct traversal and error order;
renewal streams borrowed children without a per-node temporary vector. The
function scope adopts these variants at the existing preflight positions and
propagates boolean scan refusals as errors. Full original scan bodies and the
original renewal owner remain compiled test receivers. Physical qualification
and application acceptance are pending; no quota or budget cap changes.
`hir/declared_collection/paid.rs` owns the current function's borrowed collection
preflight, and its `early.rs` child owns the unchanged early profile traversal.
Typed pending and ordered-set backing is paid before construction; an existing
borrowed invariant lookup replaces discarded formatted identities. The complete
original collection receivers remain in `declared_collection.rs`.
`function_scope/lifecycle/completed.rs` owns one function's monotone required-effect
set and completed exact zero-argument lifecycle roots. Successful roots borrow
identities from the immutable program; generic instances retain the complete
funded collection route. Inline keys select storage only, with prepaid spill
backing and sticky authentication on every hit. The complete prior function
receiver remains compiled in `function_scope/lifecycle_receiver_saved.rs`.
`function_scope/lifecycle.rs` owns borrowed declared-effect keys, borrowed active
lifecycle identities and prepaid distinct imported effect payloads. The complete
original lifecycle collector remains in `inspection.rs`; the complete prior
paid function receiver also remains in `function_scope/backing_saved.rs`. These private owners
preserve the original structural bounds, traversal and diagnostic order; combined
focused physical qualification remains pending.

`hir/owned_text_record/paid.rs` owns funded executable text containment and
text-record admission, with the existing paid collection shape receiver retaining
the complete fallback. Owned substitutions retain their independent semantic
route and pay each actual backing constructor. The complete prior executable
receivers remain in the owning `saved.rs` children.
`hir/validation/executable_profiles.rs` owns one exact immutable-index observation
directory shared by primary validator clones and nested closure validators.
Only known zero-argument non-generic record observations are memoized; every
request authenticates sticky refusal, and per-expression validation remains
independent. The reference-counted carrier and directory backing are prepaid.
Physical qualification and complete validator funding remain separate.

The map-entry adapter retains map publication and its charges. Persistent inputs
have no physical publication map; their guard returns the selected root on Drop.
`scope_checkpoint/transaction.rs` pays each actual node carrier and owning Node
initializer while staging an immutable shared suffix. A scalar depth identifies
the unique prefix; the sealed scope borrow pins it until infallible publication
and rotations by unique Rc access. Binding carriers precede owned payload clones;
copy insertion shares existing binding and identity handles. Sticky zero-byte
checks also cover allocation-free replacement. The full former `3 * height + 8`
receiver and tree insertion remain independent controls in `coarse.rs`/`tree.rs`.
No allocation or application-fit improvement is claimed before qualification.
Branch, loop, match and source-move checkpoints share immutable roots;
mutation pays for copied paths and full binding payloads before copying. Output
publication moves the last complete state into prepaid map slots after child
checkpoints drop. Nested guard publication restores a private scope directly. Contract validation
uses `scope_checkpoint/fresh.rs` to inspect every current flag and share clear
bindings/subtrees, paying complete true-flag payload clones and changed node
constructors before returning a staged baseline. Empty/clear baselines retain
sticky refusal. Its immutable root is shared across independent clause mutation
and publication domains; the full-copy baseline/tree builder remain test oracles.
`hir/validation/record_pattern.rs` retains complete record-pattern admission
against the same ordered read/write interface. Neither owner accepts attached
proof authority or changes the validation traversal or admitted language profile.
`hir/validation/generic_template/values.rs` owns the separately paid persistent
ordered symbolic directory: keys retain existing identity handles and types
borrow the exact immutable current HIR. Wholly unique insertion paths prepay
the leaf before mutation; shared paths publish only a complete paid replacement.
Contract, block, branch, match, loop and closure environments preserve their old
isolation boundaries. Complete old borrowed-map and owned-map test receivers
remain independent. [Validator Scope Checkpoints v1](VALIDATOR-SCOPE-CHECKPOINTS-V1.md)
owns private storage/payment invariants and remaining qualification obligations.

`hir/validation/byte_range.rs` re-derives named-slice and exact inline
owned-Bytes range origins from live scope. Source loan origin bookkeeping
independently retains the same owner for immutable composed-range locals;
call admission and both HIR walkers consume that borrowed authority without a
new retained declaration index or carrier schema.

`hir/validation/call_parameters.rs` owns validation-only byte-operation
signature views and argument ownership checks. Byte views borrow the immutable
operation table and format synthetic parameter identities only for diagnostics;
other signatures retain their owned metadata and full frame capacity census.
The test-only recursive validator retains the allocating signature reference.

`string_ops/take.rs` owns the exact named-String transfer shape. Source and
independent HIR admission retain availability/loan authority; cleanup producer
and replay derive operand moves separately. Engines forward the same canonical
argument/result carrier, with no new runtime identity or public ABI.

`literal_format.rs` owns the closed decoded-template scanner and reserved
operation identity. Source verification and HIR validation independently
admit its dedicated `ResolvedExprKind::LiteralFormat`; the cleanup planner
stages dynamic owned arguments in ordinary CallArgument epochs. The native
and Wasm emitters use private rendering workers, while Project snapshot replay
re-resolves format-bearing synthetic source before accepting retained HIR.

The private retained record carrier is produced by
`workspace_graph/static_text/record_closure.rs` before defining HIR is filtered.
`source_schema/static_text/primitive/helpers/types.rs` authenticates demanded
flat declarations against that source revision and namespace, then exposes the
actual borrowed type members through `ReplayContext::type_count/type_at`.
`primitive/records/prepared.rs` compares layouts and constructs the minimal index
on the same preparation ledger; imported type names and layout facts alone grant
no helper-body or owned-construction permission. The borrowed-record scalar
producer and independent replay receiver restrict reads to current borrowed
parameter roots and exact declared scalar fields.

The additive retained scalar import route captures defining-source facts in
`workspace_graph/static_text/scalar_helpers.rs` before HIR filtering. Its
`scalar_helpers/capture_directory.rs` child precharges borrowed lookup and
authored-order selection storage, classifying each eligible body once; source,
signature and digest authentication still precede inventory publication.
`source_schema/static_text/primitive/helpers.rs` authenticates the demanded acyclic
closure and exposes exact borrowed function members across modules; imported names
never enter the consumer's local declaration-name index. Its `helpers/graph.rs`
child walks each selected body once against a balanced borrowed directory holding
only the caller's functions and already selected external members in publication
order. Charged comparisons, growth and rotations preserve that order; reached
members reserve storage on demand. The closure retains the directory for later
lookup, records contiguous outgoing-edge ranges, and visits each edge once in
Kahn order; a directory hit carries no authority, so first discovery still
runs unchanged target authentication and its provider receipt. The private
`cleanup_plan/replay/selected_entry.rs` preparation transfers its single work and
backing ledger into the existing session, while `scalar_replay.rs` independently
replays each nonlexical scalar helper. `hir/borrowed_scalar.rs` checks exact Borrow
Str/Slice parameter roots and supported scalar read/conversion call shapes;
its Option-u8 child holds independent canonical metadata predicates, with
production Option receiving admission kept closed pending cumulative lookup and
schema metering. The unchanged lexical driver replays the
consumer. Broader imported nominal/loan/intrinsic profiles remain closed and #745
remains open; authored execution and allocator controls await qualification.

Project execution selects interpreter closure admission from the retained manifest
profile in `interpreter/resolved_case.rs`. Project v25 stream-text and its v27
stream-data successor admit pure, explicit-ID owned-String helpers with the
checked parameter/result shapes. V27 additionally admits shared
`Vec<Copy scalar>` parameters only on authenticated non-root helpers.
Entry, ordinary/named tests, cancellable execution and prepared-origin closure
maps use that same selector. Legacy interpreter and Project profiles retain
their existing closed maps; this selection grants no host effects or authority.

`hir/copy_record_collection.rs` and the independent source classifier own the
bounded flat Copy-record Vec element shape. `hir/collection_outcome.rs` and
`source_verify/declared_type/collection_outcome.rs` independently classify direct
two-case results with one or two of these owned vectors; ordinary variant
layout and conditional cleanup own transport, without new graph authority.
The independent `collection_outcome/stream_input` classifiers compose exact
normalization owners with these existing results; [the join contract](INPUT-COLLECTION-OUTCOME-JOIN-V1.md) preserves ordinary carriers and settlement.
Native lowering lives under
`native_emit/expression/vec_ops/copy_record.rs`; Core Wasm lowers the same
checked field words in `wasm/aggregate/vec_copy_record.rs`. Both retain one
canonical Vec owner and the existing scalar storage ceiling. Project/profile
admission remains an independent boundary. The explicitly selected Project v29
stream-data successor uses `hir/workspace_link/stream_record.rs` to authenticate
its retained nominal closure and exact codec outcome shapes after the existing
owned-data linker reconstructs source-owned declarations. Native and prepared
interpreter routes recheck that selected profile; v27 remains frozen.
`hir/declared_collection.rs` and its source twin separately own logical text
collection declarations with no runtime carrier authority. Both reject every
transitive executable use, including uncalled functions; [Declared Text
Collections v1](DECLARED-TEXT-COLLECTIONS-V1.md) owns that explicit boundary.

`source_verify/declaration/record_shape` owns the ordinary owned-Bytes record
shape diagnostic and exact six-field diagnostic dependency used by error-only
recovery. Real parameter bindings retain their original type and ownership;
only a dependent match shape is unavailable after the same declaration refusal.
Independent body expressions, parameter modes, lexical pattern checks and valid
record patterns continue through their existing owners.

`ast/type_properties.rs` owns primitive type formatting and classification.
The reserved mutable callable type has independent source and retained-HIR
admission guards in `source_verify/declared_type.rs`, `source_verify/closure.rs`
and `hir/validation/callable_types.rs`. Leaf type helpers remain under their
existing graph, Wasm, capacity and workspace owners; `properties/scalar_types.rs`
owns the property analyzer's scalar spelling projection.

The staged transactional carrier is owned by `hir/closure/mutable.rs` (fixed
state/argument body product and independent receiver checks),
`interpreter/mutable_closure.rs` (copied state and scoped invocation guard),
`codegen/native_emit/mutable.rs` (success-only native publication), and
`wasm/aggregate/function_value.rs` (guarded indirect call and state commit).
The Rust interop builder's `public_sdk/mutable_callback` renderer retains the
actual source-created native carrier behind an exclusive safe Rust owner.
These internal products do not remove the source or HIR admission guards.

### Byte record parameter cleanup

`src/interpreter/call_frame/byte_parameters.rs` selects a checked terminal
exit for a scalar call with owned records. Selection uses the root commit
or the failed expression and status lane in this frame. A root block
can require a live byte local as well as parameter leaves when an
operation fails or the body completes without postconditions.
`evaluate_control.rs` asks the same executor to preflight and apply that
complete vector before truncating the block. The function, body and frame
must agree. Parameter-only exits settle at the call boundary. Lexical
certificates, staged temporaries, partitioned and fused owners are outside
this path. The allocator probe
in `scripts/verification_audit/ownership/observe.rs` runs in a separate
test executable and is never linked into the compiler.

### Agent and generic owners

The optional [local arithmetic agent](../scripts/checked_agent/README.md)
runs outside the compiler. `serve.py` authenticates each loopback request,
`tasks.py` reserves the caller's budget, and `executor.py` runs an offline
model and the compiler in separate macOS sandboxes. Only the checked
interpreter output populates stdout. Receipt replay rechecks the exact source.

For standalone source Agents, `project/agent_lowering` selects exactly one
declaration by stable ID and compiles its canonical definition. Observation,
proposal and lifecycle callers retain their own selection diagnostics.
`agent_lifecycle` resolves the checked module once for stage binding and
proposal derivation. The proposal compiler validates the resolved HIR.
With an active builder budget, source selection retains the original
recompilation steps and charges. Linked projects use their own verified
source association in `project/agent_linked`.

The additive `agent_lifecycle/iterative` module owns checked Step transitions,
per-turn authorization, bounded stage execution, and iterative evidence. Its
step validator maps checked variant fields back to exact State/Result records;
the frozen one-pass lifecycle retains its existing owner. The `iterative/effects`
module binds scalar operation registries to deployed contracts, meters calls and
encoded argument/result bytes, and validates host results before reduction.
`agent_runtime_v2` exposes the direct consuming producer implemented by
`execution_revision/typed`; it owns exact invocation inputs and joins evidence
only from the run it actually executes. The private `iterative/driver` reserves
stages and exposes the effect and transition boundaries to
`iterative/effects/durable`, which owns the trusted-store execution adapter.
`agent_runtime_v2/checkpoint` owns only the closed journal codec and accounting;
its hashes confer no authority. The durable producer replays checked stages and
fresh authorizations before accepting retained host observations, charges replay
fuel, and stops on uncertain delivery. `execution_revision`
joins retained Project source, ProgramRoot, deployment, invocation and actual
lifecycle evidence through opaque consuming producers. These associations grant
no host authority. The generic collection helper under `hir/generic_collection`
owns exact private Box/Vec signature admission; source verification and HIR
materialization independently validate concrete substitutions.

The additive durable target selector in `iterative/effects/durable` and the
joined Runtime v2/migration wrappers forward only caller-held native compiler
or Core Wasm runtime capabilities into that same journal driver. The target
does not enter checkpoint identity or grant effect authority. A linked Project
without exact retained Wasm source refuses selection before the initial
migration handoff store commit; accepted replay still checks the ordinary
identity, limits, grant and observation sequence before further dispatch.

Private generic collection and iterator-helper admission lives in
`src/source_verify/declared_type/generic_collection.rs` and the independent
`src/hir/generic_collection.rs` profile. Existing monomorphization and HIR
validation check all eight concrete Copy substitutions; Box/Vec interpreters
and backends consume the same canonical cleanup plans and runtime carriers.
The [owning specification](GENERIC-COMPILER-COLLECTIONS-V1.md) defines the exact
private signature boundary.
The [generic iterator profile](GENERIC-ITERATORS-V1.md) reuses those source/HIR
classifiers for scoped `Iter<T>` and `IterStep<T>`, with exact Step field
identities and independent match-binding ownership validation.

Authored generic variant admission is owned by the independent
`source_verify/declared_type/generic_variant` and `hir/generic_variant` profiles.
The HIR validator checks all concrete substitutions and match bindings.
`cleanup_plan/build/generic_variant` produces the canonical arm-result and
continuation transfers; native and Wasm helpers consume those transfers in
order. Private workspace signature admission checks retained declaration facts
in both workspace collection and HIR linking. Public signatures retain their
separate admission boundary.

## Representations

`src/parser/effect_rows.rs` validates [callback forwarding](FUNCTION-VALUES-V1.md#forwarding-a-callback)
and emits checked direct-call instances in bounded acyclic chains, one for
each target or ordered [pair of targets](FUNCTION-VALUES-V1.md#two-callbacks).
The graph records the authored helper, targets and forwarding links.

For [live terminal sessions](TERMINAL-EVENTS-V1.md#run-an-application-between-events),
`src/hosted_interpreter/terminal_events/session.rs` owns the event provider,
output sink, polling and restoration of the host-supplied terminal. The
session uses a separate operation budget for its one virtual read path.
Ordinary filesystem providers retain their existing bound.

The registry compiler and unpublished toolchain share one compiler library and
`src/cli_driver.rs`. The root dispatches; `context_dispatch.rs` owns the
bounded source, Project, and prepared Rust API context routes;
`options.rs` parses bounded command options, `report_options.rs` parses report/analysis options, and
`source_execution.rs` owns single-file build, run, and diagnostics.
For [protected commands](COMMAND-FLOW-V1.md), `hosted_interpreter/flow.rs`
resolves the selected program and `flow/walk.rs` checks source and sink
ordering before dispatch. `flow/confine.rs` owns the opt-in value labels and
redactor digests. `flow/prompt.rs` checks host-attributed model
requests before the underlying adapter starts. The host owns the policy,
destination binding and prompt provenance. Ordinary grants remain independent.
Its `diagnostic_pages` child recomputes single-source diagnostics and binds
an ordered, [paged response](DIAGNOSTIC-WRITER-V1.md#single-source-check-pages)
to the exact input and filter. It has no persistent state or commit authority.
The `matrix` child routes [Project family queries](PACKAGE-MANIFEST-V1.md#read-only-target-query)
through the authenticated Project check. `cli/build.rs` owns target
visibility and defaults. `project/manifest/tables.rs` owns the required
family and matrix decisions. The offline [ELF reader](ELF-ISA-V1.md)
has no role in compilation, execution or artifact publication.
`diagnostic/writer.rs` borrows caller output for shared JSON/human rendering; the CLI report path owns its stream lock. Active bounded JSON retains the complete legacy renderer and its logical quote order. Neither writer nor stream lock certifies prepaid report/output storage.
`help_dispatch.rs` prints the global and scoped `cli::help` surfaces.
`cli/help/authoring/tasks.rs` owns V6 fixed task/profile pages over an embedded scaffold-derived descriptor and the existing library catalog. Its test child rederives complete manifest/source/import bindings; help itself performs no host I/O or source compilation. The old V5 cards and v2-v8 scaffold capsules retain their owners and bytes.
The `source_execution.rs` module’s `fused_profile` child dispatches the explicit source-only profile before
ordinary checking. Public `fused_source` parses once and lends a private full
selected owner to each target; it accepts no caller HIR or grant.
[Fused source profile v1](FUSED-SOURCE-PROFILE-V1.md) owns the finite caller
account policy and pending executable admission qualification.
`cli_driver/native_test.rs` owns explicit bounded execution of Project v26/v28
native test artifacts; `project/native_test.rs` selects only authenticated test
roots and reuses the existing native source-command emitters and publication
checks. `native_scratch.rs` owns identity-bound scratch cleanup. The route adds
no interpreter argv/file provider or manifest capability.
The CLI uses a shared launcher for native children of file and Project runs,
command policy, the fused profile, HTTPS and both regular and declared native
tests. It clears inherited variables except for `SystemRoot` on Windows for
startup. Ordinary file and Project runs can also pass [explicitly granted
variables](TEXT-TOOLKIT-V1.md#flags-that-grant). This limits process exposure
without sandboxing the child or changing source capability checks. The CLI's
own environment, build tools, Node runners and executables launched directly
are outside this policy.
The standalone binary supplies no private-host hooks.
The private `source_live_cli` host supplies the versioned durable source CLI,
held-directory checkpoint store and restart-stable clock. It derives bindings
from retained Projects and explicit task/read snapshots, then uses the existing
source journal and migration driver. A predecessor-held claim restricts CLI
migration to one destination; neither journal hashes nor that claim authenticate
a store replaced or rolled back by its owner.
`crates/semaprax-toolchain` owns the `doctor` implementation and the held-parent
staged publication behind its `new`; the compiler library owns the bounded
standalone `new` route (`src/project/create.rs`), and both share one grammar and
one scaffold. The toolchain also owns the
Project Native Rust package publication adapter, and safe Windows revision-store
host. Its `rich_native_host` module wraps admitted rich-Cargo builds and native
callback dispatch with path-free human/JSON refusals. The private
`native-authority-check` command inspects selected plan, crate, and tool bytes,
target, trust policy, and per-call effects without launching Cargo or native
code; the full CLI does not yet route rich-Cargo builds. Its `opencode_host`
module owns the explicit fixed-provider process,
transport receipt binding. `bounded_capture` owns shared Unix nonblocking
process-group capture; `claude_host` owns the separate native Claude print-JSON
transport and reported-usage validation for [repair V3](CLAUDE-PRINT-REPAIR-V1.md).
The private repair host keeps config parsing and receipt rendering in
`source_live_cli/repair/config.rs` and `receipt.rs`; both transports retain the
same compiler-owned lifecycle, proposal decoder and checkpoint recovery. Its source adapter
implements the existing lifecycle `ProposalSource`; compiler-owned `run_live`
retains canonical proposal admission and checked deterministic stages. The
core exposes only the existing read-only retained-value encoding for context.
`live_invocation/priced` wraps the generic kernel with paired work and money
reservations. `live_invocation/persistence/priced` commits both in one additive
checkpoint envelope; recovery preserves unknown charges and never authorizes
redispatch. `live_invocation/io` and `persistence/priced_io` own the opt-in v2
outer envelope's exact logical request bytes, maximum response reservations,
and successor I/O carry. Monetary and I/O handoffs share one predecessor
identity, generation, and chain. Existing generic journal bytes remain unchanged.
The source-specific checkpoint grammar lives under
`src/live_invocation/source_journal`; it uses the existing caller-owned
`CheckpointStore` and keeps the generic journal wire unchanged. Its validated
recovery data supplies the existing cumulative ledger's source restoration
route. The v2 execution profile additionally owns full stage-fuel reservations,
charged replay reservations, optional usage observations, and terminal snapshots.
`source_journal/io_v5` owns additive cumulative request/response reservations
and their nonrefundable migration carry; [Source Live I/O v5](SOURCE-LIVE-IO-V5.md)
defines the bound limits and the private CLI v3 projection.
`source_journal/wait_v7` owns the opt-in combined model-wait inventory, canonical
wire, replay closure grammar, fuel and phase-specific capacity; `sink` retains
the one caller-owned checkpoint writer. Frozen v1-v6 profiles remain separate.
`source_journal/owned_wait_v8` owns the separate private typed owned-wait
inventory, exact E/B bindings, phase capacity and fixed same-file append
adapter. Its `inventory/accounting` child retains the exact Context borrow in
an incremental authenticated accounting prefix; the target protocol's
`owned_wait_v8/settlement/accounting` child owns shared reservation/result-charge
verification. Pure entry checking publishes no authenticated history. Its shared journal container retains the exclusive physical lease;
borrowers keep that container through owned stages. Physical uncertainty
permanently poisons the container; pure prospective row refusal does not.
`live_upstream` owns fresh initialization through real reservation and State
ACKs, followed by one actual Observe and TurnObserved ACK, in an explicitly
selected initialized profile. Its private `runtime` child owns lifecycle custody independently of disposable
borrowed session handles and dispatches the existing acknowledged failed-Observe
cleanup/Stop tail. Its `continue_run` child consumes the retained first Model
through the original Authorize/effect/Reduce/Step ACK joins into the existing
second-turn driver. Success retains only the consumed Report projection; each
incomplete join retains its physical owner in runtime quarantine. An actual
first-turn failed target retains its typed State owner in runtime custody and
can enter the existing acknowledged State cleanup, receipt, and sticky Stop
driver; a failed cleanup boundary retains the reached owner without retry.
The `failed_state/continued` child retains the actual second-turn failed-target
State through the same fixed State cleanup/receipt/Stop adapter. Its distinct
continued lineage borrows the original funding hold and checked proposal; it
cannot reconstruct owners from journal evidence. Normal close is admitted after
authenticated Complete Report consumption or acknowledged failure Stop. Pending
physical phases refuse normal runtime close; forced host teardown retires
journal authority before backing release and does not claim semantic settlement.
The `runtime/abandonment` child owns the bounded actual Refused route: its
private ACK-created permit allows `registered_stage/authorize/abandonment` to
consume the original scalar-only Refused Decision and State. The candidate and
inventory `refusal` children validate exact inert refusal coordinates, canonical
State operations and successful receipt before Stop; they cannot create owners.
The `runtime/recovered_authorize` child owns exact first-TransferCompleted
recovery. `candidate/authorization_recovery` derives inert current-tail facts;
`live_upstream/authorize` issues a consuming reconstruction permit, and
`registered_stage/live_run/authorize/recovery` retains materialized State even
when a subsequent guard fails. The physical `store/source_v8/recovery_grant`
child binds the one recovered append transition to exact prefix pins. Recovery
then reuses charged source Authorize and the existing two-turn owner chain.
The `runtime/shutdown` child owns eligible first-model Completed State
abandonment: its private Started-ACK permit enables the interpreter
`registered_stage/live_run/shutdown` child to release the original State.
Candidate/inventory `shutdown` children validate exact Completed basis, wait,
proposal, compiler operations and observed receipt before Cancelled Stop.
`runtime/public/shutdown` exposes the opaque prepare/finish/shutdown boundary;
other quarantined phases retain custody. Public construction is owned by
the `runtime/public` child described below.
Its `wait` child retains the actual helper park;
`append/checkpoint` seals the frozen v2 frame from the same held session and
actual witness inventory without exposing the key or restoring an owner. Historical rows cannot
mint physical owners or permits. The `append/owned_effect/consumed/reduce_hold/terminal`
child owns final registry retirement: only consumption of the actual claimed
Complete Report can settle its same inherited hold against the exact current
terminal ACK. All incomplete holds retain quarantine on Drop. `append/owned_effect/intent` owns the actual
held Intent durable ACK and sealed successor; its callback-free registry
transition retains the same exclusive future-Reduce hold. The consuming
`live_upstream/effect/authorization/prepared/intent/activation` adapter owns
fresh post-ACK checks and the zero-target-call engine activation permit. Its
`intent/dispatch` sibling consumes that actual Activated owner and carries the
private invocation accounting ledger with the same hold through one host call;
`registered_stage/effect/live_append/intent/dispatch` owns the shared legacy
and live dispatch body.
`registered_stage/reduce/live_stage` borrows inert full-Step or failure facts
from the actual physical reducer stage, including canonical cleanup vectors
and observed evaluator fuel; descriptive facts grant no execution or cleanup
authority.
The source, append, and engine `settlement/cleanup` children retain actual
Recorded ownership through fixed cleanup ACKs, physical Decision release,
receipt settlement, and guarded one-use Outcome handoff with the same ledger
and future-Reduce hold. Failed target or observer settlement retains its actual
State obligation; postmint guard loss retains actual Executed ownership.
The `observe/settlement/failed_state` and closed continued descendant retain
actual failed Observe ownership through fixed State-cleanup ACKs. Engine
`observe/failed_cleanup` captures real per-action outcomes around the existing
release primitive; postrelease checks use actual released holders and cached
facts. Append, candidate and fold `failed_observe` children bind the exact
failure/vector/Started index and current lineage. Continued cleanup retains the
same ledger and Reduce hold; initial cleanup creates neither. These private
routes require owning runtime verification before acceptance.
The source and append `settlement/cleanup/reduce` children consume that actual
Executed owner through the original full-F reservation ACK, spending the same
prospective hold under the append marker. `registered_stage/reduce/live_stage`
then enters the existing evaluator with those same roots and retains Staged
ownership, observed fuel, accounting, and the fresh charged Reduce lineage.
Default ObserveOnly remains separate.
The later `continue/later/settlement/start/resume` child moves the actual Parked
owner through the existing continued Resume interpreter with a closed lineage
permit. Its `observe/settlement/later_carry` Completed selector accepts only the
successful physical Resumed State, retaining failures and exact observed fuel.
The fixed Model writer owns the Completed ACK and cumulative hold transition.
Its `completed/join` child checks the exact physical Resume/Completed pair and
moves the owner into the existing continued authorization/effect/Reduce/Step
pipeline. The source `model/join` child retains the actual request and ACK
history; `continue/join` selects the physical hold from either the first Step
or the retained later Step. No journal fact constructs this lineage.
The append `step/continue/run` child composes the actual first Continue owner
through the second turn and terminal Report projection. It derives the journal
from that physical owner, delegates every ACK and effect to the existing fixed
joins, and seals each incomplete owner in a private opaque quarantine while
retiring the store. It is not a public session or a runtime quarantine registry.
[Source Agent owned wait v1](SOURCE-AGENT-OWNED-WAIT-V1.md) owns these bounded
private successors. Its restart child may reauthenticate only a first-turn
Prepared prefix, materialize fresh Bytes backing, and consume that owner once
through the original model path under a separate trusted-host grant; later,
uncertain and post-intent prefixes remain closed. Public Agent execution and
the remaining recovery classifications remain unfinished.
The `live_upstream/runtime/restart` child consumes that exact Prepared owner
directly into the existing runtime slot before Model continuation. Completed
Model owners enter the same full two-turn chain as fresh runs; continuation
failures retain their reached physical owner in a distinct restart quarantine.
No caller session receives a restored owner, new reservation ledger, or store
authority. The source-added process and append-fault gates remain unexecuted.
`source_journal/policy_v6` owns independently folded quote reservations, observed
and unknown exposure, and cumulative policy carry. Its V6 profile composes I/O
limits and restores reservations before source continuation.
`provider_adapter_sdk/source_bridge/policy` owns ordinary adapter quote admission
and observed overage accounting; the journal remains the durable authority.
[The speech adapter](../examples/spoken-instruction/README.md) in
`provider_adapter_sdk/speech` binds a checked sequential channel to one
negotiated voice and price. The host owns transport and playback. The SDK
bounds PCM, reserves live calls in memory and releases recordings only
after source acceptance. Replay consumes an explicit recording.
`provider_adapter_sdk/bridge` implements the generic `ModelHandler` seam over
explicit adapter capabilities. It streams deltas through the existing compiled
Proposal decoder before the kernel's independent compiled-schema decode and
authorization. `model_budget_policy/live_hook` composes explicit request-bound
host token/cost estimates with the existing work hook, retaining conservative
charges in memory without claiming generic-journal crash recovery.
`model_budget_policy/retry` owns bounded in-process adapter attempt scheduling
and the reservation trail. It consumes an explicit provider factory and host
backoff/classification seams; it adds no durable journal or deployment authority.
`model_budget_policy/durable` derives retained execution and deployment limits.
`model_budget_policy/request_limits` owns the granted, read-only request
planning report; the ledger repeats its admission check at dispatch. Its
`source` child maps that query to an existing typed `yields` request and answer
and holds no authority of its own.
`model_routing/engine` is the one deterministic model-routing decision core
(screen, rules, policy, frozen plans, advisory validation, v2 rendering,
cache/replay), also mounted as the `publish = false` workspace crate
`semaprax-decision-core` that `semaprax-harness` re-exports; it has no I/O and
mints no deployment, grant or transport. `model_routing` is its runtime-facing
boundary: an untrusted recommendation over host-admitted ids that existing
deployment and durable-policy authority rechecks
([decision core](DECISION-CORE-V1.md)).
The sorted-key JSON writer in `model_routing/engine/json.rs` also supplies
canonical bytes for owned-frame checkpoints and the v8 owned-wait journal.
Each reader checks its own schema, bounds and authentication. The owned-frame
codec shares immutable declaration spellings from the checked program during
decoding. Field order, type and binding checks still use the wire values.
`live_invocation/policy_kernel` and `policy_kernel_v3` compose that scheduler
with caller-owned checkpoints; the V3 journal binds exact SDK envelope-byte
reservations beside frozen V2 policy bytes. Journal recovery validates all
retained associations before the scheduler can construct an adapter.
`provider_adapter_sdk/vendor` owns Responses and Messages wire normalization
behind the explicit `HostHttpStreamTransport` seam. The host retains origin,
TLS, proxy and credential configuration; compiler-derived Proposal admission
remains in the streaming/schema owners.
`provider_adapter_sdk/vendor/http` implements the native HTTPS seam with
explicit origin, TLS and credential configuration, disabled redirects/proxies,
and bounded buffered responses. It does not provide incremental network polling.
`authentication` owns explicit Rust-host secrets, bounded Argon2id password
hashing, authenticated session transitions and account/session composition.
Storage, entropy, clock and signing authority remain supplied by the embedding
host; no source operation or generated backend authority is added. See
[Authentication host v1](AUTHENTICATION-HOST-V1.md).
`authentication/broker/checked` evaluates a pure credential-use request
and binds the exact module, entry and scope. `authentication/broker/lease`
ties a one-use approval to a particular broker and host-held sink.
The authorizer supplies the decision. Only the sink holds the credential.
`authentication/identity/verifier` accepts a host-selected external issuer,
current key generation and time. Only verified issuer, subject and
audience reach `authentication/identity/policy`. Its retained, pure
application function must return true before the host handler runs.
External tokens create no local session.
`job_runtime` owns single-job checkpoint persistence and host-driven execution;
`job_fixture` owns lifecycle decisions and `job_evidence` owns replay validation.
Payload admission uses a supplied compiled schema; handler implementation and
checkpoint storage authority remain explicit host responsibilities.
`job_runtime/source_handler` binds a retained, effect-free source callable to
a domain-separated deployment identity stored in the existing job descriptor.
Its checked drive verifies descriptor and schema before the existing runtime
claims work; evaluation uses the retained-call interpreter without adding host
authority. Imported callable closures remain outside this bounded source route.
`provider_adapter_sdk/progress` reassembles bounded caption fragments for
one source model attempt. The host grants a static plain-text vocabulary
and a synchronous display callback. Only exact matches select a frame.
The source bridge checks cancellation and live authority before display.
Captions cannot populate proposal bytes, journal records or effect arguments.
A stop or blocked display requests cancellation and preserves cost uncertainty.

`provider_adapter_sdk/source_bridge` adapts the ordinary source `ProposalSource`
with explicit fresh adapter factories, bounded canonical retained context, and
`streaming_proposal_decode/source` admission against the authoritative source
Proposal schema. `streaming_proposal_decode/grammar` consumes a bounded
DAG lowered by both schema owners, enforcing nested identity/order/scalar
rules while retaining final whole-decoder admission. Sorted auxiliary case
lookups narrow candidates per byte without changing declaration order.
`AgentRuntimeV2::run_live` consumes that ordinary source
through Direct Runtime v2 only after canonical proposal admission and at the
typed-effect boundary; submitted proposal inventories are refused on this live
route. The separate `run_live_bound_model_durable` entry in
`execution_revision/typed_durable` reuses Source Live Journal v2. It binds the
typed registry and effect ceilings into the program-root commitment, ACKs model
intent before adapter dispatch, and restores typed effect accounting from exact
acknowledged observations without redispatch. The source adapter retains raw
settlement bytes for that journal; canonical decoded proposals alone enter
source authorization. It adds no provider transport or ambient authority.
`execution_revision/typed_durable/model_wait` exposes the separate ordinary-v2
interpreter wait route. `agent_lifecycle/iterative/model_wait` derives its opaque
checked wrapper binding; `agent_proposal/model_wait` projects decoded Copy
carriers. The source-live session owns charged preparation/resume/replay inside
the same journal and retains the existing model-intent dispatch boundary.
The typed owner joins the actual terminal and ordinary model evidence roots.
[Source Model Wait v1](SOURCE-MODEL-WAIT-V1.md) owns this bounded profile.
`agent_lifecycle/iterative/model` owns the separate bounded local target-parity
model boundary. It projects the lifecycle-owned Proposal request into one
canonical authority-free request, consumes a private per-turn grant, reserves
model call/byte/fuel accounting before an injected host, and emits independently
replayable canonical evidence. The combined test seam runs the surrounding
checked stages and target effects on interpreter, native C11 and Core Wasm; it
does not make the Direct Runtime provider adapter a target ABI or add provider,
network, checkpoint, or production-backend authority.
`compact_semantic_projection/selected` wraps existing task, public API, candidate,
and Agent graph producers and independently regenerates selected content on
replay; encoded evidence cannot replace the owning compiler object.
`semantic_service_transport/compact` selects from exact retained service
snapshots and feeds the same codec; MCP forwards to that dispatcher.
`cli/compact` owns explicit host input/replay paths and writes only stdout.
`compact_semantic_projection/model_text` owns additive model-text v2 with
selective dictionaries and bounded expansion. It normalizes independently
decoded bytes through the existing projection encoder, preserving v1 wire
semantics and producer authority.
`embedding_api/analysis_request` owns source/label/symbol preflight and bounded
refusal echoes for stateless operations, with shared hard caps for execution.
`embedding_api/project_session` exposes caller-owned source admission and the
existing semantic service through opaque handles and canonical reports. It
retains the service's staged refresh and replay boundaries; caught stateful
panics poison the facade rather than presenting its state as reusable.
`model_call_receipt/invoice_import` bounds raw invoice input before explicit
adapter verification, retains canonical imports and reconciliation evidence,
and gives neither record dispatch authority. `audit_view/canonical` owns the
exact audit wire projection; verification requires complete disclosure coverage
and independently retained payload association.
`model_call_receipt/emission` provides checked receipt methods on actual live
run/checkpoint objects while keeping required host facts explicit.
`model_call_receipt/receipt_decode` owns the bounded canonical v1 inverse.
`model_call_receipt/generic_enrichment` reconstructs rich host-bound receipts
from validated journals and independently compiled decode outcomes; observed
adapter joins retain separate logical and transport byte counts.
`model_call_receipt/source_enrichment` binds recovered source attempts to
independent host facts and canonical observation/prompt preimages. Recovery
retains the already-committed optional ProgramRoot for read-only comparison;
identity and journal wire formats remain unchanged.
`model_call_receipt/observed_usage` projects only declared provider accounting
into the existing reconciliation vocabulary, preserving missing dimensions.
`model_call_receipt/journal_projection` validates generic journal inputs and
folds per-attempt evidence; `model_call_receipt/source_projection` folds opaque
recovered source checkpoints. Both bind the complete journal chain, preserve
unknown host facts, and export read-only Audit Capsule object references.
Neither projector writes journal rows or grants replay/dispatch authority.
`provider_adapter_sdk/observation` decorates actual adapters with bounded,
commitment-only ordered attempt capture. `model_call_receipt/adapter_projection`
joins settled captures to independently validated generic journals and compiled
schemas using the live bridge's shared request projection.
[Model Call Adapter Evidence v1](MODEL-CALL-ADAPTER-EVIDENCE-V1.md) owns that
additive evidence and its zero-dispatch replay.
[Model Call Journal Receipt v1](MODEL-CALL-JOURNAL-RECEIPT-V1.md) owns this
additive schema separately from the enriched host-metadata receipt contract.
`agent_runtime_v2/source_model` owns the additive source-model binding and
redacted attempt observations. The bound streaming adapter checks deployment
selection and compiler schema before dispatch; `execution_revision/typed`
joins that exact binding, attempt digest and closed outcome into EvidenceRoot
v4. Its opt-in policy path reuses `model_budget_policy` admission before
adapter construction and commits nonrefundable reservations. The compatibility
live route retains v3 roots. This addition is nondurable;
[Source Model Operation v1](SOURCE-MODEL-OPERATION-V1.md) owns its scope.
`agent_lifecycle/iterative/source_live` owns the one ledger and replay cursor;
its optional session hooks reuse the checked loop in `iterative/driver/live`
for fresh and recovered execution. Replayed stages reserve fresh fuel before
evaluation, while acknowledged model/effect results replay without physical
redispatch. Unresolved intents fail closed. Recovered terminal bytes are an
opaque receipt, never a newly checked carrier or continuation authority.
`source_live/migration` selects both retained Project role closures, rechecks
the predecessor's actual Suspend State against its flat schema, and reuses the
checked pure migrator from `execution_revision/typed_migration`.
`source_journal/migration` owns the additive v3 handoff identity and charged
pure-evaluation prefix in the same source journal. After an acknowledged,
schema-checked migration settlement, the checked live driver starts at Observe
on the migrated State; it skips Initialize and carries the predecessor's
model, stage, effect, turn, fuel, clock and deadline commitments forward.
Uncertain model/effect intents still forbid redispatch. Store freshness and
exclusive writer ownership remain caller obligations across both checkpoints.
The private adapter's `source_checkpoint` module records explicit model attempts
through that sink. Its `durable_source` wrapper borrows the driver's ledger for
one attempt, acknowledges intent before transport and settlement before exposing
response text, and records optional usage in the same journal. The private `source_live_cli`
host composes that adapter with an explicit filesystem checkpoint store for
run, resume and checked migration. An in-memory receipt is not a checkpoint.
For [local model execution](SOURCE-LIVE-CLI-V1.md#run-a-checked-agent-with-an-adopted-local-model),
the Unix host's `source_live_cli/local` validates an operator-selected
harness catalog and checks the live model identity. The host selects a
JSON response mode of its loopback transport. It shares the durable
intent and proposal path with OpenCode and has no process fallback.
The local server and its claims about inference location are trusted.
Pre-dispatch host cancellation returns a `Cancelled` source-live failure with
no attempt intent or provider dispatch. Adapter-local cancellation, deadline
or budget classification without a receipt is accepted only when the journal
is untouched and healthy. A changed journal or claimed dispatch without its
receipt remains `ModelFailed`; an unresolved intent cannot become a clean stop.
No private crate is a normal or optional dependency of the registry
package. Compiler-owned SDK replay and Windows carrier preparation/replay remain
before/around explicit injected host calls; opaque prepared facts are not
filesystem authority. See [development](DEVELOPMENT.md) for binary selection.

For Windows Project v8–v10 npm/Web publication, the compiler's opaque
`ProjectNpmPublication` retains preparation and replay under the live snapshot.
The private toolchain's `owned_npm` module alone performs held-handle six-file
publication; the CLI dispatches before legacy output-parent creation. Standalone
publication rejects safely. Cleanup authority ends before settlement/rename;
post-publication byte, inventory and path rechecks cannot regain rollback.
See [Windows owned npm publication](WINDOWS-OWNED-NPM-PUBLICATION-V1.md) for
admission restrictions and the explicitly scoped physical gates.

The full toolchain's calculator, library, service, and Project v26
source-command generators check exact owned template bytes before staging
through `NewProjectAuthority` in the lower package crate. The template choice
fixes either the three-file calculator/
service `src` inventory (identical file names, distinct contents) or the
three-file library `src` inventory before namespace creation. The source-command
choice instead fixes the two-file `src` inventory and the root `digits` file;
it has no authority for calculator `core.spx` or an arbitrary root entry.
Staging selection excludes exact/ASCII-case-equivalent destination names before
creation; the lower authority independently rejects the same collision.
Publication latches before final held-byte and destination-path authentication;
the CLI additionally rechecks the original requested parent spelling. Failure
after that latch cannot regain cleanup authority. See [Calculator project
publication v1](NEW-PROJECT-PUBLICATION-V1.md) for the correction and maintained regression gates.

`src/project/scaffold.rs` separately derives and independently replays the same
five calculator files, including the in-project `AGENTS.md` guide, as a bounded
`semaprax.project-scaffold.v2` artifact.
The standalone CLI prints those canonical bytes directly to stdout. The
artifact owns no path, file handle, staging namespace, process, or publication
authority; materialization remains entirely caller-owned. See [Public Project
Scaffold Capsule v2](PROJECT-SCAFFOLD-V2.md).

`src/doctor.rs` (with `src/doctor/offline_profile.rs` and
`src/doctor/version_token.rs`) is the doctor policy module shared by both
binaries: it owns strict bounded `--profile` selection and one scoped
offline-profile admission per report, and it spawns nothing. The toolchain's
`settled_report.rs` renders a provisioner-owned settled observation through
the same policy and is the only doctor code that names the private platform
crate. Missing/unavailable profiles fail
required checks without ambient discovery or tool execution; returned selector
and platform facts are checked before tool callbacks. No production admission
backend is implemented, so the real CLI currently reports unavailable rather
than invoking installed tools. Reports describe selected tools, not ambient
build readiness. No root unsafe code or dependency is added.

The separate safe `DoctorOfflineInput` facade delegates only borrowed-file
sealed-memory acquisition to the existing sys quarantine. Native64 Linux checks
seals before metadata or positional reads and never duplicates/closes the
caller's descriptor. It returns bounded immutable untrusted bytes, not profile
or execution authority; unsupported hosts reject. This input primitive is not
connected to the CLI. See [Doctor sealed input v1](DOCTOR-SEALED-INPUT-V1.md).
The adjacent `offline_input/create` component creates only anonymous
non-executable sealed transport files from explicit bytes, then reuses that
acquisition path before transferring the file and snapshot together. Its Linux
adapter owns bounded writes, seal/property checks and one-shot failure cleanup;
the safe facade only delegates. It performs no path discovery or worker launch.
The explicit executable-image factory shares this ownership/write/acquisition
engine under a private fixed storage policy, with native ELF preflight, checked
owner-only execute mode and mandatory executable sealing. It creates storage,
not an approved image or profile admission; the ordinary input route stays
non-executable and the launcher independently validates its inherited files.
The sys quarantine's unsafe-free `DoctorOfflineBundle` parser consumes that
snapshot into a closed selector/architecture-bound inventory with zero-copy file
views, bounded paths/roles and minimum ELF/interpreter checks. The safe facade
delegates to this single validator; no public constructor bypasses admission.
It owns no OS effects and does not establish full ELF validity, library closure
or execution authority. See [Doctor offline bundle v1](DOCTOR-OFFLINE-BUNDLE-V1.md).
Its `encode` module prepares canonical bytes from explicit borrowed entries and
role indices, with size preflight and replay through that same full validator.
The `request` module derives exact worker-request binding from the retained
opaque bundle. Both preparation routes are unsafe-free and return only bytes;
they do not mint sealed-input or settled-observation authority or discover files.
The separate private `doctor/offline_root` component preallocates a bounded plan
from that opaque bundle and materializes a detached read-only tmpfs inside an
already controlled child context. It owns only newly created descriptors and
does not perform namespace bootstrap, inherited-handle cleanup, root entry or
tool execution. The general-host launch route remains deliberately unwired;
inherited descriptor closure can itself dispatch foreign filesystem flushes.
See [Doctor offline root materialization v1](DOCTOR-OFFLINE-ROOT-V1.md).

The private `doctor/offline_worker` component connects sealed request/bundle
validation (`wire.rs`) to fresh pidfd-owned PID namespaces and bounded capture
(`capture.rs`), controlled root/capability preparation (`child.rs`) and a
default-deny syscall policy (`guard.rs`). The separately invoked
`semaprax-doctor-worker` binary lives in the existing sys quarantine and invokes
only its unsafe dedicated-process entry; no safe embedding facade exposes that
operation. It requires an externally provisioned clean process,
private user/mount namespaces and aggregate resource/lifecycle ownership.
There is no ambient worker discovery, installer or CLI activation. Its reply
binds observations to request bytes, not executable provenance or admitted
version policy. Linux execution and hostile fixtures are included in the v0.4.0 hosted-green regression corpus;
macOS/Windows require separate native implementations. See
[Provisioned offline doctor worker v1](DOCTOR-OFFLINE-WORKER-V1.md).
Capture's private native-operations adapter owns OS effects, while native and
scripted test operations share the observation/settlement control flow. Test
scripts cannot create process authority. External lifecycle fixtures inspect a
stopped supervisor's pinned child; they do not expose procfs to the tool or
change the production syscall filter.

The separate `doctor/offline_collector` sys component consumes a provisioner-owned
live worker handoff. It alone constructs opaque settled observations after exact
pidfd exit/reap, bounded capture, request/bundle/reply binding and owned-handle
closure. The safe facade reexports only immutable observation types. A small
unpublished `semaprax-doctor-collector` entry crate bridges that unsafe process
boundary to the toolchain library's shared doctor report policy, avoiding a
dependency cycle or an unsafe ordinary CLI. Tool rows stay keyed by role even
when their bundled paths alias. This provisioned entry does not activate ordinary
CLI worker discovery. See [Provisioned offline doctor collector v1](DOCTOR-OFFLINE-COLLECTOR-V1.md).
The adjacent `doctor/offline_launcher` component owns seal-first preflight of
both inputs and approved executable images, high descriptor preparation,
exclusive worker-pipe construction, pidfd-owned cloning and collector exec.
It shares the existing minimum ELF validator and never reopens image paths.
Its separate private binary consumes an already provisioned process, preserving
parenthood while transferring the collector's fixed inventory; it neither
bootstraps namespaces nor authenticates image/loader provenance. See
[Provisioned offline doctor launcher v1](DOCTOR-OFFLINE-LAUNCHER-V1.md).
The outer `doctor/offline_provisioner` sys component now supplies the first
bounded Linux bootstrap around that launcher. Its dedicated private binary
admits one signed release capsule and exact sealed request/bundle/static-image
inventory, creates private user/mount/network/IPC/UTS namespaces, places the
child atomically into one authenticated delegated cgroup-v2 scope, and retains
pidfd plus cgroup authority until reap and `populated 0`. The worker selects one
closed default-deny syscall table per authenticated tool role. This boundary
does not activate ordinary CLI profile discovery, prove hostile binfmt/kernel
policy absent, package a signed production profile, or supply macOS/Windows
confinement. See [Linux production offline doctor provisioner v1](DOCTOR-PRODUCTION-PROVISIONER-V1.md).
The separate `semaprax-doctor-release::install` library boundary owns a
Unix-only, explicitly selected signed-generation store. It retains the exact
private root authority for the store object's lifetime, replays signed release
bytes through held files, publishes immutable generations without adoption,
and changes the fixed `ACTIVE` record only under a cooperative lock and an
expected-current check. Recovery authenticates the complete held inert-stage
inventory before its first effect. This layer does not execute a generation,
activate the ordinary CLI, provide a kernel compare-and-swap against hostile
same-principal writers, or add Windows support. See [Signed doctor generation
install v1](DOCTOR-SIGNED-INSTALL-V1.md).
The collector's lifetime state owns authentication, the irreversible reap transition and
fixed handle closure; only the native adapter performs pidfd and descriptor
operations. The separate report-delivery module owns bounded writes and final
standard-pipe closure after collection. Resource-free scripts exercise the same
state transitions without constructing observations or process authority.

The standalone `doctor/windows_confinement/primitive/image.rs` boundary checks
one explicit signed image role against a held local NTFS file and its pinned
volume-GUID path components before process setup. An owned asynchronous read
oplock remains live through child settlement and detects observed breaks before
creation/resume. Its breaks are advisory; retained writable-section mutation
can still race and exact image binding remains unresolved. It supplies the
checked name to the Windows spawn primitive. That primitive now copies the
signed request/bundle slots into read-only inherited mapping handles, binds
their fixed order with the signed selector and chosen image role, and retains
them through child settlement. Each section's protected DACL has no access
grants and an OWNER RIGHTS denial, preventing a same-user child from obtaining
writable duplicates or restoring access through the owner's DACL permission.
The same primitive configures a one-process job with a two-second user CPU
ceiling and a 256 MiB committed-memory ceiling. Its inherited stdout/stderr
writers terminate at parent-only anonymous-pipe readers: bounded settlement
counts the combined streams to 64 KiB, selects output-limit failure, and then
terminates and reaps the owned job. The native gate includes actual CPU burn,
committed-allocation, and output-flood fixtures for those limits; its exact
Windows execution receipt remains required.
It does not implement ordinary CLI admission;
its added native regression cases remain unexecuted.
See [Windows doctor v1](DOCTOR-PRODUCTION-PROVISIONER-WINDOWS-V1.md).

The retained safe `semaprax-native-rust-interop-platform` facade and platform-sys
quarantine's separate `doctor/` module are no longer connected to that CLI route.
This lower-level fixed `--version` probe owns bounded combined
output, deadline observation, and private Unix-group or Windows-job settlement;
it does not alter the authenticated build runner. The private CLI retains report
policy and UTF-8/version parsing, with no unsafe code. Native64 little-endian
Linux x86-64/AArch64 probes additionally install an inherited no-new-privileges
and seccomp syscall-denial layer before exec; unsupported Linux ABIs and setup
failures cannot fall back to unfiltered execution. Its argument-filtered Unix
stream/seqpacket pairs preserve the Rust fork/exec handshake; datagram pairs,
socket creation and named connection/listen/accept operations remain denied.
Its trusted installed tools still
lack complete no-network isolation, including discovery, filesystem and broker
paths; macOS/Windows isolation is unchanged. See the [doctor lifecycle
contract](DOCTOR-PROBE-V1.md).

### Related locations live outside the diagnostic

`diagnostic/related.rs` keeps the [related locations](DIAGNOSTIC-WRITER-V1.md#related-locations)
of a diagnostic in a process-wide table. `Diagnostic` holds only a four-byte key,
in padding it already had. The workspace graph builder charges each fallible step
for the inline size of its error and publishes the sum as `used_builder_bytes`.
Each byte added to `Diagnostic` therefore changes the graph and the digest of
every program, also of one without an error. An assertion beside the table keeps
the size at 136 bytes on 64-bit targets. Do not add an inline field; keep rare
data in a table like this one.

One diagnostic owns one key. A clone gets its own key, and a drop removes the
entry. Keys count up; after the last one they start again at 1 and pass over keys
in use. Keys and table order never reach an output. Lists are cloned and dropped
without the lock, and a poisoned lock is recovered. In a debug build the language
server asserts after each publication that the table is empty, and the `mcp`
command that a language tool call added no entry.

`used_builder_bytes` also contains the size of the loop helper index
(`loop_calls/byte_writer/module_index.rs`) once for every index that is built. An
assertion keeps that type at 168 bytes; its finalizer count is a `u32` in padding.

### Canonical source

`src/parser/lazy_run.rs` collects a contiguous run in a single precedence
frame. It groups otherwise over-depth long boolean runs before constructing
a left spine. All downstream stages consume ordinary binary expressions.
The [language contract](RFC-0001.md) defines the limits and split rule.

`src/parser/option_callbacks.rs` recognizes the closed Option adapter bodies,
selects named pure targets, and specializes private functions before ordinary
verification and HIR lowering. The graph reuses the same selection logic.

`src/lexer.rs`, `src/parser.rs`, and `src/ast.rs` parse human-readable source.
`ast/drop_frontier.rs` owns the four inline Program-teardown frontiers, preserving
all original child scheduling and field destruction. Wider frontiers retain
ordinary Vec spill, and the existing method-function accumulator remains an
unpriced compatibility boundary. Drop never refuses destruction or grants a
budget. `ast/drop_original.rs` compiles the complete prior destructor and its
original deep-root owner independently; whole-source and actual free-order
controls accompany the unchanged custody receiving observer.
`ast/program_source` owns sealed ordinary and projected declaration views and a
concrete presentation identity. `workspace_graph/expected_projection/borrowed_leaf`
lends authored AST collections for admitted import-free synthetic inputs and
owns only their optional scalar main. The ordinary imported route owns generated
aliases and checking bodies while lending immutable authored slices. The source verifier,
prelude/declaration index and resolver consume that exact input; invariant
transformations and semantic cache publication keep genuine owning boundaries.
`ast/program_source/function_alias.rs` owns provider-bound borrowed function
views and the projected `DeclSlices` directory. A view requires the exact
provider member; its local alias remains the binding used by name lookup.
Under the existing linked-source authority, the intrinsic classifier checks
the complete declaration payload, including its reserved name, identity,
signature and forwarding body; it reads the declaration name instead of the
local binding name. Exact provider membership remains the checked producer's
boundary, rather than a new classifier callback. Intrinsic HIR templates retain
that declaration name. The source declaration index separately stores the
canonical provider declaration name for every generic function and the local
function lookup key; monomorphic metadata retains its effective local name.
Each actual String is prepaid at its own complete UTF-8 length before formation.
Template-name selection first reserves its receiving
carriers, then the complete selected name's UTF-8 bytes before cloning. All generic templates use canonical declaration metadata while their source
calls continue to resolve through the independent local binding index. A pointer, alias or
origin label alone grants no authority. Its `FunctionDirectory` retains one `GeneratedRoots` owner
for all generated types and fallback functions, including partial-construction
teardown. `expected_projection/borrowed_imports/typed/alias.rs` owns the ordered
import walk. The original full wrapper classifier still admits the shape;
unsupported declarations retain the owning fallback and ordinary diagnostics. The actual core selects this
transient route only for retained-output uncached construction without a
frontend; it cannot publish a checked cache key. A shared, prepaid allocation-free
identity-family prefilter selects the original producer in cached mode and
probes ordinary function imports only on the uncached transient route. Closed
primitive/string signature views lend immutable metadata and exact finite defaults; their
profile iterator preserves the original iterator carrier width while excluding
only the provably false finite-default feature contribution. Positive family
matches still run the full unchanged classifier and provider checks. This avoids
an all-owned transient directory; it does not establish cache parity for actual
retained wrappers or grant authority from a name. Existing semantic replay and
final owning products retain their original boundaries.
`expected_projection/borrowed_imports/receiving.rs` owns the actual core import
walk, retaining the full standalone producer as an independent receiver. Its
`bounded_output/key_directory.rs` affine owner allocates and pays real spare
Vec backing on the current ledger; `ast/program_source/receiving_roots.rs`
retains inseparable directory owners through recursive teardown and transfers
them once to the unchanged `generated_roots.rs` iterative destructor. The consuming
`borrowed_leaf/checked_key.rs` receiver validates payer/source/backing, transfers
those same directories once and restores authored-before-generated order.
`project/incremental.rs::resolved_module_receiving` executes cache-key construction
only for semantic publication. Ordinary/warm spare backing is an explicit tradeoff,
not forecast credit, source authority or a qualified memory reduction. The
standalone key receiver and all prior full graph/authority controls remain;
`key_directory/tests.rs` and `borrowed_imports/tests/full/receiving.rs` own the
additional physical backing and complete constructor-through-Drop controls.

The parser separates recursive prefix atoms from postfix construction so
inactive postfix temporaries do not accumulate during nested atom parsing.
`src/parser/prefix_atoms.rs` also isolates unary and parenthesized builders,
keeping their inactive temporaries out of every recursive atom frame.
Token order, contextual grammar, spans and diagnostics are unchanged.
`src/parser/patterns.rs` holds match-pattern parsing and `src/parser/types.rs`
type syntax, both moved verbatim, and `src/parser/hints.rs` attaches fix hints to rejections of habits from other
languages (`return`, `for`, `else if`, expression statements, compound
assignment, tuples, indexing, `Some(x)` patterns, `struct`/`enum`/`pub`/`const`
declarations, missing trailing commas, missing or unit result types, valueless
blocks) without admitting any new syntax or changing a stable code.
`src/format.rs` is the canonical source projection. Revision digests bind the
canonical bytes, not incidental whitespace. `src/graph/revision_digest.rs`
counts and hashes that projection through the same formatter without retaining
a source String for ordinary callers; the prelude selector reads the retained
AST. Active bounded-output callers keep the materialized revision route and
its exact formatter-work reservations and overflow behavior.
`src/ast/statement_if.rs` carries
parser-minted statement syntax provenance on the existing normalized let tree.
`src/format/statement_if.rs` authenticates that shape and projects the preserved
statement spelling through the shared iterative formatter, including exact
measurement of omitted normalization nodes. No alternate semantic tree is kept;
[Statement If Canonical Source v1](STATEMENT-IF-CANONICAL-V1.md) owns the projection.

`src/prelude/base_schema.rs` owns borrowed Option/Result construction metadata
shared by the ordinary prelude producer and workspace forecasting.
`expected_projection/prelude_forecast.rs` charges this unconditional retained
prefix separately from synthetic AST and authored expression discounts, without
initializing or duplicating the process prelude table. Complete original
constructors and forecast receivers remain test-only controls; physical and
forecast qualification is pending.

`src/parser/vec_constructor.rs` forecasts and expands typed `vec_of<T>` source
into separate ordinary capacity/push commits. `src/ast/vec_constructor.rs` and
whole-function projection hygiene retain its syntax provenance;
`src/hir/vec_constructor.rs` independently authenticates the single Block-like
execution node and original-item capture boundary.
`src/graph/vec_constructor.rs` owns selective Graph v81, while
`src/workspace_graph/expected_projection/vec_constructor.rs` replays exact
current source sites. [Typed Vec Constructors v1](TYPED-VEC-CONSTRUCTORS-V1.md)
owns the authored profile and its pending executable qualification.

`src/parser/return_flow.rs` owns additive acyclic function guard-return
normalization. Returning arms become ordinary value blocks and a missing-else
suffix moves once into the alternative. Conditions are parsed once through
the shared statement-if entry. Canonical output uses existing value-if syntax;
there is no retained exit marker, HIR authority or backend jump. Existing
source, HIR, cleanup, loan and source-byte capsule checks remain independent.
[Acyclic guard returns v1](ACYCLIC-GUARD-RETURNS-V1.md) owns its bounded admission
and pending focused evidence; general loop exits remain separate work.

Source is the canonical Git representation. A managed workspace publishes an
immutable generated source set for cooperating readers; it does not rewrite the
original files or grant atomic visibility to Git, editors, or arbitrary raw
path readers.

### Validated HIR

`hir/declaration_index/owner_name.rs` owns borrowed logarithmic field/case
lookup on the existing `(DeclarationId, String)` BTree keys. A private trait
object compares the exact `DeclarationId::Ord` followed by name byte order;
stack queries borrow their owner/name and return the map's original value
reference. Stored keys, cache encoding, duplicate insertion, namespace rules
and caller verification remain under their existing owners.

`project/json_codec/suitability.rs` owns the read-only exact-type explanation
and bounded whole-row continuation. Its `inspection` child retains compact facts
for the complete ordered profile inventory; `paging` renders and moves only
queried rows into the envelope. Full fragment checks precede paging. It shares
the existing profile fragment
predicate dispatch and codec selector descriptor, binding checked source and
Project/workspace revisions while keeping candidate and backend admission
unperformed. `cli/json_codec/suitability.rs` accepts strict optional policy and
uses the ordinary authenticated held-input route; it has no output/publication
boundary. Existing codec derivation remains the only source candidate consumer.

`project/application_starter` composes the existing checked codec plan/replay
with an explicit same-profile command activation, canonical authored inventory
and exact original/generated source receipts. It performs full ordinary Project
construction without filesystem or native execution authority. The full host's
`new_project/application/held_input_path` supplies only lexical Windows drive/UNC
verbatim spelling for the held input parent. It performs no filesystem resolution;
the original selected spelling still owns metadata and final identity rechecks,
and the platform retains its strict canonical-path and no-follow checks.

`new_project/application` invokes the original scaffold `publish_files` held-parent
sequence; `project_publication/application` supplies a bounded owned-name source
inventory to that same authority. Static template inventories and frozen capsules
remain separate. The explicit collection-record pure native-test selector reuses
the existing native test runner after complete typed HIR validation; the old
native test selector retains its old admission and schema. No managed apply or
raw-path atomicity is added. [Application Starter v1](APPLICATION-STARTER-V1.md)
and [typed native tests](PROJECT-NATIVE-TEST-COLLECTION-RECORD-PURE-V1.md) own limits.

`src/project/json_codec` owns checked-source application codec derivation and
exact regeneration replay. Its `plan` child derives a bounded set against one
immutable retained revision and admits the complete combined candidate through
ordinary Project construction. Its private starter-only draft carries unverified
source/receipt bytes; independent complete regeneration precedes one codec
candidate build and both ordinary HIR checks. The public derive/verify APIs
retain checked replay, and command activation retains its distinct final build.
It retains authored sources separately from the
complete candidate and exact per-entry evidence; no new semantic index, hidden
helper admission or managed publication authority is introduced.
Its `decode_only` child is an explicit versioned generation-stage projection:
it checks a closed encoder/helper/import omission inventory and retained AST
dependencies before removing source declarations; full old generators stay
unchanged and the complete projected candidate follows ordinary admission.
It emits ordinary source and rebuilds the original
Project/profile; generated names have no HIR authority. Its `template` module
expands compiler-owned markers once, keeping authored names and identities opaque
through UTF-8 text helpers and streaming normalizers. Its `emit` module
composes existing scanner/token operations. `views` owns checked identifier
spans, array/request carriers and the ordinary incremental `stream.spx` template;
stream errors use raw offsets while downstream schema errors use their supplied
normalized input. Every emitted carrier is independently checked by ordinary
source/HIR/profile rules. `json_codec/owned` layers actual String/record
materialization and checked encoding over the same identifier request policy;
the application no longer retains input spans. The opt-in `json_codec/utf8`
successor emits a replay-bound per-value byte policy, separate escape/raw scalar
validation and canonical escaping for ordinary owned Strings; it does not inherit
identifier uniqueness or schema authority. Its owning outcomes are classified
independently by the source and HIR `collection_outcome/owned` modules. The
original Copy-only outcome remains separate, and v30 alone adds the new private
command closure. Ordinary variant layout, cleanup, native/Wasm runtime selection
and interpreter validation replay the owning fields. `src/cli/json_codec.rs` owns the
explicit exclusive-create artifact route and the unchanged Doc dispatch bridge;
`project::standard_library::application_json` owns its backend gates.
The [application JSON contract](APPLICATION-JSON-CODECS-V1.md) keeps the explicit
identifier-only owned successor, unsupported general nested/Unicode shapes and
remaining executable/application acceptance gates distinct.

[`src/inline_views.rs`](INLINE-BYTE-VIEWS-V1.md) expands named byte-view
helpers in a private caller tree before standalone resolution. The verifier
retains the authored program and marks the handoff as lowered. Every
consumer must resolve the projection before execution. Checked aliases
bind both arguments and the selected root. The source graph includes
the authored identities alongside the core operations. No borrowed
result crosses an ABI.

`src/verify.rs`, `src/source_verify.rs`, and `src/hir.rs` own checked meaning.
The `src/hir/` modules own validation, inspection indexes, declaration lookup,
and bounded Project linking.
Source declaration verification lends its exact immutable `TypeTable` to generic
profile and cycle checks rather than rebuilding its directories. Requires clauses
borrow the original parameter state before the body; `require_bool` retains its
independent full clause copy and freshness reset. `source_verify/type_table.rs`
keeps the existing namespace HashMap, prelude precedence and class inheritance
storage; declared record/class fields use reverse borrowed lookup to preserve
the former secondary HashMap's last duplicate winner. Complete former program,
function and table-construction/lookup receivers live in `declaration/old.rs`,
`declaration/functions/old.rs` and `type_table/old.rs`. Constructor owners retain
the full original source corpus and public/private ordered diagnostic JSON.
Source-only; no observed allocation, ledger, application-fit or work gain is
claimed before consolidated execution.

HIR carries resolved identities and typed operations. A backend or report may
apply a stricter admission profile, but it may not reinterpret unresolved AST
or silently widen the verified program.

`hir/resolve_expr/path_arena.rs` owns the iterative resolver's private
expression-path coordinates: four-byte frame handles, parent/edge nodes with one
closed segment table, frame-height release and the borrowed `ExprPath` view that
shared lowering helpers accept from either resolver. `hir/ids/streamed.rs` owns
exact streamed scoped-identity emission beside the unchanged `scoped_identity`
encoder, which stays the independent oracle and the reference resolver's route.
`hir/resolve_expr/super_method.rs` holds the relocated `super.method` continuation
with its original evaluation order. Coordinates confer no authority; identity
bytes, validation and caches are unchanged. The
[workspace graph contract](WORKSPACE-SEMANTIC-GRAPH-V1.md#resolver-path-arena-opt778-representation-tranche)
owns the accounting.

`src/hir/owned_text_record.rs` owns the additive internal monomorphic
String/Bytes-record classifier. It is independent of the frozen public Bytes
classifiers; source admission has its own bounded walk. Native borrowed record
signatures carry typed aliases to canonical owned leaves, and Wasm retains the
existing owned-byte arena carrier. [Owned String Records v1](OWNED-STRING-RECORDS-V1.md)
owns the proposed executable profile and its focused gates.

The interpreter authenticates typed Map and Set fields passed to borrowing
helpers through `hir/owned_collection_record.rs`. Its field walk checks
the declared owner, each stable field identity and the final type. The
Map and Set route requires the internal text-record profile. The vector
route retains its own root and element checks.
Native place lookup resolves owned collection leaves through the
full-path slot or the borrowed field alias. Native conditional results
use the selected arm's canonical transfer. The cleanup shape profile and
the two paid inventory profiles count nested typed collection drops
when selecting the cleanup schema.

`hir/owned_leaf_collection.rs` owns the target-neutral descriptor for the
additive flat owned-leaf collection slice. It derives ordered field identities,
typed String/Bytes positions and independent scalar/carrier charges from
authenticated declaration facts. `source_verify/declared_type/owned_leaf_collection.rs`
reconstructs source admission independently; neither classifier changes the
frozen two-Bytes-plus-scalar predicate. `vec_ops.rs` owns the distinct clone,
replace, reserve and order operations. Ordinary source/HIR loan and cleanup
replay still owns their call-local borrows, grouped transfer and result leaves.
`interpreter/owned_vec/owned_leaf.rs` owns deep cloning with fresh Bytes identities
and stable whole-carrier ordering; source and HIR capacity walks charge each
Bytes clone without weakening the existing allocation/loop limits.
[Owned Leaf Collections v1](OWNED-LEAF-COLLECTIONS-V1.md) defines this source
batch's boundary. Its executable and application gates remain pending.

`vec_ops/sort_keys.rs` independently derives/replays finite explicit field-key
identities from complete admitted record layouts. `source_verify/sort_keys.rs`
and `workspace_graph/expected_projection/sort_keys.rs` derive source authority;
`hir/resolve_expr/sort_keys.rs` lowers the literal metadata into an ordinary
consuming Call. Native `native_vec/{sort_keys,owned_sort_keys}.c`, interpreter
`owned_vec/owned_leaf/sort_keys.rs`, and Wasm
`aggregate/vec_owned_leaf/sort_keys.rs` own stable in-place execution. Selective
prelude v15 binds only this additive operation. The literal is not a runtime
String and the synthetic callee is not a declaration/import target. The owning
contract is [Explicit Record Sort Keys v1](EXPLICIT-RECORD-SORT-KEYS-V1.md).

`FieldWire` in `vec_ops/sort_keys.rs` encodes and parses the three length-delimited parts
shared by field uniqueness and scalar updates. Each operation supplies its own
prefix, rederives its descriptor from current declarations, and checks all
three borrowed parts before it returns a field position or identity.

`source_verify/arguments.rs` admits a direct `vec_len<T>(result)` in a
Copy-scalar Vec postcondition. `hir/validation/vec_intrinsic.rs` independently
compares provisional result references with direct length-call arguments in
functions and concrete instances. Ordinary scope, type and loan validation
still applies. The interpreter, C and Wasm emitters use their existing
provisional result and failure cleanup paths.

`vec_ops/field_unique.rs` owns the distinct borrowed `core.vec.unique-by.v1`
descriptor, reusing only the sort-key layout derivation. Source admission is
`source_verify/field_unique.rs`; the resolver shares the literal-metadata route
in `hir/resolve_expr/sort_keys.rs`; HIR validation replays it in
`hir/validation/vec_intrinsic.rs`, the whole-root call loan is the
`field_unique` receiver in `loan_plan/call_arguments.rs`, and workspace source
replay is `workspace_graph/expected_projection/field_unique.rs`. Runtime owners
are interpreter `owned_vec/field_unique.rs`, native
`native_emit/expression/vec_ops/field_unique.rs` with
`native_vec/{field_unique,copy_field_unique,owned_field_unique}.c`, and Wasm
`aggregate/vec_owned_leaf/field_unique.rs` (private
`env.spx_vec_unique_by_v1`). Selective prelude v18 binds it. Contract:
[Borrowed Record-Field Uniqueness v1](BORROWED-RECORD-FIELD-UNIQUENESS-V1.md).

`src/hir/vec_field.rs` authenticates the additive `vec_field<Row>(items, index, "field")`
descriptor and its literal field selection; `src/hir/byte_slice_provenance/vec_field.rs`
retains the complete named-vector origin. Native `field_read.rs` reads the
selected field directly from the authenticated row layout, borrowing String or
Bytes and copying scalar fields. `graph/scoped_vec_field.rs` selects Graph v75
only when this expression occurs and records field provenance as non-authority
metadata. `src/patch/source_index.rs` and `src/repair/scoped_vec_field.rs`
retain the authored selector span. The owning cross-backend, graph, cache, loan,
source-index, and repair qualification remains pending.

### Cleanup meaning

`src/cleanup.rs` inventories structurally owned leaves.
`src/cleanup_plan.rs` and `src/cleanup_plan/` own the target-neutral cleanup
control-flow schema, builder, validation, execution model, and independent
replay. `cleanup_plan/build/helper_index.rs` owns immutable module construction
helper-site authority and reserved all-function plan staging. Construction drops
its borrowed index before attaching plans; validation and replay independently
reconstruct current HIR authority.
The source-only OPT878 candidate keeps factored merge grouping in
`cleanup_plan/replay/skeleton_work/merge_keys.rs`, with paid indices into
retained groups instead of cloned ownership/commit lookup keys. The complete
prior merge bodies remain independently compiled test controls.
`cleanup_plan/replay/owned_suffix.rs` retains the caller-owned original suffix
vector while thin merged rows lend observation unions and representative
metadata to sequencing. Its original borrowed sequence route and payment
bodies remain compiled; exact owner-free-order and cumulative storage
qualification are pending. This changes no cleanup schema or public support.

`loop_calls/byte_writer/validation_frontier.rs` owns the separate ordered
cleanup-validation demand phase. Sealed current-member receivers lend stable
lazy helper/family cells to `cleanup_plan/build/helper_index/validation.rs`;
future bodies remain unforced until earlier canonical comparisons pass. The
complete original validator remains under `cleanup_plan/validate/owned.rs` for
tests. One inline current-member cell is released by consuming completion and
mutable advancement after the canonical comparison; shared proof/census state
and cumulative debits remain owned by the phase. Validation drops that phase
before independent final replay.


Current graph versions select the minimum schema needed by the admitted
feature, from legacy scalar/Result meaning through Option, aggregates,
generics, loops, byte data, command I/O, and owned-byte record/variant matching. The
owning feature specifications define exact schema numbers and preservation
requirements; architecture depends only on monotonic, deterministic selection.

[Owned Byte Variant Algebra v1](OWNED-BYTE-VARIANT-ALGEBRA-V1.md) is the
closed non-Copy sum slice. Cleanup Inventory v2 identifies owned leaves by
stable case and field identity; CleanupPlan v6 authenticates conditional entry,
selected-case transfer, and exact case liveness; Graph v22 projects those
facts. Interpreter, native, and Wasm lower only the active case field-by-field.
Invalid owned tags or tag/liveness disagreement fail-stop before payload
authority, cleanup, or result publication. Exact authored generic one-owned and
two-owned profiles plus compiler-owned `Result<Bytes, Bytes>` reuse this
conditional path. The exact compiler-owned
`Result<Bytes, Bytes> -> Result<Bytes, Bytes>` postfix-`?` path evaluates once,
moves the selected Ok payload, transfers the Err residual to provisional result
storage, and joins ownership inventories before shared postconditions. Cleanup
replay groups only equal control/staged-result states at topological joins and
retains both guarded cases for failure cleanup; interpreter, native O0/O2, and
Core-Wasm consume that same authenticated plan locally. Mixed/general/nested
owned propagation, generic-function carriers, Project/public aggregate ABIs,
hosted promotion, and general resource variants remain outside this boundary.

[Owned Bounded Byte Buffer v1](OWNED-BOUNDED-BYTE-BUFFER-V1.md) is one exact
internal write-once collection profile: a literal-bounded `bytes_zeroed`
allocation followed by at most 256 nested literal-index `bytes_set` owner
transfers, then an immutable binding. Source and HIR independently authenticate
the chain, and CleanupPlan transfers one owner through every call commit so only
the frozen binding is finalized. The interpreter, native O0/O2, and internal
Core-Wasm execute that same profile locally. Core-Wasm uses the frozen
`env.spx_bytes_zeroed`/`env.spx_bytes_set` host-arena protocol, mutates the same
opaque token, emits neither `memory.copy` nor `memory.grow`, and settles before
re-entry. The additive
[Same-Owner Byte-Buffer Renewal v1](BYTE-BUFFER-RENEWAL-V1.md) covers only the
already admitted whole-binding update through CleanupPlan v17 and Graph v70,
including conditional bounded-loop updates with other live owners. Allocation
in loops, growth, general owned-loop state, wider elements, Project/public
layouts, and public byte adapters remain outside this boundary.

`literal_format::moving_string_operands` derives the existing direct String
argument transfer exception from the dedicated checked operation. Cleanup
construction and independent replay, native and Wasm use the same typed-HIR
classification; only actual concat renewal operands reserve initialization
history. Formatter moves do not create a clone or a renewal. Standalone format
host status handling is bound by the already authenticated selected closure.

`src/loan_plan.rs` owns the additive plan schema, builder, and replay;
endpoint and edge loan-ID lists use immutable boxed slices in their original
canonical order. `loan_plan/compact_ids.rs` reserves possible vector-to-slice
copy overlap before conversion; the cache slice codec preserves the original
vector wire and charges the same decoded conversion overlap.
`loan_plan/origin.rs` reconstructs alias prefixes through borrowed discovery and
one prepaid materialization, preserving canonical projection order.
`loan_plan/owned_capacity.rs` accounts retained carriers and distinct immutable
expression-identity backing allocations. Its pointer inventory is temporary,
charged before allocation, and grants no semantic identity or graph authority;
byte equality and independent replay remain authoritative.
`workspace_graph/loan_retention.rs` proves the physical union with retained HIR
backing already covered by its prebound. It charges the HIR inventory and any
unmatched proof inventory before allocation; fully covered proof identities need
no second inventory. It keeps unknown backing and all vector/place storage, and falls back to the full
proof census when a bounded inventory cannot prove sharing. The independent
cache census and canonical proof bytes are unchanged. The final uncached core
moves a completely selected exact-capacity HIR carrier into its retained module
without a duplicate allocation, and reuses one explicitly owned key-inventory
scratch across retained functions;
each new backing allocation keeps its full cumulative charge and each census
clears earlier keys before proving sharing. The full pattern package
budget gate exercises the unchanged production builder cap.
`src/graph_loan.rs` owns its Graph projection. The
[Shared Loan Plan v1](SHARED-LOAN-PLAN-V1.md) is a bounded, target-neutral proof
plan for synchronous immutable loans. It assigns dense
resolved-function-local loan identities, authenticates exact owner places and
parent reborrow provenance, and records path-sensitive last-use edges for
multiple loans. Validated HIR independently rebuilds and exactly replays the
plan before Graph v23/v24 may project it. Try propagation retains distinct normal
and residual-return CFG successors so later uses cannot extend a loan across
an early return. When the same module also carries owned-variant Graph v22
facts, additive Graph v32/v33 serialize the complete conditional cleanup and
unprojected/projected loan contracts together; Semantic Workspace admits those
exact schemas and continues to reject unknown spellings. The plan neither changes CleanupPlan
liveness nor creates runtime
references; legacy programs retain their prior Graph and cleanup bytes.
The implemented additive
[Projected Owned-Byte Field Shared Borrow v1](PROJECTED-OWNED-BYTE-FIELD-BORROW-V1.md)
preserves one direct stable field-ID projection through byte-slice provenance,
aliases, ranges, and the same plan. Additive Graph v24 owns the new facts while
unprojected Graph v23 schema selection and serialized fields remain unchanged.
The interpreter, native C11, and
Core-Wasm lanes lower that exact profile.
The admitted profile has hosted-green release evidence. General borrowing and
public borrowed ABIs remain outside this boundary; separately implemented nested
record profiles retain their own loan and cleanup contracts.

The authored [Acyclic Nested Owned-Byte Records
v1](NESTED-OWNED-BYTE-RECORDS-V1.md) tranche extends only the internal
monomorphic record tree. Source and HIR independently derive bounded complete
stable-field-ID paths; CleanupPlan v7 owns recursive construction, whole moves,
call commits and reverse cleanup; Graph v26/v27 distinguish nested ownership
from nested projected loans. Interpreter, native C11 and Core Wasm consume that
validated meaning without shallow owner copies. Project, FFI, package and
Component boundaries remain closed, and the tranche is not promoted until its
three-engine and hostile-plan gate executes.

The additive [Concrete Generic Owned-Byte Records
v1](CONCRETE-GENERIC-OWNED-BYTE-RECORDS-V1.md) composes the flat projected-byte
cleanup path with exact generic-record substitution. Only concrete authored
record instances whose recursively substituted leaves are `Bytes` or Copy scalars
are admitted. The Copy closure is exactly `i64`, `i32`, `u8`, `usize`, `char`,
`f32`, `f64`, and `bool`. One narrower generic-function path relays exactly one
owner through an identical parameter/result type for any bounded acyclic
authored-record template tree, with every type argument explicit and in that
Copy closure. `Box<Pair<Bytes, T>>` and `Pair<Box<Bytes>, T>` are the two
focused representative nestings. Source verification and HIR independently
authenticate the template, concrete instance, nested type and ownership; Graph
v14 and CleanupPlan v7 remain unchanged. Source verification, validated HIR,
cleanup inventory/replay,
interpreter, Native64 layout/emission, and Wasm32 layout/emission each derive
the same concrete field types; target layout is never substitution authority.
Nested-nonflat generic composition with multiple owners or non-identical
results, generic classes/variants/resources, Project, FFI, package, Component,
and public ABI surfaces remain closed. The legacy flat generic-function
admission is unchanged.

Generic templates in those two admitted function profiles may now forward
directly to another admitted generic template when the callee arguments are the
exact caller-owned type-parameter vector in declaration order. Source
verification and HIR derive a deterministic transitive closure of at most 256
corresponding concrete function instances and reject cycles, remapping,
permutation, missing instances, and profile drift before execution. This reuses
Graph v14 instance/call identity and the existing CleanupPlan v2 scalar, v5
flat-owned, or v7 nested-owned transfer meaning. It does not admit construction, projection,
variants, resources, effects, inference, constraints, non-identical owning
results, or a public generic ABI.

The ScalarV1 ResolvedProgram classifier has one implementation-only extension
of that profile: any exact reachable body may compose the admitted flat
concrete generic owned-byte record internally, independent of source or
dependency provenance. Every callable and selected export retains its frozen
value-scalar signature, so the public scalar descriptor and
Core-Wasm/JavaScript/TypeScript adapters do not carry the record, template,
instance, layout or owner. Exact Subject-v3/Report-v2 replay provides the
cross-package fixture, whose sole exposed function is `fn() -> i64`; it is
evidence for the general body classifier, not an origin selector. Project-local
authored generics, `use type`, aggregate cross-package signatures and public
aggregate ABIs remain closed. This changes no manifest, package report,
Project, descriptor, Wasm or package-semantic-graph schema and grants no
acquisition or publication authority.

The additive [Acyclic Nested Owned-Record Exact Destructuring
v1](NESTED-OWNED-RECORD-DESTRUCTURING-V1.md) consumes the same bounded record
shape and stable paths for recursive `match own` and `match borrow` only.
CleanupPlan v8 authenticates the exact recursive pattern and atomic whole-owner
transition; Graph v28/v29 distinguish destructuring without and with an
authenticated nested projected loan. The interpreter, native C11 and Core Wasm
remain fieldwise, while variants, mutation and every public ABI stay closed.

The additive internal [whole-subtree binding v2](NESTED-OWNED-RECORD-DESTRUCTURING-V2.md)
uses `hir/owned_record_subtree.rs` and the independent source-type receiver to
validate the complete monomorphic root, including hidden child descendants.
Cleanup construction and replay map the existing exact field-prefix transfer
onto a complete child binding inventory; native/Wasm retain fieldwise moves.
Frozen public profiles explicitly reject these bindings. Qualification is pending.

The successor [Acyclic Nested Owned-Record Immutable Update
v1](NESTED-OWNED-RECORD-UPDATE-V1.md) admits only top-level immutable
reconstruction of that same closed record tree. CleanupPlan v9 authenticates
unchanged descendant transfers, replaced-old settlement, replacement-prefix
completion and one result commit; Graph v30/v31 distinguish reconstruction
without and with universally authenticated nested loans. Interpreter, native
C11 and Core Wasm remain fieldwise. Dotted mutation, resources, variants,
generics and public ABI surfaces remain closed.

The source-authored [nested collection-record slice](NESTED-OWNED-COLLECTION-RECORDS-V1.md)
is classified independently by `source_verify/declared_type/collection_record.rs`
and `hir/owned_collection_record.rs`. Existing Vec element profiles remain
atomic owning leaves within bounded record trees. Aggregate layout represents
the full 40-byte native Vec carrier and the 8-byte Wasm token; nested-record
backend children and interpreter `nested_owned` move those leaves through the
canonical cleanup plan. Projected reads use authenticated field paths and
call-local loans, never the cleared native record shell. The negative all-module
profile scan grants no authority; `hir/workspace_link/stream_collection_record.rs`
independently validates the v31 closure, while the v30 validator rejects the new
carrier even in unused helpers. `interpreter/resolved_case` selects the matching
private helper map. Owning source/backend regression execution is pending.

The source-authored [owning nested-outcome slice](OWNED-NESTED-OUTCOMES-V1.md)
adds a proper error-or-record carrier. Independent source and HIR
`collection_outcome/nested` classifiers authenticate the entire explicit shape;
`cleanup/iterator` binds its exact case/payload field before recursively deriving
full record-leaf paths. VariantLayout delegates the payload to AggregateLayout.
Native construction moves the inert scalar shell separately from canonical
owner slots; Wasm active-case moves and borrowed payload aliases retain those
same ownership boundaries. `hir/workspace_link/stream_nested_outcome` owns the
v32 positive gate; older validators reject the carrier even behind scalar
signatures. `graph/owned_nested_outcome` owns the non-authoritative Graph v74
projection. Same-source success, no-allocation error, hostile replay and physical
failure-settlement gates are authored but execution remains pending.

The finite nested request generator in `project/json_codec/nested_request`
separates source-derived path/bound descriptors, allocation-free recursive
validation, and post-validation materialization. Its wrapper returns the ordinary
#729 tagged outcome; helpers and the original schema pass the same Project
rebuild as authored source. UTF-8 scalar pulls share a separately named checked
template, with no identifier policy, new runtime intrinsic or authority bypass.
The additive `nested_request/stream` adapter authenticates a worst fully escaped
valid-spelling envelope against the unchanged normalizer buffer, then holds that
normalized input only until the owned decoder returns. Original schema permits
and ordinary Project capability checks remain authoritative. Both selectors and
their independent owning Project corpora are source-only pending qualification.

`project/json_codec/nested_response` owns the finite borrowed response selector;
it reuses the checked nested descriptor with its separate response policy.
Its `emit` module computes exact escaped lengths and punctuation before rendering,
checks the complete output against the ordinary String bound and caller limit,
and emits ordinary source for the same Project rebuild. Copy-record vector reads
use `vec_get`; owning-record reads use scoped `vec_field` borrows. Nested helpers
keep the admitted root borrow and exact field paths rather than staging a
projected nominal record argument. Generated helper names grant no HIR authority.

`collection_response/writer` owns shared ordinary source helpers for both finite
response selectors. They write literals, decimal integers and escaped UTF-8 into
one exactly sized bounded Bytes owner, then perform the ordinary final UTF-8
String copy. The compiler admits helper renewal from a bounded transitive
source/HIR closure proof in `src/loop_calls/byte_writer`, independently of codec
names. Primitive String-slot reads use the complete canonical fixed-call
inspector in the typed proof and exact named-root/arity checks in the source
proof, including the compiler-only fused byte form. Its immutable phase-owned
ModuleIndex retains original census and proof order, with separately precharged borrowed numeric directories for functions,
positive targets and exact expression-ID fields. Numeric keys only discover a
candidate; receiving checks still require current pointer identity and original
binding equality. Unseen/negative targets retain independent proof fallback.
Numeric directory radix passes have fixed work independent of allocator address
order, with exact scratch and histogram reservation. Constructor-only function
ID discovery uses a stable original-ordinal directory, actual byte comparison
debits and merge relocation debits on the same existing work ledger. The first
duplicate ID remains the old linear winner; discovery supplies no target proof.
Query
lookup allocates nothing and never clones IDs or grants equal-text authority. `graph/byte_helper_renewal` projects distinct Graph v76 authority;
`workspace_graph/source_schema/byte_helper` replays retained declaration and
callee bodies without cloning an entire program. Cleanup v19 composes helper
renewal with optional lexical certificates; `cache_codec/lexical_cleanup`
retains all earlier byte encodings and appends that optional control only for
v19. The grouped executable gates remain pending.

### Semantic graph

`src/graph.rs` and `src/graph_cleanup.rs` project validated program and cleanup
meaning. `src/graph/generic_instances.rs` owns additive Graph v34 instance
ownership and exact source replay; `src/graph/generic_mapping.rs` owns Graph v35
symbolic forwarding projected through authenticated template-to-instance
expression paths. Identity-only mappings retain Graph v34 bytes. Frozen
versioned consumers explicitly use the legacy projection. `src/cleanup_plan/replay/schema.rs` independently selects
the cleanup schema from HIR with a freshly rebuilt inventory. The builder and
replay must agree before any execution. The canonical workspace's
`canonical_workspace_revision/generic_instances.rs` embeds the linked closures
in SemanticProgram v2, which the existing ProgramRoot segment authenticates. `src/call_index.rs`, `src/impact.rs`, `src/review.rs`,
`src/properties.rs`, and `src/hygienic.rs` build bounded read-only views over
verified representations.

`src/properties/optional.rs` selects optional input shapes and renders
their witnesses. `src/properties/carrier.rs` checks the generated caller
before the reference interpreter evaluates a sample.
`src/properties/witness.rs` classifies scalar cases for both property
reports and [single-function reduction](PROPERTY-WITNESS-V1.md). The
`property_witness` and `brace_preview` examples read caller-selected paths
and compare opaque receipts to fresh output. Neither applies edits.

The [result mutation check](PROPERTY-MUTATIONS-V1.md) reuses the scalar
evaluator and the current function's postconditions. A surviving alternate
value witnesses a permitted output on one input. It grants no authority to
replace the function or its result.

Scoped Vec field reads add a feature-conditional Graph v75 projection in
`src/graph/scoped_vec_field.rs`; it preserves prior graph bytes when the feature
is absent. The selector is projected as authenticated field metadata rather
than a dynamic expression. Graph replay and feature-free byte preservation are
authored gates, not yet qualified execution evidence.

`src/source_verify/function_value_inventory.rs` owns lexical bare-reference
inventory and conservative callback dependency candidates for Function Values
v1; `src/hir/function_value.rs` independently authenticates the admitted target
universe and signatures, and its `recursive.rs` proves the one self call that
may carry a callback. `src/graph/function_values.rs` owns the additive Graph
v36 callable type, reference, invocation, candidate-target, and target-universe
facts. `src/project/canonical_workspace_revision/generic_instances.rs` retains
their exact graph strings in SemanticProgram v3. These modules keep function
identity in checked declarations rather than source names, backend addresses, or
Wasm table indexes.

`src/iterator_ops.rs` owns the closed scalar `Iter<T>` / `IterStep<T>` identities
and consuming operation signatures. `src/prelude.rs` selects additive Prelude
v7 without rewriting v1-v6 bytes; `src/cleanup/iterator.rs` and
`src/cleanup_plan/build/iterator.rs` derive the v10 lifecycle and conditional
`Yield/rest` owner path, while replay independently rederives it. Graph v38,
workspace prelude binding, cache tokens, and ProgramRoot retain the selected
types, consuming calls, cleanup schema, and exact v7 contract. Native and Wasm
lowering consume that checked representation; the profile has no public ABI.

`src/hir/resolve_for_own.rs` lowers consuming traversal to one hidden Step slot,
a borrowed Done/Yield condition, and an owning Step replacement. The independent
`src/hir/iterator_loop.rs` recognizer authenticates the mutable seed and complete
loop protocol; `src/hir/validation/iterator_loops.rs` preserves the ordinary
body admission and exact ownership boundary; its `iterator_loops/field_scope.rs`
child confines owned Bytes pattern leaves to their authenticated current arm.
Cleanup build and replay select
v11, and graph selection independently binds it through v39. Wasm borrowed
remainder bindings alias the active payload; consuming moves may clear only a
distinct source slot. Native conditional owners stay in canonical plan storage.

`src/hir/resolve_for/bytes.rs` lowers immutable `Slice<u8>` traversal onto the
shared `for` paths (`resolve_for::lower_profile`) with one single-arm
`byte_get` receiver, after debiting its exact backing on the builder ledger.
The independent `src/hir/validation/byte_traversal.rs` replays the region,
`BorrowBytes` latch and body freeze. Its census confines the only partial match
HIR admits to that receiver and freezes the view's authenticated provenance
root. `src/loan_plan/traversal.rs` adds the region-spanning `TraversalFreeze`
loan on the resolved owner. `src/source_verify/byte_traversal.rs` freezes the
same root at source. `src/graph/byte_traversal.rs` selects Graph v83 over the row-loan v82 layer.
The private `validation/byte_traversal/nested` census lends exact immutable
function/context/region references to the actual loan-plan and lexical contour
receivers. Its paid borrowed node/definition indexes and ancestor freeze intervals
are structural proof; late replay independently adds freshly authenticated
provenance roots. No nested authority persists in HIR/cache markers, and the
complete contextless v1 receiver remains strict. The additive v2 source profile
and all cross-engine/refusal controls await executable qualification.

`src/hir/iterator_loop/renewal.rs` recognizes only compiler-owned same-owner
Vec intrinsic assignments in `If` branches of an authenticated `for own` body.
`src/cleanup_plan/build/renewal.rs` derives the reserved cleanup position and
renewal edge, while `src/cleanup_plan/replay/renewal.rs` independently
authenticates them before execution. `src/wasm/aggregate/post_transitions.rs`
is the Wasm post-transition child that consumes those replayed facts; it does
not select reservations or grant runtime authority. Source and HIR generic
collection classifiers admit the bounded one- or two-type-parameter operation
shape; cache encoding retains its exact ordered type vector and renewal facts.

`src/wasm/aggregate/binary_ops.rs` owns aggregate Wasm scalar/String binary
lowering and lazy Boolean evaluation, keeping the aggregate orchestration
module within its recorded size budget as additive operations are composed.

`src/cleanup_plan/build/live_flags.rs` finds the live flags of the storages that
leave a scope, without visiting the other live flags of the function.

`src/cleanup_plan/build/while_condition.rs` derives optional condition child
regions, settles them before both Boolean outcomes and checks entry-state
preservation. String condition read classification remains in
`src/string_ops/conditions.rs`; independent source/HIR loop validation checks
surrounding ownership before body evaluation. Native and aggregate Wasm use
the canonical scoped Boolean exit hooks for condition temporaries.

`src/hir/vec_loop_renewal.rs` separately derives direct same-binding scalar Vec
updates in ordinary `while` bodies, excluding authenticated consuming traversal.
`src/cleanup_plan/renewal_profile.rs` supplies that exact site identity to build
and independent replay. CleanupPlan v15 retains the existing reservation and
history algorithms; `src/graph/vec_loop_renewal.rs` composes Graph v66 with all
preceding admitted facts. [Ordinary Vec Loop Renewal v1](VEC-LOOP-RENEWAL-V1.md)
owns this additive profile and its executable gate.

`src/string_ops/replacement.rs` derives whole mutable String replacement sites.
`src/cleanup_plan/build/string_replacement.rs` and the independent
`src/cleanup_plan/replay/string_replacement.rs` own the v16 history boundary;
`build/transfer.rs` owns ordinary and replacement transfer construction.
`src/cleanup_plan/execute/string_replacement.rs`,
`src/codegen/native_bytes/replacement.rs` and
`src/wasm/aggregate/string_replacement.rs` consume authenticated guarded release
and publication actions. `src/hir/validation/string_replacement.rs` restores
only the target's availability after RHS ownership checking.
`src/graph/string_replacement.rs` composes Graph v68 without dropping preceding
facts. [Whole String Replacement v1](STRING-REPLACEMENT-V1.md) owns the contract.

`src/source_verify/diagnostics.rs` reserves the exact String/conversion intrinsic
identities against authored declarations. The independent
`src/hir/validation/string_intrinsic.rs` guard checks declaration-index IDs and
function names, executable headers, generic templates and attached instances.
Retained origin labels do not authorize an intrinsic or exempt an alias from
this check; cache decoding must repeat ordinary HIR validation before dispatch.

`src/byte_ops.rs` independently derives the four authenticated same-owner byte
updates. `src/cleanup_plan/renewal_profile.rs` supplies those exact sites to the
builder and replay; CleanupPlan v17 restores the binding's reserved history
without changing v15 or v16 meaning. `src/graph/byte_buffer_renewal.rs` composes
Graph v70 and projects the exact function, expression, and binding identities.
[Same-Owner Byte-Buffer Renewal v1](BYTE-BUFFER-RENEWAL-V1.md) owns the boundary.

The separate `bytes_zeroed_bounded` operation keeps its literal upper bound in
source/HIR capacity authority and checks the computed requested length before
allocation. Native and Core-Wasm lowering reuse the existing zeroed allocator
only after the normalized bounds failure gate. A host without
memory ends an ordinary native call with `semaprax.allocation.v1` code 1
([string operations](STRING-OPS-V1.md)); providers and the older command
profiles stay fail-stop. The explicit-context
C kernel under `native_emit/checked_string_allocation` is a private precursor:
its registered native probe and [allocation contract](CHECKED-STRING-ALLOCATION-V1.md)
do not confer production cleanup, status-token or application-outcome authority.

`src/graph/owned_string_byte_view.rs` selects additive Graph v71 only when
validated byte-slice provenance has the exact fused owned-String root kind;
otherwise it preserves the selected prior schema and payload.

`src/graph/owned_collection_records.rs` selects Graph v72 for authenticated
nested collection-record uses and binds ordinary layout/cleanup/loan facts.
Its descriptive marker carries no authority; legacy projections fail closed.
`graph/operator_text.rs` owns the unchanged small operator/match text helpers.

`hir/projected_string_view.rs` and the independent source
`arguments/projected_string_view.rs` authenticate rooted record-field String
views. They retain the complete field path in BorrowPlace and ordinary loan
replay. `interpreter/projected_string_view.rs` reads the leaf without semantic
String copying; native canonical leaf aliases and Wasm borrowed carriers keep
ownership unchanged. `graph/projected_string_view.rs` owns Graph v73 selection
and its non-authoritative marker; `graph/evidence_schema.rs` owns the unchanged
frozen-evidence refusals plus the new schema refusal. The staged contract and
required gates live in [Rooted String Views v1](PROJECTED-STRING-VIEWS-V1.md).

The additive owned-payload iterator is split across
`src/interpreter/iterator.rs`, which validates the initialized suffix and uses a
detached-prefix sentinel for the moved slot, and
`src/codegen/native_iter/owned.rs`, which changes the native authority kind,
zeroes the moved Vec slot, and settles only the remaining suffix. Core Wasm
imports and lowering live in `src/wasm/aggregate/iterator_ops/owned.rs`; its
separate iterator authority prevents Vec operations from accepting iterator
carriers. These modules consume the selected Prelude v8, CleanupPlan v13, and
Graph v45 facts; the admitted native/Wasm regression corpus is HOSTED GREEN for v0.4.0.

The exact two-Bytes-plus-one-Copy record iterator extension is owned by
`src/hir/owned_record_collection.rs`, the typed iterator classifiers, and
`src/wasm/aggregate/iterator_ops/owned.rs`. It selects Prelude v11, the existing
independent-item/remainder CleanupPlan v13, and additive Graph v67. Its separate
record-v3 Wasm imports authenticate poisoned output frames before call commit;
prior scalar/Bytes iterator frames and schemas retain their old meanings.
[Owned Record Iterator v3](OWNED-RECORD-ITERATOR-V3.md) owns the focused local
execution and hostile-carrier gate; this addition has no public iterator ABI.

Function Values v2's private generic-collection profile is owned by
`src/source_verify/declared_type/generic_collection.rs` and
`src/hir/generic_collection.rs`; `src/hir/validation/generic_template.rs`
rechecks its substituted callable expressions and mutable collection bodies.
The template cycle graph uses persistent template declaration identities. Every
materialized generic call separately carries a `FunctionInstanceId` derived from
that template identity and its exact substituted type vector, so callback
spelling cannot alter a cycle or instance edge. Callable parameters are Copy
`Value` slots with no cleanup owner; only the admitted `Box<T>`/`Vec<T>` carrier
slots remain `Own`. Source and HIR substitution preserve those parameter modes
while rechecking the concrete callable signature before normal cleanup and
backend lowering.

Scalar Snapshot Closures v1 is checked by `src/source_verify/closure.rs` and
independently by `src/hir/closure/` and `src/hir/validation/closure.rs`. Each
creation expression owns a derived private function identity and an ordered
inventory of scalar place snapshots. Ordinary runtime/ownership visitors inspect
capture reads; the body is a separate checked function with its own loan and
cleanup plans. `src/graph/function_values.rs` adds Graph v37 body definitions and
capture facts, retained by SemanticProgram v5. The interpreter retains the
compiler-derived body products. Native `native_emit/closure.rs` uses typed
entry thunks and eight scalar cells; `wasm/closure.rs` uses environment-aware
table adapters and caller-owned aggregate frame slots. Copies and returned
closures preserve snapshots without transferring any owning payload. See
[the closure contract](CLOSURES-V1.md) for bounds and release regression evidence.

Before capture analysis, `src/parser/composed_closures.rs` resolves direct
calls through unambiguous immutable aliases to named scalar functions.
The declaration stays in the checked body. The source projection keeps
the alias and the graph records the resolved target.

The [generic construction extension](CLOSURES-V2.md) uses
`src/hir/closure/materialize.rs` to substitute scoped types and rebuild private
body identities from exact concrete creation sites. Source verification checks
every admitted scalar substitution, including unused templates. The graph
retains symbolic template closure bodies separately from the executable
inventory; only concrete bodies reach interpreter and backend target tables.

A graph, report, review, or evidence capsule is descriptive data. It is not a
capability, signature, approval, or commit token.

Target Evidence reports the pinned wasmparser 0.264.0 validator. Validator
version facts participate in report hashes and Evidence v2 replay; dependency
updates require capsule regeneration without granting target execution or
publication authority. See [Target Evidence v1](SEMANTIC-TARGET-EVIDENCE-V1.md).

### Lookups in large programs

Most phases visit every function and ask the same questions for each one: which
function or type has this identity, and does any function use this feature. A
phase that borrows a `ResolvedProgram` calls `program_scope::enter`. Until the
guard is dropped, lookups by identity on that thread use sorted ordinals, and
each question about the whole program is answered once.

The guard holds the borrow, so the program cannot change while its index exists.
A lookup uses the index only when the queried slice has the address and length
of the entered one; a clone, a rebuilt program or a selection is searched
itself. Only the innermost phase counts: entering any program hides the outer
index until the inner guard is dropped. The answer is always the first match in
program order, as in a linear search.

An index is access data, not proof. Each validator and replay enters the program
that it reads, so it never uses an index of the phase that it checks. Layout
validators run once for each layout; `program_scope::check` gives them a second
index that emission does not read. Programs with fewer than 64 functions,
instances and types, and code outside a scope, use the linear search. Source
resolution keeps the same kind of order for its own functions
(`hir::source_cells`).

New code that runs once for each function must not scan the program. Use
`resolve_call_target`, `type_declaration` or `program_scope::fact`. The test
`phases_do_not_search_the_program_for_every_function` counts lookup steps and
allocations.

## Compiler and execution lanes

### Interpreter

`src/interpreter.rs` evaluates admitted verified HIR with bounded fuel and
normalized statuses. `src/hosted_interpreter.rs` adds Project-facing execution.
`src/interpreter/hosted_batch.rs` admits a bounded list once, runs independent
interpreter states in order and accounts for aggregate steps and released
bytes. [Hosted budgets](HOSTED-COMMAND-BUDGETS-V1.md) define stop behavior.
`src/cli_driver/source_execution/command_policy.rs` intersects explicit
command grants with policy limits and takes one input snapshot. It gates
transcript release for the interpreter, native executable and Core Wasm.
Policy preview stops after admission, before reading stdin or opening a
provider. Its receipt grants no authority.
[A policy deadline](HOSTED-COMMAND-BUDGETS-V1.md#limit-the-whole-command)
selects `src/cli_driver/source_execution/command_policy/deadline.rs`.
It runs the ordinary CLI in a dedicated process group on Unix, drains both output
pipes under a shared deadline and withholds output until settlement.
On Windows `semaprax-full` supplies the same supervision through
`PrivateHost::supervise_command`: the platform-sys quarantine's
`supervised_command/job.rs` creates the worker inside a kill-on-close job. The
published CLI has no such host and refuses the option there.
The worker owns the only policy and program input reads.
The bundled Node host supplies only the command imports. For
[compiled file reads](HOSTED-COMMAND-BUDGETS-V1.md#file-reads-on-native-and-wasm)
`command_policy/policy_files.rs` holds the directories and counts in the CLI
process and answers the read callbacks of its native or Node child over pipes.
For compiled commands with per-call limits, the CLI additionally requires a successful
metered interpreter run and identical observable results.
The [frame emitters](HOSTED-COMMAND-BUDGETS-V1.md#compiled-per-call-frames)
share hosted policy admission. Native C maintains a linked stack in command
state. Core Wasm stores effective ceilings in private globals and saves the
prior values in function locals. Both enforce limits without CLI assistance.
`src/interpreter/lexical_temporary.rs` retains actual completed String operands
in precharged frame slots until their exact canonical region or exit finalizers;
inactive flags distinguish skipped lazy operands from unknown carriers.
This is a development/conformance lane, not a target backend or proof engine.

`src/interpreter/construction_fusion.rs` holds the private invocation range
registry; its `carriers` child keeps internal owner/view receipts distinct from
ordinary Arc backing. The receiver remains closed pending selected validation
and complete original container allocation accounting.

`src/interpreter/variant_admission.rs` shares the concrete Copy-scalar payload
classifier with `src/loop_calls.rs`; constructor and pattern replay still
authenticate identities, inventories and ownership independently.

`src/source_verify/variant_guards.rs` and `src/variant_guards.rs` classify the
ownership-neutral Copy-variant guard and loop-constructor payload profiles.
The iterative source scan and recursive oracle share the source classifier;
resolver and independent loop admission use the resolved classifier. Resolver and HIR validation still
authenticate every guard and binding. `cleanup_plan/build/guarded_variant.rs`
derives Boolean guard edges; `cleanup_plan/replay/guarded_variant.rs` independently
derives case/Boolean observations and bounded census work. Native and aggregate
Wasm guard helpers own target selection after binding, including linear Wasm
fallthrough. [Copy Variant Guards v1](COPY-VARIANT-GUARDS-V1.md) owns the frozen scalar
profile; [General Loop Match v1](GENERAL-LOOP-MATCH-V1.md) owns ordinary guard
regions and private Copy helper/result boundaries.
`hir/validation/variant_guard_state.rs` independently compares surrounding
ownership facts before selection/fallthrough. Native guard anchors come from
exact plan carrier membership and emit canonical region exits.

`src/string_ops/conditions.rs` derives the narrow named String length inspection
set from typed while conditions for cleanup construction, independent replay,
and target emission. `src/interpreter/string_conditions.rs` owns while
evaluation and scopes that inspection to condition evaluation, restoring
ordinary String behavior before the body. The operand retains its fuel and
trace charge. [Named String Length Conditions v1](STRING-LENGTH-CONDITIONS-V1.md)
owns this additive profile; neither module accepts attached cleanup authority.

`src/interpreter/internal_strings.rs` owns the additive `interpret-strings`
facade and strict report boundary. A private profile selects internal String
callee admission and a distinct report schema/domain through the existing
source evaluator and renderer. External scalar/borrowed inputs and scalar
results stay unchanged; ordinary, Project, prepared, and effectful evaluators
retain their prior admission. This route adds no second execution engine or
target runtime. See [Internal String Interpreter v1](INTERPRETER-INTERNAL-STRINGS-V1.md).

`src/interpreter/prepared.rs` owns cached closure/index state, cooperative
cancellation, prepared evaluation, and trace traversal. The root interpreter
keeps the shared evaluator and only minimal Project-lane reexports.

`interpreter/evaluate_control.rs` owns the borrowed Binary/If/Call/Block
expression bodies; `evaluate_remaining.rs` retains the other original arms.
The root evaluator charges expression entry once before dispatch, keeping
unrelated arm temporaries out of recursively retained control-family frames.
This is a mechanical frame separation, not another execution strategy or an
increase to the fixed worker stack, call depth, step budget or semantic fuel.
Owning terminal-order parity and exact depth qualification remain mandatory.

`src/interpreter/retained_call/execution.rs` shares retained-call staging,
evaluation and harvesting between the existing worker API and the sealed
`retained_call/owned_handoff.rs` synchronous move-only profile.
`src/kernel_zero/rung_two_owned_handoff.rs` derives and authenticates its
exact-source/core-term/target binding once before publishing the immutable
boundary through `OnceLock`, in test builds only since formatting processes
replay no kernel (#2998); each formatter handoff there executes
the prepared wrapper and checks settlement plus exact output. The test-only
explicit-delivery path authenticates supplied binding bytes independently.
`renderer::replayed_core` shares only exact source and entry matches between
the handoff term encoder and the renderer after independent replay.
`rung_two_authority.rs` retains Rust byte authority, bounded-output bypass and
panic-safe re-entry. This is an ordinary checked ownership boundary around
unchanged scalar rendering, not an extension of the Kernel-0 theorem.
[Owned Handoff v1](KERNEL-ZERO-RUNG-TWO-OWNED-HANDOFF-V1.md) owns the private
contract and its separate target-evidence nonclaims.

`src/project/prepared_interpreter/` adds an authority-neutral retained Project
lane over the same evaluator. It caches the exact admitted entry/test closure
indexes once, owns one sequential fixed-stack worker, observes monotonic
cooperative cancellation only at evaluator step boundaries, and emits bounded
`semaprax.project-source-trace.v1` expression origins. Plain replay proves the
closed canonical wire; revision-bound replay additionally matches every event
to retained HIR and authenticated source facts. It does not independently
re-execute the dynamic path and grants no debugger, target, I/O, build, or
publication authority.

`src/project/hot_reload.rs` owns the bounded local session above that worker:
one checked active revision, one checked pending candidate, a generation-bound
opaque plan and a terminal-uncertainty state. It reads compiler-owned Project
facts and delegates the whole-state pivot to prepared interpreter replacement.
It does not own source observation, Agent checkpoint migration or target swap.

Within the retained Project lane, `model.rs` owns the public prepared options,
outcomes, cancellation handle, and worker-slot model; `origin.rs` owns exact
entry/test source-origin indexing and duplicate-fact disagreement checks; and
`worker.rs` owns fail-fast execution admission, the bounded fixed-stack worker
lifecycle, evaluation/cancellation dispatch, and trace assembly.
`worker/untraced.rs` adds explicit outcome/fuel-only requests on that same
worker, using the evaluator's existing zero-event path without rendering a
trace; it shares admission and revision replacement with traced requests.

`worker/replacement.rs` owns the additive expected-revision check and complete
prepared-state handoff. Execution and replacement share fail-fast admission;
the existing worker prepares both candidate closures and origin facts before
swapping them together with their immutable revision. Ordinary rejection
preserves the old state; a panic or lost replacement acknowledgement makes
the worker terminal. This adds no filesystem refresh or incremental compiler
cache. See [Prepared Project Revision Replacement v1](PROJECT-PREPARED-REVISION-REPLACEMENT-V1.md).

Within that lane, `trace/model.rs` owns the closed wire vocabulary, digest
domain, normalized status parsing, and trace data model; `trace/render.rs` owns
bounded prefix selection and canonical rendering; and `trace/verify.rs` owns
closed-wire replay plus revision-bound closure/source checks. This split and
its focused evidence are authored but unpromoted; the completion matrix remains
the sole status authority.

`src/resumable_effects/lowering.rs` and `lowering/sequential.rs` own the deterministic ordered-state HIR
plan for one to eight direct sequential, Copy-scalar source `yield` sites. It
derives exactly bound per-site suspension identities and independently
validated, yield-free start and per-site resume projections;
`src/interpreter/resumable.rs` consumes the same plan identities plus an opaque
in-memory scalar request/answer history for source replay.
`src/interpreter/resumable_entry.rs` owns the checked whole-function entry
binding; the separate sequential channel API admits bounded Copy-only
record/variant parameters and results on the interpreter and binds their
canonical leaves to replay. The scalar entry and v1 durable journal retain their
existing scalar function boundary. This is not live
frame or liveness lowering. Projection retains the
selected function and authored-entrypoint direct-call closures in authored
order, prunes disconnected functions and correlated declaration-index facts,
and rederives byte provenance. Retained functions must remain explicit,
effect-free and Copy-scalar with no owned cleanup; authored nominal/authority surfaces,
generic calls, function references and retained yielding callees fail closed.

The separate `src/resumable_effects/owned_frame/plan.rs` seals a private checked
whole-owned-record plan. `src/cleanup_plan/owned_liveness/owned_frame.rs` derives
actual record-field liveness; `src/cleanup_plan/build/owned_frame_finalizers.rs`
shares the ordinary builder's canonical finalizer order.
`src/interpreter/resumable/owned_frame.rs` owns the consuming evaluator: it
validates inert declaration-ordered Bytes and scalar input before creating one
opaque live root, retains that root through park/resume and staged terminal
failures, and performs explicit ordered settlement or consuming result handoff.
Its environments contain Copy observations, and alias checks precede physical
leaf release. This private foundation is separate from scalar replay. Durable
checkpoint owner restoration, target emission and public Agent session
integration remain unfinished. Its `registered_stage/effect` child consumes
actual State/Decision roots under sealed effect ACK envelopes and retains the
same held journal container through Decision release, fresh Outcome and Reduce.
`registered_stage/reduce/physical_step` retains that lineage through ordered
per-operation cleanup observations and actual mapped Step moves; its
`continue_observe` child consumes the mapped State through one checked Observe.
The owned-wait adapter now connects actual live Authorize/Consumed/Intent
ACKs through zero-call activation and consuming actual dispatch; the subsequent
settlement and Recorded adapters retain that same Staged owner and ledger
through actual durable ACKs. Their cleanup and original Reduce children now
connect actual Decision release, Outcome and original Reduce reservation and
evaluation. Fixed Step append children connect actual cleanup, transfer and
frozen Transition ACKs. The failed-State children of the source adapter and
registered effect/authorize stages consume only actual failed-target State
through ordered disposal and sticky Stop, preserving the same ledger and hold.
Context retains immutable checked Reduce proof; current inventory and physical
guards are recomputed. Cumulative continuation and terminal delivery still
require actual live obligations. Other ACK constructors remain
test-only until those obligations are connected;
unpublished durable holders release backing without claiming semantic cleanup.
The fixed Continue children carry actual mapped State through State and original
Observe ACKs, retaining the same ledger and hold. The initial and continued
Observe settlement children retain actual engine holders through fixed settlement
and TurnObserved ACKs. Their hold child advances the same registry cursor with
unchanged R/S; profile-only fold grammar requires sole-evaluator consumption
and exact full failure cleanup receipt. Failed State cleanup and next exchange
remain separate live obligations. The observer-terminal child
owns permanent normal poison plus independent monotonic cleanup-seal retirement;
its authorize/effect children borrow actual failed full-receipt State provenance.
The observer State source/append/fold children use that seal through actual
State disposal, ordered receipt and sticky Stop; ordinary authority stays closed.
Continuation carry children retain real successful Observe lineage and move its
State into existing helper preparation without evaluator/model/target entry.
Their Start and Prepared children bind actual Created/reservation ACKs to the
existing evaluator and retain its actual Parked/Terminal/Refused owner. Fixed
append children publish the checkpoint and Prepared witness before advancing
the same hold cursor; continued SDK and target entry remain separate routes.
Candidate continued-Prepared inventory checks live in an audited child.
The continued `prepared/model`, `append/continued_model` and engine
`wait/continued/model` children retain that actual owner through fixed Intent,
settlement, Usage, Resume reservation and Completed ACKs. The existing SDK
dispatcher uses a closed initial/continued request guard; incurred failed
settlement keeps physical provenance checks while omitting new-work cancellation
admission. Candidate `continued_model` retains the authenticated accounting proof,
and `reduce_hold/turn_model` advances the same spent-token cursor only after a
true durable ACK. Decoded proposal data grants no owner or dispatch authority.
The continued `model/authorize`, `append/continued_authorize` and engine
`wait/continued/model/authorize` children consume the actual Completed owner
through Proposal, Transfer and full-F Authorize ACKs into a real Staged result.
Candidate `continued_authorize` and `reduce_hold/turn_authorize` bind the actual
accounting and advance the same registry token. Initial and continued paths
share the existing checked authorization evaluator; partial source failure
retains the actual holder and measured consumption. Ready, target dispatch,
renewal and public recovery remain required.
Static Reduce capacity templates are privately retained under exact Context and
checked proof identity; all current fold/prefix/physical checks remain fresh.
`registered_stage/live_run` consumes the separately bound live initialization
permit, retaining actual Task Bytes provenance in initialized State.

`src/resumable_effects/target.rs` owns the public, authority-free production
preparation profile for those already authenticated projections. It emits an
exact bounded inventory of deterministic native C11 source or Core-Wasm bytes
in memory, binding each artifact to the plan, target, projection role/state,
selected entry symbol, and artifact bytes. Native projections suppress the
ordinary program-entry wrapper and expose only their plan/site-specific wrapper
as the selected resumable entry. Emission is capped while backend sinks build
the artifact; preparation performs no compilation, execution, publication,
host call, or checkpoint recovery. Ordinary backend entry points continue to refuse
source `yield` directly. The crate-private `src/resumable_effects/backend/`
runners remain `cfg(test)`-only and execute the prepared semantic projections
through local native C11 and Core-Wasm target paths as parity evidence. Their
test process explicitly owns its temporary storage and local `clang`/Node
process use; production library code and generated programs gain none of that
authority. The preparation profile adds no public continuation ABI, scheduler,
or checkpoint authority. Covered
arithmetic and contract failures retain exact normalized statuses; arbitrary
NaN payload preservation is not claimed across the JavaScript `Number` test
adapter. Ordinary backend emission retains its explicit `yields` refusals.
`src/resumable_effects/source_checkpoint.rs` wraps the admitted sequential
scalar continuation in a bounded canonical public envelope. A caller-owned
256-bit HMAC key authenticates the continuation together with exact
caller-supplied ProgramRoot, invocation and policy-epoch facts, preventing an
untrusted store from rebinding answer history across those scopes. Decode
rechecks the tag and facts, re-lowers the current checked program and
reconstructs an inert continuation; the zeroized key grants no effect or resume
authority, and the codec performs no dispatch or persistence.
The seven public checkpoint versions share framing and authentication in
`src/resumable_effects/source_checkpoint/envelope.rs`. The caller selects the
version. Its schema, authentication domain, byte limit and validation order
travel together. Each decoder retains its own checked program, argument and
continuation checks.
The bounded request-channel extension lives in
`src/interpreter/resumable/channel_bytes.rs` and the v6 branch of
`src/resumable_effects/source_checkpoint/channel.rs`. It admits one direct
sequential suspension with up to eight 1 KiB owned `Bytes` leaves in a flat
record or variant request. HIR validation and workspace relinking recheck the
one-site bound; the interpreter and durable journal consume a canonical
64 KiB-limited v6 checkpoint. A `Bytes` response and an Agent operation binding
remain outside this profile.
[The shared counter](../examples/shared-counter/README.md) uses that
one-site interpreter channel. `src/shared_state.rs` validates the request
fields and all four response cases before calling the store. It keeps
publication separate from the result of resuming the program.
`src/shared_state/store.rs` owns the host grant, per-session operation limits
and single-process mutex protecting comparison and publication.
[Resumable Effects v1](RESUMABLE-EFFECTS-V1.md) owns the bounded contract and
remaining general-lowering/runtime gaps.
`src/resumable_effects/continuation.rs` is the public library driver for that
profile's durable execution: it runs the compiler-owned start/resume plans on
the interpreter and journals each step in `continuation/journal.rs`, an
append-only, HMAC-chained, `fsync`-acknowledged store confined to one
owner-private directory descriptor the host passes in. Answers are bound to
program digest, invocation, site and envelope digest and require the host's
capability policy; recovery never redispatches a settled yield or reruns
cleanup. [Resumable Effects Continuation v1](RESUMABLE-EFFECTS-CONTINUATION-V1.md)
owns that contract. The separate `continuation/aggregate.rs` facade owns the
Copy-only aggregate invocation lifecycle. It uses `continuation/journal/channel.rs`
for the distinct v2 journal and `source_checkpoint/channel.rs` for the v7
authenticated envelope, revalidating checked argument and answer shapes before
append. The v1 scalar lifecycle and v5/v6 checkpoint codecs remain separate.
This adds no Agent operation binding or scheduler.

### Native bootstrap backend

The owned-leaf source batch is isolated in `codegen/native_vec/owned_leaf.rs`
and `.c`, `native_emit/expression/vec_ops/owned_leaf.rs`, and
`native_iter/owned_leaf.c`. Compiler-emitted immutable descriptors bind the
nominal/ordered-field identity, field kinds, offsets and capacity. The private
native runtime uses vector tag 12 and iterator tag 13; legacy record vector tag
10 and iterator tag 11 keep their existing meaning. A descriptor pointer stored
with the allocation is checked together with the invocation's vector authority
entry and generation. These tags and offsets are internal carriers, not a
public ABI. Push/replacement preflight retains the canonical staged owners;
the successful group commit transfers all leaves together. Clone results use
ordinary aggregate temporaries and projected cleanup-plan initialization.
Partial-clone allocation failure selects Vec/3 before settling the completed
prefix. `cleanup_backends::owned_leaf_collections` owns the authored C11 O0/O2
pointer-inventory, failure-injection and replay regressions; execution is pending.

`src/https_client.rs` owns a separate explicit native-host HTTP service. Its
reusable Reqwest client disables ambient proxy discovery, applies bounded
redirect/body/pool policy, and reports HTTP/1.1 or HTTP/2 through a typed
response. Hosted source execution reaches it only through the explicit
`network.http` capability and injected provider; it grants no compiler or
generated target ambient network authority. `src/network_provider/tcp.rs`
owns the lower Rustls client/server stream policy, including explicit
server-config injection and accepted-stream settlement. See [HTTPS Client
Runtime v1](HTTPS-CLIENT-RUNTIME-V1.md).
`src/interpreter/network.rs` owns source-visible GET/POST capacity and status
boundaries described by [HTTPS Client I/O v1](HTTPS-CLIENT-IO-V1.md) and
[v2](HTTPS-CLIENT-IO-V2.md). For single-file GETs, `cli_driver/source_execution/https.rs` checks the
explicit host and port before dispatching to an offline fixture or the
no-redirect HTTPS client. The interpreter receives that provider directly.
On Unix, `codegen/native_source_https.rs` emits a bounded request and reply
protocol on a private duplex descriptor in place of stdin. The native child
has no HTTP client, and stdout and stderr never enter the request protocol.
`source_command::validate_https_get` restricts both paths to GET and output.
`src/network_provider/redirect.rs` owns the caller-selected redirect loop,
destination authorization and redacted metadata for `https_get_redirect`. The
fixture, TCP and CLI providers supply only its single-request sender, and
`source_command::refuse_https_redirect` stops native and Wasm emission.
[Public-only GET](HTTPS-CLIENT-IO-V1.md#public-destinations) uses the same
origin grant and redirect loop. `network_provider/public` checks the whole
answer per hop and passes one address to `https_client/pinned`. Its single-use
client retains the TLS name, denies fallback DNS and shares no pool. The
fixture route accepts public literals only. Providers that do not implement
this operation deny it before dispatch.
`src/network_provider/websocket.rs` wraps an injected TLS transport and owns
`wss` endpoint grants, the upgrade, framing and message limits. See [WebSocket
Client v1](WEBSOCKET-CLIENT-V1.md).
[HTTPS event subscriptions](SSE-CLIENT-V1.md) use a separate injected
provider in `src/network_provider/sse.rs`. Its decoder parses bounded HTTP
framing and delivers one event at a time. A host pins the entire request,
and only a checked write can start it. Both adapters share the TCP provider's
TLS readiness checks, which inspect decrypted input before waiting for
additional records.
The [body provider](../examples/https-fold/README.md) shares that HTTPS
framing state machine. A separate GET grant selects binary mode. The
provider enforces the declared and observed size, wire limit and idle
deadline. The host owns delivery of provisional bytes and releases a
consumer result only after complete framing.
The POST destination policy remains host-owned;
fixture v4 binds exact request bodies without granting physical network authority.
`src/outbound_host_adapter/` owns the higher-level issue-#193 host boundary for
structured operational exports and signed webhooks. It consumes one explicit
deployment capability, validates bounded request policy before one injected
adapter call, and emits authority-free replay evidence. Its native Reqwest
adapter disables ambient proxies, redirects, and retries; custom Rust adapter
implementations remain trusted host code rather than a sandbox boundary. See
[Outbound Host Adapter v1](OUTBOUND-HOST-ADAPTER-V1.md).
`src/wasm/http_io.rs` and `src/wasm/aggregate/http_io.rs` own its distinct
Core-Wasm import/status boundary and owned-result authentication;
`src/project/npm/https_command.rs` and `https_runtime.mjs` own the replayable
Project-v13 fixture-v3 carrier. Those generated adapters grant no ambient
browser fetch, Node socket, TLS-key, or WASI authority.

`src/codegen/native_emit/http_io.rs` owns the distinct Project-v13 native C11
HTTPS runtime and command runner. It embeds the pinned
`src/codegen/mozilla-roots.pem` trust projection, configures bounded libcurl
TLS/HTTP policy, canonicalizes the complete response, and settles its
invocation-owned handle before publication. `src/codegen/native_emit/compiler.rs`
owns the narrow `-lcurl` link route; ordinary native profiles retain their
existing linker inputs. The explicit test-CA override exists only in generated-C
loopback tests and is never selected by production emission.

[Checked task scopes](TASK-SCOPES-V1.md) enter through
`src/parser/task_scope.rs`. The source verifier checks signatures after
import resolution. `src/hir/validation/task_scope.rs` authenticates task
bindings and dependencies alongside ordinary block checks. The interpreter
and Web backends use ordinary block lowering. Native lowering in
`src/codegen/native_emit/expression/task_graph.rs` can dispatch a typed
frame after `task_admission.rs` rechecks the transitive scalar callees.
`task_admission/reader.rs` checks the complete indexed byte fold.
The ordinary native profile snapshots immutable slice descriptors and
bounds every length before a worker can read the caller's storage.
`task_queue.c` owns the bounded ready set and mandatory joins.
`task_admission/split.rs` checks the single decreasing recursive shape.
`task_split.c` reserves a thread per outstanding right subtree in a
pool scoped to the current invocation.
`task_dispatch.c` owns child status arenas and selected failure publication. `src/graph/task_scopes.rs` exposes the checked
edges in graph and bounded context facts.

`src/structured_tasks.rs` owns the bounded Rust scoped-thread runtime and its
invocation-owned HTTPS task adapter. The gate in
`src/structured_tasks/startup.rs` releases bodies only after all starts
succeed. [Byte transforms](STRUCTURED-TASKS-RUNTIME-V1.md#transforming-disjoint-byte-ranges-from-rust)
in `src/structured_tasks/ranges.rs` bind pure functions by ID. Their engine
splits a Rust vector into exclusive slices and shares only scalar inputs
with the interpreter. It reuses the same stack-sized worker entry point
as the timed mailbox in `src/interpreter/retained_call.rs`.

The [scoped mailbox](SCOPED-MAILBOX-V1.md)
in `src/structured_tasks/mailbox.rs` serializes accepted messages and
commits only a successful checked reducer result. Its handler module
selects a pure export from a retained Project revision.

The [owned byte pipeline](TASK-SCOPES-V1.md#owned-byte-pipelines) in
`src/structured_tasks/pipeline.rs` bounds interpreter concurrency and
orders observer delivery. Its `stages.rs` authenticates a closed chain
before any dispatch. Its `queue.rs` owns admission, transfer, wakeup,
fair selection and cancellation of queued messages.

[Ordered collections](ORDERED-COLLECTIONS-V1.md) in
`src/structured_tasks/collection.rs` use the same checked invocation path
as pipeline stages in `src/structured_tasks/checked.rs`. The collection
engine assigns whole owners to scoped workers, selects failures by input
index and publishes a complete ordered vector. Reduction stays sequential.

[HTTP task batches](TASK-HTTP-V1.md) in `src/structured_tasks/io.rs` reserve
per-child GET slots and reply bytes before dispatch. The admission module
checks the wrapper and the provider module narrows grants at each hosted
interpreter call. A live transport is an explicit host trust boundary.

[CPU checkpoints](TASK-CHECKPOINTS-V1.md) in `src/structured_tasks/search.rs`
bind pure callbacks to a binary search. The budget module numbers points,
the engine joins bounded workers and the projection module emits a portable
replay with an explicit cutoff. Only the Rust host can signal cancellation.

For HTTPS, a provider moves into one lexical task,
settles exactly once on every exit path, and publishes a typed result only
after settlement. Pre-start cancellation prevents transport; started blocking
I/O drains, and a late response is discarded against a bounded caller-selected
deadline. This is host runtime behavior, not SEMAPRAX task syntax or native/Wasm
task lowering. See [Structured Tasks Runtime v1](STRUCTURED-TASKS-RUNTIME-V1.md).

`platform-tests/https-browser-v1` owns the provisioned Chromium consumer for
the generated Project-v13 npm carrier. Its loopback server exposes only the
committed harness and a separately generated package; the browser test
authenticates Wasm through the generated runtime, proves one-shot invocation
and hostile-byte rejection, and records every request origin. This gate proves
fixture-provider browser execution without granting ambient browser `fetch` or
live public-network authority.

`src/codegen.rs` owns native orchestration and admission. The
`src/codegen/native_*` modules own C11 emission, runtime statuses, aggregate
and byte-data lowering, command I/O, callable bundles, resource fixtures,
capability envelopes, conformance traces, and private host contracts.

The public executable lane emits C11 and invokes the host's `clang` command.
The compiler and legacy single-source CLI share the private
`src/native_scratch.rs` helper for exclusive temporary-directory creation,
retained file identity, and explicit fixed-inventory cleanup. Failed or uncertain
work retains its scratch; this does not add a deleting destructor, process
sandbox, or the SDK builder's separate held-tool authority. Its Unix
`ownership` child lets the command deadline supervisor reclaim authenticated,
unchanged scratch after it cancels a worker. See
[Native compiler scratch v1](NATIVE-SCRATCH-V1.md).
Private callable and resource lanes are narrower host-integration evidence;
they do not establish a stable general native ABI.

`native_emit/owned_strings.rs` also owns the authored ordinary/stdout inline
String ledger. Only String-bearing functions stage bounded output for hoisted
owner cells; String-free functions retain direct emission. Ordinary String
helper discovery includes materialized generic instances as well as
monomorphic functions. The authored [owned-data provider correction](NATIVE-OWNED-DATA-STRING-SETTLEMENT-V1.md)
extends the same ledger, length-header runtime, and instance discovery to v8/v9
provider emission without widening public or Project admission. Full provider
translation units with Strings intentionally change; String-free output,
v10 selection and versioned command projections remain unchanged.
See [Native Inline String Settlement
v1](NATIVE-INLINE-STRING-SETTLEMENT-V1.md) for exact compatibility and open gaps.
The ordinary/stdout runtime selector also reuses the existing length-header
String helpers to preserve embedded NUL. Representation selection is separate
from v10 provider carrier support, so this does not add byte-carrier machinery
to ordinary String-only output. See [Native String Contents
v1](NATIVE-STRING-CONTENTS-V1.md).

### WebAssembly backend

`src/wasm.rs` and `src/wasm/` emit Core WebAssembly and generated host
carriers for admitted profiles. Scalar, selected aggregate, text, byte-data,
owned, and command-I/O paths remain separately admitted. The owned-byte variant
path uses active-case field moves and hard traps for malformed carriers; legacy
Copy-variant status behavior remains unchanged. The default product
is not a general WebAssembly Component Model runtime.

The [raw literal table](../proofs/wasm-literals/README.md) in
`wasm.rs` interns UTF-8 bytes before scalar emission. Its active segment
starts at 1,024. The initial memory must contain the entire segment
before the first host call. `wasm/scalar_emit.rs` encodes both memory32
arguments to `spx_string_new` as signed LEB128 immediates. Fixed-memory
text exports and standalone internal Strings own separate layouts.

`wasm/aggregate/vec_owned_leaf.rs` owns the additive owned-leaf lowering,
private imports, declaration/ordered-field descriptor encoding and typed
reconstruction of the existing `Step<T>` result. `wasm/vec_ops.rs` owns runtime
selection. The
authoritative owning test host in `tests/owned_data/owned_leaf_vec/host.js`
authenticates descriptor, shape, handle and generation together; its private
vector tag 11 is independent of native tags. It is an explicit host boundary,
not a Wasm integer becoming an owning source value or ambient host authority.
Canonical cleanup order and grouped transfer stay compiler-owned. The authored
strict Core-Wasm, hostile-host and settlement gates are not execution evidence.

The separately selected `wasm::internal_strings` API authors a standalone
String-settling profile. `internal_strings/admission.rs` owns selection and
static work limits; `aggregate/internal_strings.rs` owns the new ten-import
module and checked mint lowering, reusing the private String owner cells and
common status epilogue. The explicit `emit_copy_variant_module` additive profile reuses this module
and arena with selected Copy-variant layouts and checked fixed-array byte
reads; `internal_strings/admission.rs` keeps its admission separate from the
older nominal-free entry. The separately selected
`emit_general_loop_match_module` adds ordinary checked guards and private Copy
variant helper/match results; earlier selected profiles remain closed.
`interpreter/guarded_variants.rs` owns actual
Copy-payload binding, guard evaluation and authored fallthrough on the
reference evaluator. The existing aggregate entry points explicitly leave
that mode off. Generated modules pass structural validation before return.
`internal_strings/runtime/` separates exact input/artifact admission, bounded
UTF-8 arena ownership, and a scalar-only poisoned-on-uncertainty facade.
Its additive runtime renderer borrows only the authenticated selected functions
through the shared text/collection import selectors. It does not clone the full
HIR or let unrelated declarations and instances contribute imports.
The shared `aggregate/expressions.rs` keeps recursive scalar dispatch and block
statement lowering separate from inactive aggregate-arm temporaries. The
`aggregate.rs` expression wrapper still applies canonical post-transitions and
String scope cleanup exactly once, after the selected handler returns.
Capacity refusals run generated cleanup; unexpected traps do not promise
settlement or permit reuse. See [Standalone Wasm Internal String Settlement
v1](WASM-INTERNAL-STRINGS-V1.md#local-validation-record) for selected local
evidence and remaining gates; ordinary Wasm
imports, Project v1-v10 and Target Evidence do not select this profile.

`internal_strings/web.rs` and its small rendering/template modules expose that
profile through an explicit source-only Web build selector. The early CLI
branch bounds and authenticates the source snapshot before compilation and
rechecks it before reusing the existing fresh-output scalar Web publisher.
Its eight-file package preserves exact compiler/runtime outputs; a separate
manifest binds artifacts, while the local browser console authenticates the
descriptor before constructing scalar controls. Legacy `build_web` rejects
String-bearing ordinary and materialized generic functions before output
creation because its runtime lacks those imports. `src/wasm/web_import_inventory.rs`
owns the following legacy Web import-inventory admission: `build_web` emits the
module in memory and refuses, with `SPX-W131` before output creation, any import
the generated loader does not link on its selected branch.
`src/wasm/owned_vec_web.rs` adds the owned-payload Vec imports of
`src/wasm/owned_vec_runtime.js` to the loader of a module that needs them.
`src/wasm/live_entries.rs` raises the loader's limits on live text and collections for a program
that `wasm/aggregate/owned_stack/live_entries` finds can hold more. Raw emission and
successful String-free legacy packages whose imports the loader supplies stay
unchanged. See [Standalone internal String Web
package v1](WASM-INTERNAL-STRINGS-WEB-V1.md#local-validation-record) for selected
local consumer and boundary evidence; required host/release gates remain open.

`src/wit_component.rs` and `src/wit_component/` provide default-off private
boundary evidence. They cannot be cited as public Component Model execution.

`src/project/scalar_wit.rs` projects an already admitted retained Project-v1
scalar surface into a public, authority-free WIT interface artifact. Stable
declaration IDs become injective hexadecimal WIT names, parameters use ordinal
identities, and every scalar result is represented as `result<T, status>`.
Its canonical subject-bound descriptor is independently replayed against the
retained manifest, HIR, revisions, graph digest, selected order and regenerated
WIT before exposure. This path emits no Core Wasm or Component bytes, performs
no I/O, and does not promote the private Component harness.

### Shared runtime status

`src/runtime_status.rs`, `src/semantic_trace.rs`, `src/conformance.rs`, and
`src/trace_path_certificate.rs` normalize failures and execution traces. The
first selected failure is sticky: cleanup cannot replace it, and result
publication occurs only after postconditions and non-result cleanup.

## Agent query and mutation architecture

### Single-file queries and changes

`src/agent_transport.rs` serves bounded JSON-RPC over one checked program.
It shares the unsigned integer and bounded string ID parser in
`src/project_transport/codec.rs`. Each transport retains its own request
grammar, notification handling and response framing.
`src/patch.rs` owns single-file transactions and A0; `repair.rs`, `impact.rs`,
and `review.rs` are read-only planners/projections.

`src/patch_evidence.rs` independently reconstructs supported evidence. The
evidence-gated apply route acquires ordinary A0 authority first, replays before
staging, and rechecks the unchanged source before commit. Ordinary `patch`
remains a separate legacy route.

### Managed workspace

`src/workspace.rs` owns immutable generations and authenticated `ACTIVE`.
`workspace_patch_evidence.rs` binds and replays exact child evidence before a candidate.

`src/semantic_workspace.rs`, `src/workspace_graph.rs`, and
`src/workspace_analysis.rs` own cross-file initialization, graph construction,
context, impact, and review. `src/semantic_workspace_change.rs` and its modules
own replacements-only evidence and publication. Operations and structural
change are separate, bounded derivation layers in
`src/semantic_workspace_operations.rs` and
`src/semantic_workspace_structural_change.rs`.
`workspace_graph/source_schema.rs` owns retained module schema selection. Its
`nominal_context` child borrows unique type declarations from their authenticated
module/fact owners when classifying imported nominal profiles. `ItemSource`
keeps the emitted view local and defaults contextual lookup to that same view;
only this metadata adapter supplies cross-module lookup. Missing, foreign or
duplicate context keeps the existing conservative profile guard. The adapter
reserves its own carrier before construction and clones no HIR. It
borrows existing authored type declarations and exact origin/owner facts,
replays field layouts against independently retained checked type facts, and
passes renewal authority explicitly through the Graph classifiers for that
invocation. It retains no additional declaration index. Cleanup selector
equivalences are checked before higher Graph selectors can mask a mismatch;
frozen from-parts routes without declaration provenance retain their refusal.
`workspace_report.rs` retains the affine selected-replay failure and its exact
ledger/backing, an opaque initial report, or a complete unreceived primary and
failed owner. `workspace_graph/initial_report.rs` and `initial_report/build.rs`
own the sealed builder error policy: the legacy Vec strategy invokes the
original lexical renderer once, while the typed strategy records complete
message/help/evidence/combined-help acceptance on the real active parent before
invocation restoration. `diagnostics/initial` then moves the existing attribution
Strings and renders later without consulting TLS or spending that original
payer again. Initial inline controls and ordinary caller output are explicitly
unfunded; explicit legacy materialization remains an allocating boundary.
`semantic_workspace/reporting.rs` owns checked preflight and its independent
receiving replay; its manifest/revision view grants no filesystem lock or
publication authority. The actual typed change, structural-change and operations
callers retain their existing read/commit authorities. Snapshot/base-operations
compatibility routes and unmatched legacy reports remain explicit boundaries;
this policy does not certify complete report funding. See
[Workspace Report Owner v1](WORKSPACE-REPORT-OWNER-V1.md).
`workspace_graph/paid_view.rs` owns the typed change, operation and schema
view refusal (`ViewRefusal`). The actual selected lexical replay caller in
`source_schema/static_text/primitive.rs` acquires the caller's outward report
carrier (`cleanup_plan/replay/selected_entry/paid.rs`) on its module ledger
before preparation. Acquisition, preparation and Session retain the report and
its ledger as one affine stage; refusal and finish accept no foreign carrier.
The closed local guard family in
`cleanup_plan/replay/selected_context/paid.rs` acquires its refusal controls
before constructing a static `semantic_refusal::Receipt`.
`selected_owner/paid.rs` and `selected_profile/paid.rs` retain the original
member and profile checks; the retained first receipt selects the outward
stage. Arbitrary child Diagnostics retain their explicit Owned boundary.
`structural_maps/paid_reference.rs` owns the finite selected reference-coverage
receiver: actual vector/node wrappers prepay their own same-ledger receiving
before arguments, while complete old validators remain independent. It carries
closed refusal data and does not grant report, source or payer authority.
Every later refusal transfers that carrier, together with
the exact failed ledger owner. The authenticators and selected declaration
constructors on that route refuse with the Copy `SelectedReplayRefused`. A
budget's prepaid text or a Session's own Diagnostic stays in the failed
preparation as its first receipt. Remapping Change, Structural Change and
Operations callers pass the literal they publish. A missing or mismatched form
fails closed to `SelectedReplayUnpaid`. The remaining allocating boundaries
are listed in
[the selected replay protocol](SELECTED-REPLAY-RECOVERING-CONSTRUCTOR-V1.md).
`workspace_graph/static_text/scalar_lexical.rs` captures a separate closed
scalar lexical inventory in both retention routes; it retains no revision,
plan or schema. `source_schema/scalar_lexical.rs` receives it only with the
Semantic Workspace preflight's own held sources, recomputes the source
revision, replays every member on one paid Session, and yields a private
consumed receipt that alone selects the module's family through the shared
`graph/base_lattice.rs` mapping.
`src/workspace_graph/session_protocol_decl.rs` owns issue #297's follow-on
(R21) projection of declared `.spx` `session protocol`s into the Workspace
Semantic Graph: `semaprax.workspace-semantic-graph.v2`, selected only for a
workspace with at least one declaring module, with one fact per declaration
bound to its owning module, path, `@id`, span, and checked `via` functions
(see `docs/SESSION-PROTOCOL-TYPES-V1.md`).
The sibling `structural_maps/paid` owns selected slot/region/leaf traversal with
closed structural receipts. `flat_records/paid_leaves` and `leaf_index/receiving`
own the attached-leaf and storage-index constructors; each real clone, node or
vector wrapper acquires its exact same-ledger receiving bank before arguments.
The shared lexical bank expansion lives in `selected_context/child/receiving`;
only genuine ReplayBudget primitives can create its sealed budget-failure arm.
Complete old constructors and paid drivers remain independent test receivers.
Inventory construction and other unconverted Session families still return
owned Diagnostics; these finite routes do not certify transitive #781 funding.


Only the live workspace invocation may publish. Evidence capsules never carry
reusable authority.

### Operational semantic images

`src/project/agent_lowering.rs` lowers verified `.spx` Agent declarations
through the frozen AgentDefinition v1 compiler and returns stable-ID-ordered
HIR-equivalent Agent nodes plus exact AgentDefinition/AgentGraph/Runtime Profile
products. `src/project/build.rs` and `src/project/revision.rs` retain those
products as immutable Project facts.

`src/project/canonical_workspace_revision.rs` derives the authority-free
Canonical Semantic Workspace Revision v1 from one already admitted immutable
`ProjectRevision`. It owns nine distinct typed node projections and keeps the
semantic, exact source projection, canonical Project manifest, and admitted
dependency-closure digests separate before binding their four digest strings
into one composite canonical revision. Replay always rederives the complete
object and exact-compares caller bytes; it never trusts serialized HIR or grants
mutation, cache, service, or publication authority. Existing Project, managed
Workspace, and Semantic Workspace Image v1 bytes and revision algorithms remain
unchanged. See [Canonical Semantic Workspace Revision
v1](CANONICAL-SEMANTIC-WORKSPACE-REVISION-V1.md).

The canonical workspace's existing AgentDefinitions node has two distinct
population paths. The explicit bridge accepts a bounded stable-ID-ordered list
of compiler-admitted definition/graph/profile bundles. Language-native `.spx`
Agents are instead retained by `ProjectRevision` and selected automatically;
their source-only rows also carry exact replayed Proposal and Observation
contract facts. Both paths flow through the same ProgramRoot segment and grant
no runtime or external authority. See [Explicit AgentDefinition Association
v1](EXPLICIT-AGENT-DEFINITION-ASSOCIATION-V1.md) and [Agent Interaction Contract
Facts v1](AGENT-INTERACTION-CONTRACT-FACTS-V1.md).

`src/project/program_root.rs` adds the SEG-02 ProgramRoot v1 foundation as a
small content-addressed manifest over that same canonical workspace object. It
does not derive a competing program graph: nine ordered segment descriptors
bind the existing typed node schemas, digests, and exact byte lengths without
copying or deserializing node payloads. DeploymentRoot, InstanceRoot, and
EvidenceRoot are typed, compiler-created unbound relationships only. ProgramRoot
derivation and replay are authority-free, and the legacy canonical workspace,
Project, Image, and Graph bytes and identities remain unchanged. See
[ProgramRoot v1](PROGRAM-ROOT-V1.md).

`src/project/interface_artifact_facts.rs` and
`src/project/program_root/dependency_lock.rs` provide the next SEG-02 inputs
without widening the frozen v1 root. The first freshly derives exact existing
Project interface descriptors and selected pathless Image artifact reports.
The second delegates exact caller-supplied `semaprax.lock` admission to Project
Lock v1 and privately retains the admitted bytes for later replay. Both expose
typed, content-addressable fact bundles; neither is inserted into ProgramRoot
v1. A versioned exact ProgramRoot context must bind them before service/query/
transaction selectors may claim the enriched root.

`src/project/program_root/v2.rs` and
`src/project/exact_program_context.rs` provide that additive exact selector.
ProgramRoot v2 retains the enriched workspace's nine v1 descriptors and appends
the interface/artifact and Project Lock association descriptors while naming
the distinct default Project root explicitly. `ExactProgramContext` retains all
typed inputs and requires both enriched workspace and v2 root digests. The
semantic service, universal query, transaction, and structural diff expose
additive in-memory exact entry points; their existing serialized contracts stay
unchanged. Exact refresh and candidate-v2 identity fail closed until Project
Lock replay has a candidate-safe authenticated input owner.

`src/project/contracts_and_tests_facts.rs` derives a separate bounded
contract-association and declared-test inventory from the admitted Project's
retained HIR. Stable-ID-sorted function and function-template rows carry
ordered `requires`/`ensures` expression facts; the test inventory contains only
the declared test `main` and executable named tests selected by the ordinary
Project rule. The object explicitly claims neither contract proof nor coverage
nor test execution. `src/project/program_root/v3.rs` freshly derives ProgramRoot
v2, retains its eleven descriptors and three unbound relationships exactly,
and appends a descriptor for this fact bundle. Neither layer changes Canonical
Semantic Workspace Revision v1 or ProgramRoot v1/v2 bytes. See [Contracts and
Tests Facts v1](CONTRACTS-AND-TESTS-FACTS-V1.md) and [ProgramRoot
v3](PROGRAM-ROOT-V3.md).

`src/project/exact_program_context/v2.rs` owns the additive ProgramRoot-v3
selector. It independently replays exact context v1, contract/test facts, and
ProgramRoot v3, then requires the enriched workspace and v3-root digests on
every exact route. Query, transaction, service, and service-history adapters
retain v3 (and where applicable v2) only on typed in-memory results; their v1
wires remain unchanged. Exact transaction history still binds the authenticated
default Project-derived base workspace. Its candidate-refresh bridge
independently replays current and host-authenticated successor contexts against
a separately compiler-admitted candidate revision. The semantic service stages
the candidate generation, cache, unchanged receipt, and history entry before
one exact adoption; failure preserves all installed state. No external fact is
copied from the current root, and no serialized root becomes trusted state.
See [Exact Program Context v2](EXACT-PROGRAM-CONTEXT-V2.md).

`src/project/semantic_transaction.rs` owns the bounded authority-free Universal
Semantic Transaction v1 kernel. It binds an exact canonical workspace revision
and admits a closed one-operation algebra containing a typed display rename and
a typed whole-function `ReplaceBlock`. Both delegate to immutable
`ProjectCandidate` machinery and derive canonical impact, review, result, and
exact-replay evidence. `ReplaceBlock` authenticates the old body span, then
requires exact prefix, suffix, and unrelated-source equality after the complete
candidate rebuild. The shared canonical source guard
(`src/project/canonical_sources.rs`) prevents other trivia changes and a lost
comment. It has no
filesystem or publication authority. See [Universal Semantic Transaction
v1](UNIVERSAL-SEMANTIC-TRANSACTION-V1.md).

`src/project/semantic_transaction_v2.rs` owns the additive Universal Semantic
Transaction v2 `ReplaceExpression` kernel. It selects an actual revision-scoped
HIR expression identity, authenticates its exact old source slice, delegates
the typed rewrite and complete Project rebuild to `ProjectCandidate`, and
independently proves source preservation outside the selected expression. Its
versioned artifacts and replay are authority-free and leave every v1 byte
unchanged. See [Universal Semantic Transaction v2](UNIVERSAL-SEMANTIC-TRANSACTION-V2.md).

`src/project/semantic_transaction_composition.rs` owns Universal Semantic
Transaction Composition v1. It derives an exact four-component/nine-node
structural diff from a validated Candidate, rebases one RenameDisplayName
transaction onto an independently admitted canonical workspace revision, and
merges two distinct-target sibling rename transactions in one explicit order.
It freshly validates transactions and delegates reconciliation, conflict
selection, and complete source replay to Project Candidate; it does not fork a
second merge engine. Rebase remints one ordinary v1 transaction and requires
exact Candidate parity. Merge returns a validated Candidate and explicitly is
not a multi-operation v1 transaction. All outputs are bounded immutable
evidence with no commit, generation-pivot, transport, or publication authority.
See [Universal Semantic Transaction Composition
v1](UNIVERSAL-SEMANTIC-TRANSACTION-COMPOSITION-V1.md).

`src/project/semantic_query.rs` owns the transport-neutral Universal Semantic
Query v1 core. Its closed canonical request/result boundary binds every read to
one Canonical Semantic Workspace Revision and exposes exactly five operations:
bounded Project declaration paging, image symbol lookup, Workspace Analysis
context and impact, and installed transaction-operation availability. The
availability projection calls the same read-only rename classifier that
transaction validation uses; it does not duplicate eligibility policy or
validate an arbitrary proposed name. Queries execute against one immutable
service snapshot, exact replay re-executes and compares the complete result,
and neither route mutates the service. There is no wire, CLI, MCP, LSP, editor,
streaming, or publication adapter in this badge, and frozen Project Agent
Transport v5 bytes remain unchanged. See [Universal Semantic Query
v1](UNIVERSAL-SEMANTIC-QUERY-V1.md).
The same module also owns the additive in-memory `AgentDefinitionsQuery`; it
selects the existing canonical node without extending the closed wire grammar.

`src/project/semantic_service.rs` owns the transport-neutral, process-resident
Persistent Incremental Semantic Workspace Service v1 core. One service retains
one immutable current generation, including its admitted Project revision,
Canonical Semantic Workspace Revision, Semantic Workspace Image, and
compiler-created semantic cache. Refresh builds a complete successor from
caller-owned source bytes, then performs one expected-current in-memory
generation/cache compare-and-swap; stale or failed work leaves the complete old
generation installed. Revision-bound snapshots delegate bounded symbol,
context, impact, and Universal Semantic Query v1 operations to the retained
immutable image and Project. Transaction validation delegates to Universal
Semantic Transaction v1 or the additive v2 ReplaceExpression kernel and returns
authority-free artifacts without adopting the candidate or changing current
state. The core opens no path, owns no disk store, and exposes no wire, CLI,
MCP, LSP, editor, watcher, build, execution, commit, or publication route. See
[Persistent Incremental Semantic Service
v1](PERSISTENT-INCREMENTAL-SEMANTIC-SERVICE-V1.md).

`workspace_graph::identity_resolution::base::cache_billing` separates the
actual invocation-wide prelude acquisition from each cached module's resolver
bill. Hits perform full HIR validation before reacquiring their exact current
prelude through the live core and funded identity owner. The invocation's
successful-debit counter supplies accounting only; it grants no source,
reservation or cache authority. Actual debits are never refunded.

`src/project/workspace_execution.rs` owns the exact SEG-04 binding selector and
receipt replay for one retained service generation and its selected
ProgramRoot; it accepts no caller-supplied root decoding or authority. Its
`runtime.rs` child owns the consuming `bind_once`, `bind_iterative`, and
`bind_typed` delegates and joins evidence only from the producer run that
actually executes. Typed `run_current` holds the service borrow across the
freshness check and run; typed durable execution delegates the existing
caller-owned trusted checkpoint store. These modules add no snapshot
structure, disk store, wire, MCP, CLI, task/proposal authority, or migration
association, and preserve historical bindings across refresh while rejecting
stale current execution.

`src/project/workspace_execution/runtime/migration.rs` owns the bounded
workspace-to-workspace migration child. It consumes matching old and
destination workspace runtime producers plus actual durable Suspend evidence,
verifies provenance, and delegates pure migration and recovery to the existing
state-migration/runtime producers. It emits a public migration association
only from the checked bindings and actual run evidence; receipt replay
reconstructs fresh retained state and exact-compares canonical bytes. The
child keeps checkpoint-store authority caller-owned, permits recovered runs
only through the durable path, and checks destination currentness before any
stage, store, or host operation. It adds no disk store, service wire, MCP, CLI,
snapshot structure, task/proposal authority, or automatic retry.

`src/project/semantic_service/history.rs` owns the bounded immutable snapshots
and revision-bound queries over successful validation and refresh outcomes;
failed attempts append nothing, and ordering means only mutex-serialized
observed-call order. `src/semantic_service_transport.rs` owns the bounded
JSON-RPC-lines adapter over one retained semantic service. The full refresh route
accepts caller-owned manifest and source bytes. The edit route in
`src/semantic_service_transport/edits.rs` checks half-open byte ranges
against one retained revision and expands them in manifest order. Both
routes use the same staged service refresh and complete receipt. The
session retains only the latest successful refresh receipt, scoped to
that active revision and exact receipt digest. Brief acknowledgements
and read-only receipt recovery use this slot without retaining another
Project or replaying a refresh. `src/cli/service.rs`
authenticates one explicitly selected Project at startup and serves that
session on standard input/output. The transport is single-process and
single-client; it has no path selection after startup, socket, MCP/LSP,
watcher, durable store, concurrency, source write, execution, commit, or
publication authority. Frozen Project Agent Transport v5 and its
`serve-workspace`/MCP adapters remain separate. See [Persistent Semantic
Workspace Service Transport v1](PERSISTENT-SEMANTIC-SERVICE-TRANSPORT-V1.md).

`src/semantic_service_mcp.rs` owns the additive MCP stdio facade over that
retained service session. It admits only MCP initialize/initialized, ping,
one-page tool discovery, and the closed tools listed in the MCP specification.
An explicit edit-only initialization restricts both discovery and dispatch to
brief status, brief edits and latest receipt reads for that session.
Tool results preserve the complete inner service response as bounded text.
`src/cli/service.rs` selects this facade through the exact optional `--mcp`
suffix after the startup Project, or through the `mcp` alias. The service tools
cannot select or reopen host paths and add no authority. An embedding host can
add tools through `SemanticServiceMcpHost`; `src/cli/mcp_tools.rs` uses it for
help, `check_source`, `run_source`, `check_project` and `test_project`. The
last two read only the startup Project again, through the authenticated loader.
The `mcp` session starts without a Project and opens the workspace through the
same loader on the first service tool call that can load it. Frozen Project Agent Transport v5 and its distinct
MCP adapter are neither imported nor changed. See [Persistent Semantic
Workspace Service MCP v1](PERSISTENT-SEMANTIC-SERVICE-MCP-V1.md).

`src/cli/query.rs` and `src/cli/change.rs` own the read-only one-shot Universal
Semantic Workflow CLI v1 adapter. The Project-only `query` subcommands construct
one of the five canonical Universal Semantic Query operations and print its
exact result. `change preview rename-display-name` derives the current display
name from the same retained generation. The additive `replace-expression` form
selects a replaceable expression from that exact revision's authenticated
catalogue and derives its old source slice before constructing Universal
Semantic Transaction v2. Each route prints its exact core result or evidence.
Query and change routes run wholly within one `with_authenticated_project` lifetime, including
the final held-input recheck. They create no parallel schemas or semantic
implementation, do not retain the process-local service, and own no source,
cache, commit, managed-Workspace, transport, MCP, LSP, or publication authority.
Additive structural-diff, rebase, and explicit-order merge forms print the
exact Universal Semantic Transaction Composition v1 reports. Rebase retains
and finally rechecks both explicitly selected Projects; merge retains one
shared-base Project. These adapters add no automatic order, transaction-input,
source-commit, or publication path.
Frozen Project Agent Transport v5 remains unchanged. See [Universal Semantic
Workflow CLI v1](UNIVERSAL-SEMANTIC-WORKFLOW-CLI-V1.md).

`src/installed_document.rs` shares compiler metadata, canonical JSON lines and
envelope construction across installed guidance, diagnostics and fix plans.
It hashes the payload including its final LF and embeds the same bytes without
that LF. Each caller supplies its schema, digest domain and document limit,
and retains its own diagnostics and replay checks.

`src/installed_guidance.rs` owns Installed Agent Guidance v1. It packages six
closed, version-matched, authority-free skill documents from compiler-embedded
quick-reference, shape, standard-library, package, protocol, and effect facts.
The module also projects the exact five installed Universal Semantic Query v1
operations with no host grants. Canonical payload and independently identified
embedded-source bytes are digest-bound; compiler metadata explicitly declines
binary-identity attestation. `src/cli/skills.rs` and the capabilities branch in
`src/cli/query.rs` only select and print these exact core artifacts. They do not
read resource paths, discover a live service, execute guidance, grant host
capabilities, or modify the legacy source-query route. See [Installed Agent
Guidance v1](INSTALLED-AGENT-GUIDANCE-V1.md).

Root `build.rs` owns the closed build-time scan of Rust diagnostic code tokens
below `src/` and workspace-member `crates/`, including the explicit inventory
of unresolved dynamic `Diagnostic` constructor sites. It writes only Cargo
`OUT_DIR` generated arrays. `src/installed_diagnostics.rs` embeds those arrays
and owns the bounded canonical Installed Diagnostic catalogue and per-code
explanation, compiler-version binding, domain-separated digests, and exact
explanation replay. `src/cli/explain.rs` is a one-shot selector and exact
text/JSON printer; it adds no catalogue CLI and does not reinterpret emitted
messages. Runtime construction reads no source path or current directory and
grants no filesystem, process, network, repair, transaction, or publication
authority. Static token coverage remains distinct from runtime reachability,
and unresolved dynamic sites remain visible rather than being inferred away.
See [Installed Diagnostics v1](INSTALLED-DIAGNOSTICS-V1.md).

`src/installed_fix_plan.rs` owns the authority-free Installed Fix Plan v1
catalog and exact current-source plan. The catalog advertises only the already
admitted `SPX-S103` `assign_function_id` repair class. The current plan
delegates held-source authentication, eligibility, and final drift checking to
`src/repair.rs`, embeds its exact discovery report under a separate digest,
and never calls repair instantiation or patch application. `src/cli/fix.rs`
parses the catalog and explicit-source `--plan` forms and prints exact
core bytes. Its `--apply` form is the editor-rule route described above. The plan modules own no source write, persistent-ID selection,
candidate, patch, ranking, process, transport, or publication authority. See
[Installed Fix Plan v1](INSTALLED-FIX-PLAN-V1.md).

`src/project/image.rs` derives an immutable, bounded Semantic Workspace
Image from one already admitted `Arc<ProjectRevision>`. It retains validated
HIR in memory and projects the complete Project graph plus existing typed
stable-ID and adjacency indexes. Canonical `.spx` remains the Git authority;
image bytes are optional caller-persisted data, never trusted serialized HIR.
Replay freshly derives and exact-compares the complete canonical image before
returning it. Digest-bound symbol, Context, and Impact queries grant no file,
cache, execution, or commit authority. Compiler package version binding is not
a binary fingerprint. This foundation and its regressions are included in the v0.4.0 hosted-green regression corpus;
incremental rechecking, general graph mutation, and persistent daemon caches
remain outside it. See [Semantic Workspace Image v1](SEMANTIC-WORKSPACE-IMAGE-V1.md).

### Source-owned static protocol conformance

`src/static_protocol.rs` checks persistent, source-owned static implementation
mappings from local protocol requirements to ordinary existing functions.
`candidate/interface.rs` derives eligible member discovery and admits a closed
`implement_interface` intention for the bounded monomorphic local-record slice.
Required members must be covered exactly and signatures must match; canonical
source is reparsed and complete Project admission runs before a candidate is
retained. These mappings do not introduce runtime witnesses, virtual calls,
dynamic dispatch or an unchecked graph-only implementation.

[Static Protocol Conformance v1](STATIC-PROTOCOL-CONFORMANCE-V1.md) and
[Interface Change v1](PROJECT-INTERFACE-CHANGE-V1.md) own the exact subset.
[Image Protocol Conformance v1](IMAGE-PROTOCOL-CONFORMANCE-V1.md) carries
source-bound conformance as a separate derived projection and exposes additive
v4 `protocol/conformance` and `candidate/interface-catalog` queries. The runtime
Graph and earlier protocol method sets retain their existing contracts. Discovery
facts grant neither execution nor publication authority. These authored slices
bring all eleven requested operation classes into bounded scope; they do not
complete general interface semantics or the graph-operational programme, and
the admitted implementation has HOSTED GREEN v0.4.0 regression evidence.

### Unified workspace session v5

`project/candidate/archive.rs` packages canonical original source/manifest and
the existing complete-history recovery capsule into an independently replayed
archive. `candidate_archive_store` owns a separate explicit immutable file store:
private host root, held no-follow directory chain, bounded exact inventory,
exclusive create-new stage and no-replace pivot. Load recompiles archived source
and history under the held store input; no serialized HIR is trusted and raw
source is not reconstructed on disk. Post-pivot uncertainty never regains
cleanup or retry authority. This is candidate persistence, not warm HIR reuse.

The same store now has typed draft persistence/load entry points over a private
shared byte-transport seam. Draft source/history/selector replay runs before
root opening on persist and inside the held-input scope on load. Both archive
kinds share the fixed inventory but retain separate schema admission. CLI
`draft_archive.rs` and host-policy v6 add explicit draft storage and startup
selection; neither path restores approvals or opens a new request authority.
See [Typed-draft persistence](DRAFT-ARCHIVE-PERSISTENCE-V1.md).

`image_transport/vnext/recovery.rs` admits independently recovered candidates
only through startup host APIs, under live snapshot authentication and ordinary
registry bounds. Canonical manifest equality permits historical source revisions
without making them current. CLI host-policy v3 supplies at most sixteen explicit
store selections; earlier policy versions stay closed. Git authority opens only
after these loads and remains separately approved. [Candidate Archive](PROJECT-CANDIDATE-ARCHIVE-V1.md),
[Archive Store](CANDIDATE-ARCHIVE-STORE-V1.md), [Recovery](IMAGE-WORKSPACE-ARCHIVE-RECOVERY-V1.md)
and [CLI](CANDIDATE-ARCHIVE-CLI-V1.md) own release-tested cases and exact bounds.

`image_transport/vnext.rs` composes a fixed host-selected policy over the
existing candidate engine. Read-only access, candidate preparation, diagnostic
attempts, fixed-policy interpreter tests and pathless carrier builds have
distinct grants; disabled operations are absent from discovery. V1–v4 method
sets and byte contracts remain separate. `workspace/refresh-preview` observes the
new source revision without swapping state. `workspace/refresh` loads only the
fixed manifest and checks exact expected revisions before swapping the retained
snapshot/image. Immutable historical candidate handles survive; drafts and
attempts are cleared on success. The default constructor uses cold source
recovery; the explicit cache constructors below select reuse strategies.

`image_transport/vnext/test_tasks.rs` owns the one-task session registry and its
queued/running/terminal lifecycle. It detaches one immutable exact candidate and
fixed host test policy into a named scheduling worker, while the coordinator
retains every source-authentication and result-release decision. The project candidate layer
shares replay/report rendering between synchronous and cancellable execution;
a fixed-stack prepared evaluator thread supplies the monotonic step-boundary
cancellation flag. A process-wide eight-task permit bounds the scheduling and
evaluator thread pairs across sessions.
Drift, successful refresh, finish, and drop cancel and join before a late report
can escape. [Candidate Test Tasks v1](IMAGE-CANDIDATE-TEST-TASKS-V1.md) owns the
wire shapes, race semantics, authority ledger, and bounds.

The optional `image_transport/vnext/mcp.rs` adapter consumes a configured v5
session. Its pinned MCP lifecycle and stdio framing delegate semantic calls
to the ordinary v5 handler, preserving source and publication boundaries.
`mcp_catalog.rs` derives a collision-checked tool mapping and local-reference
input schemas from selected methods. Response capacity is reserved before
forwarding calls so wrapper escaping cannot hide a completed mutation or
publication. The CLI shares `workspace_session` startup policy loading between
ordinary NDJSON and `serve-workspace-mcp`; no client capability becomes authority.
Selected candidate-test task methods remain ordinary MCP tools; the adapter does
not advertise the optional MCP Tasks facility or map `notifications/cancelled`.
See [MCP Adapter](IMAGE-MCP-ADAPTER-V1.md) for bounds and evidence limits.

Discovery's `clients.rs` retains selected-method request generation and runtime
validation. Its bounded response normalizer lifts only document-local definitions
from reachable schemas into an internal absolute-reference registry and retains
all supported assertions. `repair_schemas.rs` composes the closed repair report
from the existing constructor owner, restricted to actual body repair forms.
`response_types.rs` builds a shared bounded response-type model with guarded
recursion from the already audited reachable payload schemas; `response_types_rust.rs` and
`response_types_script.rs` emit concrete Rust, TypeScript and Python shapes.
Additive typed decoders enter through validators whose work budget is shared
across recursive references and failed alternative trials. Constant discriminants
are checked before recursive fields. Unbundled reports
remain opaque, and no generated helper owns transport or publication authority.
See [Typed Response Clients](IMAGE-TYPED-RESPONSE-CLIENTS-V1.md).

`request_types.rs` separately models selected complete request shapes, retaining
document-local reference scopes and admitting recursive constructor shapes.
Its Rust and script emitters supply additive typed request builders through the
existing outer validator. They do not add nested runtime validation, semantic
admission, transport or publication authority. See
[Typed Request Clients](IMAGE-TYPED-REQUEST-CLIENTS-V1.md).

`project/candidate/draft_navigation.rs` derives compact hole summaries and
bounded facet pages from the existing exact full context. Opaque references bind
the draft, hole, context bytes and selected facet; they grant no authority.
The v5 `hole_navigation.rs` adapter exposes these pure projections through
ordinary live-source authentication and detached reads. Full contract, loan and
cleanup contexts retain their existing owners and bytes. See
[Compact Hole Navigation](PROJECT-HOLE-NAVIGATION-V1.md).

`project/candidate/draft_suggestions.rs` derives bounded place and direct-call
proposals from the existing exact hole context, then invokes ordinary fill on
the original draft for each attempt. Type/effect matching prunes enumeration;
full source admission owns ownership, loan, cleanup and profile checks. Preview
drafts are dropped, and their digests confer no registry handle. The v5
`hole_suggestions.rs` adapter and detached reads share the pure query; its
finite output grammar is derived from compiler constructor schemas. See
[Fill Suggestions](PROJECT-HOLE-FILL-SUGGESTIONS-V1.md) for search, replay and
report bounds and the distinction between source admission and intended behavior.

`project/candidate/draft_expression_catalog.rs` reuses the private last-valid
candidate's checked expression catalogue and wraps it with exact draft and
region bindings. The separate last-valid digest fields are descriptive; this
query releases no candidate, source or publication handle. V5 and detached
reads share the projection, and the editor uses it for further hole selection
after fills. See [Draft Expression Catalogue](PROJECT-DRAFT-EXPRESSION-CATALOG-V1.md).

`project/candidate/source_review.rs` independently replays candidate history and
derives a closed source-pair/diff report, lazily retained on that exact candidate.
The v5 `source_review.rs` adapter shares its immutable bytes across bounded
chunks and detached reads; held-source authentication remains in the coordinator.
`editors/vscode` supplies an optional explicit-start MCP client and read-only
virtual diff documents. Its general command allowlist excludes build and source
publication; the separate candidate-test task controller consumes only the four
task methods when they already exist in the startup-selected server catalogue.
Editor
events invalidate UI state but never authorize or replace source authentication.
See [Source Review](PROJECT-CANDIDATE-SOURCE-REVIEW-V1.md) and
[Saved-Source Editor](VSCODE-SAVED-SOURCE-ADAPTER-V1.md).

`editors/vscode/holes.js` coordinates an editor-owned typed draft through the
existing body, expression and contract-hole routes. It validates bound handles
and compact navigation, preserves failed fills, retires superseded draft
handles and requires explicit completion before candidate review. Editor
scratch bindings and source epochs are local freshness checks, not semantic
proof or publication authority; compiler admission remains unchanged.
Checked fill suggestions bind a closed bounded report to the controller's own
current summary. The extension requires an explicit choice before copying only
its expression into ordinary bound scratch; preview digests are never adopted.
Epoch and selection checks surround each asynchronous UI step, and actual fill
remains a separate compiler-validated request.

`editors/vscode/repairs.js` retains rejected attempts separately from the valid
candidate, verifies exact raw diagnostic report bytes and binds compiler repair
catalogues to the predecessor. Explicit selection sends only attempt and repair
IDs; displayed change bodies never become requests. The controller retires old
attempt handles after validated transitions and fails closed on uncertainty.
Diagnostic locations remain descriptive, with no source navigation authority.

An opt-in `open_with_frontend_cache` constructor uses the same authenticated
filesystem loader with `ProjectFrontendCache` as its build strategy. It parses
fresh source directly on first load, then stages exact-source AST reuse during
refresh/preview while rebuilding all checked semantics. Only successful explicit
refresh installs the staged cache alongside the new snapshot/image. Host-policy
v2 selects this strategy through a required boolean; v1 stays closed and cold.
The optional work report records actual frontend calls, not elapsed speed.

`open_with_semantic_cache` additionally retains compiler-created checked module
HIR against exact synthetic AST inputs, including imported declaration stubs.
Host-policy v4 selects this strategy explicitly. Source authentication, HIR
validation, cross-file checks, linking and profile admission remain mandatory;
only eligible resolver work is reused. The cache shares the existing staged
refresh/preview lifecycle and grants no publication authority.

`semantic_cache_store.rs` and its Unix host module own a separate keyed cache
root, exact compiler-file binding and immutable publication. They authenticate
the complete envelope before the private `cache_codec` and `hir/cache_codec`
construct cached AST/HIR. `project/incremental/snapshot.rs` reparses canonical
sources, requires exact synthetic-input reuse, and repeats complete Project
admission and graph comparison before returning an opaque cache.
`snapshot/loan_replay.rs` independently reconstructs nonempty loan proof storage;
its `bound.rs` preflights actual decoded HIR before planner allocation, separately
charging old/new proof coexistence and construction under the unchanged cache
ceiling. Complete proof equality precedes replacement with immutable body-ID
backing clones; wire values, zero source resolutions and full replay stay required.
The current-source executable gate for this storage repair remains pending.
HIR validation
alone does not prove source correspondence: the host must protect the signing
key and keep its static compiler installation immutable from exec. Host-policy
v5 can select one entry before live source authentication; no RPC gains storage
or signing authority. Existing source-backed Image/Revision stores stay cold.

`semantic-cache-lifecycle` composes the existing host-selected cache operations
with authenticated v5 opens and same-revision refresh into one deterministic
compiler-work receipt. It records cold, authenticated restored, refreshed,
evicted and cold-rebuilt stages plus exact retained byte counts and semantic
identity equality. It is an explicit CLI storage effect against an existing
empty private root; it neither changes canonical source nor supplies wall-time,
RSS, cross-process, target-execution or publication evidence.

`image_transport/vnext/read_batch.rs` adds an embedding-host batch API for up to
sixteen selected immutable semantic requests on at most four scoped workers.
Source authentication surrounds the complete joined batch, and rows remain in
input order. Workers receive no registry, snapshot handles, cache, Git host or
test interpreter. Retained reads resolve only request-selected candidate, draft
and attempt references inside authentication, then share pure payload handlers
with sequential dispatch. Diagnostic inventory reads detach a bounded immutable
attempt-reference inventory and retain ordinary matching/error order.
Policy-bearing discovery values are prepared by the serial coordinator inside
authentication, so workers receive no execution policy. Refresh, registry mutations, runtime
tests, builds and publication are excluded. `read_batch_rpc.rs` adds only an
explicit startup-selected `workspace/read-batch` entry point over that same
worker engine. Host-policy v7 configures a fixed worker count independently of
other grants; MCP and generated discovery derive the selected method. The
complete outer response is bounded before final source authentication, including
all-error batches, and keeps the existing 1 MiB cap. The CLI NDJSON loop remains
sequential across outer requests. See [Parallel Read Protocol](IMAGE-READ-BATCH-PROTOCOL-V1.md),
[Frontend Cache](IMAGE-WORKSPACE-FRONTEND-CACHE-V1.md) and
[Parallel Reads](IMAGE-PARALLEL-READS-V1.md) and
[Parallel Retained Reads](IMAGE-PARALLEL-CANDIDATE-READS-V1.md) for bounds and release regression evidence.

`image_transport/vnext/commit.rs` holds separately supplied fixed Git authority
and a startup-only private approval slot. A request cannot choose its repository,
ref, old commit, metadata or approval. A review/export session precedes a new
host-approved commit session that restores the exact candidate. Publication
runs after the initial held-input selection boundary; the Git library owns its
fresh replay, ref pivot and post-pivot uncertainty classification. Compact
receipt handles prevent escaped receipt overflow after a pivot. The original
raw checkout remains unchanged, and consumed or terminal approval is not
refreshed by a source reload. Provider deadlines are never silently reset.

`project/image_targets.rs` and the v5 projection adapter derive actual target
emission facts and replay existing pathless Web/npm carriers. Declared export
and input relationships do not imply runtime coverage or external consumer use.
`candidate/build` needs a host grant, independently restores candidate history,
and returns bounded report chunks; it does not publish filesystem artifacts,
install packages, invoke a native toolchain or execute generated code.

`project/image_coverage.rs` inventories exact retained source/manifest bindings
and interface-import declarations, and explicitly reports deployment,
generated provenance, external behavior, runtime and consumer analysis gaps.
Its closed `blind_spots` ledger binds absent deployment-configuration,
generated-file-provenance and external-API/deployed-runtime evidence to the
exact retained Project/source inventory while explicitly refusing to infer
that the corresponding contract is absent.
The v5 `image/analysis-coverage` read shares ordinary source authentication and
the detached parallel read path. It neither scans external inputs nor mistakes
missing edges for absent external systems. See
[Analysis Coverage](SEMANTIC-IMAGE-ANALYSIS-COVERAGE-V1.md).
`candidate/deployment_contract_evidence.rs` can attach a canonical value-free
configuration declaration to one exact candidate and its complete explicit
manifest-export inventory. It accepts only sorted key/type/required shapes and
changes the deployment row to partial; it never reads environment values,
secrets, paths, URLs or provider locators and does not verify or perform a
deployment. The candidate-only v5 adapter exposes the same pure derivation as a
bounded chunked read and generates its client/MCP surface from the selected
catalogue; declaration bytes remain request data rather than a path or grant.

The v5 discovery catalogue generates its granted methods, schemas, instructions
and typed client helpers together. Opaque nested payload references remain
explicitly incomplete; a generated bundle is not a complete executable response
validator. [Agent Discovery v5](IMAGE-AGENT-DISCOVERY-V5.md) owns the exact
request/envelope schemas, concrete transport payloads and explicitly unbundled
compiler-report schemas; generated clients perform no I/O or execution. See
[Workspace Protocol v5](IMAGE-WORKSPACE-PROTOCOL-V5.md),
[Source Commit v5](IMAGE-SOURCE-COMMIT-PROTOCOL-V5.md),
[Target/Artifact Projections](IMAGE-TARGET-ARTIFACTS-V1.md), and
[Workspace Session CLI](WORKSPACE-SESSION-CLI-V1.md). All evidence for this batch
is included in the v0.4.0 hosted-green regression corpus; no complete-workflow or current-head promotion follows.

### Project profile and daemon

The additive Project v30 `language-command-io.owned-data.v1` route is owned by
the ordinary manifest/admission, workspace graph, retained validation and
Project revision paths. `hir/workspace_link/stream_owned.rs` independently
replays its exact private helper/carrier closure; command roots remain
`fn () -> i64` and use the existing explicit process grants and provider caps.
`workspace_graph/retained_validation/stream_admission.rs` checks every selected
source module for new owned-collection use before old-profile reachability
cropping. Its nested-outcome guard receives the actual selected export roots:
only v8 with an empty selection keeps the existing pure internal-library route,
without a public descriptor or weaker source/HIR checks. HIR and native entry replay also reject body-only new carriers under
frozen stream profiles. Neither an unused logical schema, a cached descriptor,
generated codec name nor successful private lowering grants public runtime
authority. `project::tests::stdin_stream_command::owned_data` owns the authored
manifest, retained/prepared, native-command and hostile-profile gates; v30
remains unqualified until those gates and full application acceptance execute.

`project/incremental.rs` owns an opt-in, invocation-local cache of exact-source
canonical ASTs. It can avoid parsing/canonicalization for eligible retained
modules while the ordinary graph, linking and profile gates still revalidate
semantics. Its separate semantic-cache constructor also retains exact synthetic
AST/HIR pairs and conservative reverse-import invalidation. Complete module
hits replay checked-HIR validation and preserve cold builder accounting without
calling the source resolver again. A changed module can reuse exact monomorphic
free-function HIR only under complete non-body environment, signature,
contract, span and selected-AST equality; source verification, declaration
reconstruction, HIR validation and every Project-wide gate still rerun. Only
the separately authenticated snapshot loader can
restore serialized HIR into this cache. `candidate/draft.rs` now carries
disjoint expression holes as well as whole-body holes; completed fills pass
ordinary candidate admission and reauthenticate surviving selections against
the resulting canonical source. Neither cache nor draft owns source authority.

[Project overlays](PROJECT-OVERLAY-V1.md) in `src/cli_driver/project_overlay.rs`
select existing sources in one authenticated snapshot. A local semantic
cache checks all replacements together. The retained graph supplies the
import dependencies. The optional independent build compares accepted
revisions or ordered diagnostics before the loader rechecks the base.
`project_overlay/session.rs` retains an accepted frontend cache and a private
revision. Each request forks that cache. Rejected edits cannot change the
next request's starting point. [Project references](PROJECT-REFERENCES-V1.md)
in `src/project/references.rs` join authenticated source tokens to direct
calls in the retained HIR. The CLI serves a complete bounded page only
after the project loader rechecks its inputs.
`project_overlay/editor.rs` binds the entire direct-function index to
declared source bytes for editor discovery. `session/patches.rs` verifies
original byte preimages before staging a joint revision. `session/brief.rs`
retains a single exact response for authenticated evidence retrieval.

`workspace_graph/custody.rs` transfers the restored current invocation's
parsed programs and source metadata into separate immutable owners. Its actual
new directories, headers and authored-selection ordinals use the original core
payer before acquisition. `current_source.rs` separates metadata-only file
facts from parsed generations; metadata does not retain an AST. Project linking
and `project/incremental/source_directory.rs` borrow the current parsed owners
for source lookup and Agent/law extraction.

`ast/program_source/checked_key.rs` owns deferred checked-key association. Full
directory and exact key/path validation precede binding and cache publication;
unbound keys cannot expose or encode a program. Unsupported source profiles
retain the complete owning route. Source custody changes neither ordinary
semantic revalidation nor source authority. Complete original source receivers
and cold/warm controls remain independent; this source batch awaits execution.

`project/image_reference.rs` exports exact image-bound stable function/facet
selectors and resolves them only through ordinary admitted image provenance.
Its conservative cross-revision rebind authenticates both images and the source
selector, then requires one unique explicit identity and exact source/module
facts before exporting a fresh destination selector. Provenance classification
does not infer revision ancestry, semantic equivalence or compatibility.

`project/target_cache.rs` owns separate caller-scoped exact scalar-Web,
pathless native-C11 and pathless npm target entries. Their keys bind the admitted immutable
Project/workspace/graph identities, canonical manifest, target selectors,
compiler compatibility and byte bound. Every hit independently verifies its
retained carrier; the C lane replays artifact and embedded header-envelope
bindings, while npm replays its closed semantic recipe and ordered file bytes.
Reuse skips only target emission and grants no persistence, filesystem,
package-manager, compilation, execution or publication
authority. See [Project Target Cache v1](PROJECT-TARGET-CACHE-V1.md).

`src/semantic_retention.rs` owns a pure bounded metadata policy for exact image,
candidate and draft identities. It derives canonical chained checkpoints and
separately digest-bound GC plans from caller-supplied inventories. Recovery
authenticates predecessor and policy bytes and returns
`RetentionAuthority::None`; the module never reads storage, deletes an object,
establishes freshness, restores approval, or publishes a generation.
`project/image_store.rs` and `candidate_archive_store.rs` translate only
successful image/candidate/draft publication receipts into that inventory.
Those receipts retain exact logical byte counts and identities but no path or
store handle; heterogeneous planning still performs no discovery, checkpoint
persistence, deletion, replay, approval or publication.
`src/semantic_retention_store.rs` separately persists one already authenticated
checkpoint/plan pair as a fixed immutable envelope through a single no-replace
Unix pivot. Held private root/file identities and independently supplied
checkpoint/predecessor/plan selectors guard ordinary restoration. This store
persists metadata only: it cannot apply the plan, enumerate/delete subjects,
infer newest state or restore any source/image/candidate authority.
`src/semantic_retention_registry.rs` composes successful typed receipts, the
pure planner and that unchanged pair store behind a separate explicit private
registry root. A held `0700` `metadata` child owns immutable pairs; a canonical
`0600` `CURRENT` cursor binds the consecutive sequence, exact pair selectors and
fixed policy. Pair operations stay descriptor-relative to that held child.
Initialization and CAS advancement settle the pair before the cursor pivot.
Recovery authenticates only the pair named by `CURRENT`; exact pre-pivot pairs
may be reused after rederivation, while post-pivot uncertainty requires recovery
from the same explicit root. An interrupted cursor stage must be canonical,
backed by its exact held-directory pair and consecutive with `CURRENT` before
exclusive cleanup; malformed or unrelated stages fail closed. Cursor-stage
cleanup never deletes a retained subject or immutable pair. The registry grants
no source, subject-store, GC, approval or publication authority and has no CLI
or session integration. See [Semantic Retention Registry v1](SEMANTIC-RETENTION-REGISTRY-V1.md).
`src/semantic_retention_lifecycle/automatic.rs` composes one separately held
candidate/draft archive store with that registry. Immutable archive publication
precedes checkpointing. A fresh coordinator can replay an exact already stored
archive into a typed receipt, then either recognize its exact retained subject
or attempt one registry checkpoint, closing the crash window without weakening
ordinary no-adoption publication. Its canonical replay and resume reports are
accountability data only; current source, Git, approval, GC, warm HIR and
publication authority remain outside the module. See [Automatic durable
candidate/draft lifecycle v1](AUTOMATIC-CANDIDATE-DRAFT-LIFECYCLE-V1.md).
`src/cli/retention_metadata.rs` is the narrow command-line adapter. It receives
an explicit bounded canonical declaration inventory whose rows contain only a
closed image/candidate/draft subject and byte accounting. Declaration rows use
visible canonical subject-JSON order; compiler code derives their subject
digests and emits the exact digest-ordered observation inventory consumed by
planning. No caller-supplied subject digest is trusted. The adapter then
receives an explicit bounded canonical observation-inventory file and optional exact
prior-checkpoint file/digest/predecessor tuple for authority-neutral planning.
Planning returns canonical checkpoint and GC-plan metadata without reading a
store or persisting or applying either value. The same adapter receives an
explicit existing store root, explicit bounded checkpoint/plan files for
publication and all exact selectors as positional operands. Load requires the
same selector tuple and returns the authenticated canonical metadata only. The
adapter introduces no receipt trust, inventory or root discovery, freshness
selection, GC execution, subject restoration, approval or publication path. See
[Semantic Retention Metadata CLI v1](SEMANTIC-RETENTION-METADATA-CLI-V1.md).

`candidate/git_publication.rs` authenticates Git object identities and original
Project source before constructing canonical replacement blobs, trees and a
commit. Its explicit host authority owns one expected-old Git ref update. The
Unix process adapter selects a bounded bare SHA1 or SHA256 repository,
executable and lease. It launches from held executable and repository handles,
gives the child only its exact standard-pipe descriptor inventory and a fixed
safety environment with no inherited entries, and settles the owned process
group before ordinary return.
Linux uses descriptor execution and handle-relative cwd selection; macOS derives
a path from the held executable, starts suspended, and attests executable-vnode
and cwd identity before resume, failing closed on disagreement. The
adapter disables inherited config, hooks and Git transports and never rewrites
a checkout. Target OID width must match the held repository format.
SHA1 is legacy Git compatibility: exact original-source comparisons, staged-object
readback and an independent SHA256 content binding do not constitute SHA1
collision detection or a signature. The trusted host owns the executable and
repository. Held execution closes the same-byte pathname-substitution gap, but
the cooperative lease and object scan do not make a same-UID writer to the
repository's contents trustworthy or form an OS network sandbox.
This authority remains separate from managed Workspace `ACTIVE` and ordinary
image/candidate reasoning. V5 can hold it only through an explicit startup host
extension with independently supplied exact candidate approval. `candidate/diagnostic_intent.rs` rederives a selected repair
from a fresh rejected attempt before ordinary candidate admission records its
typed history; no invalid image or submitted replacement becomes trusted state.

`src/project/image_store.rs` binds semantic image receipts to secure persisted
Project source inputs. Loading rebuilds and re-derives the image. The separate
`ImageWorkspace::with_semantic_cache` opt-in uses checked-module reuse for
owned-source refresh; cold and AST-only constructors retain their behavior.
Those source-backed image-store routes do not restore serialized HIR.
`candidate/delta.rs` derives source-bound before/after
semantic facts with exact replay. Diagnostic protocol v4 retains bounded rejected
attempts and verified repair proposals, with test authority selected only by the
host. Store and managed publication remain separate from protocol authority.
`candidate/interface_delta.rs` separately compares complete source-owned protocol
and implementation inventories, actual member-function facts and static call
dependencies. Verification replays the candidate before recomputing the report;
no runtime dispatch facts or graph authority are introduced. V5's
`review_facets.rs` exposes the candidate-bound chunk query. Its sibling
`symbol_diagnostics.rs` joins only retained attempts whose predecessor and intent
target match exactly, derives available repairs through ordinary candidate
admission, and binds chunk continuations to the exact report digest. Rejected
attempts never become checked images or trusted source spans.
`candidate/contract_delta.rs` separately compares whole-candidate ordered
predicates and their static callable dependencies. It derives checked predicate
projections and source-backed dependency facts, then independently replays the
candidate before verifying exact report bytes. V5 exposes a candidate-granted
chunk query; this read performs no target generation or execution and adds no
publication authority.
`candidate/ownership_delta.rs` compares exact checked source-nominal shapes and
supported monomorphic aggregate type facts together with source-function and
retained-instance ownership facts, complete structural inventories, and the
existing ordered loan/cleanup projections. Generic type facts remain explicitly unavailable;
layout keys are compiler facts rather than ABI judgments. Exact report
verification replays the full candidate first. The report neither changes a
plan nor turns its actions into physical ownership authority; v5 exposes it
through candidate-granted chunks.
`candidate/artifact_delta.rs` replays the full candidate before comparing base
and candidate Web/npm carriers through existing independently verified pathless
artifact projections. File-content, stable export, source and carrier bindings
remain distinct. V5 requires the existing build grant and provides report chunks;
neither report generation nor verification installs or publishes artifacts.
`project/image_targets/openapi.rs` extends this pathless review lane with actual
per-source OpenAPI envelopes. The shared `openapi.rs` renderer preserves its
scalar admission rules; the Project carrier rebuilds every canonical input and
regenerates the artifacts before exact replay. Source-selected stable IDs bind
documents to exports, while image summaries and candidate deltas retain their
existing authority boundaries. See [OpenAPI Artifacts](IMAGE-OPENAPI-ARTIFACTS-V1.md).
Its `project/image_targets/c.rs` sibling binds the actual checked native C11
entry projection to source-selected C headers through the existing renderer's
prototype extraction, admission and hygiene rules. The carrier rebuilds all
canonical Project inputs and regenerates every file before exact comparison.
Explicit header exclusions do not create ABI symbols; static linkage and
context/status conventions remain unchanged. See [C Artifacts](IMAGE-C-ARTIFACTS-V1.md).
The [integrated workflow](PROJECT-GRAPH-OPERATIONAL-WORKFLOW-V1.md) is release-tested and publishes managed generations only; canonical Git files stay unchanged.

`src/project/candidate/` owns immutable source-derived candidate overlays and
closed typed intentions. The engine mutates invocation-local ASTs; canonical
source then re-enters complete Project admission and a second source replay.
Candidates retain reviewable replacements/diffs and target projection facts,
never filesystem or publication authority. `src/project/image_facets.rs`
projects actual retained HIR into revision-bound paginated facets without
changing the original image wire. Its `image_facets/instances.rs` child adds
source-template selection and concrete retained-instance pages. It reuses the
seven applicable facet renderers and separately joins exact instance callers
and linked-closure membership, because an instance's internal function ID
still names its template. It creates no new instantiation or execution.
`src/image_transport.rs` exposes these
queries through a separately selected read-only protocol whose one method
catalog also generates discovery/schema/client material. Existing transports
keep their method sets. See [Candidates](PROJECT-CANDIDATES-V1.md),
[facets](SEMANTIC-IMAGE-FACETS-V1.md), and
[Image Agent Protocol](IMAGE-AGENT-PROTOCOL-V1.md).

`src/project/image_dependencies.rs` owns a lazy bounded dependency index retained
by each immutable image. Candidate delta relationships and the read-only v5
`image/dependencies` query share its source-HIR collector. Source-bound access
sites and direct caller closure are structural facts, not runtime or coverage
evidence. Initialization, including failure, is shared across immutable reads;
no index is serialized into Image v1 or given publication authority. See
[Declaration Dependencies](SEMANTIC-IMAGE-DEPENDENCIES-V1.md).

Its `image_dependencies/navigation.rs` child exposes compact summaries and
opaque-reference detail pages over the same retained index. Selection works on
IDs and row ordinals; only requested page rows are projected. It adds no HIR
walker, mutable cursor registry or source authority. See
[Dependency Navigation](SEMANTIC-IMAGE-DEPENDENCY-NAVIGATION-V1.md).

Its `image_dependencies/obligations.rs` child lazily indexes retained cleanup
and loan proof facts by their actual type/case/field identities. Storage shapes
and exact projection paths select original plan coordinates without another
expression-reference scan or changes to plan vectors. The cache stays outside
Image v1 serialization; image verification recomputes it from retained checked
HIR. `candidate/cleanup_dependencies.rs` reuses the collector for target-specific
before/after review, with complete source-history replay on verification. V5
keeps the image query read-only and the candidate query behind its existing
candidate grant. See [Cleanup Dependencies](SEMANTIC-IMAGE-CLEANUP-DEPENDENCIES-V1.md).

The additive [candidate-only protocol](IMAGE-CANDIDATE-PROTOCOL-V2.md) selects
ephemeral candidate/draft registry authority at host startup; it cannot grant
source writes, runtime tests or builds. Responses are bounded and held source
inputs are reauthenticated before registry mutations become visible. Typed
[body-hole drafts](PROJECT-CANDIDATE-HOLES-V1.md) expose context while blocking
materialization until all holes are filled through full candidate admission.
[Ordered signature mapping](PROJECT-SIGNATURE-EVOLUTION-V1.md) stages every
original argument once, left-to-right, before retaining, reordering or removing
Copy parameters; admitted byte, String and resource-free nominal owners must
all be retained once. Source String parameters resolve to owning HIR even
without an explicit source `own` modifier.
An additive borrowed-alias form accepts only an original `borrow str` or
`borrow Slice<u8>` parameter that remains exactly once. It derives the new
parameter type/root from checked HIR and reuses the original staged view;
ordinary post-rebuild loan and provenance validation rejects any unsafe alias.
`candidate/signature_arguments.rs` constructs explicit computed-argument
templates against each caller's bindings and reuses scope-aware substitution
to select staged original values. The signature engine appends typed computed
locals after all original stages; full candidate replay owns semantic admission.
Computed nominal types reuse stable-ID type planning separately for the provider
and each caller annotation. After source rebuild, an additional signature gate
checks exact owner/argument identities and retained Sized Copy, resource-free,
no-drop facts before exposing a candidate, including signatures without calls.
Expression-template preflight without callers is structural only. See
[Argument Expressions](PROJECT-SIGNATURE-ARGUMENT-EXPRESSIONS-V1.md).
Workspace module projections privately retain compiler-checked nominal
parameter and return TypeFacts, including types outside entry/test reachability. The
candidate admission and catalogue share those exact facts for concrete Copy
record/variant eligibility and resource-free owning record/variant eligibility;
they do not infer ownership from source spelling. Primitive String eligibility
uses the checked parameter mode and ordinary compiler TypeFacts.
These facts add no graph wire fields or source authority. These additions are
included in the v0.4.0 hosted-green regression corpus.

`candidate/expression.rs` joins retained HIR identities to canonical AST
provenance for typed body-expression replacement, preserving the selected
expression's expected type through complete Project rebuilding. Contract
insertion permits exactly one additional predicate while retaining prior
contracts and all other invariant inventories. `candidate/rebase.rs` compares
stable-ID target/dependency facts, normalizes call display names for conflict
selection, binds nominal signatures to retained checked type identities, and
replays supported intentions over an admitted base. Same-root
merge retains both histories and the original source-diff base. These APIs
produce candidates and ancestry reports, never source publication authority.

`candidate/merge_preview.rs` reuses the ordinary merge implementation in both
orders and compares exact accepted manifest/source bytes. It returns only bound
directional facts or bounded diagnostic excerpts, never either temporary
candidate. The v5 adapter uses the same detached two-candidate read subjects in
sequential and parallel paths; no registry mutation or publication host enters
the preview. See [Merge Preview](PROJECT-CANDIDATE-MERGE-PREVIEW-V1.md).

`candidate/rebase_normalize.rs` borrows the existing Operations AST/HIR
occurrence collector through a private Project view. It derives bounded,
collision-checked identity markers for nominal and member references in
comparison-only source copies, retaining checked owner shapes and ancestry.
Canonical formatting of those parse-only copies removes display-name noise
without changing binders, expression order or actual source. Candidate and
draft dependency comparisons normalize only known descriptor display fields;
ordinary source replay and publication boundaries remain unchanged.

The additive contract-expression route in `candidate/expression.rs` reuses exact
HIR/AST joins for existing pre/postcondition subtrees while leaving body-only
APIs unchanged. Its post-admission gate reconstructs the complete requested
canonical source and checks phase/path/type/ownership again. `candidate/draft.rs`
keeps contract holes separate from body regions under one shared budget and
remaps survivors after fills; draft recovery stores only selectors over replayed
valid history. V5 adds candidate-granted discovery and hole opening, with no
build or publication authority. See
[Contract Expression Holes](PROJECT-CANDIDATE-CONTRACT-HOLES-V1.md).

`candidate/builtin.rs`, a child of the intent module, resolves typed
`builtin_call` requests through the compiler-owned byte and string operation inventories.
It rejects source identity/binding collisions and supplies the same descriptors
to discovery and semantic rebase. Its shared operation selector also supplies
the exact HIR occurrence map used by declaration movement, without broadening
movement's checked type or import vocabulary. Ordinary source-call lowering and complete
candidate replay retain ownership, view provenance, cleanup and target
authority; the graph carries no new independent meaning. See
[Builtin Call Constructor](PROJECT-BUILTIN-CALL-CONSTRUCTOR-V1.md).

`candidate/aggregate.rs` resolves typed record/case/field constructors through
retained checked module declarations and existing local/imported type bindings.
The revision-aware expression constructor shares this path across bodies,
expressions, contracts, declarations and hole fills. It preserves requested
initializer order and delegates all semantic admission to the ordinary complete
candidate rebuild. Discovery projects the same checked inventory; rebase binds
referenced aggregate shapes for each original/rebased intermediate revision.
No source spelling or new import authority comes from constructor requests.
Generic construction retains checked template parameter identities and emits
explicit direct-scalar type arguments through the same AST path. The separate
prelude selection authenticates the fixed compiler-owned Option/Result
declaration inventory against retained HIR; it does not relax authored explicit
identity checks. Discovery reports templates and compiler provenance rather
than claiming concrete instantiation admission.
Record-field value projection uses the same checked owner inventory and emits
a hygienic typed local followed by the ordinary field AST. The annotation
forces nominal owner equality through existing source admission, and the base
is evaluated once under normal value-binding ownership/cleanup rules. Rebase
binds the selected field and complete owner descriptor before replay; discovery
does not treat field spelling or a matching result type as owner evidence.
Direct `field_place` construction instead authenticates the lexical root's
nominal type against the selected stable field owner and emits an ordinary
field expression without a temporary. The intent child `candidate/field_place.rs`
owns bounded nominal fact propagation. Constructor scope facts come from
authenticated parameters, selected HIR scope and bounded propagation through
typed constructors; they do not replace the source verifier's loan, move or
cleanup checks. Discovery distinguishes direct places from value projections,
and rebase retains the complete selected-owner dependency. See
[Field Place Constructor](PROJECT-FIELD-PLACE-CONSTRUCTOR-V1.md).
`candidate/aggregate_match.rs` derives whole-variant matching plans and
discovery from the same checked source/prelude identities. The expression
constructor stages the exact nominal scrutinee once and emits ordinary
exhaustive value-match patterns with arm-local payload bindings. Rebase binds
the complete case and payload inventory; ordinary candidate source admission
retains all matching, ownership, cleanup and target checks.
Record updates reuse `candidate/aggregate.rs` owner/member resolution and lower
to the existing update AST after exact-owner staging. The base is evaluated
once before requested replacements, with untouched fields left to ordinary
update semantics. Discovery exposes the complete owner inventory and rebase
binds that inventory even for fields omitted from the replacement subset.

`candidate/declaration.rs` appends a typed function under a selected module
anchor with globally fresh identity and checked namespace/effect budgets.
`candidate/type_declaration.rs` appends explicit monomorphic record/variant
declarations with bounded direct data fields or authenticated existing nominal
selectors under the same function-anchor rule. Field selection reuses the
compiler's stable-ID binding planner; full rebuilding owns data-type admission.
Its complete planned owner/case/field inventory is the only allowed graph
identity extension; exact source reconstruction follows full Project replay.
Rebase checks collisions for all new member IDs, binds nominal field dependencies
through the shared recursive intention walk, and preserves history order
when a later operation evolves or uses the new type.

`candidate/type_rename.rs` delegates source record/variant display changes to a
private owned-source entry point in `semantic_workspace_operations`, reusing
the shared `workspace_graph/operation_sidecar.rs` AST/HIR occurrence collector,
namespace checks and exact normalized replay. The Candidate route reparses the
result, performs ordinary full Project replay and checks its exact source plan.
No new reference index, managed lock or publication authority is introduced;
the public Operations proposal retains its multi-operation minima. Nominal
rebase uses separate source shape/origin/binding facts and test planning falls
back conservatively for non-callable type changes. See
[Nominal Rename](PROJECT-NOMINAL-RENAME-V1.md).

The same adapter and private planner also select explicit source record fields,
variant cases and payload fields. Member sidecar facts bind parent namespaces
and cross-file occurrence paths so constructor, pattern and projection labels
are migrated in consumers while type aliases stay unchanged. Member rebase
binds the complete owner shape and test planning uses a non-callable fallback;
no new public Operations subject or publication route is exposed. See
[Member Rename](PROJECT-MEMBER-RENAME-V1.md).

`candidate/aggregate_nominal.rs` authenticates existing record/variant type
selectors and visible bindings, including direct-scalar generic instances and
the fixed compiler prelude. Selection and catalogue templates are provisional;
after rebuilding, every function addition passes `declaration.rs`'s checked
signature gate. Value nominal parameters require sized Copy/no-drop facts;
explicit owning nominal parameters require sized non-Copy/drop facts. Both
exclude resources, as do nominal results. Bare String parameters retain their
implicit checked ownership. Owning nominal preflight uses the existing bounded
selected-declaration type-facts helper; source/import/target admission is
unchanged. Signature and checked
body-value facts share the existing 4,096-entry per-module table and builder-byte
budget. Rebase binds complete selected type inventories before each replay.
`candidate/extraction.rs` derives immutable scalar or Sized Copy nominal captures
from actual HIR ValueIds, captures complete immutable roots for field reads,
and replaces an authenticated expression in place, rejecting unsafe
boundary relocation. Only the exact declared identity may extend invariant
inventories. Rebase tracks newly introduced identities and rejects collisions.
Checked expression/local/pattern types use retained compiler TypeFacts; nominal
helper signatures use exact stable-ID type planning and the existing post-rebuild
signature gate. A separate nested-block lane retains internal resource-free
owners while keeping captures Copy. It may return one whole checked
resource-free owner through the ordinary provisional-result commit. A distinct
[owning-capture lane](PROJECT-OWNING-CAPTURE-EXTRACTION-V1.md) authenticates one
exact whole body-local Bytes/String owner with one unconditional consuming use,
then transfers it through an owning helper parameter at the original expression
position; parameters, projections, shared/borrowed roots, repeated or
conditional use and external consumers remain closed. The nested-block lane wraps the original
nested block in an empty helper root, preserving lexical cleanup before the
caller resumes and rejecting root-body relocation with owned data. Source/HIR
correspondence in `candidate/extraction_owned.rs` authenticates local values
and stable semantic identities; no
canonical ownership plan is rewritten. Retention keeps its declaration cap and charges bounded traversal
storage. Budget-report changes may change derived graph/image digests without
changing canonical source meaning or granting cache authority.
`candidate/recovery.rs` exports disposable complete histories and restores them
only by replaying against an independently admitted exact source base. It
imports neither serialized HIR nor authority and cannot materialize unresolved
drafts. `candidate/draft_recovery.rs` wraps that valid history with bounded
pending selectors, independently restores the history, and re-creates holes
through ordinary draft APIs before comparing exact draft/capsule identities.
Lineage-bearing v2 drafts additionally bind every successful fill to its exact
checked intention/history ordinal and retain bounded rebase/merge ancestry.
Recovery checks filled events against replayed history and preserves ancestry
as content-bound metadata; it does not prove the contents of parent drafts or
treat lineage as source meaning, approval, or authority. Lineage-free v1 draft and
recovery bytes remain preserved.
`image_transport/vnext/draft_recovery.rs` exposes host-selected chunk export and
transactional draft-only retention; it imports no registry or approval state.
`candidate/draft_archive.rs` composes that capsule with the existing complete
candidate source archive, so rebuilding an unfinished draft no longer requires
its original checkout. It compares the rebuilt last-valid candidate, pending
selectors and complete archive before returning only a draft. The v5
`draft_archive.rs` RPC module retains exact-current-base import; host methods in
`vnext/recovery.rs` separately allow same-manifest historical draft restore only
before the first frame. Both use ordinary authenticated registry admission and
recover no candidate entry or approval. See [Draft Archive](PROJECT-CANDIDATE-DRAFT-ARCHIVE-V1.md).
`candidate/draft_rebase.rs` rebases the private checked history through the
existing candidate owner, then uses shared semantic conflict fingerprints and
authenticated expression-origin remapping to reconstruct pending holes. The
v5 `draft_rebase.rs` adapter installs only the resulting draft after bounded
report preparation and live-source authentication; no candidate or publication
authority is released. See [Draft Rebase](PROJECT-CANDIDATE-DRAFT-REBASE-V1.md).
Its private pending-rebinding helper is also used by `candidate/draft_merge.rs`
after one ordinary candidate history merge. Both parents pass region and
dependency checks; opposing history writes are checked before their pending
maps are reconciled through ordinary hole APIs. Final contexts precede result
publication. Filled events from both branches retain their actual merged
history ordinals, while ancestry records the two exact parent draft digests;
neither fact implicitly completes a pending sibling hole. The v5
`draft_merge.rs` adapter retains only the merged draft under
the same request/registry boundary. See [Draft Merge](PROJECT-CANDIDATE-DRAFT-MERGE-V1.md).
These additions and focused regression cases are included in the v0.4.0 hosted-green regression corpus.

`candidate/movement.rs` moves eligible functions through stable-ID call/import
bindings. `candidate/movement_types.rs` checks retained resource-free nominal value facts,
plans authenticated type imports and remaps signature/local/aggregate/pattern
type syntax through destination bindings. Rebuilt type identities supplement
the existing call-inventory and exact source-reconstruction checks; source type
imports remain unchanged and ordinary Project admission still rejects cycles.
The movement planner retains exact checked builtin occurrences and reserves
their unchanged spellings during alias migration. Place roots, view operations,
type and ownership identities are compared after source rebuilding. Internal
owned byte work and String signatures add no staging or cleanup-plan edits;
explicit nongeneric resource-free record and variant type imports may carry
owned `Bytes`, while callable imports exposing owned nominal arguments remain
closed.
`candidate/record_field.rs` appends a typed scalar field and migrates
constructors and exact patterns using retained type identities and the owning
compiler type facts. `hir/record_evolution.rs` reconstructs only the bounded
selected declaration closure, including unused records, for the existing HIR
TypeFacts owner; it retains no additional whole-project index.
The operation admits existing checked sized resource-free records while
appending only inert non-droppable fields. Post-admission checks bind the old
field prefix and preserve the record's checked ownership flags; owning match bindings,
loan roots and cleanup order remain under normal source replay. Both reconstruct
the expected canonical source independently after admission; identity guards
permit only the planned function location or new record member. Rebase compares
record shape and relocation facts before full replay. No source authority is
added. `image_facets/relationships.rs` projects bounded data-access and audit
facts from retained HIR with source, expression and evidence provenance; the
existing Project admission remains responsible for excluding unsafe sources.

`candidate/testing.rs` derives test relevance from retained HIR and explicitly
executes the declared interpreter test closure only after exact candidate replay.
Image protocol v3 selects this bounded authority at host startup; policy cannot
be changed by requests. `candidate/diagnostics.rs` retains failed intentions and
diagnostics without exposing invalid source as a checked image, and routes its
bounded literal-retag and direct-field borrow repairs through ordinary complete
candidate admission. Its private `candidate/diagnostic_borrow.rs` helper requires
an actual `SPX-T266` rejection
and only changes typed projections of named roots under byte-view constructors;
source ownership and loan validation remain the admission authority.

`candidate/publication.rs` is a separate host invocation over an existing managed
Workspace. Its in-memory Change-v1 seam acquires existing shared/exclusive
authority before candidate replay, authenticates Project and managed base sources,
and delegates the sole `ACTIVE` publication to the existing Workspace engine.
It grants neither a reusable authority token nor raw Git-source writes.

`src/project/manifest.rs` parses the bounded `semaprax.toml` profiles; its
`tables` submodule parses the extensible `semaprax.manifest.v1` table layout
and lowers it onto the same frozen profile contracts.
`src/project/external_dependencies.rs` replays the exact held Subject-v3
inventory, proves that it is precisely the per-target selected closure, and
lends only embedded canonical source to the linker. Rust dependencies remain
outside that workspace and are rendered only into the authenticated generated
SDK Cargo package.
`src/project/` owns held input authority, immutable revisions, semantic
admission, linking, execution, builds, npm carriers, rename planning, and the
unpublished native Rust SDK bridge.

`src/project/admission/` is the sole exhaustive, authority-neutral Phase-A
profile dispatcher. It consumes the already linked entry HIR and exact retained
Project subject, runs the unchanged schema-selected target admission, and
retains v8/v9/v10 descriptors only as sealed compiler state. A prepared value
is neither evidence nor effect authority, and later public consumers still
replay descriptor bytes against retained HIR. This closes the ordinary v9
Project route without modifying an earlier profile or target schema. See
[Project Profile Admission v1](PROJECT-PROFILE-ADMISSION-V1.md).

The shared Unix npm publisher in `src/project/npm/publication.rs` writes through
held directories and compares the final reopened parent identity, not only its
canonical pathname, before reporting success. This detects same-path parent
replacement without cleanup or rollback; it is an observation, not atomic
publication. See [Project Manifest v2](PROJECT-MANIFEST-V2.md) for the shared
boundary and implemented regression modules. Windows routes are unchanged.

Project v8 adds one closed `owned-data-api.v1` route. `src/project/public_api.rs`
derives and independently replays the sole semantic API descriptor from the
authenticated linked-HIR subject. Authentic cross-replay regressions distinguish
its retained-signature checks from digest rejection; equal descriptors alone
do not prove function-body equivalence or source provenance.
`src/project/std_collections.rs` authenticates the sole empty-descriptor Project
v8 exception: the frozen `std.collections` manifest and exact eight transparent
Owned Bounded Vec wrappers. Lookalike manifests and sources fail before build;
ordinary Project v8 and table manifests retain their nonempty export rules.
`src/project/cxx_owned_data.rs` and its bounded renderer compose that same
replayed descriptor with the existing native provider into an authority-free,
pathless C11/C++17 package. The C++ wrapper owns one thread-bound invocation
context, copies owned results before exact handle settlement, and fails stop on
cleanup uncertainty. This is a Project-v8 library surface, not a target,
publisher, loader, package-manager integration, or support promotion.
`src/project/npm/owned_data.rs` and the
owned-data Wasm lowering consume that descriptor for the npm package. The
shared `src/project/npm/owned_data_input_v8.js` admits complete input tuples
before snapshot allocation, using captured brand/buffer intrinsics. Its
historical filename and helper bytes remain unchanged; v9/v10 explicitly
select the same admission without altering v8 JavaScript for that extension.
The subsequent shared [owned npm invocation state](OWNED-NPM-INVOCATION-V1.md)
is composed by `src/project/npm/owned_invocation.rs` from small private arena,
instantiation, invocation, result and facade templates under
`src/project/npm/owned_invocation/`. It reserves busy before preflight,
rejects non-string export identities without caller-controlled coercion,
authenticates recoverable semantic failures by
exact local error identity, and makes post-entry uncertainty and caught reentry
absorbing poison. Arena imports and result publication observe that same state;
guarded settlement/scratch cleanup preserves the first thrown value, including
falsy values. This correction changes v8/v9/v10 runtime JavaScript and integrity
bindings, not descriptors, Wasm or host signatures. Its released regressions are HOSTED GREEN. The
private `src/wasm/aggregate/owned_stack.rs` derives selected call-path frame
extents from the shared HIR call index and actual lowering plans so raw outputs
cannot overlap deeper helper frames. Native owned handles pair all 4,096 slots
with nonreused atomic issuance serials within one linked provider runtime;
contexts remain thread-confined. These corrections have release-tested
evidence and do not promote any profile. The
reference-interpreter entry in `src/interpreter.rs` returns a normalized
scalar/owned/variant value and one explicit copy-out-and-settle boundary event;
it does not grant target or publication authority.

Immutable Project revisions and snapshots expose separate read-only descriptor
accessors for the v8 owned-data, v9 flat-owned-record, and v10 owned-UTF8
profiles. Each accessor replays the sealed Phase-A descriptor against the
retained linked HIR and exact Project subject; Transport v5 continues to call
only the v8-specific accessor and is not widened. CLI success labels distinguish
the newly reachable v9 npm and Rust products without changing target authority
or promotion state.

The Rust target deliberately crosses a dependency-inverted trust boundary:

```text
held Project v8 snapshot + validated linked HIR
                    |
       canonical descriptor + semantic replay
                    |
       root-owned native provider C emission
                    |
  semaprax-native-rust-owned-data-package
       | held compiler/archive tools
       | deterministic safe/FFI package rendering
       | no-clobber staged publication + held-stage verification
                    |
       unpublished compiler-free Rust package
```

The root crate retains semantic authority and contains no new unsafe Rust. The
lower package crate receives only the already replayed descriptor, selected
stable IDs, provider bytes and their digests. It independently parses the
closed descriptor, checks provider integrity and the compiler-declared textual
descriptor binding, selects only the exact current host target, and owns
external tool and filesystem effects. It has no HIR or code-generation
authority and therefore does not independently authenticate provider semantics;
the root compiler owns that replay-equal proof. Generated safe code forbids
unsafe code; the private generated FFI sibling remains the quarantine for
opaque provider handles. Neither layer transfers provider allocation into a
host allocator.

The lower package's private `build_script.rs` renders both owned-data build
script families. It preserves target selection and validates the package path
before line-oriented Cargo output; path text cannot introduce CR/LF directives.
See the [path boundary](PUBLIC-OWNED-DATA-API-V1.md#generated-cargo-build-script-path-boundary)
for the intentional artifact change and implemented regression scope.

The generated owned-data Rust invocation guard proves whole-context settlement
through the existing context-close ABI before any outward value or recoverable
error. Inner owner guards settle before context closure, including on unwind.
Only a proven-closed context may be reinitialized on the next invocation;
uncertain settlement is fail-stop. This resets a private invocation counter,
not the linked provider's nonreused handle serial. Unknown tags or forged
inactive handles grant no payload-operation authority. The correction changes
generated safe/private Rust and integrity bindings, not provider C/ABI or public
types, and does not establish safety against arbitrary hostile native code.
Initialization rejection retains its existing error with no further provider
operation in that invocation or its cleanup. A later explicit invocation may
attempt initialization again; only success creates the close obligation.

The `oci` build target crosses a similar typed, dependency-inverted boundary,
but its lower module needs no privileged toolchain. Its one implementation
lives inside the root compiler package, not in an unpublished normal
dependency or a `PrivateHost`-injected crate:

```text
held Project v1 snapshot + verified ProjectWebBuild envelope
                    |
       src/project/oci.rs: envelope replay + field extraction
                    |
       src/oci_package: OciPlan
                    |
       hostile-input admission + credential-environment refusal
                    |
       deterministic OCI Image Layout (no base layer, unsigned, unpublished)
```

`src/oci_package` knows neither HIR nor Project manifests: it
receives only the already-verified Wasm bytes and identity strings, recomputes
and cross-checks their digests itself, and owns the local, no-clobber
filesystem publish. It has no registry client and no environment read beyond
the credential-shaped-variable refusal check. See
[OCI Deployable Artifact v1](OCI-DEPLOYABLE-ARTIFACT-V1.md) for the emitted
layout and the no-base-layer/no-signing/no-publish decisions.

The former private `semaprax-oci-package` workspace crate is retired: it had
no other production consumer, and retaining a path dependency would make
the normalized compiler archive depend on an unavailable registry package.
The complete renderer, validator, writer, and hostile test modules remain
under `src/oci_package/`, with no copied or build-generated implementation.

`platform-tests/owned-data-browser-v1/project` owns a separate fixed direct-Bytes
browser subject. Its Rust fixture test authenticates the Project and inline
carrier; its provisioned browser runner imports the actual generated package
into a test-owned isolated document for hostile-input and lifecycle checks.
It does not authenticate the host's source provenance or replace physical
cleanup evidence. The existing three-engine gate remains included in the v0.4.0 hosted-green regression corpus.

`examples/frame-payload-project`, `examples/frame-payload-web`,
`examples/frame-payload-rust`, and `tests/frame_payload_product_v1.rs` form one
authored validation product over an identical corpus. Its lanes cover the
reference interpreter, native C11 O0/O2, Core Wasm/Node, generated npm, and
generated Rust package, including stable-ID display rename and settlement
facts. The external Rust fixture has a committed standalone lock and uses
`--locked --offline`; strict TypeScript 5.8.3 and Chromium/Playwright 1.62.0
fixtures require explicit local provisioning and download nothing. Node and
browser entry points share one corpus runner. The browser gate consumes
host-provisioned before/after artifacts rather than authenticating their source
derivation; the Project test owns that rename proof. Selected local passes do
not establish exact-head hosted promotion. Gate selection is
documented in the [web consumer](https://github.com/wavect/semaprax/blob/main/examples/frame-payload-web/README.md) and
[browser fixture](https://github.com/wavect/semaprax/blob/main/platform-tests/frame-payload-browser-v1/README.md).

`tests/support/owned_frame_artifacts.rs` shares the held-Project descriptor,
provider and published-package replay between that product and the explicitly
provisioned `tests/release_archive_product_v1.rs` archive gate. The archive gate
uses caller-selected unpacked binaries outside the checkout for calculator,
read-only daemon and generated-consumer checks; the existing frame suite keeps
its interpreter/native/raw-Wasm execution lanes. Archive inventory and label
agreement establish self-consistency, not build provenance. The
[release process](RELEASE-PROCESS.md) owns selection and evidence limits.

`src/project/flat_owned_record.rs` is the authority-free additive Project-v9
description layer. It authenticates the exact one-direct-`Bytes` flat record
result shape from HIR, independently replays its versioned descriptor, and
projects safe TypeScript/Rust types, a low-level C boundary, a value-only C++17
adapter, and an opaque-handle settlement plan. The C++ adapter owns its private
provider context, copies and settles the sole byte handle, closes the context,
and only then publishes a host-owned aggregate; it exposes no native layout.
`src/project/npm/flat_owned_record.rs`, the aggregate-aware owned-data Wasm
adapter, and the root native provider wire that descriptor to the additive npm
and safe-Rust package routes. The lower unpublished package crate replays the
descriptor, provider integrity binding, held tools, and publication facts,
then verifies the renamed stage through its retained stage authority. It does
not authenticate provider semantics; root HIR/codegen replay alone owns that
proof. No route exposes a target aggregate layout. See [Public Flat Owned
Record API v1](PUBLIC-FLAT-OWNED-RECORD-API-V1.md).

The selective `src/project/npm/semantic_recipe_lexical_v1.rs` wraps the frozen
recipe renderer for authenticated condition-latched lexical control. It validates
linked and replayed HIR, preserves exact canonical source and inventory replay,
and leaves headerless v8 admission unchanged. It grants no publication authority.
See [lexical npm recipe v1](OWNED-NPM-LEXICAL-RECIPE-V1.md).

The compiler-private `src/project/npm/semantic_recipe_v8.rs` is shared by
owned-data npm and Project Rust replay. Its collision-only type-name projection
retains original presentation facts, then reconstructs the resolved declaration
index through the existing owned-data linker before descriptor or target replay.
It does not grant publication authority or replace the descriptor's identity
contract. Source identity literals use the source formatter, independently of
the canonical JSON descriptor writer.

Project v10 adds the distinct `owned-utf8-api.v1` descriptor without treating
text as raw `Bytes`. The root Wasm and native adapters retain the exact byte
length, validate UTF-8 before host publication, and preserve the opaque
provider-handle settlement boundary. npm consumes the carrier before fatal
decoding to a JavaScript string. The dependency-inverted lower Rust package
replays the v10 digest domain and provider-integrity binding, owns held tools
and publication, verifies the renamed stage through retained stage authority,
copies and settles the handle, and only then constructs a safe `String`;
invalid UTF-8 therefore cannot escape or retain provider ownership. It receives
no HIR and cannot independently prove provider semantics; root HIR/codegen
replay alone owns that proof. V8/v9 renderer and carrier identities remain
separate. See [Public Owned UTF-8 API v1](PUBLIC-OWNED-UTF8-API-V1.md).

Project v11 keeps nested owned-record results in a separate descriptor and
carrier family. `src/project/nested_owned_record/` owns target-neutral shape
and stable-path authentication; `src/wasm/owned_data_exports/nested_record.rs`
and `src/codegen/native_owned_data_provider/nested_record.rs` independently
replay target layouts. The npm and safe-Rust consumers validate every private
owner before copying any payload, copy the full bounded batch, settle all
owners, and publish the nested value last. No target aggregate layout or raw
owner handle enters the public API. See [Public Nested Owned-Record API
v1](PUBLIC-NESTED-OWNED-RECORD-API-V1.md).

For v10 Wasm, `src/wasm/aggregate/owned_strings.rs` owns inline String cell
settlement derived from validated HIR and exact emitter locals, separately
from resource CleanupPlan liveness. Place reads clone; temporary moves clear;
scope and failure exits sweep nonescaping owners. `owned_stack.rs` derives a
checked selected-call-path arena bound from these cells plus Bytes cleanup
leaves. For the v10 native provider only,
`src/codegen/native_emit/owned_strings.rs` owns a separate per-function physical
String ledger. Bounded staged emission hoists initialized owner cells before
failure branches; expression lowering moves ownership at binding, branch,
call, and result boundaries. Normal scope cleanup and the common epilogue
settle those cells without reinterpreting resource CleanupPlan liveness.
Neither ledger confers provider-handle or publication authority. The separate
ordinary/stdout correction reuses the native ledger without changing v10
provider bytes. Frozen earlier provider and command profiles retain their
existing unselected-String cleanup limitation; Wasm accounting and
context-handle closure alone do not prove native allocation settlement.

`src/project_revision_store.rs` and `src/project_revision_store/unix.rs` own
the additive [Project Revision Store v1](PROJECT-REVISION-STORE-V1.md). The
authority-neutral layer independently binds canonical manifest/source facts,
Workspace and Project revisions, and the Project graph digest into one closed
content-addressed entry. The Unix authority layer opens one host-injected
absolute root component-by-component, requires current-euid ownership and
exact `0700` mode, and treats the advisory lock only as cooperating-caller
serialization under an explicit host guarantee excluding uncooperative
same-principal mutation. It performs all reads and effects relative to held
descriptors, retains every created parent authority, publishes a completely
replayed create-new stage with a same-root no-replace rename, and settles held
directories before and after the pivot. Root admission authenticates and
caches unrelated content-addressed metadata and structural/identity facts once
per invocation; later checks revalidate names and top identities without
rereading metadata. Selecting an entry or
publishing a new one additionally owns all bytes and rebuilds meaning through
the ordinary Project Phase-A/HIR path; stored bytes never bypass verification.
For read availability, one exact inert stage-shaped top identity may be cached
and rechecked without being opened or traversed; persistence still rejects all
residue. A pure locator exposes the deterministic subject digest so callers can
resolve post-pivot ambiguity only through ordinary full load replay. Neither
surface adopts, deletes, repairs, or authorizes the stage. Darwin callers also
own the explicit host precondition excluding ancestor and ACL-granted mutation
authority that owner/mode checks cannot prove.
The separately selected [Windows-entry-v1 route](PROJECT-REVISION-STORE-WINDOWS-V1.md)
uses additive APIs and a distinct schema/domain; ordinary v1 stays Unix-only
with unchanged bytes. Its Windows orchestration and unpublished
`semaprax-project-revision-store-windows-sys` quarantine accept only drive-absolute fixed local NTFS,
opens every component relative to retained handles, authenticates exact token
SID/protected-DACL/identity/link/stream/short-name facts, serializes by a
validated root-identity mutex, and performs one no-replace non-POSIX
handle-relative rename. Unsafe Windows calls remain quarantined behind opaque
safe handles and facts; raw handles and unsafe FFI do not enter the compiler crate. Other
hosts fail before an entry effect. No store handle, receipt, daemon integration, build authority,
cleanup, recovery, eviction, or garbage collection is exposed.

`src/project_transport/` and `src/bin/semapraxd.rs` retain one authenticated
Project revision for bounded requests. Read-only v2 is the default. Explicit
opt-ins add one server-derived rename, the bounded workflow, or the additive
read-only Project v8 descriptor/npm carrier surface. Additive Transport v6 is
a separate opt-in read-only surface over exactly Project v8-v11. The retained
manifest profile, never a request field, selects the typed descriptor and npm
carrier schema. V5 and v6 compare each independently replayed carrier's typed
descriptor binding with the separately replayed retained descriptor before
returning either. `src/project_transport/session/owned_data.rs` owns frozen v5;
`src/project_transport/session/public_api.rs` owns v6 dispatch and complete
wrapper budgeting; `src/project/npm/carrier.rs` owns profile-specific carrier
replay and descriptor authentication. These profiles do not add general patch,
filesystem, process, publication, network, persistence, or recovery authority.
The generated v6 codecs remain pure request/response codecs. Their conformance
harness executes Python and provisioned Node/TypeScript adapters as closed-
environment direct children and compiles the exact generated Rust codec into
the owning Rust harness. This is local codec evidence, not a general process,
tool-provenance, registry, or hosted-client authority claim.

The opt-in selected-law v7 stdio profile lives in
`src/project_transport/selected_law.rs`. It uses the existing bounded framing
and JSON-RPC codec, but reloads host-selected law policy and the current Project
revision for each request. Its startup config pins the installed proof tool;
request fields cannot select a root, executable, or host profile. The shared
`src/assurance_manifest/law_set/installed_workflow.rs` evaluator owns exact
strict-report replay, candidate binding, bounded views, and concrete model
checks for both this profile and the CLI. Neither surface owns source edits or
publication. `src/project_transport/selected_law_mcp.rs` is an opt-in MCP
stdio wrapper around that same selected-law dispatch. Its two fixed tools
preserve complete v7 result/error text and add no root, process, source-edit,
or publication grant. The direct v7 JSON-RPC mode remains available.

## Reports and projections

Read-only commands live in focused modules such as
`src/abi_report.rs`, `src/c_header.rs`, `src/cxx_shim.rs` and its bounded
`src/cxx_shim/package.rs` replay/package child,
`src/capability_manifest.rs`, `src/freestanding_object.rs`, `src/openapi.rs`,
`src/package_report.rs`, `src/plugin_manifest.rs`, `src/region_report.rs`,
`src/simd_report.rs`, and `src/ui_schema.rs`.

`src/webapp/model/routes.rs` checks [declared HTTP paths](WEBAPP-ROUTES-V1.md)
and resolves their handler IDs against classified views and actions after
default policies bind. The generated schema, graph, API inventory and Rust
client consume that model. The server owns caller and row authorization.
For [verified routes](WEBAPP-VERIFIED-ROUTES-V1.md), an explicit operator
preload supplies a projection-bound identity host. The reference host in
`scripts/web_identity/host.mjs` checks signed inputs against trusted public
keys, a generation and a clock. The server checks the local account and
repeats authorization after reading the body, before an action runs.
For [projected reads](WEBAPP-ROUTES-V1.md#keep-stored-fields-on-the-server),
`webapp/publication.rs` retains the executable model in a server-only module
and builds a client inventory from the declared result fields and action
inputs. The translator tracks helper dependencies separately. The server
checks the deployment digest before storage access and applies the read
policy before projecting a row for filtering, rendering or transmission.

`src/webapp/runtime/server.mjs` publishes one atomic `state.json` snapshot
containing DB rows, authentication state and audit entries; the legacy files
are recoverable mirrors. A canonical data-directory `.writer-lock` admits one
writer and leaves crash recovery under explicit operator control. The self-test
parent creates a private Node IPC channel for graceful child shutdown, including
on Windows; forced termination still retains the writer claim.

The opt-in [shared SQLite store](WEBAPP-PROJECTION-V3.md#share-a-local-sqlite-database)
uses `state.mjs` to hold one projection-bound generation in a private local
database. `server.mjs` rechecks the generation after asynchronous work and
publishes rows, audit, credentials, sessions and spent tickets together.
`security.mjs` derives separate CSRF and ticket keys from the shared secret.
Only the operator can select and initialize the store. A [shared upgrade](WEBAPP-PROJECTION-V3.md#upgrade-a-shared-database)
binds the reviewed candidate to the original generation, secret and
projection. The store rechecks the live row under a SQLite writer lock
and replaces the projection, state, secret and sign-in counters together.
Older handles lose access even if the original projection returns.

For [offline Web migrations](WEBAPP-PROJECTION-V3.md#migrate-to-a-fresh-directory),
`server.mjs` binds a session-free backup to the old account identity.
`state.mjs` reconstructs historical storage descriptors and runs the new
site's migration functions and constraints on private tables. Only the
apply command can publish this candidate. It rechecks both digests before
claiming a fresh output directory.

`src/doc.rs` projects checked declarations and comments—identity, signature,
ownership, effects, contracts, members, descriptions—to Markdown or one-line
`semaprax.doc.v1`, both with `graph::revision`. It reuses formatter writers, so
signatures match canonical formatting. `src/cli/doc.rs` verifies before its
closed `doc <file|project> [--module <source-path>] [--json]` render.
`src/doc/project.rs` derives Project documentation from the retained admitted
source and graph, binds each module revision, and exposes complete relationship
inventories. The CLI rechecks held Project inputs before delivering output. The harness ensures each documented graph
identity is a `semaprax graph` node at that revision. See
[Documentation Projection v1](DOC-PROJECTION-V1.md).

`src/query.rs` filters the documentation model by kind, name, ID prefix, and
effect. Single modules join `call_index.rs`; Projects join retained source facts
and graph calls from the same revision. Results include path/module/source and
cross-file callers without treating a library as standalone. `src/cli/query.rs`
owns selection/grammar; `src/cli/package.rs`
rewrites `package report|lock|resolve` to the long-form routes and re-enters
the dispatcher. See [Unified CLI v1](UNIFIED-CLI-V1.md).

`src/agent_transcript.rs` is the scripted Agent Runtime v1 host behind
`agent run` and `agent replay`: it parses a closed transcript of provider
responses and tool results, implements `AgentHost` by consuming them in order
with a zero clock and the transcript's policy epoch, runs the task through the
profile derived from the compiled AgentDefinition, and compares recomputed
evidence byte for byte on replay. It owns no transport, process, filesystem,
network, or credential authority, and it neither persists nor resumes a run.
See [Unified CLI v1](UNIFIED-CLI-V1.md).

For the [browser agent](../examples/browser-agent/README.md),
`src/cli/agent.rs` derives a client contract from a retained Project.
The owned-data npm package supplies checked Wasm decisions. The trusted
host in `platform-tests/browser-agent-v1/host.mjs` owns grants, fetch,
stream settlement, Proposal decoding and tool dispatch.
`src/agent_proposal/runtime_v1.rs` owns the authority-free generated bridge
from one exact compiler-derived Proposal Schema v1 shape to the frozen Runtime
v1 final-action grammar. `compile_agent_proposal_runtime_v1_compatibility`
cross-binds an already compiled Proposal schema and AgentDefinition;
`AgentProposalRuntimeV1Compatibility::decode_and_render` delegates untrusted
Proposal admission to the existing decoder before producing bounded canonical
`AgentRuntimeV1ActionBytes`. The exact canonical Proposal document becomes the
final message without case or field translation. The bridge neither parses a
competing proposal grammar nor selects a Runtime tool or invokes a host.
Runtime Profile, Task, Action, Trace, and Evidence v1 remain byte-frozen. See
[Agent Proposal to Runtime v1
Compatibility v1](AGENT-PROPOSAL-RUNTIME-V1-COMPATIBILITY-V1.md).

The public `context` dispatcher resolves a Project directory or manifest before
standalone source verification. Project inputs authenticate and retain one
`ProjectRevision`, then render `semaprax.project-semantic-context.v1` through
that revision's typed cross-file analysis index and the calls inside one file
(`src/workspace_analysis/local_calls.rs`). The CLI projects those
authenticated facts into positional `semaprax.project-agent-context.v1` rows,
binding the complete underlying artifact digest while applying the caller's
byte bound only to transferred compact bytes. The explicit Project
`--indexed` projection uses the same revision and replaces repeated edge
endpoints by positions in that response’s node array. The [v2 wire
format](AGENT-CONTEXT-V2.md#indexed-project-edges) preserves unmatched
identity and path pairs inline. File inputs retain the existing
Agent Context v1/v2 route and bytes. Direction, depth, and node bounds map
exactly; Project context rejects file-only facet filters.

`src/cli/resolve/review.rs` compares the replayed baseline with the
candidate [project resolution](PROJECT-DEPENDENCY-RESOLUTION-V1.md).
Both caches are explicit inputs. Review neither updates the stored
resolution nor fetches a missing provider.

`src/cli/add.rs` extends a table manifest through
`ProjectManifest::with_dependency`, which inserts the row, renders the
canonical table layout, and re-parses before the one write. `src/cli/fetch.rs`
replays each named Subject-v3 envelope through `package_lock_v3` and files it
into the resolver's content-addressed cache by its own digest; it decides every
address before writing any, and `resolve` remains the cache's only reader. See
[Unified CLI v1](UNIFIED-CLI-V1.md).

`package_cache_host` owns the additive `fetch --lock` host boundary;
`src/cli/fetch/locked.rs` is its byte-compatible CLI adapter:
held nofollow ancestor/input handles, cooperative authority before exact lock
replay, fd-relative directory creation, all-subject staging, no-replace
publication and receipt rechecks. It never rolls back by pathname; retained
stages require explicit reconciliation and a failed publication may leave an
authenticated prefix. Unsupported hosts fail before effects. Same-principal
uncooperative mutation remains excluded by the host, not defeated by an
advisory lock. The versioned CLI contract owns the exact supported scope.
The original hostile transaction regressions live in `package_cache_host/tests`.
The same held writer serves the explicit signed-store resolver-cache bridge;
source generation authority is rechecked during staging/publication, with no
multi-store atomicity or persistent trust inherited by copied subjects.

`src/cli/verify.rs` is the schema-selected front over the independent
verifiers: it reads a capsule's top-level `schema` once, selects the verifier
admitted for that schema and operand count from a closed table, and hands the
unchanged paths to it; the receipt is the verifier's bytes and the front adds
no verification or authority. `src/cli/agent.rs` owns the `agent` verb and
admits only `inspect`, which prints `agent_definition`'s AgentGraph v1 or
profile projection. See [Unified CLI v1](UNIFIED-CLI-V1.md).

`src/package_lock.rs` is an authority-free additive offline graph layer above
the Interface Package Report. It accepts only explicit already-owned subject
envelopes, independently replays each exact report, rejects coordinate and
graph confusion, derives deterministic dependency-first order, exact target
intersection, and transitive declared-capability closure, then emits an
independently replayable lock to memory/stdout. `src/cli/package_lock.rs`
retains each explicitly
named input handle, rejects duplicate held file identities, and reads it once;
neither layer discovers paths, resolves or fetches versions, runs scripts,
compiles targets, publishes files, or treats optional license/provenance claims
as signed or trusted facts. See [Offline Package Lock v1](OFFLINE-PACKAGE-LOCK-V1.md).

`src/package_report_v2.rs` and `src/package_report_v2/` define the additive
self-contained Semantic Package Report v2. Its verifier rebuilds the exact
report from embedded canonical source through the ordinary verifier and
validated HIR. Stable-ID type/ownership/effect/contract facts, reachable
nominal closure, and closed ternary target proofs are read-only evidence; the
surface performs no compatibility decision and grants no package authority.
See [Semantic Package Report v2](PACKAGE-REPORT-V2.md).

Additive `package_lock_v2` binds exact source-replayed V2 reports into a
bounded offline graph. `package_compatibility` emits stable-ID-only comparison
evidence; unknown closure or lock-context drift is indeterminate. See
[Lock v2](OFFLINE-SEMANTIC-PACKAGE-LOCK-V2.md) and
[Compatibility Evidence v1](OFFLINE-PACKAGE-COMPATIBILITY-EVIDENCE-V1.md).

Additive `package_resolver` is an authority-free deterministic selector over a
finite caller-owned catalog of those exact source-replayed V2 subjects. It
normalizes strict semantic versions and the three frozen range forms, applies
target and declared-capability admission, explores one transactionally bounded
DFS trace, and emits exact replay evidence containing one unchanged Lock-v2
result. The focused public evidence is implemented. This layer performs
no discovery, registry or network access, fetch, build-script or target
execution, cache, publication, signature/provenance authentication, or runtime
capability enforcement. See
[Offline Deterministic Package Resolver v1](OFFLINE-PACKAGE-RESOLVER-V1.md).

Additive `package_resolution_snapshot` packages exact caller-owned Resolver-v1
input, unchanged resolution evidence, and the returned unchanged Lock-v2 into
three independently replayable byte strings. Raw Subject-v2 envelopes remain
embedded byte-for-byte and are never JSON-re-rendered. The pure layer has no
filesystem authority. The lower `semaprax-offline-wasm-package` crate exposes
only one fixed three-file create-new publication facade through its existing
held/no-replace authority state machine; an internal sealed inventory preserves
the build-v1/v2 names, order, bytes, and failure selection. Evidence is release-tested and the surface is unpromoted. See [Offline Published Semantic Lock
Snapshot v1](OFFLINE-PUBLISHED-SEMANTIC-LOCK-SNAPSHOT-V1.md).

Additive `package_lock_v3` authenticates package dependency ranges in new
Subject-v3 envelopes and binds each range to the selected coordinate in a new
dependency-first Lock-v3 graph. `package_resolver_v2` intersects those root
and transitive ranges during deterministic bounded search and exactly replays
Lock v3. These modules are release-tested. They do not widen the
v1/v2 subjects, locks, resolver, CLI, capsule, build, compatibility, or
publication surfaces and gain no registry, network, acquisition, cache, build,
execution, or publication authority. See [Lock v3](OFFLINE-SEMANTIC-PACKAGE-LOCK-V3.md)
and [Resolver v2](OFFLINE-PACKAGE-RESOLVER-V2.md).

For [locked library publication](PACKAGE-PUBLISH-V1.md#publish-a-locked-library),
`cli/package/producer` reads lock-bound sources. `project/program_link/producer`
checks the exported entry and links its imports. `package_lock_v3/producer`
reconstructs the report for replay and binds exact inputs. Its `closure`
module rebuilds nested producers in dependency order against one set of
shared objects. Only the local
publisher checks credentials, runs the author tests and commits store records.

`package_registry::leaf_manifest_v1` owns dependency-free Build-v1 producer
admission and exact Subject-v3/Subject-v2 source/report association, separately
from byte-only inspection. `package_registry::registry_v3` composes admitted
leaves with existing linked-build roots, retains independently verified
source/dependency facts, and checks complete Lock-v3 selections against that
exact compiled closure. Its sealed snapshots cannot be constructed from decoded
inspection data. Both modules are pure and preserve registry-v1/v2 and the
existing build/capsule profiles. Managed-host v3 integration remains separate.
See [Leaf Manifest v1](PACKAGE-LEAF-ARTIFACT-MANIFEST-V1.md) and
[Registry Snapshot v3](PACKAGE-REGISTRY-SNAPSHOT-V3.md).

`package_registry::trust` adds a pure TUF-style local trust boundary above
registry-v2 independently admitted entries. It verifies disjoint Ed25519
root/timestamp/snapshot/publisher thresholds, namespace and exact manifest
bindings, root rotation and caller-supplied checkpoint/time consistency.
Its verifier returns only a non-authoritative candidate. The separate
`package_registry::trust::host` owns an explicit owner-private held directory
and cooperative lock, independently pinned bootstrap root, immutable
root/checkpoint/selected-artifact generations, one `ACTIVE` pivot, and exact
revalidation after ambiguous effects. A host receipt is evidence, not a
fetch/read capability. This managed store is separate from the existing flat
offline `fetch --lock` cache; neither route gains online registry authority,
and no physical power-loss or hostile same-principal storage guarantee follows.
[Registry Trust v1](PACKAGE-REGISTRY-TRUST-V1.md) owns these boundaries.

`package_registry::trust::registry_v3` separately owns signed metadata-v2 proof
over a borrowed producer-backed Registry-v3, exact leaf/linked manifest targets,
Lock-v3 compiled-closure checks, and a one-way Checkpoint-v2 protocol floor.
It shares root/threshold authentication but returns only a non-authoritative
candidate; the v1 managed host and CLI do not consume it. See
[Registry Trust v2](PACKAGE-REGISTRY-TRUST-V2.md).

`package_registry::trust::host::registry_v3` owns additive generation-v2 durable
commit/recovery and explicit one-way v1 migration, plus an additive
generation-v3 mirror timestamp anchor for the local mirror-refresh route. It
requires complete Lock-v3 selection and one exact core Wasm artifact per
selected root/leaf coordinate. Its `generation` child owns canonical wire and
lineage; `store` owns held CAS, commit and exact recovery. The existing Unix
effect primitive is shared through a predecessor-decoding callback; ordinary
v1 bytes/routes and historical v2 reads remain unchanged. Receipts grant no
fetch/read/execution capability. See
[Registry Host v2](PACKAGE-REGISTRY-HOST-V2.md).

Its `read` child owns explicit offline artifact consumption through the live
held store: exact generation/Lock-v3 pin, independently sealed Registry-v3,
current signed-metadata freshness and manifest-bound bytes, with a final ACTIVE
recheck before returning immutable payload/evidence. No receipt becomes a
serializable bearer token or arbitrary filesystem/execution authority.

Its `cache` child bridges complete signed-store reads to that shared cache
writer. Every locked core artifact is freshly checked before the first cache
write; only exact Subject-v3 bytes are copied. The real Resolver-v2 consumes
that flat cache to reproduce the selected Lock-v3, while artifacts stay in the
managed store. See [Registry Cache Bridge v1](PACKAGE-REGISTRY-CACHE-BRIDGE-V1.md).

`package_registry::mirror_transport` is a distinct native host acquisition
boundary. A host supplies one HTTPS origin, timeout and exact immutable
metadata/artifact paths with raw SHA-256 bindings; the module disables ambient
proxies, credentials, redirects and retries, bounds every response, and returns
only matching bytes. Those bytes remain untrusted until separately passed to
the Registry-v3 signed proof and held-host update APIs; mirror acquisition has
no root/store/cache/resolver/execution authority and establishes no hosted
availability. See [Package registry mirror transport v1](PACKAGE-REGISTRY-MIRROR-TRANSPORT-V1.md).

The [source catalog](PACKAGE-SOURCE-CATALOG-V1.md) is a separate CLI
consumer of byte transport. `src/cli/package/source_transport.rs` acquires
an operator-pinned source index and named source envelopes. The catalog
module authenticates each envelope through Subject v3 or v4. The install
module replays Resolver v2 per target, checks the staged Project and
verifies the ordinary project lock. Only the private staging module can
publish that tree. These files supply no signed artifact or registry
checkpoint and never enter the held trust store.

`src/cli/package/command.rs` owns [package commands](PACKAGE-COMMANDS-V1.md).
It replays a cataloged declaration against the verified source, requires an
equal operator grant, builds through the ordinary single-file native route and
publishes one directory through the same staging module. Library installation
never calls it.

`trust::advisory` owns signed [package advisories](PACKAGE-ADVISORIES-V1.md)
and their rollback checkpoint. It reuses the trust-root signature checks and
never admits registry content. `src/cli/package/advisory.rs` applies it to the
current project lock, and as an optional gate before the staging module
publishes an installation or update.

`src/package_interface.rs` owns [package exports](PACKAGE-EXPORTS-V1.md). The
parser validates a provider's own declaration, and both Project linkers ask
this module before they resolve an import from another package.

`trust::registry_v3::verify_mirror_update` separately binds one exact acquired
metadata-path set back into the existing signed Registry-v3 proof. It retains
independent root/bridge-checkpoint/time and producer-sealed registry requirements,
replays signed timestamp/snapshot/publisher-manifest associations, and applies
a seven-day maximum interval after a checkpointed timestamp before accepting
another offline mirror update. It returns the existing non-authoritative
candidate only; durable Host v2 commit remains required. See [Package registry
mirror trust v1](PACKAGE-REGISTRY-MIRROR-TRUST-V1.md).

`trust::host::registry_v3::acquire_commit_and_read` is a native local
composition layer that borrows the preceding mirror authority, sealed registry,
fixed times and existing held store. It derives the root and bridge checkpoint
from the live held generation—not caller state—then proves acquired metadata
and lock/manifest-bound artifacts before the Host-v3 mirror commit and one live
generation/Lock-v3 artifact read. The immutable pivot carries an authenticated
timestamp version/digest/first-observation anchor; replay preserves it and only
a newer signed timestamp moves it. A v2 generation without that anchor may
start this route only at the original bootstrap generation. A post-commit read
failure carries receipt and next bridge evidence distinctly. The result
confers no resolver cache, root, filesystem, execution or hosted-availability
authority. See
[Package registry mirror flow v1](PACKAGE-REGISTRY-MIRROR-FLOW-V1.md).

Additive `package_source_capsule` consumes exact Resolver-v1 replay and two
through four caller-owned canonical implementation sources. The ordinary
semantic-workspace graph derives function imports over synthetic logical paths,
exact-compares that direct module graph with the selected Subject-v2 graph,
and exact-compares normalized scalar interface vectors with selected Report-v2
facts before using a package-only variant of the existing authority-free scalar
HIR linker. It retains every explicit root export and its transitive callees,
uses the byte-lowest root-owned `fn() -> i64` only as the HIR anchor, and leaves
the Project linker's authored-`main` rule unchanged. Report source is interface
evidence only; capsule source is the sole executable code. The explicit
selected root and only its sorted explicit export IDs are bound in the capsule,
while a crate-private replay seam retains linked HIR for the separate
linked-build consumer. The implemented surface has hosted-green release evidence and adds no build or
publication authority. See [Offline Multi-Package Source Capsule
v1](OFFLINE-MULTI-PACKAGE-SOURCE-CAPSULE-V1.md).

`package_semantic_graph` consumes that same complete capsule replay to retain
coordinate-qualified package, source, interface, import and cross-package call
facts. Its immutable consumer index is independent of a Project image. A v5
host may attach the verified graph before requests and expose read-only package
queries through the selected discovery and parallel-read paths; equal stable
IDs do not establish any Project/package relationship. No source, acquisition,
build or publication authority crosses this boundary. See
[Package Semantic Graph](PACKAGE-SEMANTIC-GRAPH-V1.md).

Additive `package_build` consumes that exact resolver evidence only through an
independent replay route. The v1 profile deliberately admits one selected,
dependency-free Subject v2 whose embedded canonical source is rebuilt through
Report v2 and the ordinary verifier/HIR path. It then reuses the unchanged
Public Scalar Export Profile v1 to emit one structurally validated Core-Wasm
module, a canonical manifest, and independently replayable evidence. The
module's seven fixed `env` function imports are recorded as runtime semantic
dependencies; they are not SEMAPRAX capability declarations. Submitted
manifest/evidence facts never become reconstruction inputs. The pure compiler
layer has no filesystem, process, registry, network, publication, runtime, or
sandbox authority. See [Offline Effect-Free Scalar Core-Wasm Package Build
v1](OFFLINE-PURE-WASM-PACKAGE-BUILD-V1.md).

Additive `package_build_v2` consumes only the capsule's independently replayed
private receipt and retained linked HIR. It emits a distinct canonical v2
manifest/evidence pair around the unchanged effect-free scalar Core-Wasm
emitter, binds the complete selected package closure plus capsule, source-set,
link, and root-export facts, and revalidates the exact seven-import/export
inventory. Its two-package, cross-pair, mutation, bound, fixed-point, and
publisher evidence is implemented. It adds no source reconstruction,
external tool, registry, runtime, or publication authority. See [Offline
Linked Scalar Core-Wasm Package Build v2](OFFLINE-LINKED-SCALAR-WASM-PACKAGE-BUILD-V2.md).

The separate `semaprax-offline-wasm-package` crate is the only publication
boundary for both build profiles. Its safe facade replays the complete caller-owned
build before acquiring a held destination, stages exactly three create-new
files, exact-compares held staged bytes before settle, and performs one
no-replace directory publication. File handles are settled before that rename;
post-publication authentication reopens the fixed inventory through the renamed
held directory and compares it with the retained identity-and-digest proof.
Previsibility cleanup is limited to the
authenticated stage inventory; publication uncertainty is fail-stop. This is
create-new local publication, not acquisition, a registry/cache, provenance,
runtime enforcement, or a hermetic operating-system build sandbox. Its
implemented regression evidence is hosted green and the crate is unpromoted. Every platform has the
explicit host precondition excluding every uncooperative mutation of the
destination path, parent, ancestors, or stage for the invocation. Unix/macOS
additionally requires and checks a current-euid-owned exact-mode-0700 parent;
the precondition includes Darwin ACL-granted authority because POSIX directory
creation cannot atomically return the created directory handle.

These modules must:

- consume verified representations;
- use closed admission and exclusion vocabularies;
- emit deterministic bounded output;
- independently replay digest-authenticated envelopes where specified;
- make target execution and unsupported surfaces explicit non-claims.

A report can deepen a completion row from Missing to Partial. It cannot prove
the runtime or ecosystem feature it describes.

## Private host and proof boundaries

The CLI formatter parses all selected inputs before projecting changes.
`cli/fmt/preview.rs` owns the read-only formatter envelopes and compares
the serialized single-range and paired-line candidates for `--edits`.
The Project `--batch` route keeps the exact manifest from source selection
and binds both complete inventories with length framing in the same module.
It publishes no changes. The independent Python reader consumes supplied
bytes in manifest order without opening source paths.
`cli/fmt/staged_write.rs` owns the shared single-file replacement boundary
for write mode and selected package commands. [Canonical Comments
v1](CANONICAL-COMMENTS-V1.md#staging-boundaries) records filesystem limits.
`diagnostic::terminal_field` escapes one human-readable field without
changing the JSON writer.

The [Rattle comparison](RATTLE-OPT-V1.md) adds opt-in proof and diagnostic
paths. `assurance_manifest::law_set::workflow` owns the host-held strict
snapshots and complete verdict delivery. Its sibling
`installed_workflow::held` binds restart to a fresh selected check and
separately retains checked model values only under host consent. The
[experiment protocol](LAW-SET-V1.md#experimental-verdicts-restart-and-witness-pages)
describes the local example. `diagnostic::positions` borrows one document
and indexes UTF-16 coordinates for read-only consumers. Callers must retain
the revision alongside each diagnostic when it is produced.
`assurance_manifest::modular_law` owns the guarded translation,
transcript replay and opaque caller cache keys. The comparison adapters
under `benchmarks/cross-language-v1` and the proof experiments under
`proofs/` have no authority over publication, source, policy or approval.
The scalar differential harness evaluates generated expectations before
comparing the independent interpreter and backend observations.

These areas are deliberately outside the public compiler contract:

- `crates/semaprax-native-loader`: unsafe dynamic-loader boundary;
- `crates/semaprax-native-host`: connected callable and settlement host.
  For [concurrent serving](REFERENCE-SERVICE-HOST-V1.md#concurrent-serving-and-shutdown),
  `src/network_provider/tcp/pending.rs` transfers one peer and its TLS policy.
  The host's `reference_service/serve/pool.rs` owns admission, socket
  cancellation and worker lifetimes. `reference_service/mapping/bounded.rs`
  keeps the store on one thread and delegates one authorized delivery at
  a time. Only the owner commits the settlement.
  Its opt-in [reference service SQLite adapter](REFERENCE-SERVICE-HOST-V1.md#sqlite-state)
  isolates system SQLite calls in `src/reference_service/sqlite_store/connection.rs`.
  The adjacent `driver.rs` checks the held private directory, database and
  sidecars and applies migrations under explicit authority. The operator
  controls ancestor access, ACLs and same-user replacement throughout use.
- `src/host_ownership/session_endpoint.rs`: private bounded fresh-cell
  acquisition certificates using the existing owner slots and generations;
  actual backing stays in the registry through rollback or retirement. Its
  bounded map contributes to the actual registry footprint.
- `crates/semaprax-native-host/src/session_endpoint.rs`: a new lexical include
  within private `desktop_api`, retaining actual host ledger and module
  credential custody around fresh acquisition and local retirement. These
  foundations supply no source endpoint attachment, interpreter/Wasm endpoint
  admission or imported-finalizer support; owning runtime verification is pending;
- `crates/semaprax-native-rust-interop-*`: unpublished deterministic Rust SDK
  builder and platform-specific publication authority;
- `crates/semaprax-native-rust-interop-builder/src/public_sdk/demanded.rs`:
  inert RI-07 concrete type/const demand plans, generated Rust specializations
  over the checked scalar C bridge, and captured trait-error mapping to exact
  Semaprax call spans. Index/package identity is replayed here; tool execution
  and package publication remain with the later authority-owning caller.
  `public_sdk/serde_projection.rs` and its `serde_wire.rs` child own nominal
  local Serde mirrors, fallible field-wise wire admission, and explicit payload
  copy accounting; they never equate Rust and Semaprax record layouts;
- `crates/semaprax-native-rust-interop-builder/src/public_sdk/regex_project_package.rs`
  authenticates the exact indexed Regex Project, registry checksum, compiler,
  target and pinned Cargo lock before returning inert package bytes.
  `regex_project_native.rs` lowers its checked scalar export body through the
  canonical cleanup CFG to C, with ordinary String storage and Result-owned
  Regex finalizers. Native String loans suppress value cloning in both planner
  and independent replay. The existing Rust Result-owner carrier creates the
  actual Regex and scoped references; caller-held tools execute the artifacts.
  This route grants no publication authority;
- `crates/semaprax-native-rust-interop-builder/src/public_sdk/indexed_url_project.rs`,
  `url_project_package.rs` and `url_project_native.rs` own the separate inert
  exact Url registry Project route. The checked scalar body lowers through
  canonical cleanup CFG; `url_project_carrier.rs.txt` owns receiver-bound view
  leases and validates context, owner generation, pointer and length. Its
  `url_project_exclusive.rs.txt` companion owns a safe Rust HRTB callback lease:
  the Url moves outside the table while its slot is exclusively reserved, then
  is restored on success or panic without holding a table borrow across user
  code. This is distinct from selected source `&mut` admission. The route does
  not supply CLI execution or publication authority. Source signature admission
  lives in `src/native_rust_binding/url_view.rs`, independent HIR admission in
  `src/hir/validation/native_borrow.rs` and `workspace_link/native_owner/url_view.rs`,
  and returned-view loan ancestry in `src/loan_plan/native_view.rs`. The ordinary
  scalar workspace linker rebuilds byte provenance from every retained body,
  including nongeneric functions. `src/rust_api_index/closed_owner.rs`
  owns closed Regex/Url selection without widening general index support.
  The public compiler package owns the shared replay implementation under
  `src/rust_api_index/`; the private index crate reexports that same source for
  builder consumers, so the public package has no private crate dependency;
- `crates/semaprax-native-rust-interop-builder/src/public_sdk/callback.rs` and
  `registered_callback.rs`: inert RI-08 checked scalar-snapshot closure and
  explicit next-state projections, plus authored registry-export admission.
  Generated Rust owns private callback environments and independent registry
  leases; two scalar C bridge instances share depth and receiver guards. An
  uncertain foreign teardown quarantines the lease. These renderers grant no
  execution/publication authority and do not admit mutable or owned source
  captures. The sibling `result_callback.rs` authenticates checked pure named
  Result bodies, projects terminal constructors into private scalar result
  staging, and publishes the tag/payload only after boundary/postcondition
  success. `callback_runtime.rs` shares lifecycle guards while keeping authored
  signed domain errors distinct from native status failures. `indexed_callback.rs`
  replays exact selected package/index identities and derives the local safe
  Result trait impl from a bounded mutable method and associated Error; actual
  rustc compilation remains mandatory for safety/coherence obligations absent
  from partial metadata;
- `src/hir/closure/once.rs` authenticates the closed source-owned affine
  capture and its constructor/invoke identities. Ordinary CleanupPlan owns
  staging, commit and finalization; `src/codegen/native_emit/once.rs` and the
  Wasm aggregate lane execute the retained carrier. `public_sdk/affine_callback.rs`
  renders an inert Rust unique owner around the actual source-created native
  environment. Its v2 `FnOnceI64` scalar snapshot may read a mutable binding at
  construction, but it admits no state-retaining mutable environment, borrowed
  capture or registry authority;
- `src/source_verify/borrowed_closure.rs` and `src/hir/closure/borrowed.rs`
  authenticate the synchronous parameter-rooted borrowed-text capture and its
  nonescaping local uses. Native closure cells retain the existing pointer and
  length; interpreter and Wasm retain their established borrowed descriptors.
  `public_sdk/borrowed_callback.rs` binds a scoped generated Rust callback to
  the checked source entry that creates and invokes the actual source closure.
- `src/hir/closure/mutable.rs` authenticates the noncopyable scalar state and
  direct transition profile. `src/interpreter/mutable_closure.rs`,
  `src/codegen/native_emit/mutable.rs` and the Wasm aggregate invocation lane
  own guarded success-only state commit. `public_sdk/mutable_callback.rs`
  renders a same-thread unique Rust owner and FnMut adapter for the actual
  source-created native receiver; each call owns a fresh checked status context;
- [`crates/semaprax-inline`](../crates/semaprax-inline/README.md) is a standalone
  Cargo build dependency. It parses one declaration from the selected Rust
  file and binds its tokens to a generated module in private Cargo scratch.
  Rust module visibility belongs to the matcher and wrapper. Publishing a
  module leaves the SEMAPRAX declarations, grants and SDK selection intact.
  The explicit single-source builder checks scalar blocks and their import
  signatures. Rust checks the actual callback paths or closures. An `owned;`
  block selects the standalone v8 package or v10 for UTF-8 results in
  `owned_cli.rs`. Its short functions call the generated safe methods. Descriptor replay and
  publication live in `semaprax-native-rust-owned-data-package`, which also
  renders the read-only preview signatures. Standalone source digests do
  not authenticate a Project. The application, tools and output directory
  share the Rust host's trust boundary.
- `crates/semaprax-native-rust-interop-builder/src/public_sdk/indexed.rs`:
  narrow public RI-04 admission for one checked scalar Rust import. It replays
  the selected RI-03 index and exact caller-supplied package source bytes
  before invoking private Phase A+B. The older builder returns caller-held
  adapter source. The separate single-file SDK builder retains selected source
  bytes and a selected stable rustc header through held Phase B compilation,
  then publishes the typed adapter and exact source in the manifest-bound SDK
  package. Its short `rust selected fn` source form is parsed and formatted by
  the compiler, but ordinary checking refuses it until this builder binds an
  exact selected index signature. The bound HIR and Graph v53 retain that
  index digest separately from the persistent import ID. The scalar `&self`
  method profile maps an `i64` carrier to a temporary Rust receiver through
  compiler-checked `From<i64>`, with HIR and Graph v54 retaining receiver mode;
  it does not transport an owned Rust object through the C ABI. The compiler-owned
  `src/native_rust_binding.rs` keeps the source/identity-bound plan and stable
  physical symbol separate from the persistent import ID;
- `src/cleanup_plan/owner_admission.rs` classifies checked native owner calls;
  `build/finish_call.rs` inserts the ordinary precommit failure exit, and
  independent replay authenticates its v14 status/commit order. The generated
  `owner_sdk_admission.rs` C bridge caches immutable validation results and
  follows that exact exit on refusal.
- `src/cleanup_plan/native_rust.rs` selects ownership-bearing native imports
  for canonical argument epochs and atomic call settlement; scalar native
  imports retain their existing plan projection. Ordinary independent inventory
  comparison lives in `replay/ordinary_inventory.rs`: a paid sorted borrowed
  ordinal directory preserves last duplicate storage selection, while entry and
  supplemental comparisons select mismatches only after the complete original
  fallible collection frontier. Its `owned.rs` retains the full old receiver;
  `storage.rs` and `substitute.rs` acquire direct actual backing. Paid direct
  shape reconstruction lives in `replay/nested_shape/paid.rs`, retaining the
  complete original shape derivation. `replay/supplemental/receiving.rs` owns one
  paid fixed 1028-frame cursor reused between source expressions; parameter
  providers retain their original semantics and explicitly unpaid residual
  storage. `replay/paid_type_facts.rs` binds the actual ordinary nested-shape
  and Result/Option fact probes to their existing invocation payer.
  `hir/declaration_index/flags/paid/{compute,key,substitute,storage,builtin,admission}.rs`
  owns the corresponding paid classifier, exact key and inline semantic
  substitution receivers; the complete original classifier/key/substitution
  bodies remain independent. `bounded_output/classifier_string.rs` owns physical
  string growth while preserving original logical floor/partial-output rules.
  `paid_type_facts/droppability.rs` retains the complete ordinary cleanup walk
  with a paid fact callback as an independent test oracle. Its
  `droppability/{paid,key,text}.rs` children acquire borrowed-root/owned-child
  pending and visited backing, complete substitution and raw semantic/final
  replay diagnostic strings through that same invocation payer. The paid root
  classifier runs once before outer carriers: terminal and leaf decisions retain
  exact cache/diagnostic precedence, while nominal traversal carries its first
  paid facts into the complete original walk. `droppability/saved_paid.rs`
  preserves the entire prior paid receiver independently for tests; the original
  ordinary callback and cleanup receiver remain intact. The separate
  key retains raw outer formatting and the original capped nominal-child
  frontier; absent visited keys acquire conservative BTree node upper bounds. These internal owners grant no replay admission
  and make no all-profile funding claim. `replay/supplemental.rs`
  independently reconstructs their argument slots.
- `src/hir/workspace_link/native_owner.rs` admits only the destructor of a
  resource tied to an indexed constructor/consuming-method pair in one Rust
  type and index. Linked declaration reconstruction retains its resource/drop
  facts before ordinary cleanup-plan rebuilding and independent validation.
- `src/native_rust_binding/owner.rs` owns the closed selected-owner signature
  projection into declared source resources. `public_sdk/indexed_owner.rs` in
  the native Rust builder replays package/type identity against linked HIR. The
  lower owned-data package crate owns additive `opaque_owner.rs` packaging and
  `publication/opaque_rust.rs` held compiler authentication; existing scalar and
  owned-data package schemas remain separate.
- `crates/semaprax-native-rust-interop-builder/src/public_sdk/owner_sdk.rs`
  owns the experimental pure opaque-owner renderer. `owner_sdk_c.rs` consumes
  validated cleanup CFG vectors directly; `owner_sdk_calls.rs` closes and bounds
  acyclic checked helpers, including owned parameter entry and guarded owner
  returns, without changing canonical cleanup vectors. `owner_runtime.rs.txt` retains real
  Rust objects behind C-compatible context/generation/slot carriers. This seam
  grants no build, Project publication, or general owner-ABI authority.
  `owned_string_sdk.rs` and `owned_string_runtime.rs.txt` own the separate
  bounded String renderer, fallible table reservation, and core-compatible
  String place cloning. `src/native_rust_binding/string.rs` binds its exact
  selected String signatures; this renderer does not publish Project packages;
  `owned_container_sdk.rs`, `owned_container_runtime.rs.txt`, and
  `owner_sdk_container.rs` own the closed Option<String>/Result<String,i64>
  renderer, explicit tagged C carrier, and canonical active-case cleanup.
  Its source/HIR admission requires a matching native constructor; it grants
  no selected container binding or Project publication authority;
- `public_sdk/borrowed_input.rs` in the native Rust builder owns private
  direct-reference Regex invocation fragments. Its `borrowed_view.rs` child
  adds exact Regex/Url owner-tied view methods, callback scope, and per-owner
  invocation guards. Rust type checking protects this private seam; it grants
  no HIR loan authentication, carrier conversion or Project publication;
- `public_sdk/future_bridge.rs` and `future_runtime.template` in the native
  Rust builder own the pure, same-thread Rust Future adapter source. The caller
  supplies the executor and build authority. This seam grants no Project
  selection, Semaprax async import/export, network effect, or checkpoint route;
  the toolchain's local HTTP Project-v8 fixture separately checks response
  bytes through an authenticated synchronous Semaprax export after the Rust
  await point, without moving suspension into Semaprax source;
- `src/resumable_effects/source_local_future.rs` owns a separate ephemeral
  source-interpreter Future adapter for one checked scalar yield. It retains
  only an in-memory suspension binding and caller-owned host Future. It has
  no Project lock admission, native SDK emission, journal or effect authority;
- [Bounded Rust workflows](PROJECT-SOURCE-LOCAL-FUTURE-V1.md#chain-checked-calls-from-rust)
  in `src/resumable_effects/source_local_future/workflow.rs` retain the
  admitted revision and one suspended scalar invocation at a time. The
  caller owns the grant, executor, cancellation signal and provider.
  Rust auto traits control transfer across threads.
- `src/project/admission/source_local_future.rs` owns the opt-in Project
  Phase-A signature check for one manifest-selected Rust-only async export.
  `ProjectRevision` retains the admitted signature and the local Future
  constructor replays it against the selected linked HIR. This route has no
  Web/npm/native publication target and grants no host effect authority;
- `src/project/revision/source_local_future_sdk.rs` renders an inert Rust
  module from the admitted revision and compiler-owned source plan. Its
  one-shot registration checks those exact facts before accepting a callback;
  execution still uses the ephemeral source-interpreter Future. The host owns
  package staging, compilation, executor and network authority;
- `src/project/indexed_rust.rs` and
  `crates/semaprax-native-rust-interop-builder/src/public_sdk/indexed_project.rs`:
  explicit source-bound indexed Project admission and authenticated SDK
  publication. The shared workspace frontend binds signatures before checking;
  `src/workspace_graph/indexed_rust.rs` owns authority-free selected-import
  graph projection. Prepared index facts change cache identity, while held
  Project files and the selected native compiler retain publication authority;
- `crates/semaprax-native-rust-interop-platform/src/host_target.rs`: shared
  compile-time native target classification; scalar and owned-data package
  callers retain their narrower publication allowlist, separate from private
  Phase-A target preparation and all held-tool authority;
- `crates/semaprax-native-rust-owned-data-package`: dependency-inverted
  Project-v8 held-tool, archive, deterministic rendering, publication, and
  held-stage verification authority; it receives no source, HIR, or provider
  semantic-authentication authority;
- `src/parser/scoped_pair.rs` lowers [two scalar calls](SCOPED-PAIR-V1.md)
  to an ordered record. `src/codegen/native_emit/expression/scoped_pair.rs`
  checks resolved scalar bodies and includes `pair_scope.c` from the same
  directory. Only standalone unmetered POSIX `Legacy` units with an
  approved pair add a private scope pointer to the context. The canonical-zero
  check requires `NULL`. The wrapper binds its stack scope to the invocation
  context. Worker children never inherit the pointer. Dispatch checks the
  full context against the 16 KiB limit and requires an exact owner address
  match for reuse. The first eligible pair joins a fresh thread. Later
  eligible pairs share one lazy worker, draining each job before failure
  selection. The wrapper joins that worker and clears the pointer to `NULL`
  before publishing success or failure.
  Other eligible callers retain the per-pair join.
  The interpreter and Web use ordinary ordered construction.
- `src/native_settlement.rs`, `src/arc_zones.rs`, and `src/scoped_tasks.rs`:
  target-neutral proof models rather than wired runtime features;
- `src/agent_definition.rs`: the additive canonical AgentDefinition v1 compiler,
  deterministic AgentGraph v1 projection, and canonical Runtime v1 profile
  compatibility boundary; it has no language parser or execution authority;
- `src/agent_harness.rs`: the authority-free AgentDefinition/Economic Policy
  graph binding and the injected-host Runtime v1 to Economic Agent v1 handoff;
  it owns no provider, journal, approval, custody, chain, or broadcast host;
- `src/agent_runtime.rs` and `src/economic_agent.rs`: injected-host Rust APIs
  with no built-in provider transport, keys, wallet, or ambient authority.
  `src/agent_runtime.rs` owns the public types, the shared provider/tool sink
  boundary, and canonical document framing (one JSON parse per document).
  Runtime v1 internals live under `src/agent_runtime/private/`, each owner
  private to the runtime: `private.rs` holds run state and the `Agent`
  constructor/run entry. The public `Agent<H>` retains its concrete host;
  private execution, routing and deadline helpers borrow `dyn AgentHost`
  without allocating a new host carrier. `admission.rs` owns profile/task/action admission and
  the host-free profile admission that AgentDefinition compilation reuses;
  `request.rs` owns routing, tool authorization and provider request
  construction; `execution.rs` owns the run state machine, provider turns, tool
  execution and event transitions; `evidence.rs` owns external-boundary
  capacity preflight and trace/evidence rendering; `replay.rs` owns independent
  trace/evidence replay; `accounting.rs` and `deadline.rs` keep provider
  accounting and deadline selection. `tests/agent_runtime_v1.rs` audits every
  non-test file there for ambient authority through a maintained inventory that
  fails on any unclassified new file;
- `platform-tests/`: installed application and runtime fixtures whose claims
  count only when the owning hosted jobs are green.

Private or proof-only evidence can validate a design boundary without creating
a supported language, CLI, ABI, or runtime surface.

## Trust boundaries and invariants

1. Safe source must have equivalent checked behavior on every backend that
   claims to implement the admitted feature.
2. Evaluation order is left to right; lazy boolean operands execute only when
   required.
3. Public declaration IDs persist; expression IDs may be revision-scoped.
4. Source formatting, graph JSON, reports, diagnostics, patches, and generated
   artifacts covered by a contract are deterministic.
5. Failed or stale transactions leave authoritative source or the active
   generation unchanged.
6. Capabilities are explicit. Compiler and generated code gain no ambient
   filesystem, process, network, home, or secret authority.
7. Ownership errors are compile-time diagnostics, never backend accidents.
8. Owned calls stage arguments left to right and transfer them together at the
   declared commit boundary.
9. Proof data never authorizes a physical finalizer, build, or publication.
10. No feature is complete without the completion matrix's executable gate.

### Internal owned-data libraries

`workspace_graph/owned_function_import.rs` authenticates explicit nongeneric
record signatures over Bytes and Copy scalars. Its `text_collections` helper
replays finite String/vector result variants and explicit root imports.
`expected_projection/private_layout.rs` independently reconstructs their private
record descendants from held provider declarations. Its `registry` and `ledger`
children hold lazy caller directories, one sticky work remainder and a monotonic
preparation receipt across forecasts, synthetic construction and core retries;
`sorting` owns fallible allocation-free ordering. `held_projection` and
`workspace_graph/import_validation` retain the ordinary projection/import checks.
Its `names` child reserves
fresh synthetic names against every identifier in the bounded plain-module
caller. Its `authority` child reconstructs borrowed private type/provider roots
and both signature validators compare exact current provider layouts. Its `view`
child reuses the caller-held authored index only after proving exact old
top-level membership. Slices holding class methods keep the old owned map. Copied declarations and prototypes use those names without adding source
imports or graph edges. `expected_projection/type_rewrite.rs` rewrites exact
compiler-owned Vec elements through the current imported/private alias closure,
with matching clone, identity and default-cost replay. See
[Private Nominal Layout Closure v1](PRIVATE-NOMINAL-LAYOUT-CLOSURE-V1.md); owning
executable qualification is pending.
Selected Project profiles still independently admit the linked HIR closure.
`expected_projection/defaults.rs`
precharges checking-only empty leaves; execution retains provider body and
ordinary HIR/cleanup replay. Record-match results use the same transfer before
settlement across verifier, HIR, interpreter, C11, and Wasm. No target repairs
the canonical plan.

`call_index.rs` owns a sealed `ValidatedBorrow` containing one shared
`ResolvedProgram` reference after complete live HIR validation. A staged
`CandidateNative` retains the validator's static-text decision alongside
that borrow for Wasm, then discards the decision on transfer to native
emission. An ordinary receipt reconstructed for descriptor replay carries
only the original proof and no static-text decision. The read-only index
builder still rebuilds every map and authenticates
sticky budget state. `codegen/native_resource.rs` wraps that same receipt for
ordinary native receiving. Ordinary native emission constructs it
at its complete HIR validation boundary and consumes it at resource ABI
construction, over the same immutable authoritative program rather than an
emission view. Raw builders still validate independently; selected fused,
partition and checked-allocation owners retain their own replay routes. The
receipt retains no allocated backing or publication authority. Owned Bytes and
UTF-8 providers acquire the same sealed receipt at their original upfront full
HIR validation boundary, independently replay the descriptor and rebuild its
call index through that same sealed proof, then consume the native receipt through
semantic-C emission over that exact immutable borrow. Required provider rendering
uses only the remaining parent allowance above its reserved wrapper floor. A
child account has no soft trailer lane, settles its actual debit into the parent,
and discards refused output while propagating sticky failure. The reserved floor
and total account limit remain unchanged. This
handoff refuses foreign program identities and non-provider profiles. Its
pointer-sized carrier replaces the preceding authoritative-program reference
across that interval. The complete previous receiving function remains test-only in
`codegen/native_emit/emission_before.rs`; invocation-count, byte-debit, diagnostic
and carrier-layout controls are authored, with execution qualification pending.

The Project v8 empty-export route admits checked internal libraries in either
manifest layout while leaving descriptor and public-package routes absent.
Nonempty exports retain their original admission rules. `std/io` owns the
source-level Reader/Writer cursor contracts and composes only caller-provided
buffers; `standard_dependencies.rs` bundles its exact module. The standard
library harness projects record and function documentation through its catalog
child and exercises the package across the three execution lanes.

## Repository map

`hir/validation/nominal_facts.rs` owns a lazy, validation-local sorted reference
index for retained zero-argument nominal TypeFacts. Its metadata is charged
before allocation and shared immutably by prepared validator clones; identities
and fact payloads remain borrowed from the retained Program. Generic or missing
entries retain the original owning lookup/recomputation path. Declaration facts
still undergo the independent cached-versus-recomputed audit, and cache encoding
is unchanged. This index supplies no new type, source, or cache authority.

| Area | Primary owners |
| --- | --- |
| Source projection | `src/ast.rs`, `src/lexer.rs`, `src/parser.rs`, `src/format.rs` |
| Verification | `src/verify.rs`, `src/source_verify.rs`, `src/source_verify/` — `src/verify/handoff.rs` owns the opaque verified source that single-file native emission resolves without a second source pass, `declaration/` owns the per-pass declaration checks, `iterative/` the frame machine, `oracle/` the test-only recursive cross-check, `function_value_inventory.rs` the lexical function-value reference/candidate inventory, `hints.rs` the shared fix hints both verifiers attach to unknown-function, generic-argument, literal-suffix, and borrowed-view diagnostics, and `loans.rs`/`place.rs` the loan lifecycle |
| HIR | `src/hir.rs`, `src/hir/` — `ids.rs`, `nodes.rs`, and `expr_nodes.rs` own the data model; `ids/instance_match.rs` owns prepaid exact streaming comparison at retained-instance validation predicates; `nodes/instance_key.rs` retains the original key traversal with a root completeness destination and `bounded_output/checked_string.rs` observes its actual omitted writes, while public key construction, ordinary sinks and the complete allocating identity oracle remain unchanged; `resolve_*.rs` own AST lowering; `resolver_scope.rs` owns call-local borrowed-root Cow binding scopes and their complete-map mutation boundary; `borrowed_root_oracle/` retains the fixed test-only nonrecursive prior receiver and helper/frame bodies; `function_value.rs` owns independent callable target/signature validation; `validation.rs` owns core validation; `validation/canonical_loans.rs` independently rebuilds loan proof and retains each exact origin once behind private endpoint ordinals |
| Primitive String Vec slot views | `src/vec_ops/string_slot.rs`, `src/source_verify/string_slot.rs`, `src/loan_plan/call_arguments.rs`, `src/graph/string_slots.rs` and `src/workspace_graph/expected_projection/string_slots.rs`; [Primitive String Vec Views v1](PRIMITIVE-STRING-VEC-VIEWS-V1.md) owns exact whole-root views, fixed builtin identity and Prelude v17 / Graph v80 replay. Backend execution qualification remains pending. |
| Scoped record row loans | `src/hir/row_loan.rs` (descriptor, resolution seam, lent-parameter derivation) and `src/hir/row_loan/validate.rs` (independent call-slot, traversal and helper-body proof); `src/source_verify/record_traversal/row_loan.rs`; `src/hir/validation/row_loan.rs`; `src/interpreter/row_loan.rs`; `src/codegen/native_emit/expression/row_loan.rs`; `src/wasm/aggregate/row_loan.rs`; `src/cleanup_plan/row_loan.rs`; `src/graph/row_loan.rs`; `src/workspace_graph/record_traversal/row_loan.rs`; [Scoped Record Row Loan v1](SCOPED-RECORD-ROW-LOAN-V1.md) owns the call-only contract; executable qualification is pending |
| Scoped Vec field reads | `src/vec_field.rs`, `src/hir/vec_field.rs`, `src/hir/byte_slice_provenance/vec_field.rs`, `src/codegen/native_emit/expression/vec_ops/field_read.rs`, `src/graph/scoped_vec_field.rs`, `src/patch/source_index.rs`, and `src/repair/scoped_vec_field.rs`; [Scoped Vec Field Reads v1](SCOPED-VEC-FIELD-READS-V1.md) owns the bounded contract; executable qualification is pending |
| Cleanup and layouts | `src/cleanup.rs`, `src/cleanup_plan.rs`, `src/cleanup_plan/`, `src/aggregate_layout.rs`, `src/variant_layout.rs` |
| Graph and read-only analysis | `src/graph.rs`, `src/graph_cleanup.rs`, `src/call_index.rs`, `src/impact.rs`, `src/review.rs`, `src/doc.rs`, `src/query.rs`; `src/graph/agent_render.rs` tracks selected and omitted fact bytes for both context versions. It assembles the chosen response once for ordinary queries and preserves the original join and append charges under an active builder budget. `src/graph/function_facts.rs` owns per-function agent-context fact rendering (split out of `src/graph.rs` to stay under its module-size budget); `src/graph/session_protocol_facet.rs` owns issue #206's `session_protocol_kernel` projection -- this compiler's built-in `src/session_protocol/` reference-kernel catalog surfaced as declaration-independent reference data, behind `AgentContextFilter::SessionProtocol` in `context` (CLI-reachable via `--filters session_protocol`) and as the standalone `graph::session_protocol_kernel_json()` Rust API with no CLI verb of its own -- explicitly not a fact about any `.spx` declaration and deliberately not merged into `graph`'s own per-program `to_json` output (see that function's doc comment for the byte-budget regressions that ruled the merge out); `src/graph/session_protocol_decl.rs` owns issue #297's projection of declared `.spx` `session protocol`s (graph v48, selected only for a declaring program, and `context`'s `session_protocol_kernel.declared`), with lowering, `SPX-K1xx` checks, HIR `via` binding and the shared declaration fact in `src/session_protocol/source.rs`, the bounded affine Bytes endpoint flow checker in `src/session_protocol/typestate/endpoint.rs` (source identity/move/close checking, reusing ordinary HIR ownership and backend byte cleanup), the `protocol_realizers_bound` claim in `src/architecture_claims/session_protocol.rs`, and `session_protocol` obligations in `src/assurance_manifest/session_protocol.rs`; `tests/projections/shapes_catalog.rs` generates the Markdown and JSON language-shape catalogs, `tests/documentation.rs::agent_quick_reference` generates the indexed diagnostic-help companion from the compiler-checked language card, and `src/cli/help.rs` selects bounded exact or smallest-exemplar shape, diagnostic, and language-section results from those static projections; `src/cli/help/diagnostic_index.rs` renders exact diagnostic advice and the bounded common-code shortlist, with navigation to the complete table |
| Semantic retention metadata | `src/semantic_retention.rs`, `src/semantic_retention/`, receipt adapter in `src/candidate_archive_store.rs` |
| Retention metadata persistence | `src/semantic_retention_store.rs`, `src/semantic_retention_store/`, explicit adapter `src/cli/retention_metadata.rs` |
| Retention registry cursor | `src/semantic_retention_registry.rs`, `src/semantic_retention_registry/` |
| Automatic candidate/draft retention lifecycle | `src/semantic_retention_lifecycle.rs`, `src/semantic_retention_lifecycle/automatic.rs`, held replay adapters in `src/candidate_archive_store.rs` |
| Single-file transactions | `src/patch.rs`, `src/patch/`, `src/patch_evidence.rs`, `src/repair.rs` |
| Managed workspace | `src/workspace.rs`, `src/workspace_*`, `src/semantic_workspace*` |
| Canonical Project-derived semantic workspace revision | `src/project/canonical_workspace_revision.rs` |
| Segmented source-owned ProgramRoot | `src/project/program_root.rs`, `src/project/program_root/v2.rs`, `src/project/program_root/v3.rs` |
| Exact ProgramRoot selection contexts | `src/project/exact_program_context.rs`, `src/project/exact_program_context/v2.rs` |
| Contract association and declared-test facts | `src/project/contracts_and_tests_facts.rs` |
| Source Agent interaction contract facts | `src/project/agent_contract_facts.rs` |
| Project, public descriptor, and daemon | `src/project/`, `src/project/public_api.rs`, `src/project_transport/`, `src/bin/semapraxd.rs` |
| Project v8 promotion observation replay | `src/project/v8_promotion.rs` |
| Exact Project semantic references | `src/project/image_reference.rs` |
| Exact Project target reuse | `src/project/target_cache.rs` |
| Immutable Project revision inputs | `src/project_revision_store.rs`, `src/project_revision_store/unix.rs` |
| Generated Rust package authority | `src/project/native_sdk.rs`, `crates/semaprax-native-rust-owned-data-package/`, `crates/semaprax-native-rust-interop-builder/`; exact Project crate inputs originate in `src/project/manifest/tables.rs` |
| Signed doctor generation store | `crates/semaprax-doctor-release/src/install.rs`, `crates/semaprax-doctor-release/src/install/` |
| Interpreter | `src/interpreter.rs`, `src/interpreter/variant_admission.rs`, `src/interpreter/string_conditions.rs`, `src/interpreter/lexical_temporary.rs`, `src/string_ops/conditions.rs`, `src/interpreter/prepared.rs`, `src/hosted_interpreter.rs`, `src/project/prepared_interpreter/`, `src/project/prepared_interpreter/trace/` |
| Explicit Rust HTTP/TLS host runtime | `src/https_client.rs`, `src/network_provider.rs`, `src/network_provider/tcp.rs` |
| Filesystem I/O | `src/filesystem_ops.rs` owns the closed compiler operations and bounds; `src/filesystem_provider.rs` and `src/filesystem_provider/` own fixture, denied and Unix scoped providers plus the borrowing read-only adapter; `src/interpreter/filesystem/` and `src/project/filesystem.rs` bind injected providers to checked execution; `src/codegen/native_emit/filesystem_io.rs` and `src/codegen/native_emit/filesystem_io_v2.rs`, and `src/codegen/native_emit/filesystem_io_v3.rs` own the native callback ABIs; `src/wasm/filesystem_ops.rs`, `src/wasm/filesystem_v2.rs`, `src/wasm/aggregate/filesystem_ops.rs`, and `src/wasm/aggregate/filesystem_v2.rs` own the injected Core-Wasm imports and v2 lowering; `src/wasm/filesystem_v3.rs` and `src/wasm/aggregate/filesystem_checked.rs` own checked outcome lowering; `src/graph/filesystem.rs` owns filesystem facts and the final `src/graph/filesystem_outcome.rs` wrapper selects Graph v46 without replacing environment/process/iterator facts; `src/project/manifest/` owns Project v14 and private Project v15/v19 profile admission; `std/fs/` owns the source-authored `std.fs` composition. [Filesystem I/O v1](FILESYSTEM-IO-V1.md) and [Filesystem I/O v2](FILESYSTEM-IO-V2.md) and [Host Operation Outcome v1](HOST-OPERATION-OUTCOME-V1.md) own the frozen and additive contracts and authority boundary. |
| Environment I/O | `src/environment_ops.rs` and `src/environment_snapshot.rs` own the closed operation vocabulary, status domain, immutable snapshot bounds, and canonicalization; `src/interpreter/environment.rs` and `src/project/environment.rs` bind the caller-supplied snapshot; `src/codegen/native_emit/environment_io.rs` and `src/codegen/native_emit/environment_runtime.c` own the native callback ABI; `src/wasm/environment_io.rs` and `src/wasm/aggregate/host_command.rs` own the private Core-Wasm imports and lowering; `src/graph/environment.rs` owns Graph environment facts; `src/project/manifest/` owns private `environment-io.v1` admission; `std/env/` owns the source-authored `std.env` composition. [Bounded Environment I/O v1](BOUNDED-ENVIRONMENT-IO-V1.md) owns the additive snapshot contract and authority boundary. |
| Process I/O | `src/process_ops.rs` owns the closed `process_run` and `process_run_checked` operations, eight-argument signature, wire bounds, status domain, and Process v1 admission facts; `src/process_provider.rs` owns request/output encoding, reservation accounting, and provider settlement; `src/process_provider/registered.rs` owns held executable/cwd/tool registration and explicit environment/argv policy; `src/process_provider/registered/platform.rs` owns the separate Unix pipe, launch, Darwin vnode/executable attestation, Linux `fexecve`, deadline, group-kill/reap, and settlement quarantine boundary. This provider has no Git process authority. `src/process_provider/terminal.rs` and `src/process_provider/terminal/macos.rs` own the separately granted, host-only pseudo-terminal sessions of [Terminal Sessions v1](TERMINAL-SESSIONS-V1.md). The selected `std.process` example, conformance, and bundled-consumer commands pass locally on the interpreter, native C11 `-O0`/`-O2`, and Core Wasm, with five focused physical Darwin provider cases also passing; Linux physical-provider and hosted/full-profile gates remain open. [Bounded Process I/O v1](BOUNDED-PROCESS-IO-V1.md) owns the additive contract. |
| Linked Agent lifecycle | `src/project/agent_linked.rs` owns retained Project source replay, deterministic role closure, linked Proposal schema derivation, and `semaprax.agent-linked-source.v1`; `src/agent_lifecycle/iterative.rs` and its effect extension own linked v3 lifecycle/v4 typed-effect schema composition; `src/execution_revision/typed.rs` owns `bind_linked_agent_runtime_v2` and typed v3 roots. The path consumes ordinary checked source data and an injected effect driver; it grants no authority and has no native/Wasm Agent-stage claim. [Project Linked Agent Lifecycle v1](PROJECT-LINKED-AGENT-LIFECYCLE-V1.md) owns the pending additive boundary. |
| Observed Agent stage work | `src/agent_lifecycle/iterative/effects/metered.rs` owns the opt-in public live target selector, its bounded semantic fuel and ordered cleanup observations. The sealed `StageExecutor` dispatch remains in `src/agent_lifecycle/authorization.rs`; interpreter, native C11 and Core Wasm execute the same selected stage through caller-held target capabilities. Durable checkpoint and migration routes retain reservation accounting and do not use this observed meter. [Agent Target Host Protocol v1](AGENT-TARGET-HOST-PROTOCOL-V1.md) owns the bounded profile and local evidence. |
| Native backend | `src/codegen.rs`, `src/codegen/native_*`; Project-v13 HTTPS runtime in `src/codegen/native_emit/http_io.rs`, pinned trust data in `src/codegen/mozilla-roots.pem` |
| WebAssembly backend | `src/wasm.rs`, `src/wasm/` |
| Reports and offline package graph | the focused `*_report`, `package_lock`, `package_resolver`, `package_resolution_snapshot`, schema, manifest, header, and shim modules; candidate replay/conflict projection in `src/project/candidate/package_consumer_replay.rs` |
| Foreign Rust law trust frontier | `src/native_rust_binding/foreign_law.rs` rechecks selected scalar import plans and carries declared behavior as exact conditional evidence, never as a theorem. `src/project/revision/foreign_law.rs` derives the canonical lock identity from retained Project HIR, checks a narrow public direct-forwarding caller and can read-only replay a published SDK manifest, file inventory and generated guard against a host-held digest. `crates/semaprax-native-rust-interop-builder/src/public_sdk/foreign_law.rs` issues an opaque token only from the guarded builder's private publication bundle after exact replay and owns a distinct one-law conditional strict report; `public_sdk/indexed_project.rs` rechecks the selected policy before package staging and its exact rendered digest before no-clobber publication. Ordinary core LawSet/strict and managed Workspace `ACTIVE` routes remain open; `src/assurance_manifest/law_set/evaluate.rs` keeps the foreign selector open without the builder token. [Foreign Law Trust Frontier v1](FOREIGN-LAW-FRONTIER-V1.md) owns this bounded profile. |
| Source-bound protocol safety | `src/assurance_manifest/model_checking/source_protocol.rs` derives a complete finite transition table by executing checked pure HIR for every protocol state/event pair, compares it with retained session `via` declarations, and reuses the bounded model-checker with concrete source replay of found traces. The authenticated Project diagnostic route stays read-only. [Source-bound protocol safety v1](SOURCE-BOUND-PROTOCOL-SAFETY-V1.md) owns the finite claim and nonclaims. |
| Project assurance evidence | `src/project/` owns authenticated Project snapshot, canonical workspace revision, ProgramRoot, complete source inventory, shared entry/public/test HIR obligation derivation, and exact architecture-claim result binding for the additive Project Assurance Manifest v1; [Project Assurance Manifest v1](PROJECT-ASSURANCE-MANIFEST-V1.md) owns the schema and replay boundary, while [Assurance Manifest v1](ASSURANCE-MANIFEST-V1.md) remains the unchanged single-file profile. |
| Protected law inventory | `src/assurance_manifest/law_set/` owns explicit typed law-module admission, persistent law identities, versioned semantic digests, immutable Project/ProgramRoot/profile binding, independent protected-baseline policy, complete expected rows and counts, and exact canonical replay. It reuses existing assurance obligation IDs, architecture evaluation and bounded reference-model checking; reference-model results describe only those models. [LawSet v1](LAW-SET-V1.md) owns selection, capacities and nonclaims. `law_set/protected.rs` owns independently held intent baselines, conservative specification closure and opaque host-approved change binding; `project/candidate/protected_laws.rs` joins the review to the existing publication lock through `publication.rs`. [Protected Law Intent v1](PROTECTED-LAW-INTENT-V1.md) owns the additive review schema and host boundary. `law_set/strict.rs` joins the independent inventory to derived Project evidence and method-specific requirements; `project/candidate/strict_law_assurance.rs` binds exact candidate/policy/proof reports to managed publication under the ordinary lock. `law_vc.rs` owns the backend-neutral typed scalar subject and operation/path inventory lowered directly by SMT and Lean without granting solver authority; `law_set/native_proof.rs` owns opaque exact-inventory typed scalar evidence; `proof_export/installed.rs` uses the bounded registered process provider for explicit installed Lean/Z3 execution, while `installed_project.rs` binds selected postconditions and `cli/project_proof.rs` exposes read-only checks. The additive `cli/project_proof_workflow.rs` route obtains the host-selected protected baseline through `project/host_policy.rs` before acquiring an installed tool. `law_set/installed_workflow.rs` shares complete strict summary/detail and checked Z3 model replay with CLI and selected-law transport; `proof_export/installed.rs` exposes monotone held-process reservation counts for the v2 diagnostic envelope. A local work count or diagnostic view grants no proof, source, publication, model-cost, or billing authority. [Strict Law Assurance v1](STRICT-LAW-ASSURANCE-V1.md) records the remaining protected-route matrix; [Installed Proof Tools v1](INSTALLED-PROOF-TOOLS-V1.md) owns explicit tool authority, bounds and confinement refusal. |
| Source-bound list induction | `src/source_verify/declared_type/generic_variant.rs` and `src/hir/generic_variant.rs` narrowly admit a pure monomorphic `Iter<i64>` tail match returning `Vec<i64>`; ordinary interpreter/native/Wasm paths lower the checked match. `src/proof_export/list_induction.rs` independently recognizes exact append/reverse source bodies, fixes five theorem statements, binds a separate proof module and complete declaration coverage into a versioned certificate, and replays binding before a caller-held pinned `LeanKernel`. [Source-bound list induction v1](LIST-INDUCTION-V1.md) owns the mathematical-list/runtime boundary; this direct API does not attach protected Project publication authority. |
| Collection law pack | `src/proof_export/list_sort.rs` fixes sorting/permutation/multiplicity statements, separately held proof modules, inert certificates and concrete source counterexample reports. `list_sort/source.rs` rechecks source/HIR and translates every admitted immutable-List body expression, with direct-tail recursion and exact core List identity. The shared `source_verify/declared_type/generic_variant.rs` predicate admits one i64 insertion key beside a required List input. Existing pinned installed Lean execution supplies physical proof evidence; no certificate grants Project publication or runtime authority. [Collection law pack v1](COLLECTION-LAW-PACK-V1.md) owns versions, limits and trust; `tests/language/collection_law_pack.rs` binds saved correct/mutated/repaired sources to the owning gate. |
| Project dependency admission | `src/project/external_dependencies.rs` for exact ordinary Subject-v3 closure replay, including cross-package evidence for the provenance-independent ScalarV1 internal generic-owned body profile behind scalar calls/exports, and `src/project/standard_dependencies.rs` for compiler-bundled packages |
| Effect-free package build and fixed-inventory publication | `src/package_build.rs`, `src/package_build/`, `src/package_build_v2.rs`, `src/package_build_v2/`, `crates/semaprax-offline-wasm-package/` |
| Private host/runtime evidence | `crates/semaprax-native-*`, `platform-tests/` |
| Standard library | `std/<package>/` Project packages, `src/project/standard_dependencies.rs` for closed bundled dependency expansion, `std/packages.json` tier and target metadata, generated `std/catalog.json`; `src/cli/help.rs` embeds the generated Markdown catalog unchanged and derives exact module/name/stable-ID lookups from the JSON catalog; gate `tests/project/standard_library.rs`. `std/data-ndjson/` owns ordinary LF framing/Copy faults and the Catalog Normalizer receiver composition under [Bounded NDJSON framing v1](BOUNDED-NDJSON-FRAMING-V1.md); numeric cuts carry no span authority |
| Owned Bytes profile selection | `src/prelude/owned_payload.rs` checks source declarations, signatures and calls for Box and Vec. Each operation family supplies its function view and allowed intrinsics. Vec also checks resolved fields and owned iterators. |
| Owned bounded Vec | `src/vec_ops.rs` owns exact compiler intrinsic identities/signatures and bounds; `src/prelude.rs` owns `core.vec`, preserves frozen five-operation `semaprax.prelude.v2`, and selects additive v3 only for reserve/set/clear use; v6 binds the additive owned Bytes profile through graph and semantic workspace revisions. `src/codegen/native_vec/owned_payload.rs`, native expression `vec_ops/owned_payload.rs` and Wasm `aggregate/vec_owned_payload.rs` implement recursive initialized-payload settlement and versioned host imports. Source/HIR authenticate explicit scalar and admitted owned Bytes instances and same-owner rebind; cleanup and backends consume those identities. The bounded source `for item in values { body }` profile is resolver-owned sugar over one frozen simple immutable `Vec<T>` binding: it snapshots len once and lowers to existing len/get/while HIR, adding no HIR node, stable ID, graph/cleanup schema, prelude, backend operation, package declaration, or public ABI. Gates live in the existing language and owned-data harnesses; [Owned Bounded Vec v1](OWNED-BOUNDED-VEC-V1.md), [Owned Bounded Vec v2](OWNED-BOUNDED-VEC-V2.md) and [Owned Bounded Vec For Traversal v1](OWNED-BOUNDED-VEC-FOR-TRAVERSAL-V1.md) own the exact profiles. |
| Owned bounded Box | `src/box_ops.rs` owns exact compiler identities and scalar/Bytes operation admission; `src/prelude.rs` preserves v1-v4 and adds v5 for owned Bytes payloads. `src/cleanup_plan/deferred_commit.rs` classifies allocation-before-transfer; `replay/resolved_call.rs` independently checks that ordering. `src/codegen/native_box/owned_payload.rs` and native/Wasm `box_ops/owned_payload.rs` consume the checked plan and implement recursive Bytes settlement through explicit v2 host imports. `src/project/std_mem.rs` still authenticates the frozen scalar no-export wrappers. [Box v1](OWNED-BOUNDED-BOX-V1.md) and [Box v2](OWNED-BOUNDED-BOX-V2.md) own their contracts; authored records named Box, broader aggregates, regions/arenas and public ABI remain separate. |
| Streaming stdin | `src/stdin_stream_ops.rs` owns the sealed Reader and four operation identities; its `analysis` child independently derives bounded singleton-Open and exact carrier-forwarding facts. `src/source_verify/stdin_stream.rs` owns source refusal shapes; `src/hir/resolve_stdin_stream.rs` and `src/hir/validation/stdin_stream.rs` resolve and independently authenticate named-reader inspection and escape restrictions. Existing SliceView loans and ordinary cleanup transfer/replay own refill lifetime and settlement. `src/hir/workspace_link/stdin_stream.rs` owns the explicit additive command closure for the Bool v1, i64 exit-status v2, private text v25 and private data v27 selections; `src/codegen/native_stdin_stream/exit_status.rs` and its `process_adapter` child own the separate v2 result carrier, range-before-publication checks and process status; `src/graph/stdin_stream.rs` owns Graph v65 facts and Prelude v10 selection. [Bounded Standard Input Streaming v1](BOUNDED-STDIN-STREAM-V1.md), [Stream Text Command v1](STREAM-TEXT-COMMAND-V1.md), and [Stream Data Command v1](STREAM-DATA-COMMAND-V1.md) own the profiles and executable gates. |
| Owning iterators | `src/iterator_ops.rs` owns the two compiler operation identities and scalar admission; `src/prelude.rs` owns `core.iter` and `core.iter-step` and selects additive v7. `src/cleanup/iterator.rs`, `src/cleanup_plan/build/iterator.rs`, and replay retain `core.iter.drop` plus the conditional `Yield/rest` owner path in CleanupPlan v10. `src/hir/iterator_loop/renewal.rs`, `src/cleanup_plan/build/renewal.rs`, and `src/cleanup_plan/replay/renewal.rs` own the narrowly authenticated conditional same-owner Vec renewal proof; `src/wasm/aggregate/post_transitions.rs` consumes replayed transitions as a lowering child. Graph/prelude bindings, canonical workspace revision, ProgramRoot, and cache codec preserve the selected facts, including the bounded one- or two-type-parameter carrier grammar. Native/Wasm lowering remains private; [Owning Iterators v1](OWNING-ITERATORS-V1.md) and [Owning Iterator Renewal v1](OWNING-ITERATOR-RENEWAL-V1.md) own the profiles and their pending executable evidence. |
| Development harness provider host | `crates/semaprax-harness/` is a host-only crate that reuses the compiler crate’s canonical Project manifest and source parsers for protected-test inventory and repair contract authentication: `contract/` (typed `semaprax.harness-provider.v1` descriptors, per-capability payloads, envelopes, negotiation), `profile/` (`semaprax.harness.toml`, frozen lock, machine-local installations and trust grants), `host/` (stdio JSON-RPC adapter lifecycle, process-group settlement, macOS `sandbox-exec` restriction, loopback HTTP), `workflow/` (compiler-as-a-service development pipeline), `context/`, `command_view/`, `decision/`, `endpoint/`, `skills/`, `bridge/`, `observe/`, `conformance/` and `bench/`. Adapters are separate processes under `packages/semaprax-harness-adapters/`. `crates/semaprax-toolchain/src/harness_cli.rs` exposes the private `semaprax-full harness` entry point and `crates/semaprax-toolchain/src/harness_bridge/` adapts frozen routing plans to `ProviderPolicy` and loopback endpoints to the existing `OpenAiResponsesAdapter`. Ordinary compile/check paths never load it. [Harness Provider Host v1](HARNESS-PROVIDER-V1.md) owns the contract. |
| Executable evidence | `tests/`, crate-local tests, `platform-tests/`, `.github/workflows/` |

This table is the single module-level map. Other contributor documents should
link here instead of copying it.

### Module size

A Rust source file may not exceed 1500 lines unless `tests/module-size-budget.tsv`
records it, and a recorded file may not grow past the size it was recorded at.
`tests/module_size.rs` enforces both, and fails on entries that no longer exceed
the limit so the ledger shrinks with the code.

The constraint is a reading cost, not a style preference. A module that holds
several thousand lines forces every reader — and every agent context window — to
pay for the whole file to reach one item, and it makes unrelated edits collide in
one blast radius. Prefer splitting an oversized module into submodules that each
own one concern. An inherent `impl` may be split across several `impl` blocks in
different modules of the same crate, which is usually the cheapest behaviour-
preserving cut for the largest files here.

Two files exceed the budget because each is a single function whose locals are
shared across every branch — `src/hir/resolve_expr.rs` and
`src/economic_agent/agent_execute.rs`. Cutting those requires extract-method with
new signatures, which is a behavioural change and needs its own review; it is not
a relocation. The fixed test-only `src/hir/borrowed_root_oracle/resolve_expr.rs`
retains the complete frozen eb02 iterative receiver as an independent oracle.
Its recorded size is fixed; splitting its dispatch would change the reference
being compared, and it grants no additional production size allowance.

### Integration test harnesses

Cargo builds every top-level file in `tests/` as its own binary, and each one
statically links the whole compiler. The test code is a small fraction of that:
a typical file contributed ~1.5 MiB to a ~42 MiB binary. With one file per
subject the suite reached 393 binaries and over 11 GiB of executables, which
exhausted disks and dominated CI time.

Tests are therefore grouped into harnesses. A harness is `tests/<group>.rs`
declaring one module per former file, with the bodies in `tests/<group>/`:

```rust
#[path = "<group>/<name>.rs"]
mod <name>;
```

The `#[path]` is required: in a test crate root, plain `mod foo;` resolves to
`tests/foo.rs`, not to the subdirectory.

**Add a new test as a module of the harness that owns its subject.** A new
top-level file links the compiler again and gives back the saving.

Four things follow from sharing one binary, each enforced or already paid for:

- Relative paths in `include_str!`, `include_bytes!`, and `#[path]` resolve
  against the declaring file, so a body one directory deeper needs `../`.
- Modules share a process id. A temporary fixture root built from a literal
  prefix plus `process::id()` collides if two modules use the same prefix, so
  every prefix in a harness must be distinct. `tests/harness_isolation.rs`
  checks this.
- A test that re-invokes its own binary with `--exact <path>` cannot be a
  module: merging prefixes the path and the selected case silently never runs.
  Such a file stays a top-level target. `tests/harness_isolation.rs` checks this
  too, keyed by path.
- Two modules must not `#[path]`-load the same `tests/support/*.rs`. Inside one
  crate that compiles the file twice and yields unrelated copies of its types;
  `clippy::duplicate_mod` rejects it. Declare the support module once in the
  harness root and refer to it as `crate::<name>`.

A file stays a standalone target when CI or a script selects it with
`--test <name>`, when another test reads it as text, or when it re-invokes its
own binary. Documentation cites tests by path and `tests/documentation.rs` fails
on an unresolvable link, so citations move with the code, and a documented
`--test <old> <filter>` becomes `--test <group> <module>::<filter>` — the
`module::` form matters, since a bare second positional is read as a second
libtest filter.

### Source-locked contracts

Some gates assert over the *text* of a module: they read a `.rs` file with
`include_str!` or a path read, then require substrings, forbid others, count
occurrences, or slice the region between two markers. `tests/economic_agent_v1.rs`
scans for ambient authority this way, `tests/native_rust_interop_ci_contract.rs`
and `crates/semaprax-native-rust-interop-platform-sys/src/tests.rs` bind physical
authority boundaries, and `implementation/tests/ledger_capacity.rs` pins layout
constants.

Splitting a module silently narrows every such gate: the text moves to a sibling
file, the assertions still pass against the smaller root, and the coverage is
gone with nothing failing. When a split moves audited text, join the root and its
submodules — with `concat!(include_str!(..), ..)` or a path-reading helper — so
the contract binds the complete module. Use **original source order**, not the
alphabetical order `mod` declarations are formatted into, whenever the contract
slices a region between two markers. `tests/source_locked_contracts.rs` fails
when a reader binds a module root but not its submodules.

Historical byte-for-byte inverse controls use the test-only `ci_str!` reader
when a reviewed CI formatting or lint repair changes their input bytes.
`source_reflows` authenticates the complete current input against its SHA-256,
applies only the explicit inverses in `src/source_reflows.json`, and authenticates
the complete predecessor before the existing historical assertions run.
Input drift, nonunique edits and predecessor drift fail closed. The source-lock
coverage gate recognizes this reader exactly as it recognizes `include_str!`;
ordinary authority and implementation audits continue to read current source.
The nested byte-traversal custody assertion delegates its test-only file reads
to `source_reflows/nested_scope.rs`; its complete original assertion body is
byte-locked and executable there. The factored target and label custody
assertions likewise live in `source_reflows/factored_sources.rs`; their original
entries delegate to complete byte-locked bodies. Audited HIR and replay modules
retain every algorithm, physical control and test entry while filesystem
operations belong to the test source-reader layer.

The `cfg(test)` source-view helper `source_reflows_merge` delegates fixture transport
to its private `runtime_json` loader, fixed inventory, and hostile-I/O tests. The
inventory preserves 89 original repository JSON files (93,590,460 bytes), each
bound to its compiled path, exact length, and SHA-256; one additional custody
fixture restores the complete prior helper, three audit roots, and both changed
documents before the existing historical views. Each load checks one opened
regular-file handle, exact bounds, EOF, digest, and UTF-8 before parsing. It grants
no production filesystem authority and uses no discovery or global cache. All
original projection logic, stage order, JSON bytes, and source assertions remain
intact; the three source audits include every new child. Test binaries require
the repository fixtures at runtime. This source-only transport change has no
measured RAM benefit yet.
The bulk-fixture matched experiment keeps both fixed transport modules as common
source, with one `#[path]` selector choosing runtime files or embedded bytes.
Only the selected module is compiled. Both return an authenticated owned string
through the same bounded byte reader before the unchanged projection. The
original all-fixture runtime-loader and hostile-I/O owner remains compiled in
both arms and additionally compares the selected transport for every fixture.
An exact complete-source arm adapter restores the common selector before older
source views; actual authority manifests are regenerated per arm, without
relaxing their current-file checks. This preparation adds no measured memory
claim and does not make embedded-arm file availability optional for that owner.
A separate fixed metadata inventory moves the remaining 36 immutable source-view
JSON documents behind the same bounded file reader and exact compiled
source-key membership. Both bulk90 experiment arms use this same runtime
context. Its all-file owner authenticates every complete file and key
multiplicity; it does not embed a second copy of those JSON payloads. Live Rust
source snapshots remain compile-time inputs. No measured RAM benefit follows
from the static byte inventory alone.


The bounded generic inference helpers in `source_verify/generic_inference` and
`hir/generic_inference` independently unify exact argument types before normal
argument evaluation. Their bounded type-evidence traversal observes expression
types without invoking ordinary expression checking or ownership transitions.
They retain the explicit concrete instance representation;
source and graph replay remain bound to each projection's own source revision.
The declaration precheck in `source_verify/declaration/functions` independently
builds scoped static type facts for omitted generic-template mappings before
checking every admitted concrete substitution. Unknown or shadowed facts cannot
supply a stale mapping. HIR inference retains caller-owned parameter identities,
and nested evidence shares one bounded walk; graph mapping continues to consume
checked symbolic calls through authenticated structural paths.

`execution_revision/typed_migration` consumes actual durable suspension evidence,
rechecks old/new retained State schemas and executes the pure migration. Its
private `MigrationSeed` is the only initial-state entry to the iterative driver;
`iterative/effects/continuation` carries cumulative usage and binds subsequent
execution to that seed. Its opt-in `run_with_backend` selects a caller-held
native or Core Wasm stage backend for the in-memory migrated continuation;
`migrate_suspended_agent_runtime_v2_with_backend` uses the same sealed target
dispatcher for both pure evaluations, with separately bound semantic fuel and
target-specific instruction/cleanup receipts. The default migration and
continuation remain interpreter-selected. `typed_migration/handoff` owns the bounded handoff
codec, while `typed_migration/durable` commits the handoff before destination
work and recovers only against caller-trusted snapshots and independently bound
runtime roots. The recovered object exposes only durable execution.
`typed_migration/linked` reconstructs the exact checked role association and
selects a single declared or explicitly imported migration through
`project/agent_linked`; migration preparation and recovery share that selection
and the owned-parameter/pure-call validator. Linked migration root v3 carries
the selected source associations while both direct paths retain v1/v2 bytes.
`iterative/effects/durable` retains the v2 local journal and carries the immutable
migration baseline into additive v3 evidence and cumulative budgets. Parsed
hashes alone cannot authorize seed recovery or host work.

Owned string variant admission and the compiler primitive `core.string.drop`
are specified by [Owned String Variants v1](OWNED-STRING-VARIANTS-V1.md).
Inventory and cleanup replay own the lifecycle; native and Wasm finalizers
consume its canonical actions. String clone initialization helpers live in
`cleanup_plan/build/strings` and independent replay in `cleanup_plan/replay/strings`.
Native ordinary terminal-exit order selection lives in
`codegen/native_bytes/terminal_exits`; its narrow exact nonlexical route
authentication lives in `codegen/native_bytes/terminal_exits/nonlexical`.
Native scalar-match scope lookup lives in `codegen/native_bytes/scalar_match_scope`;
Wasm lookup and action emission live in `wasm/aggregate/cleanup`.
`wasm/aggregate/string_runtime` owns optional aggregate String intrinsic imports;
`wasm/browser_runtime.js` owns their generated web adapter and byte-carrier
validation. It is included verbatim by the browser runtime renderer.

The final uncached workspace graph path extracts cross-module declaration and
signature proof in `workspace_graph/validation` while each full resolved HIR is
live. It then retains only the selected output carrier before resolving the
next module. Compact proof storage and the single live resolver peak remain
charged within the existing builder cap. The final uncached path reserves the
largest synthetic AST before cloning, retaining that monotonic peak reservation
as each temporary AST is dropped. Compact signature clones receive explicit
recursive heap charges before allocation; declaration maps reserve each entry
before insertion. The remaining forecast covers retained HIR, and earlier
fallback profiles retain their existing forecast calculations.

`workspace_graph/retained_validation` owns exact cross-module replay;
its `edge_projection` helper borrows immutable edge and identity bytes for
temporary comparisons, charges the reference carriers, and preserves the
complete occurrence multiset and edge-count limit.
`expected_projection/call_sites` selects imported calls before copying owners
and borrows their HIR expression and target identities through the fallible
inspection visitor. `retained_validation/type_projection` owns full four-field
type-site comparisons with borrowed identities and one retained generated path;
`retained_validation/capability_projection` owns full ten-field permit replay
with borrowed module authority and one generated permit path. These transient
views preserve independent reconstruction and reserve their storage before
allocation; they are not retained graph authority or a measurement of peak RSS.

Only that final uncached profile resolves modules in descending temporary-HIR
overhead with a path tie-break, using a fixed-size stack index. Its forecast uses
the identical schedule, and retained modules return to canonical path order
before cross-module validation and publication. Earlier profiles keep their
existing resolution order.

### Public-generic calling-consumer settlement ownership

`public_generic_consumer::{c_calling,cxx_calling,rust_calling}` continue to own
codecs and caller settlement. Their `render/` text assets are consumed by the
existing deterministic generators, with reverse field-order cleanup emitted by
thin shape renderers. `tests/public_generic_native_adapter_v1/consumer_settlement`
and the corresponding Python scripts own test-only allocation/hostility
observations, not a second provider. The Cargo bridge byte-compares actual
generator output with fixture assembly before executing it. The generated
route now carries the descriptor, native binding, and field identities derived
and independently replayed from one checked generic source subject into the
external driver; that legacy settlement-corpus route retains its labelled
reversal fixture. Separately, `codegen/native_emit/public_generic_bridge.rs`
owns compiler-checked body admission and ordinary native emission for the
private authenticated identity and movement-body profiles. The latter admits
only origin-scoped field/record moves, immutable locals and literal branches;
it rejects allocating or status-producing bodies before the physical handoff.
`public_generic_abi/native/authenticated.rs` binds those checked bytes to a
separate moves-v1 artifact, while the existing generated C/C++ consumers and
provider admission retain carrier, ownership and settlement authority. The
focused harness checks real checked-body output and postcondition cleanup;
neither private profile grants general native-body or public support.
The additive private allocating profile is owned separately by
`codegen/native_emit/public_generic_bridge/allocating.rs` and its admission
child. They close checked Bytes-only body/callee admission, replay the existing
capacity summary, own the explicit-context reservation and result preflight,
and require a zero semantic-lease ledger before publication.
`codegen/native_byte_data/` owns only that profile's reserved allocator/drop
fragments; the default runtime emitter retains its independently pinned bytes.
`public_generic_abi/native/authenticated/allocating.rs` binds the checked
artifact, while the existing sealed C/C++ caller generators retain framing
and wrapper ownership. Canonical compiler cleanup, not arena teardown, owns
semantic finalization; freeing bridge-owned backing cannot hide a leaked lease
or replace the selected failure. This remains a private native-only bounded
profile, not general-body, cross-backend or public-support acceptance.
The authoritative contracts and nonclaims live in [Settlement Corpus
v1](PUBLIC-GENERIC-SETTLEMENT-CORPUS-V1.md#native-calling-consumer-continuation-issue-162).

The TypeScript caller follows the same ownership split:
`public_generic_consumer/typescript_calling/render.rs` emits shape-dependent
fragments, while every fixed runtime/test fragment is a normalized `render/`
text asset. `tests/public_generic_wasm_adapter_v1/settlement` and the TypeScript
settlement scripts own the host-only corpus, independent oracle, byte-fixture
assembly, hostile module/handle checks and replay. The actual-generator Cargo
bridge is separate from template-only execution. No new compiler Wasm target,
provider ABI, or allocator authority is introduced. The separate
[`public-generic-wasm-provider.v1`](PUBLIC-GENERIC-WASM-PROVIDER-TARGET-V1.md)
profile now owns compiler-derived generic endpoint admission and replay, but
every publication route fails closed; its Core Wasm provider is a compiler API.


The private source-owned Step adapter lives under `append/owned_effect/settlement/cleanup/reduce/step`, with its consuming source obligations under the matching `live_upstream` child. `registered_stage/reduce/physical_step/live_append` joins sealed live permits to the existing physical cleanup and Step field mover. Both authority inventories include these production children. These adapters preserve the same accounting ledger and charged Reduce hold through exact durable successor ACKs; the public Agent driver and cumulative/terminal routes remain separate unfinished joins.

The continued owned-Agent Decision cleanup child under
`live_upstream/observe/settlement/carry/start/prepared/model/authorize/effect/prepared/intent/dispatch/settlement/cleanup`
retains the actual second target holder and selects the existing cleanup rows.
The original fixed cleanup append adapter owns both first-turn and continued
ACKs; its hold registry moves the cumulative Recorded phase into the same
cleanup phases without replacing the token. The continued source permit and
closed interpreter cleanup-guard sum admit actual physical Decision release
through the existing release primitive. State and partial-release custody stay
inside the continued holder. Continued Outcome/Reduce and public/recovered
execution still require their own consuming joins.

The private owned-Agent runtime's `live_upstream/runtime/observer_failure.rs`
composes the existing failed Decision-receipt seal, fixed State cleanup writer,
physical release and sticky Stop. It retains every incomplete obligation; it
cannot reopen normal journal authority. The continued-run composition returns
actual failed Observe ownership to runtime custody before any next wait, and
runtime uses the existing failed-Observe cleanup/Stop consumer. Public shutdown
and general recovery remain separate admission boundaries.

`live_upstream/runtime/public.rs` owns the fresh and first-Prepared public v1 entries. It compiles
the selected Agent from the retained runtime Project, checks the typed model
binding and two-turn ceiling, opens the caller-held directory through the v8
registration protocol under an explicit protected-history assertion, and
requires complete registration facts to be retained before authorizing the
fresh lease. Its recovered constructor strictly imports those inert facts,
rechecks them against the compiled runtime and registered physical store, and
holds a read-only lease until the exact first-Prepared restoration consumes
two distinct trusted-host grants. The public journal wrapper owns the lock;
the borrowed run handle owns private runtime custody through both turns. Only
status and a checked terminal Report projection leave this boundary. Unresolved
physical owners cannot close normally, and dropping their handle retires append
authority. General semantic shutdown and other recovered phases remain
separate work. The exact public first-Prepared process-relaunch gate passed
locally on macOS with 2 MiB workers at `46d99ddfb`; this does not admit other
recovered phases.

The native emitter `native_emit/indexed_reads.rs` and aggregate Wasm
`aggregate/indexed_reads.rs` share total byte-result lowering between
`byte_get` and [Borrowed Text Byte Access v1](BORROWED-TEXT-BYTE-ACCESS-V1.md).
Both consume only previously authenticated arguments and preserve canonical
Option layouts and existing cleanup ordering.

Borrowed Str Eq/Ne is received by native `expression/str_equality.rs`,
aggregate Wasm `aggregate/str_equality.rs`, and scalar text Wasm
`borrowed_equality.rs`. The aggregate receiver preserves tagged owner handles;
the public wrapper retains its existing root validation and cumulative bound.
[Borrowed Str Equality v1](BORROWED-STR-EQUALITY-V1.md) owns exact-byte semantics
and pending backend qualification.

The additive [Project v26 source command](PROJECT-MANIFEST-V26.md) is owned
by `project/source_command.rs`, closed manifest/profile admission and the
existing owned representation workspace linker. The linked SourceCommand HIR
emitter replays HIR and exact four-effect authority before reusing
`codegen/native_source_command.rs`. A raw single file has the same runtime, whose
staged sink `codegen/native_output_stream.rs` replaces by one that publishes each
write; `cli/program_output.rs` is that sink on the interpreter. For the native
`build` of a very small printing file, `codegen/native_small_command.rs` takes
unreached runtime out of the C that was emitted. Native
publication retains held-input
rechecks and fresh output ownership. This native-only profile acquires runtime
argv/file authority only in its invocation adapter; representation linking and
Project graph/lock facts carry no host authority.

The additive [invocation-selected file input v1](INVOCATION-SELECTED-FILE-INPUT-V1.md)
selects Project v33 and a distinct native64 Unix adapter in
`codegen/native_selected_file_command.rs` and its `runtime.c`/`launcher.c`
children. Its optional host prefix binds one application argv index; checked
source reaches the read boundary before lazy acquisition. The invocation holds
and settles one regular-file descriptor before staged output publication.
Selected-path follow authority never enters the relative-root provider,
Project graphs, semantic evidence or retained linker metadata. Qualification
is pending; the owning `project::source_command::selected_file` tests define
O0/O2 usage, authority, descriptor substitution, drift and settlement gates.

The additive [selected-file resource profile](INVOCATION-SELECTED-FILE-RESOURCE-V1.md)
selects v34, a separate 256-argv carrier and selected-file resource launcher.
The exact native resource classifier covers v28/v34 String-derived views and
checked output helpers; v33's provider, launcher and bounds remain frozen.
The new LogLens reference owns source-level usage and delegates only explicit
file selection to the host. Capability-authenticated future prompt setup adds
no oracle or historical acceptance authority. Executable qualification is pending.

The additive [Project v28 resource-output source command](PROJECT-MANIFEST-V28.md)
reuses that exact argv/file provider and native publication boundary. Its
separate native output profile owns the 1 MiB per-String/authenticated
borrowed-text and combined staged-output bounds, heap staging, and append
admission; shared Slice and owned Bytes representations remain unchanged.

The explicit [Stream Text Command v1](STREAM-TEXT-COMMAND-V1.md) selector is
owned by Project profile/manifest admission, `workspace_link/stdin_stream`, and
`native_emit/output_profile`. Retained workspace stream admission selects the
exact pure-entry and command linker; neither changes capability authority.
The additive [Stream Data Command v1](STREAM-DATA-COMMAND-V1.md) selector
reuses those owners and the native runtime while adding only the private
shared-Vec signature predicate; external roots and older profiles stay closed.


`cli_driver/source_execution/webapp_report.rs` creates a fresh Workboard
project for `webapp --new` and uses the ordinary checked projection.
`webapp/output.rs` owns [output preflight and per-file publication](WEBAPP-PROJECTION-V1.md#output)
under a trusted parent with one writer.

The additive [webapp v3](WEBAPP-PROJECTION-V3.md) convention binder lives in
`webapp/model/v3.rs`. The translator emits pure two-row constraint tests.
`webapp/runtime/state.mjs` validates every pair on load. The live writer
in `server.mjs` uses that invariant to recheck only ordered pairs touched
by its candidate row. It repeats validation after asynchronous credential work.
`webapp/translate/creation.rs` projects the same admitted permission AST with
unknown row inputs for advisory creation controls. It shares the translator's
exact scalar operations; `webapp/model.rs` attaches the callback only to
row-aware write policies. `webapp/runtime/runtime.js` owns the shared
`canNew` decision used by both browser and server: a row preview can reject
only on exact `false`, while the generated server retains the concrete
post-validation permission check and re-resolves the principal after body
reads. The partial preview grants no write authority.
For [direct HTTPS](WEBAPP-PROJECTION-V3.md#direct-https), `server.mjs` reads
the operator-selected PEM files and configures the listener before opening
application data. `security.mjs` checks the pinned origin, sets browser
policies and separates HTTPS cookies from development cookies.
The embedded `security.mjs` also owns the bounded, process-local
[create ticket](WEBAPP-PROJECTION-V3.md#one-create-per-draft) table. The
server spends a ticket after validation and rolls it back together with
an unpublished row. The same module owns sign-in budgets and session-bound CSRF,
and `state.mjs` stages migration and pairwise candidate constraints before
publication. These generated host modules use the existing operator-selected
server/data authority; they grant no compiler authority. Verification pending.

For the opt-in [offline shell](WEBAPP-PROJECTION-V3.md#keep-an-offline-copy-of-the-application-shell),
`server.mjs` binds a worker to the five public files from one pinned
deployment. Only a user action in `app.js` registers it under `/offline/`.
The worker verifies the bytes before saving or reusing them. It has no
offline handler for identity, records, uploads or writes. Origin storage
is shared by everyone using the browser profile.

For account apps, `app.js` treats a [same-origin session notice](WEBAPP-PROJECTION-V3.md#clear-private-views-across-tabs)
as untrusted input. It can discard the current view and invalidate pending
callbacks. It cannot change credentials, trigger a request or supply a
session identity. Only the server can establish the current account.

[Typed webapp views](WEBAPP-VIEWS-V1.md) are classified in
`webapp/model/views.rs` before building the stored schema.
`webapp/model/dashboard.rs` binds aggregate inputs. The generated server
computes those inputs over readable rows. `webapp/runtime/runtime.js`
validates the envelope and builds the view through a supplied element
constructor. `app.js` creates DOM nodes. For the optional
[initial dashboard](WEBAPP-VIEWS-V1.md#render-the-initial-dashboard-on-the-server),
`server.mjs` escapes text and attributes into HTML for account-free apps.
`app.js` checks both version pins before using the initial inputs once.
`webapp/model/actions.rs` classifies named transformations, and
`webapp/translate.rs` lowers their checked expressions. Only
`webapp/runtime/server.mjs` applies a named action to persistent data.
It rechecks the actor and latest row after reading the body, then uses the
ordinary candidate validation, update and audit path.

[Bounded uploads](WEBAPP-UPLOADS-V1.md) are classified in
`webapp/model/uploads.rs`. `webapp/runtime/uploads.mjs` parses untrusted
multipart bodies within declared bounds and never touches storage. Only
`server.mjs` stores an upload, and only with the operator's `--allow-uploads`.

[Offline queues](WEBAPP-PROJECTION-V3.md#offline-queue) are checked in
`webapp/model/offline.rs`. For opted-in applications `webapp/emit.rs`
includes the translated callbacks and the `offline-view.js`,
`offline-network.js` and `offline-queue.js` host templates in `schema.js`.
Only the browser on the enabled offline page mounts that panel. The
private IndexedDB operation in `webapp/runtime/runtime.js` requires a
separate key and conveys no server authority.

[Live updates](WEBAPP-LIVE-V1.md) are classified in `webapp/model/live.rs`.
`webapp/runtime/live.mjs` owns the bounded history, cursors and streams. It
cannot change rows or sessions. `server.mjs` publishes to it only after a
commit and supplies the session and read-policy checks for every batch.

The [Webapp client](WEBAPP-CLIENT-V1.md) uses the same verified model
and source snapshot as the application. `webapp/api_contract.rs` projects
only the exposed HTTP types and routes. `webapp/rust_client.rs` emits the
records and operations, and `webapp/rust_client_support.rs.in` supplies
request construction and response checks. The consuming application owns
HTTP transport and credentials. Only the server authorizes operations.

The additive [Wasm Text Toolkit v1](WASM-TEXT-TOOLKIT-V1.md) is owned by
`wasm/aggregate/text_toolkit.rs`, the explicit `wasm/internal_strings` selector,
and its `runtime/toolkit.js` host extension. Checked output/status transport
reuses canonical cleanup replay; the standalone opaque-token and aggregate
owned-byte arenas remain separate trust boundaries. The toolkit Web source
route uses the existing bounded snapshot/recheck/fresh-publication machinery.

Runtime carrier type checking lives in `interpreter/value_types.rs`; it retains
independent value/declaration checks and does not authorize source or HIR
admission. Typed collection evaluation stays in `interpreter/map_collections.rs`.

Retained workspace declaration and owner identity checks live in
`workspace_graph/shape_identity.rs`; the workspace source-boundary audit joins
that child with its parent so relocation preserves the checked contract.


### Scoped owned-vector field read boundary

`vec_field` and `hir/vec_field` own the reserved operation identity and the
independently declaration-authenticated field descriptor. Source verification
and both resolver paths omit the literal selector from runtime children;
`hir/validation/vec_field` independently checks live carrier paths, child order,
field identity, ownership and result mode. The source/HIR loan planners protect
the full Vec generation during index evaluation and through a view's last use.
`hir/byte_slice_provenance/vec_field` derives exact element/field/index metadata,
including named Str aliases and ordinary ranges. This metadata is boxed only
for scoped fields and charged by the declaration-index capacity census.

The cleanup builder and independent replay retain an ordinary zero-owned
CallCommit followed by the checked Vec/2 operation-failure edge. Extracted
`cleanup_plan/replay/expression_facts` owns the same operation/child inventory;
its private paid arena keeps full exact expression keys and call payloads in an
indexed AVL tree. Online duplicate selection follows the complete preorder
dispatch. Full replacement backing and caller work are paid before acquisition
or comparisons; successor indices preserve ordered receiving iteration. The
complete BTree producer and receiving controls remain independently executable
for source-bound parity. This carrier change grants no replay admission.
`hir/validation/upcast` and `hir/resolve_expr/finish` preserve existing class and
resolver stack checks while keeping module ceilings fixed.
`workspace_graph/callee_inventory` and the retained validation `scalar_link`
child retain their existing authority checks after extraction; textual owning
audits include every moved body.

`interpreter/string_slot` retains the same primitive String-slot backing and
releases dead references at independently validated caller transfer endpoints.
`native_emit/expression/vec_ops/string_slot` and `wasm/aggregate/string_slot`
use the existing authenticated leaf-read boundary without cloning an owner;
standalone/public borrowed export permissions remain unchanged.

`interpreter/vec_field` reads the staged carrier without semantic owner creation
or UTF-8 materialization. Native and Wasm lowering use their authenticated
existing layouts and borrowed leaf carriers. Checked semantic-cache v7 invokes
`project/incremental/snapshot/vec_field` to compare the fresh source-resolved
operation tree, including same-type selector substitutions; independent HIR,
loan, cleanup and graph validation remain separate obligations. Graph v75 is
selected only for this operation. Old public adapters and command profiles keep
their closed admission. [Scoped Vec Field Reads v1](SCOPED-VEC-FIELD-READS-V1.md)
owns the exact contract and pending executable gates.


The private fused interpreter receiver lives in
`interpreter/construction_fusion/selected.rs` and its execution child. It takes
only the sealed full-validation owner, funds flat invocation-local storage from
the active physical account, and publishes after canonical settlement. This
conformance receiver is separate from ordinary and retained Project selection;
its authored controls await consolidated qualification.

The pure HIR lifecycle preflight streams the exact borrowed call preorder via
`hir/inspection/calls.rs`. It lends current target result types, retains the
owned generic-proof substitution boundary, and appends lifecycle effects to
the existing ordered union. It does not retain a cloned call staging vector or
create a separate effect-set result for each call.
`function_scope/lifecycle/completed/inline_path.rs` owns one traversal's paid
16-entry borrowed active-identity carrier and its unchanged paid BTree spill.
The exact-root completion cache remains the enclosing collector's separate
owner. Full old collector and recursive lifecycle bodies remain independent
controls; byte equality and sticky payer authentication grant no admission.
Compiler forecasts and caller
prepayment remain conservative; this storage change supplies no validation or
execution authority and makes no application-fit claim.

Ordinary HIR call frames lend immutable current callee result/effect metadata,
and native Rust argument frames lend the exact import parameter slice. The
private `hir/validation/call_signature.rs` result view retains owned intrinsic
and generic-proof types. Frame payload observations count only owned variants;
retained declarations remain owned and charged by their existing caller. The
saved recursive validator and diagnostics are unchanged, as are the conservative
compiler forecast, inline frame-size assertion, and pure-validator boundary.

Function-local HIR effect membership borrows current declaration strings in an
ordered set. The private `validation/effect_keys.rs` adapter preserves exact
membership and diagnostics while the saved recursive oracle retains owned keys.
Set nodes still allocate; this change removes key text clones only and does not
change caller payment, forecasts, or the pure-validator authority boundary.

The private `hir/validation/path_label.rs` owns streamed expected child labels:
authenticated parent text, a static suffix and at most two decimal indices. Enter
frames and local binding probes compare exact bytes and checked lengths without
owned path buffers; call continuations borrow their authenticated parent. Full
header validation still precedes borrowing from the current expression identity.
Record-pattern nested traversal streams the root and exact ancestor indices
from its existing DFS continuation directory, with no second path directory. Saved full
owned iterative/recursive oracles and the exact frame-size assertion remain;
source-authored controls are pending execution as recorded in
[Borrowed continuation paths](HIR-BORROWED-CONTINUATION-PATH-V1.md).

`hir/validation/record_pattern/binding_path.rs` owns exact nested binding path
spelling over the current Fields continuations. The saved complete receiver in
`record_pattern/owned.rs` remains the record-admission owner for both saved full
main walkers. Production removes owned root, intermediate-field and nested-record
labels while retaining all field/type/fact/ownership checks, scope mutations and
original traversal bounds. Full source-audit joins and unexecuted parity/drop
controls live under the borrowed continuation-path contract.

The Rust facade v3 diagnostic representation owns dynamic messages with
`Cow::Owned` and privately borrows fixed compiler refusal literals. Public
constructors retain `Into<String>` semantics and owned capacity; explicit
`message_owned_capacity()` retains physical accounting in out-of-crate
receivers. Diagnostic encoding is independent of facade major negotiation.
[Embedding API v3](EMBEDDING-API-V3.md) owns this source-incompatible migration;
report vectors and dynamic output storage retain their existing owners.


Private source diagnostic recovery lives in `source_verify/recovery.rs`: borrowed
authored names are keyed by actual lexical scope ordinals and published only
after initializer completion. Existing checked binding/ownership checks and
valid function values retain precedence; detached closure scopes and per-arm
pattern markers preserve independent errors and exhaustiveness. Known annotation
refusals carry a separate expected-type view while all actual checked values
remain available to call ownership and loan checks. Complete independent receiving bodies live
in the test-only `recovery_legacy` tree; source-text audits join every child.
The ordinary directory has no replay-constructor payer and retains unpaid
storage; no verifier bound or phase allowance is changed.
[Scoped diagnostic recovery v1](SCOPED-DIAGNOSTIC-RECOVERY-V1.md) owns the exact
source-authored boundary and pending qualification.

Annotation recovery keeps `CheckedValue` and `Binding` as the real checked
carriers. A separate invocation-local borrowed refusal view explains selected
expected-type failures; it never becomes an inferred binding type, ownership
mode, place or loan. Annotation facts use exact borrowed AST identity and clear
on re-entry; lookup through blocks follows only the evaluated tail. Fixed call
and constructor results reset the view. Ownership and native capability checks
remain independent. The exact verifier frame layouts and source bounds are
unchanged; the extra directory nodes remain unpaid ordinary storage.

Annotation refusal views are limited to immutable bindings. Mutable assignment
flow keeps its full original diagnostics until a dependency join model exists.

HIR final-validation comparison/scratch ownership: `hir/nodes/import_result_type.rs`
borrows exact current native result type identities; `validation/callable_types/inline_frames.rs`
owns inline frames with unchanged Vec fallback. Nominal fact preparation now
borrows cache-key bytes; Array/scalar Function flag misses project full original
facts. Paid flag Storage initializes in a separate non-inlined miss constructor;
known leaves and exact cache hits retain the existing payer's sticky zero-byte
check. Complete original receivers and the fixed builder cap remain. The ordinary function loop lends one invocation-local empty typed continuation
owner from `hir/validation/frame_reuse` to the single expression dispatch kernel;
`continuation_frame.rs` owns the lifetime-bearing enum. Scope publication and
result removal precede returning backing. Fresh generic and nested-guard calls
use the same kernel without borrowing an active lease; complete predecessor
receivers remain test-only. The bounded
contract and pending qualification are in [HIR final-validation scratch v1](HIR-FINAL-VALIDATION-SCRATCH-V1.md).

`cleanup_plan/renewal_profile/ordinary/record_presence.rs` owns the phase-local
explicit-record predicate. The ordinary module-index factory pays its complete
ordered declaration prefix once; consuming collectors authenticate the exact
immutable declaration index before reuse and retain their full body checks.
The legacy collector still performs its original prefix. This removes repeated
discovery work within the existing allowance; it supplies no ownership or
runtime authority.

Late Agent identity construction lives in `hir/resolve_program/agent_identity`.
Both the explicit and ordinary analyzed resolver thread their existing identity
owner through this helper after the original function lowering and metadata
validation. Its payment authority covers only shared identity backing; Agent
metadata and other resolution storage keep their existing owners. The complete
frozen receiver remains a compiled independent test control. ARC and scoped-task
queries reuse held keys, with complete frozen model controls under their owning
unit harnesses.

Test-only cleanup construction telemetry lives in
`cleanup_plan/build/capacity_observation`. Standalone builder maxima and the
persistent construction overlap census are separate; each construction uses
a fresh local builder maximum and restores its enclosing observation scope
on success or refusal. The overlap sums local builder, full staged-plan and
attached-plan terms without feeding an earlier aggregate back into the model.
The complete original census and feedback expression remain compiled controls.
This is a component-model upper, not allocator high-water, RSS or budget proof;
legacy text-length and collection allowances remain explicit audit gaps.

Uncached resolved-core calls use `borrowed_leaf::Input::construct_transient`
for imported overlays. This owns only generated declaration backing and borrows
authored declarations through resolution and Drop. Cache-enabled calls retain
the affine receiving directories and their original terminal publication path.
The complete old imported constructor and full funding controls remain independent;
this storage distinction supplies no forecast discount or graph budget increase.

`hir/validation/variant_or/covered.rs` owns sorted borrowed variant-case coverage
for the iterative validator. Its carrier fits the original BTreeSet frame slot
and reuses prepaid continuation Storage for growth and speculative checkpoints.
Or-pattern checks retain lexical condition/alternative order; guarded candidates
are discarded and failed checkpoints preserve the prior root. The complete old
BTreeSet helper and old dispatch remain independent compiled controls.


`cleanup_plan/replay/shape_cursor.rs` owns the ordinary leaf collector's borrowed
Shape/Push/Pop event storage. Thirty-two events are inline; larger authored event
groups acquire ordinary paid fallible spill backing before construction and
reuse it across slots. Every group retains sticky zero-byte authentication.
The complete ordered shape dispatcher, projection clones, leaf indexes, work
limits and diagnostic checks remain in `replay.rs`. The complete previous paid
collector remains compiled in `allocation/tests/shape_before.rs`, beside the
older independent receiver. Exact full-body source projection, literal spill,
whole collector Drop and pending qualification controls are recorded in
`docs/evidence/cleanup-shape-cursor/HANDOFF.md`.

`cleanup_plan/replay/structural_control/calls/cursor.rs` owns the structural
call lookup's paid continuation storage. It grows at actual depth under the
original independent 514-slot ceiling. The full signature, parameter, transfer
and leaf validation receivers remain in `calls.rs`; the complete previous
lookup owner remains compiled beside its funding and parity controls.


`loan_plan/paid_cursor.rs` owns borrowed preorder discovery for the funded
candidate receiver. One pure full discovery preflight precedes the complete
alias/ownership pass and candidate inspection; its inline references and
prepaid spill remain held and reused through receiver Drop. Each actual cursor
visit consumes the same existing `WorkCounter` later used by plan construction.
No independent allowance, new depth cap or expression vector is introduced.
The full previous paid candidate and funded receiver remain independently
compiled for exact plan, work, priority and backing comparisons in
`paid_candidate_before.rs` and `paid_cursor/funded_before.rs`. Source-only
qualification restrictions and exact pending owners are recorded under
`docs/evidence/paid-loan-cursors/`.

`cleanup_plan/replay/expression_facts/receiving/helpers/matching.rs` owns the
ActiveBuilder non-latch exit region comparison. Its fully funded borrowed state
validates complete source and target ancestry before comparing the exact ordered
prefix. Both ordinary receivers use it; loop latches and other payers retain the
complete owning region receiver. The unchanged replay work account bounds all
walks. Whole-source predecessors and pending full-fixture qualification live in
[the comparison packet](evidence/borrowed-exit-region-match-v1/README.md).

`cleanup_plan/replay/branch_clone.rs` also owns the ordinary final-branch
prefix transfer probe. It permits moving an existing observation buffer only
when a bounded terminal-chain walk proves all remaining observations fit and
the avoided clone backing covers the full new control state. The original work,
materialization count, ordering and clone fallback remain; selected replay is
unchanged. Full predecessor custody and pending owning qualification are in
[the transfer packet](evidence/last-branch-prefix-v1/README.md).
The same owner can reserve less unused capacity for a continuing branch copy.
Its bounded shape proof covers the full linear continuation and the next fork's
final terminal suffix, preserving both flat observations and the existing final
transfer. The complete old clone census remains, and avoided backing must cover
the new probe state before selection. Unknown shapes keep the old capacity.
[The capacity packet](evidence/plan-branch-capacity-v1/README.md) records custody
and the distinction between focused checks and full fixture qualification.


`workspace_graph/tests/core_attempt_trace.rs` owns the opt-in current-thread
retry receipt used by the original identity retry test. The cfg(test) root hook
borrows the complete attempt result after the bounded attempt ends. Default
execution is silent; nested and unwinding scopes restore the prior flag. It
changes no production allocation, counter, quota or retry decision. Complete
source custody and focused evidence are in
[the retry receipt packet](evidence/core-attempt-receipts-v1/README.md).

`cleanup_plan/replay/skeleton_work/isolated_paths.rs` owns the ordinary
ActiveBuilder transfer eligibility for lexical paths outside Copy regions. The
original merger keeps each such path separate. The receiver pays its new frame
census after the unchanged work charge and retains the incoming bounded-capacity
vector; every other route keeps the full original merger. Complete predecessor
custody and focused versus hosted qualification are recorded in
[the isolated-path packet](evidence/isolated-skeleton-paths-v1/README.md).

This future integration retains that incoming route under `cfg(test)` only.
Production still uses the complete current `skeleton_work/merge_keys.rs`
receiver. Activation awaits a complete query census paid before formation and
qualification of the unchanged strict small-input controls; the incoming late
payment is not a production admission. No current-head saving is established.


Ordinary cleanup replay DAG constructors in
`cleanup_plan/replay/skeleton_work/ordinary_dag/frontier.rs` retain an immutable
checked pending bound per node and prepay a reusable Work-owned destruction
frontier before publication. The existing destructor and tail order remain the
owner of release behavior. Bound-fold, future edge-pop and node-release work use
the existing replay budget; ordinary low-work admission therefore changes.
Selected nodes retain their existing session policy and expose a conservative
immutable registered-edge bound to ordinary parents, whose actual excess
frontier capacity is paid in full. Legacy nodes and incoming legacy kinds after
constructor refusal retain their original allocating destructor. The independent
old node/kind/destructor and ordinary constructors remain compiled in the owning
test module; [the source packet](evidence/ordinary-dag-drop/README.md) records
the physical boundary and pending controls.

Scoped field-read source forms are retained by `src/hir/vec_field_origin.rs`,
resolved at ordinary calls and row projections, and independently reconstructed
by the traversal receiver and row census. The workspace source-site join lives
in `src/workspace_graph/record_traversal/field_origin.rs`; the outer Graph v85
layer lives in `src/graph/vec_field_origin.rs`. The source-only contract is
[Scoped Vec Field Source Forms v1](SCOPED-VEC-FIELD-SOURCE-FORMS-V1.md); this
metadata grants no authority and leaves backend operations unchanged.


The semantic workspace change, structural change and operations `reporting`
children own the affine typed caller forks. They reuse the authenticated read
and commit authorities; `workspace_report` retains the selected primary owner
when the original unlock diagnostic overrides its outward report. The original
Vec APIs remain independent compatibility receivers.

The ordinary replay status receiver owns the affine [complete status-source
case proof](STATUS-CASE-SOURCE-PROOF-V1.md). Independent complete HIR discovery
precedes its exact held-row reuse; it grants no payer or semantic admission.

The test-only `canonical_shared::main_unit_weight` namespace retains the complete
Main unit-weight closure receiver and its five original controls independently
of the modern retained canonicalizer. Its eleven source owners participate in
all three raw source inventories; their measurements describe that historical
receiver rather than the production route. The function-alias graph/Image
control compares real Project outputs against the complete immediate-old core.
The same paid retained-wrapper alias producer is selected on the first ordinary
uncached attempt as well as compact output attempts. Its provider AST borrow
ends at resolution; both routes retain owned resolved HIR. Cache-enabled calls
and invariant-rewriting programs retain the original constructor. This does
not change the conservative forecast, dynamic payments or failure limits.

Canonical empty-closure bookkeeping is invocation-owned by `empty_memo`.
Its cold admission retains the original receipt/binding boundary; warm auth and
unit id/publication use the one paid invocation `ClosureReceiving` destination,
without a second retained Diagnostic owner or an inner id Result. The ordinary
Memo/Retained receivers remain independent. Complete immediate2d4b controls are
compiled under `before_unit`; all new gates are pending execution. A bounded bitmap records only empty results; the
ordinary Memo and general weighted closure remain separate owners. Complete
prechange receivers remain compiled under the test-only `before_empty` tree.
The singleton incoming-state route stays in `path_join`: it runs the complete
validators and original scheduling tail while avoiding constructors used only
to group multiple states. Its full old route remains an independent test owner.
The test-only `path_join::main_single_groups` namespace preserves the complete
Main531 grouping producer, key constructors, prior boxed receiver and original
controls independently. Production keeps its direct singleton route; historical
Main measurements grant no production-cost or application-fit claim.
The `path_array` module owns known-minimum capacity selection at the first
actual output; its complete Main696 helper and four receivers remain independent
test-only controls.
The branch clone/push producer is owned inline by the existing cleanup plan
enumerator in `replay.rs`; its nested work/census/backing Results remain paid,
while the prior standalone helper and complete enumerator stay test-only controls.
The `final_output` module owns fixed receiving-layout payments for the exact
one-suffix HIR and two-edge/spare-capacity plan routes. The final output receives
its already-owned flat prefix; the original work, observation identity, suffix
extension and queue order remain. Full-capacity and other arities retain their
complete old loops. Independent immediate-old functions and the historical
inline-fusion footprint contract remain test-only; direct shipping observers
report retained capacities, removed buffers and complete Drop. No shared-history
representation or universal cost improvement follows from this transfer.
These NEXT changes are source-ready and await their focused executable gates;
no application-cap or universal physical-cost improvement is certified here.

Selected status reconstruction has an independent `status_construction/paid`
owner for complete requires/body/ensures traversal. Static refusals remain closed
labels; unknown-callee receipts retain their shared identity and acquire their
actual Atom controls only on that error path. `scalar_replay/records/paid` owns
borrowed-record shape checks, and `scalar_replay/paid_nodes` owns the complete
selected scalar cursor. Original record, status and scalar-body algorithms stay
available to ordinary replay and independent test drivers. Pure type-key math
is lexical in the paid record receiver, with no extra forwarding Result or
serialized-key authority. These owners do not cover inventory construction,
lexical certificates, schema adapters or path/factored child diagnostics.
The independent Maina3 `sequence_vector/main_a3` scope retains the complete
incoming vector helper, producer, predecessor and five original controls. Its
original borrowed Candidate and completed-minimum APIs are historical controls;
shipping sequence selection is lexical and preserves the first original work
frontier. `path_array_main8a` remains the independent historical finished-path
receiver; shipping completed capacity remains at its first output frontier.

The private #854 canonical interning component keeps same-comparison weighted states and signatures in prepaid ordered AVL arenas. Its borrowed query resolves every child identity before lookup, and only a missing signature receives an owning label/ID vector. Separate immediate-parent BTree receivers and complete source views remain test-only; scratch capacity, new owner controls and growth overlap are admitted on the original budget before acquisition. Qualification and application effects remain pending.

The selected lexical certificate receiving twin in
`cleanup_plan/replay/lexical_cert/paid.rs` and its `paid/storage.rs` child owns
closed certificate refusals and same-ledger primitive receiving. The original
certificate stays independent; borrowed chain/type/drop/boundary Diagnostics
remain explicit residual boundaries. Read-only scalar children use the
existing acquire bank where no Deferred exists in that call's own scope.

`cleanup_plan/replay/lexical_boundary/paid.rs` owns selected boundary admission
with lexical callback expansion. Selected certificate storage owns the paid region-chain array; its borrowed
chain query stays original. Original path-state boundary checking,
a deliberately error-swallowing boolean chain query, and type/schema children
remain separate original Diagnostic boundaries.

The compact HIR residual constructor uses the sanctioned lexical
`hir::resolved_residual_type!` macro. Fixed receiving admission precedes its
actual Box/Option/Self construction; old fallible Type producers retain their
original order. Its public raw model field grants no checked authority:
independent HIR validation/source/cleanup admission remains mandatory. Complete
Main7c opaque models and constructor/cache controls stay test-only independent.
[HIR residual construction v1](HIR-RESIDUAL-CONSTRUCTION-V1.md) owns that boundary.

`cleanup_plan/replay/selected_type_drop.rs` owns lexical selected type/drop
classification in the existing paid certificate caller. It preserves the
complete primitive/Option/Vec/current-flat query closure without new forwarding
Results or budget parameters. Original classifiers, oracle authentication and
ordinary dynamic diagnostics remain independently owned boundaries.

The joined test-source custody front uses fixed authenticated runtime tables for independent common, arena and Main12 inputs. A sealed final sibling owns only fixed paths, lengths and digests; both bulk90 selector arms normalize by their complete source identities before these views, while each arm retains truthful physical-source authority metadata. The original five-row, Main nine-row and Main twelve-row receiver controls remain separate, and the complete compiled earlier expression model is linked to its whole-source inverse. These test-only reads grant no compiler admission or production filesystem authority.

Main-f1's complete single-successor prefix helper, current sequencing receiver,
previous clone receiver and five original controls remain independently compiled
under cfg(test) in `cleanup_plan/replay/sequence_prefix.rs`. Shipping sequencing
keeps its earlier lexical single-successor transfer byte-for-byte: it already
moves the complete funded prefix and skips the clone for every sole suffix.
No optional helper argument/result boundary or fallback eligibility probe is
added to production. A complete corpus compares the real Main receiver with
this shipping path. Original path-array work preflight remains unchanged.

`lexical_boundary::Policy` directly owns the complete ordinary Diagnostic or paid Engine boundary-check algorithm. Its paid finalizer uses the same-ledger child bank and existing node primitive. `lexical_cert/paid/chains` expands the exact bounded selected borrowed walk; its intentionally or-false query adds no budget failure to swallow. Immediate-old whole path replay and ordinary checking remain independently compiled in tests.


The test-only `replay/sequence_prefix/main24` namespace retains Main24’s complete borrowed-probe/current receiver and the preceding complete fallible wrapper, each with its original controls. The shipping replay keeps its lexical single-successor transfer and does not acquire the later-admitted Main24 probe carrier. Main24 source tables are separate aliases; historical allocation comparisons remain bound to their named representations.
Shipping `cleanup_plan/replay.rs` retains its original lexical sole-suffix
transfer. Active multi-suffix prefixes use one paid remaining-iterator frame,
clone earlier siblings in canonical order, and may move the final complete
prefix without an empty replacement. The first and last original clone work
debits precede their optional metadata payments. Every surviving clone,
extension, owned-source and publication keeps its work and materialization.
Eligibility includes all optional receiving controls and the same next growth
target or available spare backing. Per-prefix metadata can cost more than the
avoided clone; no universal reservation or capacity improvement is claimed.

`skeleton_work/prefix_fusion` removes the tuple/slice split and extra
previously constructed earlier-sibling iterator. A compile-time layout inequality
uses those removed receiving roles to fund one first-sibling eligibility probe
under the unchanged split charge. Only an ordinary live builder with sufficient
existing extension work and a sufficiently large flat prefix/nonempty flat
suffix can acquire new fusion controls. Its sole final backing has the old
clone-then-growth capacity and is acquired after the old extension-work frontier;
there is no intermediate clone backing. Declined and subsequent siblings keep
the complete old clone/extension receiver. The independently compiled frozen
whole sequence, full preimages, physical owner/Drop and byte/work controls live
beside the source packet in `docs/evidence/ordinary-prefix-fusion-20261017`.
All executable qualification and application receipts remain pending.

Finished HIR conversion performs the original first output construction,
work debit and materialization before lexical count/capacity payments.
The known-empty destination needs no capacity probe. The final power-of-two
backing is acquired only when the count covers all optional controls;
subsequent pushes and growth retain their existing receivers.

Main8a's complete helper, current/previous sequencing receivers, completed
capacity constructor and every original control remain independently compiled
in test-only `sequence_prefix/main8a` and `path_array/main8a` scopes. Shipping
nominal context pays its literal receiving layout in `source_schema::select`
before forming its three borrowed fields; Main8a's complete `Types::new`
constructor and original controls remain independently compiled. Authenticated
lookup keeps the local emitted view and conservative profile fallback.

The reconciled Maina3 vector route uses a lexical first-item view in the owning
sequence function. Original first work precedes optional selection; a false
selection consumes that work once and continues the original output growth.
One persistent empty observations scratch transfers each active slot through the
unchanged owned extension, including general DAG suffixes. Counted swap argument
receiving is prepaid cumulatively; no whole-path or per-slot default replacement
is constructed. The complete
Main vector helper and its original tests are independent historical controls.
Eligibility and new receiving costs are explicit; executable qualification and
unfavorable/common-case cost observations remain pending.


The reconciled Main44 sequencing minimum lives in
`cleanup_plan/replay/path_array/sequence_minimum.rs`. Its lexical macro owns
only the first active multi-suffix output's extra query: the original owned
path, work debit, materialization, existing capacity fee and checked old
capacity precede the additional receiving payment. The original held suffix
iterator proves S - 1 without another header traversal. Checked P + S - 1 can
select a larger capacity only when removed vector backing covers the complete
additional conservative typed control charge. Failed/no-saving probes retain
their charge; stopped-first, single-successor, empty, small and subsequent
outputs keep their existing push receivers. The complete immediate shipping
predecessor remains compiled beside field/work/growth/Drop and finite-budget
controls. Main44's complete independent implementation and original assertions
live in `path_array/main44`; neither source domain changes cleanup semantics,
the builder cap, or the shipping general-DAG vector/final-suffix transfers.
Execution qualification and net application receipts remain pending.

The #765 private-authority roots scratch receiver lives in
`workspace_graph/expected_projection/private_layout/authority_invocation/scratch`.
Its invocation-paid Vec retains backing across sequential complete consumers;
exclusive RefMut guards clear logical roots/DFS frames at Drop and retain no
current-HIR verdict. Exact source/map/caller and active-ledger binding precede
reuse. The original owning Invocation, PrivateTypes and complete prior consumers
remain independently compiled. New controls and ordinary fallback widening can
increase tiny-case debit; execution and application impact remain pending.

`canonical_shared/empty_signature.rs` owns the finite actual carrier census for
empty canonical signatures. The lexical Exit branch authenticates the same
held receiver and zero-length signature vector, then inserts the real empty
key without a borrowed child query/Zip. The full immediate receiver remains
compiled in `before_empty_signature.rs`; wider paths and all original work,
preflight and sticky failure rules remain intact. Qualification is pending.
