# Unified CLI v1: `review`, `verify`, `agent`, `query`, `package`, `add`, and `fetch`

Status: implemented bounded profile; **HOSTED GREEN** under the
[v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md). Historical local,
authoring-time, ignored, device/simulator, or separately provisioned evidence
below retains its narrower scope; public promotion, registry publication and
broader product completion remain separately gated.

Audience: SEMAPRAX users, coding agents, editor and tooling authors, and
compiler contributors.

## Purpose

The 1.0 CLI gives public workflows one `semaprax` binary and a short verb list.
Each verb selects an existing compiler capability and delegates to it. The
verbs add neither semantic validation nor authority.

## `semaprax review`

```sh
semaprax review <file> <patch.spatch>
semaprax review <project> <transaction.json> [--evidence]
```

The first form remains the byte-preserved Bounded Semantic Review v1 workflow.
The additive Project form authenticates the selected Project for the complete
invocation, derives one process-local `SemanticWorkspaceSnapshot`, and passes the
transaction file's exact bytes to `validate_transaction`. The transaction must
therefore be the canonical, revision-bound closed Universal Semantic
Transaction v1 envelope; stale, malformed, noncanonical, unsupported, and
oversize inputs retain the transaction kernel diagnostics, while the snapshot's
active-generation precheck owns stale revision `SPX-G530`.

Ordinary success prints the exact `SemanticTransactionArtifacts::review()`
bytes. `--evidence` prints the exact
`SemanticTransactionArtifacts::evidence()` bytes, which digest-bind the intent,
impact, review, and complete validation result. The adapter introduces no
wrapper or competing result schema. The grammar is closed: `--evidence` is the
only option, is admitted only once and only on the Project form, and no stdin,
implicit transaction construction, or old-revision retrieval is admitted.

This workflow reads explicitly selected local inputs and derives an in-memory
candidate. It does not change source, write a candidate or cache, stage, apply,
commit, publish, pivot `ACTIVE`, approve a change, or grant reusable authority.
The evidence is proof data, not permission. It is not a daemon, shared service,
transport, editor session, behavioral-equivalence proof, runtime execution, or
general transaction algebra; Universal Semantic Transaction v1's operation and
canonical-source limits remain unchanged.

## `semaprax verify`

```sh
semaprax verify <subject> <change> <capsule.json>
semaprax verify <manifest> <image.json>
```

For these evidence routes, the last operand is always the capsule to replay. The front reads it once,
takes its top-level string `schema`, and selects the verifier that owns that
schema for that operand count. It then hands the same paths, unchanged and in
the same order, to that verifier, which re-reads and independently replays
them exactly as the long-form route does. The receipt is the verifier's own
bytes; the front never rewrites, wraps, or summarizes it.

| Capsule schema | Operands | Verifier |
| --- | --- | --- |
| `semaprax.semantic-patch-evidence.v1` | `<file> <patch.spatch> <capsule>` | `verify-patch-evidence` ([Semantic Patch Evidence v1](SEMANTIC-PATCH-EVIDENCE-V1.md)) |
| `semaprax.semantic-patch-evidence.v2` | `<file> <patch.spatch> <capsule>` | `verify-patch-evidence-v2` ([Semantic Patch Evidence v2](SEMANTIC-PATCH-EVIDENCE-V2.md)) |
| `semaprax.semantic-workspace-patch-evidence.v1` | `<root> <patch.wspatch> <capsule>` | `verify-workspace-patch-evidence` ([Semantic Workspace Patch Evidence v1](SEMANTIC-WORKSPACE-PATCH-EVIDENCE-V1.md)) |
| `semaprax.workspace-semantic-change-evidence.v1` | `<root> <proposal.json> <capsule>` | `verify-semantic-workspace-change-evidence` ([Semantic Workspace Change v1](SEMANTIC-WORKSPACE-CHANGE-V1.md)) |
| `semaprax.workspace-semantic-structural-change-evidence.v1` | `<root> <proposal.json> <capsule>` | `verify-semantic-workspace-structural-change-evidence` |
| `semaprax.semantic-workspace-operations-evidence.v1` | `<root> <proposal.json> <capsule>` | `verify-semantic-workspace-operations-evidence` ([Semantic Workspace Operations v1](SEMANTIC-WORKSPACE-OPERATIONS-V1.md)) |
| `semaprax.agent-graph.v1` | `<definition.json> <profile.json> <graph.json>` | `agent_definition::verify_agent_graph_bundle` ([Language-Native Agent Object v1](LANGUAGE-NATIVE-AGENT-OBJECT-V1.md)) |
| `semaprax.semantic-workspace-image.v1` | `<manifest> <image.json>` | `project-image-verify` ([Semantic Workspace Image v1](SEMANTIC-WORKSPACE-IMAGE-V1.md)) |

