# Thera VII · What to reuse after an edit

Status: Comparative review.

Audience: compiler and agent tooling contributors.

[Last time](THERA-SESSION-REVIEW.md) a session avoided sending
unchanged source, but still checked every draft. Method completion
stopped at free functions. This study tests three distinct decisions
against [Thera f2e29db](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/README.md).

1. Can an editor reuse work when one independent program changes?
2. Which dependent modules must it reconsider when a provider changes?
3. Can it identify the exact method while an argument is missing, or
   when a proposed rename could change the receiver's target?

The [driver](../benchmarks/cross-language-v1/thera/incremental.py)
runs the installed SEMAPRAX CLI and two instances of the pinned Thera
language server. The [archive](../benchmarks/cross-language-v1/thera/incremental.json)
records the editor messages, project reports and work counts.
The [original study](THERA-REVIEW.md) covers language design, argument
evaluation order and execution. This follow-up focuses on editing.

## Eight generations of six independent programs

The opening batch contains the six original sketches. A client switches
one program at a time to its edited arguments. A single patch then
restores the original six inputs. Each session acknowledged all seven
mutations. The audit replay checked all eight readbacks against the
independently constructed batches.

| Route | Request + reply, o200k_base | cl100k_base | Bytes | Members checked | Reused |
| --- | ---: | ---: | ---: | ---: | ---: |
| Send every batch to `sketch-check` | 2,008 | 2,000 | 5,000 | 48 | 0 |
| Send edits to the default session | 454 | 453 | 944 | 48 | 0 |
| Send edits with `--incremental` | 457 | 456 | 958 | 18 | 30 |

Sending edits saved about 77% of the tokens relative to sending every
batch. The incremental flag itself cost three tokens. It saved 30 member
checks, or 62.5%. There were six misses on opening, one per single edit,
and six on restoration because only the immediately preceding generation
is eligible. Neither result measures elapsed time. With a stats request
and full readback after every generation the incremental exchange grew
to 2,505 o200k_base tokens. Read back only when the bytes are needed.

