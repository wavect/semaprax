# Thera on complete requests and failure recovery

Status: Comparative review.

Audience: compiler and agent tooling contributors.

A short program is useful to an agent only if the surrounding commands
and replies also fit its budget. The [previous comparison](THERA-INTEGRATED-REVIEW.md)
counted 280 tokens for six compact SEMAPRAX drafts, then 340 with their
creation commands. Compact Thera used 288 tokens as source. We kept both
languages' programs and changed how the SEMAPRAX client requests a fresh
entry point.

## What an agent sends and receives

Each row represents the same six programs. The original and edited sets
gave identical totals. We counted each request and response separately
with the cached `o200k_base` encoding. The [raw observations](../benchmarks/cross-language-v1/thera/workflows.json)
include both encodings and bytes.

| Action | Sent | Received | Combined |
| --- | ---: | ---: | ---: |
| Six SEMAPRAX `sketch` requests | 276 | 430 | 706 |
| One `sketch-batch` request | 248 | 442 | 690 |
| One `sketch-check` request | 247 | 4 | 251 |
| Thera directory check with six source files | 292 | 11 | 303 |

On `cl100k_base` the corresponding SEMAPRAX combined totals were 705,
689 and 250. Thera's total stayed at 303. For validation only, the
`o200k_base` reduction was **52 tokens (17.2%)**. On the creation path
a single batch reduced request cost by 92 tokens (27.1%) compared with
the prior six full commands. Six separate requests also came in below
compact Thera source on this sample.

The creation replies carry the full canonical source with explicit IDs.
The extra 12 reply tokens for batching are the length lines. Use
[sketch-check](EDITOR-SKETCH-V1.md) when a client needs only a verdict.
Use `sketch` or `sketch-batch` when it needs the actual program bytes.
Sending those replies back into model context is expensive. The check
response cannot be used to recover the source.

### Controls and limitations

- We used the same six integer functions, call literals and one edit
  per program from the [first study](THERA-REVIEW.md). The helper text
  retains the prior horizontal whitespace reduction in both languages.
  SEMAPRAX replaces the entry wrapper with one `return expression` line.
  This is a bounded editor operation. Canonical source syntax is unchanged.
- For SEMAPRAX we encoded one command line, LF and all stdin together.
  For Thera we separately encoded the literal `thera check .` plus LF and
  each of the six compact files. We charged neither tool for paths to local
  executables, shell quoting, writing files, tool schemas or onboarding.
  This models sending new programs. An existing Thera checkout could send
  only the check command when the model has already written the files.