The agent graph bundle is the one route without a long-form command. On
success it prints one receipt line:

```json
{"schema":"semaprax.agent-graph-verification.v1","agent_id":"...","definition_digest":"sha256:...","graph_digest":"sha256:...","verified":true,"authority":false}
```

The identities and digests come from an independent recompilation of the
definition after the bundle comparison passed; the receipt asserts equality of
bytes, not fitness of the agent.

### Fail-closed selection

Selection happens before any verifier runs, so a rejected capsule leaves no
verifier receipt and no side effect:

| Code | Meaning |
| --- | --- |
| `SPX-V201` | The capsule's schema is admitted for no verifier at this operand count. The message lists the schemas admitted for that count. |
| `SPX-V202` | The capsule cannot be read, exceeds 16 MiB, is not a JSON document, or has no top-level string `schema`. |

A capsule whose schema selects a verifier but whose contents that verifier
rejects produces exactly the long-form route's diagnostics and status; the
front adds nothing. The grammar is closed: two or three operands, none empty
and none starting with `-`; anything else exits with status two.

### Non-claims

`verify` performs no verification itself, does not authenticate the capsule
beyond reading `schema`, does not apply, publish, or lock anything, and does
not introduce a new evidence format. Evidence capsules still carry no
authority ([AGENTS.md](https://github.com/wavect/semaprax/blob/main/AGENTS.md)); a passing `verify` is proof data for the
route that owns it, nothing more.

### Inspect the locked contract source

`semaprax verify --contract-source semaprax.toml` prints the checked scalar
entry as a `semaprax.contract-source.v1` JSON object with `authority` set to
`none`. Its `project` binding is the one used by locked scalar proofs.
The `source` field discloses the projected application and provider code.
It is intended for local tools such as [backend replay](../scripts/verification_audit/BACKENDS.md).
The command requires the existing valid lock, validates the projected graph
and rechecks the held inputs before returning. It runs no solver or backend.
Refusal exits 2. A successful projection alone proves no contracts.

### Find a body for a fault trial

`semaprax verify --fault-targets FILE` takes one module or the locked
scalar `semaprax.toml`. The output is `semaprax.fault-targets.v1` with
`authority` set to `none`, SHA-256 of exact source bytes in `source`, graph
`revision` and `targets` sorted by declaration ID. Each row gives the explicit
`id` and UTF-8 byte offsets from `start` inclusive to `end` exclusive for
the braced body. For a project the offsets cover the contract projection
and the response also includes the `project` binding. The source limit is
1 MiB and the response limit is 4 MiB. Refusal exits 2. Discovery alone
does not establish eligibility for a proof. See [body selection](../scripts/graph_review/VERIFY-CONTRACTS.md#choose-a-body-by-stable-id)
and [coverage by generic instance](../scripts/graph_review/VERIFY-CONTRACTS.md#challenge-a-generic-implementation).

### Verify contracts in one source module

```sh
semaprax verify --contracts FILE --solver ABSOLUTE_PYTHON_WITH_Z3 --scratch EXISTING_DIR [--full|--explain] [--replay RECEIPT] [--timeout-ms N] [--list-laws | --variant-induction | --record-rank FUNCTION_ID FIELD_ID ...] [--exercise [--exercise-limit N] [--exercise-seed N] | --faults MANIFEST] [--strict-coverage]
```

Select a trusted absolute Python executable with `z3-solver==5.5.0.0`
and an existing private scratch parent. The compiler carries its own
checker and performs no dependency downloads or PATH lookup. To install the
solver from a pinned local wheel or diagnose an environment, see
[solver setup](SOLVER-SETUP.md). The default
JSON summary lists functions and their verification status. Use `--full`
for a replayable report and `--replay RECEIPT` to compare a fresh report
against the exact prior bytes before printing the requested projection.
Use `--explain` to include up to eight replayed failures in the summary.
These can disclose input values. The verifier process has a 120,000 ms
deadline by default. Set `--timeout-ms` to an integer from 1 to 300,000.
A timeout or oversized response exits 2 without publishing a proof.

Use [`--faults MANIFEST`](../scripts/graph_review/VERIFY-CONTRACTS.md#check-whether-contracts-reject-known-bugs)
to check known incorrect bodies against proved scalar contracts. Works on
standalone and locked scalar entries. `--strict-coverage` requires a
rejected fault for every concrete proof root. A surviving fault exits 4.
Use this mode separately from exercise, list laws and record ranks.

Use [`--exercise`](../scripts/graph_review/VERIFY-CONTRACTS.md#check-proofs-against-the-interpreter)
to compare predictions with the interpreter. Supported inputs include
scalar countdowns, flat records and flat Copy variants. Acyclic records
can carry `i64`, `bool`, `string` and an `Option` of any of these types.
The runtime witness limit is 256 UTF-8 bytes per text field. Scalar roots
in the same module also receive their own coverage rows.
A pure unary function taking an `i64`, a `bool` or a flat tuple of these
types can [return a tuple](TUPLES-V1.md#prove-the-order-of-a-result).
The receipt includes each field ID and its expected value in order.
For a recursive Copy variant module, `--variant-induction` selects the same
guarded induction engine as the graph checker. Repeat that option on replay.
It applies to standalone modules and excludes list laws, record ranks and
fault injection. `--exercise-limit N`
sets a total of 1 through 128 executions, default 32. `--strict-coverage`
requires coverage of each proved concrete function. A disagreement exits 3.
Exercise and list laws are separate profiles.

Add `--exercise-seed N` to mix reproducible property samples with boundary
cases. Use a canonical unsigned decimal integer from 0 to 18446744073709551615
and repeat it on replay. The full receipt and summary bind the seed as a
decimal string, sampling policy and digest of the compiler's draws.
Preconditions, proof scope and execution limits still apply.

Use [`--list-laws`](../scripts/graph_review/VERIFY-CONTRACTS.md#prove-map-and-filter-lengths)
to check length and capacity for concrete map and filter calls. This option
has separate summary and receipt schemas and excludes `--record-rank`.
Use the same option for replay.

For [mutually recursive record functions](../scripts/graph_review/VERIFY-CONTRACTS.md#choose-rank-fields-for-a-recursive-group),
repeat `--record-rank` with the explicit function and field IDs for each
member. Field order within each function sets lexicographic priority.
Use the same selections for replay.

| Exit | Meaning |
| --- | --- |
| 0 | Proved within the reported scope |
| 2 | Refused input, tool error or stale receipt |
| 3 | Refuted |
| 4 | Incomplete, including unsupported declarations |

[Contract verification](../scripts/graph_review/VERIFY-CONTRACTS.md)
describes the admitted profiles. The result carries no authority and
covers only the checked module and the listed obligations.

## `semaprax agent`

```sh
semaprax agent inspect <definition.json> [--profile]
semaprax agent client <semaprax.toml> --agent <stable-id> [--proposal <file>]
semaprax agent run <definition.json> <task.json> <transcript.json> [--evidence|--trace]
semaprax agent replay <definition.json> <task.json> <transcript.json> <evidence.json>
```

These commands inspect supplied documents or a selected Project. They
grant no provider, tool, process, network, clock, approval or publication
authority to the program.

`client` reads an authenticated Project revision, finds the declared agent
and derives its Proposal schema from the linked program. The JSON result
contains the definition, Proposal schema and structured output schema.
The optional `--proposal` validates the exact bytes with the native decoder
before emitting the same result. Decoding gives no tool authority. See
the [browser agent](../examples/browser-agent/README.md).

`inspect` compiles a canonical AgentDefinition v1 document through
`agent_definition::compile_agent_definition` and prints the deterministic
AgentGraph v1 canonical JSON (the compiler's projection, including its
terminal LF), or the byte-preserved Agent Runtime Profile v1 projection with
`--profile`. Diagnostics are the agent compiler's own (`SPX-G501`,
`SPX-G502`); an unreadable file reports `SPX-I001`.

`run` compiles the definition, derives its Runtime v1 profile, and executes
one canonical `semaprax.agent-runtime-task.v1` document through the bounded
runtime against a scripted host. The host is the transcript:

```json
{"schema":"semaprax.agent-runtime-transcript.v1","policy_epoch":7,
 "provider":[{"disposition":"succeeded","response":"{\"schema\":\"semaprax.agent-runtime-action.v1\",...}\n"},
             {"disposition":"definitely_not_started"},{"disposition":"failed_uncertain"}],
 "tools":[{"result":"{\"value\":\"alpha\"}"},{"result":null}]}
```

Provider attempts and tool invocations consume the two arrays in order; a
succeeded attempt streams its `response` bytes, an exhausted provider script
answers `failed_uncertain`, and a `null` or exhausted tool script fails the
invocation. Elapsed time is always zero and the policy epoch is the
transcript's, so every observation the runtime makes is a function of the
three documents and the run is deterministic. The transcript is a closed
object of at most 4 MiB and 256 entries per array; anything else reports
`SPX-V221`. By default `run` prints one receipt line naming the agent, the
terminal status (`completed`, `cancelled`, `deadline_exceeded`,
`budget_exhausted`, `provider_failed`, `tool_failed`, `policy_rejected`), the
final message or `null`, and the trace and evidence digests; `--evidence`
prints the canonical `semaprax.agent-runtime-evidence.v1` document instead and
`--trace` the `semaprax.agent-runtime-trace.v1` document. A run that ends in a
runtime failure status is still a successful invocation; only rejected input
documents exit with status one.

`replay` re-runs the same three documents and requires the recomputed evidence
to equal the supplied capsule byte for byte, printing a
`semaprax.agent-replay-receipt.v1` line with `verified: true`; any difference
is `SPX-V222`. Nothing in the capsule is trusted, so a replay proves that this
compiler, this definition, this task, and this transcript produce exactly this
evidence.

`resume` and `reconcile` are not admitted: the runtime's non-claims exclude
durable memory, persistence, recovery, and resume, and the verb rejects them
with a usage error that names the three admitted forms.

## `semaprax query`

```sh
semaprax query <file|project> [--kind <kind>[,<kind>]] [--name <text>] [--id <prefix>]
                      [--effect <effect>] [--calls <stable-id>] [--called-by <stable-id>] [--json]
```

`query` selects declarations of one checked module or one authenticated
Project from the documentation model of
[Documentation Projection v1](DOC-PROJECTION-V1.md). Every match carries the
identity and canonical signature `doc` renders. A Project match additionally
names its canonical source path, module, and source revision, while the result
binds the exact Project and semantic-graph revisions. Filters are a conjunction:

| Filter | Holds when |
| --- | --- |
| `--kind` | the declaration's kind is one of the listed kinds: `record`, `variant`, `class`, `method`, `resource`, `interface`, `protocol`, `session_protocol`, `implementation`, `function` |
| `--name` | the display name contains the text |
| `--id` | the stable identity starts with the prefix |
| `--effect` | the declaration's `uses` clause names the effect |
| `--calls` | the declaration calls the named persistent callable |
| `--called-by` | the named persistent callable calls the declaration |

Call relations come from the persistent call index that `impact` and the
use, so `--calls` is "semantic references" by stable identity, not a text
search. Project queries use the already authenticated cross-file graph and the
checked modules, so a library declaration can name callers in its own, entry and
test modules without reading the full graph. Without `--json`, a file query prints kind, identity, and
canonical header; a Project query prepends the owning path. `--json` prints
`semaprax.query.v1` for a file or `semaprax.project-query.v1` for a Project.
The Project result includes its revisions and each match's path, module, source
revision, kind, identity, name, persistence, signature, location (the one-based
line and column followed by the start and end byte offsets of the name token,
encoded as a four-integer array to keep the Project result compact), effects,
callees, and callers. The VS Code adapter's go-to-declaration, callers, and
code-lens features use the single-file route
([VS Code adapter](VSCODE-SAVED-SOURCE-ADAPTER-V1.md)).

The [fourth review](RATTLE-FOURTH-REVIEW.md) records the branch checks for escaping and comment-preserving Project revisions.

Text emits exactly one LF-terminated row per match with three tab-separated
fields for a file and four for a Project. In text fields literal backslashes
are doubled before control and directional characters are escaped as in
`diagnostic::terminal_field`. For example, an embedded tab becomes `\t`
and the two literal characters backslash and t become `\\t`. The header
begins after the entire generated identity annotation, including any
embedded newlines. JSON strings retain their decoded values. The Project
source revision covers the authenticated canonical bytes including comments.
A standalone documentation revision covers the canonical program alone.

The query fails closed rather than matching nothing: an unknown kind reports
`SPX-V211`, and an unknown `--calls`/`--called-by` identity reports `SPX-V212`.
`SPX-V213` names an impossible mismatch inside an already authenticated Project
query. A file query still follows no `use` lines and still requires a standalone
checked module; Project inspection must select its directory or manifest.
Neither route performs writes or grants source authority.

## `semaprax package`

```sh
semaprax package quality FILE --target <native|wasm> --json
semaprax package catalog --out DIR --issued N --expires N SUBJECT... [--command FILE]...
semaprax package command install DEST PACKAGE@X.Y.Z NAME --entry ID --target native64 [--allow-capability NAME]... (--directory DIR | --registry HTTPS_ORIGIN) --pin sha256:HEX --at N [--ca-der FILE] [--allow-network]
semaprax package command inspect DEST NAME [--receipt sha256:HEX] [(--directory DIR | --registry HTTPS_ORIGIN) --pin sha256:HEX --at N [--ca-der FILE] [--allow-network]]
semaprax package command upgrade DEST PACKAGE@X.Y.Z NAME [--receipt sha256:HEX] --entry ID --target native64 [--allow-capability NAME]... (--directory DIR | --registry HTTPS_ORIGIN) --pin sha256:HEX --at N [--ca-der FILE] [--allow-network]
semaprax package command remove DEST NAME [--receipt sha256:HEX]
semaprax package search QUERY (--directory DIR | --registry HTTPS_ORIGIN) --pin sha256:HEX --at N [--ca-der FILE] [--allow-network]
semaprax package install PROJECT PACKAGE@X.Y.Z --out NEW_DIR (--directory DIR | --registry HTTPS_ORIGIN) --pin sha256:HEX --at N [--ca-der FILE] [--allow-network] [--advisories DIR --root-pin sha256:HEX]
semaprax package audit PROJECT --advisories DIR --root-pin sha256:HEX --at N [--first-use]
semaprax package subject FILE --version X.Y.Z [--minimum-compiler SEMVER]
semaprax package instances <manifest> <template-id> [--require <instance-id>] [--page-size N] [--cursor <cursor>]
semaprax package report <file> [--max-bytes N]
semaprax package lock <subject.json>... [--max-bytes N]
semaprax package resolve <subject.json>... --require <package>:<range> [--require ...] --target <native64|wasm32> [--allow-capability <capability>]... [--max-bytes N]
```

Use the [source catalog workflow](PACKAGE-SOURCE-CATALOG-V1.md) for a
fresh consumer. Choose an independent raw index digest and a trusted time
in Unix seconds. Only the HTTPS form requires and accepts `--allow-network`.
`install` creates a new locked project. It exposes no package executables.
Only [`package command`](PACKAGE-COMMANDS-V1.md) installs a declared command,
by name and with an explicit grant.
[`package audit`](PACKAGE-ADVISORIES-V1.md) checks an existing lock against
signed advisories offline.

[`package quality`](PACKAGE-PUBLISH-V1.md#inspect-a-package-before-publication)
reports repeated text prepends and target blockers from a checked source
package. A successful command emits the decision, including refusals. It
runs neither tests nor application code.

`package subject` packages one self-contained source file as a verified
[Subject v3](OFFLINE-SEMANTIC-PACKAGE-LOCK-V3.md). It derives the package
name from the checked module and uses the caller's exact version. The
[Report v2](PACKAGE-REPORT-V2.md) includes the canonical source. The
command supplies empty dependency and capability lists and emits exact
envelope bytes on stdout without a final newline. Redirect them to a
fresh file. With `--minimum-compiler` the command emits a
[Subject v4](OFFLINE-SEMANTIC-PACKAGE-LOCK-V3.md#subject-v4-minimum-compiler)
that carries that explicit SemVer requirement. Use these subjects with
`semaprax resolve` and Project commands. The command performs no
publication or dependency acquisition.
See [import a generic function](PROJECT-DEPENDENCIES-V1.md#import-a-generic-function)
for a working example.

`package instances` reads a directory or manifest and emits the existing
[function instance inventory](SEMANTIC-IMAGE-FUNCTION-INSTANCES-V1.md)
as one JSON line. The CLI default is 32 rows per page with a 1 MiB ceiling.
Use a page size from 1 to 128 and pass the previous `next_cursor` with
the same page size. Selection covers retained instances, including test
code. Use `--require` with an exact `instance_id` to require membership
in the linked entry program for that template, independently of the page.
A missing template or required instance gives `SPX-G227`. An out-of-range
page size gives `SPX-G228` and a stale cursor gives `SPX-G229`.
Verify the project lock explicitly when using a pinned deployment.

The original `report`, `lock` and `resolve` subcommands each use their
long-form command (`package-report`, `package-lock`, `package-resolve`)
with the same operands and return its stdout, stderr and status. The
grammar, bounds and diagnostics of [Package Report v1](PACKAGE-REPORT-V1.md),
[Offline Package Lock v1](OFFLINE-PACKAGE-LOCK-V1.md), and
[Offline Package Resolver v1](OFFLINE-PACKAGE-RESOLVER-V1.md) are unchanged.
The usage recovery hint printed after a rejected invocation names the verb
as typed (`semaprax package --help`), which is the one line that differs from
the long form. A missing or unknown subcommand exits with status two before
any route runs.
`add` and `fetch` are not admitted by this revision.

## `semaprax add`

```sh
semaprax add <dir>|semaprax.toml <package> <range> [--external]
```

`add` appends one `[dependencies]` row to a Package Manifest v1 table manifest
([Package Manifest v1](PACKAGE-MANIFEST-V1.md)). It parses the manifest,
inserts the row in strict byte order, renders the canonical table layout, and
re-parses the result before its one write, so a rejected package identity or
range surfaces as the manifest's own `SPX-J100` and the file is untouched. A
frozen `semaprax.project.v*` manifest has no `[dependencies]` table and is
rejected with `SPX-J127`, which names `project-scaffold --layout tables`; a
dependency already present is also `SPX-J127`.

`add` writes no row that `check` would refuse: the name must be a bundled
`std.*` package whose range admits 0.1.0, or an ordinary package already listed
under `[dependency-sources]`. Anything else is `SPX-J121`, with the nearest
bundled name or the available version, and the file is untouched.
`--external` declares an ordinary package before its subjects exist, so that
`fetch` and `resolve` can select it; `check` accepts it once
`[dependency-sources]` lists it. The flag never admits an unknown `std.*` name
or an unsatisfiable bundled range. `add` fetches, resolves,
and contacts nothing; the next steps stay explicit (`fetch`, then `resolve`).

## `semaprax fetch`

```sh
semaprax fetch <cache-dir> <subject.json>...
semaprax fetch --lock <lock.json> <cache-dir> <subject.json>...
```

`fetch` is the caller-populating step [Project Dependency Resolution v1](PROJECT-DEPENDENCY-RESOLUTION-V1.md)
leaves outside the compiler's implicit actions. Each operand is a Semantic
Package Subject-v3 envelope file (at most the resolver's subject size). Every
subject is independently replayed through the same verifier the resolver uses
before anything is written; its cache address is `<hex>.json` for its own
`digest` `sha256:<hex>`. An operand that fails replay, carries a non-canonical
digest, or would overwrite an entry holding different bytes rejects the whole
run with `SPX-J128` before any write; an identical entry is reported as
`present`. The cache directory is created when missing and may not exceed the
resolver's 64-subject bound. One receipt line is printed:

```json
{"schema":"semaprax.fetch-receipt.v1","cache":"cache","subjects":[{"package":"examples.meaning","version":"1.0.0","digest":"sha256:...","state":"added"}]}
```

`fetch` reads only the paths it is given. Its optional `--lock` form
independently verifies that the exact Lock-v3 file replays the complete
subject-byte set before it creates any cache entry. A stale lock, substituted
valid subject, or tampered content-addressed entry is refused without a
cache-key or byte substitution. It performs no network access, registry
lookup, version selection, signature/trust verification, or build; `resolve`
remains the only reader of the cache and still replays every subject itself.

The additive lock-bound host implementation uses held-directory operations on
Linux, Android, Apple Unix hosts and Redox; other hosts refuse with `SPX-J128`
before cache effects. Relative and absolute paths, `.` and descriptor-relative
`..` traversal are admitted; symlink path components and symlink inputs are
refused. The selected cache must be caller-owned and not group/world writable.
Its ordinary cooperative directory lock (or the deepest existing parent's
lock for a new cache) is acquired before replay. Missing directories are
created relative to that held authority only after replay; retained input
handles are checked against their names and exact bytes before creation.

All missing subjects are written and settled under exclusive `.fetch-stage-*`
names before any digest name is published. Those names are not resolver
`.json` inputs. Publication uses descriptor-relative no-replace renames, then
checks held identities, exact bytes and the directory chain before producing
`semaprax.fetch-receipt.v2` with `lock_binding: true`. `present` means the exact
entry was held during preflight; `added` means this invocation published it.
A competing new destination is refused, even when its bytes match.

This is not atomic multi-file visibility. An I/O or interference failure can
retain stages and a published prefix; failures after any publication explicitly
report partial/uncertain completion and print no success receipt. There is no
pathname rollback or automatic deletion. A retained `.fetch-stage-*` entry
blocks subsequent lock-bound fetches until the caller explicitly reconciles
the cache. The directory lock coordinates cooperating writers only: the host
must exclude uncooperative same-principal namespace/content mutation during the
invocation. Path and byte rechecks detect interference but do not turn advisory
locking into protection against a malicious process with the same credentials.
The existing unlocked fetch form does not acquire this stronger host contract.

## Guided help

The guided page lists `review` and `verify` under `Change by meaning`, `query`
under `Inspect meaning`, and `agent inspect` under a new `Agents` group;
`package`, `add`, and `fetch` appear in the exhaustive catalog only. Both
capability pages stay within the 2048-byte bound of [Guided CLI Help
v4](CLI-HELP-V4.md); the shapes and several summaries were shortened to make
room, and the exhaustive catalog remains the grammar authority.

## Executable gates

- `tests/workspace/unified_review_cli.rs` (workspace harness): the Project form
  prints the exact transaction review and evidence artifacts and leaves every
  input byte unchanged; noncanonical and stale transactions retain kernel
  diagnostics; unknown, repeated, and misplaced options fail as usage; scoped
  help pins both forms. The existing semantic harness continues to pin the
  single-file form's exact API bytes plus one LF.
- `tests/semantic/verify_front.rs` (semantic harness): for patch evidence v1
  and v2, workspace patch evidence, semantic workspace change evidence, and a
  project image, the `verify` receipt is byte-identical to the long-form
  route's; a v2 capsule handed to the v1 subject reproduces the owning
  verifier's rejection exactly; wrong operand counts, foreign schemas,
  schema-less documents, non-JSON, and missing capsules fail closed with
  `SPX-V201`/`SPX-V202` and no stdout; the source is unchanged afterwards.
- `tests/agent_runtime_v1/agent_inspect_cli.rs` (agent runtime harness):
  `agent inspect` prints the exact AgentGraph v1 bytes and, with `--profile`,
  the exact profile bytes of the library compiler; `verify` over the
  definition, profile, and graph prints the receipt with the pinned digests; a
  tampered graph fails with `SPX-G503`; `agent run` follows a tool-then-final
  transcript to a `completed` receipt, prints deterministic evidence and trace
  documents, reports an exhausted script as `provider_failed`, and rejects
  malformed transcripts with `SPX-V221`; `agent replay` verifies the printed
  evidence and rejects a tampered capsule with `SPX-V222`; `resume`,
  `reconcile`, and malformed grammars exit with status two.
- `tests/projections/query_projection.rs` (projections harness): filters
  select by kind, name, identity prefix, effect, callers, and callees on the
  committed examples; authenticated Project queries find library declarations,
  owning paths and cross-file entry/test callers while a raw library file keeps
  `SPX-T105`; the exact calculator result stays below 1 KiB, 256 lexical units,
  and one eighth of its full Project graph; directory and manifest selectors
  print the library's same one-line JSON; unknown kinds and identities fail
  closed with `SPX-V211`/`SPX-V212`; malformed grammars exit with status two.
- `tests/offline_package/package_namespace.rs` (offline-package harness):
  every `package` subcommand's stdout, stderr, and status equal its long
  form's, and a missing or unknown subcommand exits with status two.
- `tests/project/add_fetch_v1.rs` (project harness): `add` appends
  byte-sorted rows that re-parse canonically through both operand forms and
  leaves the manifest untouched on duplicate, grammar, frozen-layout, and
  missing-file rejections; `fetch` files replayed subjects by digest with an
  exact receipt, reports refetches as `present`, feeds `resolve` directly, and
  rejects tampered, foreign, missing, and colliding subjects before any write.
- Unit tests pin the closed grammars, the route table, and the namespace map.
- `src/package_cache_host/tests.rs` pins held publication, partial-stage failure,
  retained-stage refusal, root/parent substitution, concurrent destination and
  same-byte replacement, partial publication, cooperative contention, bounded
  input reads and input identity replacement. This additive gate is local
  evidence only, not part of the historical release baseline above.

## `semaprax network-run`

```sh
semaprax network-run [<dir>|semaprax.toml|--manifest-path path] \
  --fixture fixture.json [--arg UTF8]... [--stdin path] [--max-steps N]
```

`network-run` is the deterministic execution verb for the exact Project v12
`network-command-io.v1` profile. It authenticates the Project, injects one
bounded `semaprax.network-fixture.v1` provider, and executes the manifest's
selected command. It never constructs the TCP provider and therefore never
opens a socket. The fixture is limited to 1 MiB and eight connections;
combined argv/stdin remains limited to 65,536 bytes. Successful `true` writes
the settled success-only transcripts and exits zero; `false` exits one, and
all failed outcomes publish no transcript.

### Compact semantic views

`semaprax compact` provides read-only dictionary projections and independently
checked reconstruction through the existing compact projection codec:

```sh
semaprax compact graph <file|project> [--encoding text|binary]
semaprax compact context <file> <stable-id> [--max-bytes N]
semaprax compact task-context <file> <stable-id> [--max-bytes N] [--max-tokens N]
semaprax compact api-surface <project>
semaprax compact candidate-diff <project> <recovery-capsule.json>
semaprax compact agent-definition <definition.json>
```

Every form admits `--encoding text|binary` (text by default) and
`--replay <encoded-file>`. Without replay, stdout contains exactly the compact
wire bytes. With replay, the command regenerates the selected view, verifies
wire integrity and exact profile/root/revision binding, compares reconstructed
content, then writes the full ordinary semantic view. Stale or self-rehashed
alternate content fails closed; replay grants no write or commit authority.
The encoding flag describes both the emitted format and the replay input.

`graph` accepts either a single checked source or an authenticated Project's
full graph. Both use the `full-graph` profile; the reconstructed graph's schema
identifies its original semantic object, and its source revision is respectively
the graph revision or Project revision. `api-surface` is specifically the
Project v8 owned-data descriptor. Candidate capsules are restored against the
live authenticated Project before selection. Agent definitions are compiled
from explicitly supplied bytes. No compact index becomes an operation identity.

Context uses forward depth one and at most 256 nodes; its default byte limit
is 65,536. Task context creates one explicit root seed and delegates selection
to the goal-aware compiler. Its default budget is 65,536 **byte-v1 units**, not
model tokens. CLI `--max-tokens` changes that explicitly named accounting budget;
model-token savings are measured separately by the benchmark helper.