The [sketch protocol](EDITOR-SKETCH-V1.md#atomic-patches-and-incremental-checking)
admits independent programs. A byte-identical member can reuse its
successful validation and canonical frame size even after it moves.
The compiler charges the frame again for every occurrence. It splits
the complete candidate before making that decision, so an edited separator
can add or remove a member. Overlap, excess members, stale generation
and late type errors cannot advance any part of the batch.
[Tests](../tests/projections/editor_buffer/incremental.rs) cover reordered
and repeated programs, prior failures and changes to whitespace.

## Dependencies require stricter keys

A provider's text can change without altering its interface. Thera's
[overlay update](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/session.thera#L97-L151) compares parsed
surface signatures. A preserved surface can leave importers checked.
A different surface or unsuccessful parse can evict the reverse
dependency closure. The server also handles [file events](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/server.thera#L383-L404).
Those matter when an editor or build changes a closed file. See
[upstream #121](https://github.com/thera-lang/thera/issues/121).

We opened a provider and a consumer in the Thera server, changed addition
to subtraction, removed the imported name by renaming the provider's
function and restored it. We pulled consumer diagnostics after each step.
With both original paths present on disk, the counts were **0, 0, 1, 0**.
With the same open buffers and neither path present, all four pulls
reported an unresolved import. Both sessions used `rootUri: null`.
This is a specific limitation of that setup. A diagnostic result alone
does not measure how many files the server rechecked.

SEMAPRAX's [project overlay](PROJECT-OVERLAY-V1.md) deliberately
selects sources already present in an authenticated manifest. It requires
an exact base revision and checks multiple unsaved replacements together.
It has no authority to open arbitrary overlay paths. The process seeds a
cache for this request. Thera keeps a workspace session across requests.
This study makes no comparative latency claim between those lifetimes.

In the three-module calculator, changing the body of `calculator.add`
affected the core source. The app and test modules were direct importers.
The [retained project graph](../src/cli_driver/project_overlay.rs)
explains those edges. Compiler counters independently show actual work.

| Body edit, candidate pass only | Incremental | Fresh |
| --- | ---: | ---: |
| Modules parsed | 1 | 3 |
| Bytes parsed | 548 | 1,602 |
| Checked module bodies reused | 2 | 0 |
| Monomorphic functions resolved | 1 | 19 |
| Monomorphic function bodies reused | 18 | 0 |

The original project admission and cache seed cost additional work.
Both candidate paths still run source verification, HIR validation,
cross-file checks and link/profile admission. They agree on the result.
Changing the provider's persistent ID without updating its consumers
triggered `SPX-G172` and withheld a candidate revision. Replaying the
original source recovered the original revision. The
[CLI tests](../tests/cli_check_routing_v1.rs) also exercise a coordinated
signature change across all three modules and a transitive dependency.

## Methods under edit

Thera's [signature help](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/signature_help.thera#L1-L54)
resolves the receiver and hides `self` from the active parameter list.
The [upstream test](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/signature_help_test.thera#L73-L90)
uses a one-argument method. We exercised two arguments and one extra comma.

| Buffer ending before the enclosing brace | Thera active slot | SEMAPRAX insertion |
| --- | ---: | --- |
| `c.add(` | 0 | `0, 0)` |
| `c.add(1, ` | 1 | `0)` |
| `c.add(1, 2, ` | 1 | Refused |

Thera keeps the last parameter highlighted for display. A corrective
insertion into a surplus slot would be misleading. SEMAPRAX returns
only edits that resolve to the checked receiver, declaring class, method
and parameter. The [completion tests](../tests/projections/editor_buffer/complete.rs)
include inherited dispatch, explicit `super`, same-name methods and
variant arguments. One example used 650 reply bytes against 30,997
bytes for the replayed semantic graph. The graph contains much more
information. The compiler checks types. The user still chooses the intended value.

The inherited call exposed a compiler defect. During receiver conversion
the iterative resolver removed the already resolved visible arguments
from its stack. Resuming the call then consumed unrelated results or
panicked. The fix preserves those arguments and restores the converted
receiver ahead of them. A [nested subtraction test](../tests/language/class_inheritance.rs)
checks the enclosing argument, receiver identity and both argument slots
independently. The expected value is 52. Reversing the arguments gives 68.

## Rename without capturing a different target

Thera's [reference collector](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/references.thera)
uses symbol identity across the [candidate files](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/analysis.thera#L650-L738).
SEMAPRAX now joins an authored method token to its resolved call.
The [editor client](../scripts/editor_lsp/navigation.py) cross-checks
the owning class in the outline and converts positions for the negotiated
encoding. Method rename re-resolves the edited buffer and compares the
ordered caller and target identities before returning a preview. It
rejects override families. It grants no semantic patch or file authority.

The live rename probe put `get` on two unrelated types, A and B.
Both tools changed A's declaration and its call to `fetch` while
leaving B alone. Both edited programs passed their respective checks.

The second request tried to rename A's `get` to `other`, which was
already a method of A. Thera's language server returned two edits.
After the driver applied them in scratch, `thera check` exited 1
with a duplicate-method diagnostic. SEMAPRAX refused the preview
and emitted no edit. This difference is specific to the tested
method collision. Thera's [rename check](https://github.com/thera-lang/thera/blob/f2e29dbdab3b78ab5cda3c99d4e4434d8cf5b592/pkgs/cli/lsp/analysis.thera#L675-L729)
also considers top-level name collisions and SDK protection.

Thera still offers broader cross-file navigation and continuously
maintained editor state. The new method profile is standalone and
monomorphic. The project overlay checks existing project files and
does not maintain a long-running filesystem watcher. The scripted
probes cover a small set of changes. No result here establishes general
language superiority, production machine-code correctness or end-to-end
model productivity.

## Evidence and issues

The [reproduction guide](../benchmarks/cross-language-v1/thera/INCREMENTAL.md)
describes the pinned tools, normalized URIs and separate audit turns.
The [execution replay](../benchmarks/cross-language-v1/thera/seventh.json)
checks 12 paired programs and eight additional SEMAPRAX evaluation-order
and failure controls. It records interpreter, native and Wasm outcomes.

- [#1924](https://github.com/wavect/semaprax/issues/1924) Check unsaved project sources against authenticated revisions.
- [#1925](https://github.com/wavect/semaprax/issues/1925) Reuse checked project state across a joint overlay.
- [#1926](https://github.com/wavect/semaprax/issues/1926) Explain import dependencies affected by an overlay.
- [#1927](https://github.com/wavect/semaprax/issues/1927) Compare incremental overlay results with independent cold analysis.
- [#1928](https://github.com/wavect/semaprax/issues/1928) Navigate method names using resolved receiver identities.
- [#1929](https://github.com/wavect/semaprax/issues/1929) Expose checked method edges through call hierarchy.
- [#1930](https://github.com/wavect/semaprax/issues/1930) Preflight receiver-scoped method renames.
- [#1931](https://github.com/wavect/semaprax/issues/1931) Carry receiver identities into editor navigation clients.
- [#1932](https://github.com/wavect/semaprax/issues/1932) Complete missing method arguments on typed receivers.
- [#1933](https://github.com/wavect/semaprax/issues/1933) Resolve inherited, overridden and super method signatures.
- [#1934](https://github.com/wavect/semaprax/issues/1934) Disambiguate incomplete method calls by semantic target.
- [#1935](https://github.com/wavect/semaprax/issues/1935) Replay typed method completions and pin refusal behavior.
- [#1936](https://github.com/wavect/semaprax/issues/1936) Reuse verified independent sketches by exact input bytes.
- [#1937](https://github.com/wavect/semaprax/issues/1937) Submit multiple byte replacements as an atomic generation.
- [#1938](https://github.com/wavect/semaprax/issues/1938) Differentially test warm and cold sketch validation.
- [#1939](https://github.com/wavect/semaprax/issues/1939) Replay live Thera language-server requests against editor changes.
- [#1940](https://github.com/wavect/semaprax/issues/1940) Compare dependent project edits and cache behavior on real projects.
- [#1941](https://github.com/wavect/semaprax/issues/1941) Account for request traffic and verification work during incremental editing.
- [#1942](https://github.com/wavect/semaprax/issues/1942) Fix inherited method resolution losing a child result.
- [#1943](https://github.com/wavect/semaprax/issues/1943) Replay method rename previews against same-name and collision controls.