- The [Thera CLI](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/main.thera#L365-L441)
  checks files and documentation and reports issue counts. The SEMAPRAX
  route checks independently named standalone alternatives, including
  canonical expansion. It accepts no project graph or documentation.
  These operations overlap on the selected inputs and have different
  generality. For a negative control we renamed the sixth helper without
  updating its call. Thera named `bucket.thera` and reported one issue
  across six files. SEMAPRAX refused member 6 with empty stdout.
- We executed and formatted each compact Thera input. Each of the 12
  SEMAPRAX programs reconstructed byte for byte both individually and in
  a batch. The [separate execution replay](../benchmarks/cross-language-v1/thera/third.json)
  checked all twelve canonical pairs and eight additional SEMAPRAX order
  and failure probes. Every SEMAPRAX outcome was checked against an
  independent expectation on the interpreter, native C and Wasm.
- We used the same local Thera VM, self-compiled frontend and pinned
  [upstream tree](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/README.md) as before, and a fresh SEMAPRAX
  test build on Darwin arm64. See [reproduction instructions](../benchmarks/cross-language-v1/thera/WORKFLOWS.md)
  for tools, compiler identities and replay. No language-wide speed,
  model productivity or production machine-code proof follows from this
  finite sample.

## Testing three reported failures

Thera's [onboarding guide](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/sdk/doc/idioms.md#L266-L304) gives a
compact library overview and recommends frequent checks. Its
[productivity study](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/docs/agent-productivity-results.md)
shows why the error path matters even when final correctness is high.
We reviewed the open pull requests [224](https://github.com/thera-lang/thera/pull/224)
and [226](https://github.com/thera-lang/thera/pull/226), both dependency
updates. We tested the language issues directly against the current
pinned executable. Each [probe](../benchmarks/cross-language-v1/thera/workflows.py)
failed with exit 1 and passed after one correction.

### Field syntax

Thera's [parser](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/parser/parser.thera#L926-L945)
requires `let` at the start of a struct field. As reported in
[#212](https://github.com/thera-lang/thera/issues/212), adding `pub`
before it yielded three messages. Removing that word fixed the program.
SEMAPRAX already stopped on a single parser error, but highlighted the
word after the misplaced modifier. The [field hint](FIELD-AND-TYPE-HINTS.md)
now points to the first modifier, retains an explicit field ID and shows
the correct comma-terminated shape. A real field named `pub` still works.
The reserved name `let` still receives `SPX-S110`.

### Type identity

The [checker](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/checker/checker.thera#L3675-L3693)
suggested `json.Json` correctly and also reported `expected Json, found Json`
for the map value, replicating [#211](https://github.com/thera-lang/thera/issues/211).
Qualifying the type removed both errors. In SEMAPRAX the corresponding
problem was a generic recommendation to declare a resource, even for
names that could never be resource identifiers. [Unknown type guidance](FIELD-AND-TYPE-HINTS.md)
now distinguishes qualified names, type arguments, foreign spellings
and JSON. Successful authored-type resolution still wins.

### Failure rendering

Thera's [VM renderer](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/runtime/src/main.rs#L220-L255) handles
strings and some wrappers specially. Our malformed JSON program reached
the general debug fallback described in [#213](https://github.com/thera-lang/thera/issues/213).
The failure on stderr included `EnumObj` and a heap reference. A valid
empty object passed. The SEMAPRAX regression uses arithmetic failures to
exercise its own developer interface. The old `dev --jsonl` invocation
serialized a Rust debug string. It now supplies a normalized status object.
**Clients that parsed the old string must update.** The
[watcher contract](HOT-RELOAD-WATCHER-V1.md) describes the transition.
Human output includes the actual result or failure and steps. Both
renderers check the 8 KiB bound including LF before writing. Project
run and test output retain the machine envelope and explain arithmetic
failures to people.

## Navigating calls without a workspace

Thera exposes [references](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/server.thera#L916-L935)
and tracks call hierarchy in [#122](https://github.com/thera-lang/thera/issues/122).
SEMAPRAX already had an editor integration. The new
[stdin operation](EDITOR-CALL-SITES-V1.md#incoming-and-outgoing-calls-on-an-unsaved-buffer)
gives command-line clients a checked view of one function's direct callers
or callees. It groups exact name spans by neighboring stable ID. A changed
source byte, direction or identity invalidates a continuation.

On the [40-site fixture](../tests/projections/editor_buffer/calls.rs)
the complete outgoing projection took 752 bytes versus 3,018 for all
symbols. Reassembling the same calls through smaller pages took 1,527
reply bytes. These figures exclude resending the source with each request.
Paging limits peak reply size and repeats work, so use one page when it fits.
This route is limited to the existing standalone direct-call profile.

## SEMAPRAX implementation issues

- Field and type guidance — [#1851](https://github.com/wavect/semaprax/issues/1851), [#1852](https://github.com/wavect/semaprax/issues/1852), [#1862](https://github.com/wavect/semaprax/issues/1862).
- Direct calls and paged output — [#1853](https://github.com/wavect/semaprax/issues/1853), [#1854](https://github.com/wavect/semaprax/issues/1854), [#1855](https://github.com/wavect/semaprax/issues/1855).
- Entry expressions, batches and check-only mode — [#1856](https://github.com/wavect/semaprax/issues/1856), [#1857](https://github.com/wavect/semaprax/issues/1857), [#1858](https://github.com/wavect/semaprax/issues/1858).
- Creation costs, live probes, analysis and validation costs —
  [#1859](https://github.com/wavect/semaprax/issues/1859), [#1860](https://github.com/wavect/semaprax/issues/1860), [#1861](https://github.com/wavect/semaprax/issues/1861), [#1867](https://github.com/wavect/semaprax/issues/1867).
- Runtime status, developer output, project explanations and frame limits —
  [#1863](https://github.com/wavect/semaprax/issues/1863), [#1864](https://github.com/wavect/semaprax/issues/1864), [#1865](https://github.com/wavect/semaprax/issues/1865), [#1866](https://github.com/wavect/semaprax/issues/1866).
