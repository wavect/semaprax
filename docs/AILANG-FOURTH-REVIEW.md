# AILANG review IV | Can an agent finish the edit safely?

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: language designers and benchmark maintainers.

20 December 2026 · [Third review](AILANG-THIRD-REVIEW.md) · [Earlier follow-up](OPT-FOLLOW-THROUGH.md) · [Draft PR #1022](https://github.com/wavect/semaprax/pull/1022)

The most useful improvement came from replaying a failure. The earlier
SEMAPRAX compiler could fix twelve independent comment markers but withheld
all thirteen. The revised compiler repairs up to 128 eligible markers in
one checked batch. The same operation now works in an unsaved VS Code buffer.

We rechecked [AILANG development at 9fad89e](https://github.com/sunholo-data/ailang/tree/9fad89efdb6eb53162d8a55c8551a0a13762613b).
The head was unchanged from review III. We inspected the CLI, language
server, quick fixes, package resolver, effect accounting and trace handling,
and reviewed open reports and proposed changes. Runtime comparisons used
[AILANG v1.1.0](https://github.com/sunholo-data/ailang/releases/tag/v1.1.0)
at `154bc3aa5df701f331cfe7da7e44038e5060b26a`. Source observations and
unmerged PRs are distinguished from release behavior below.

## What does one repair request buy?

AILANG has a useful separation of responsibilities. Its
[language server](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/lsp/code_action.go#L13-L86)
adapts diagnostics and returns an editor action. Its
[shared engine](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/quickfix/quickfix.go#L78-L108)
knows the source edits. Its [CLI](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/cmd/ailang/check_fix.go#L55-L99)
checks and writes between passes, up to four times. This supports partial
progress. A caller that wants an unchanged file on any failure needs to
isolate the working copy. AILANG also has rules such as imported symbol
renames outside the SEMAPRAX mechanical repair set.

We kept [SEMAPRAX repair rules](CANONICAL-COMMENTS-V1.md#checked-repair-suggestions)
in the compiler. After the parser diagnoses the first eligible marker,
a bounded scan finds other possible whole-line comments. The lexer must
confirm the proposed positions as actual comments before they can join the
batch. A marker inside a string must survive. The verifier checks the entire
candidate. An unsupported error withholds all edits. Edits refer to exact
original UTF-8 bytes. The buffer limit is 256 KiB. At most 128 edits and
12 rounds are available across all rules (#1327).

The [checker](../src/lib.rs) now returns warnings with a successful program.
The editor used to invoke the verifier again to recover them. The
[repair loop](../src/cli/editor_buffer/suggest.rs) consumes typed diagnostics
and retains message, path, count, byte and span checks. Only the public
projection builds the wire form. A selected Rust import without an index
still refuses with `SPX-B147` (#1328–1329).

### Matched trials

The [six-case receipt](../benchmarks/cross-language-v1/ailang/repairs/matched-local.json)
pins the earlier SEMAPRAX binary from the [cross-review run](OPT-FOLLOW-THROUGH.md)
and the [revised repair code](https://github.com/wavect/semaprax/commit/df33499c9).
Each tool received a fresh input for each of three repetitions. The harness
reversed tool order on alternate runs. These are complete response token
counts using `o200k_base`. AILANG edits a disposable file and reports its
result. SEMAPRAX returns proposed edits and can separately regenerate the
checked source (#1330).

| Input | AILANG edits written | Earlier SEMAPRAX edits offered | Revised edits offered | AILANG fix tokens | Revised suggestion tokens | Optional preview tokens |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| 12 markers | 4 | 12 | 12 | 909 | 271 | 193 |
| 13 markers | 4 | 0 | 13 | 998 | 285 | 200 |
| 128 markers | 4 | 0 | 128 | 11,233 | 1,720 | 774 |
| 129 markers | 4 | 0 | 0 | 11,322 | 78 | unavailable |
| 2 markers and a type error | 2 | 0 | 0 | 93 | 73 | unavailable |
| 128 incorrect typed bindings | outside trial | 128 | 128 | outside trial | 1,966 | 1,933 |

On 128 markers, the revised suggestion and preview together cost 2,494
response tokens. AILANG still reported `PAR_HASH_COMMENT` after writing
four lines. At 129 markers the tiny SEMAPRAX response was a refusal.
With the independent type error, AILANG had already fixed both comments
and SEMAPRAX left that work for a future request. For one marker the
[earlier AILANG success](../benchmarks/cross-language-v1/ailang/repairs/README.md)
cost just 30 response tokens. A success acknowledgement and an edit
proposal carry different information. Input, reasoning and billing are excluded.

The 12-marker batch went from twelve rounds to one. The local median of
three requests was 13.53 ms before and 13.63 ms after. Process launch and
wrapper costs are included. These samples do not establish a speed advantage.
The two SEMAPRAX builds returned byte-identical check results on all six
inputs. Both mutually successful cases also had identical preview bytes.

### What the editor can apply

Enable `semaprax.checkWhileEditing` in user settings. On a matching error in
a trusted standalone dirty buffer, invoke **Quick Fix**. The first request
offers a count. Only resolving the action requests a preview. The
[decoder](../editors/vscode/checked-fixes.js) checks the source spans, allowed
replacement shapes and candidate digest. The provider also reconstructs
the proposed text using the editor's UTF-16 offsets. The compiler preview,
byte reconstruction and editor reconstruction must agree (#1332–1334).

The [extension-host regression](../editors/vscode/test/extension-host/checked-fixes.js)
called the registered provider in VS Code, applied 13 edits on a CRLF buffer
with an emoji and rechecked the result. The original disk bytes stayed
unchanged. An edit followed by restoration of identical bytes still invalidated
the old offer because the document version changed. Automatic, cancelled
and mixed-error requests produced no applicable edit. A valid candidate
still needs human review for intended meaning. The extension relies on the
user-selected compiler and on VS Code for application and subsequent saves.

## Which dependency changed the answer?

[AILANG #2687](https://github.com/sunholo-data/ailang/issues/2687)
describes a dependency bump where a sibling still requires an older
version of the shared package. The [resolver](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/pkg/resolver.go#L20-L40)
names the requester in a conflict. Its [tests](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/pkg/resolver_test.go#L351-L493)
distinguish conflicting versions from shared versions. That requester context
also matters when *both* projects check and there is no conflict.

The [opt-in impact review](../scripts/project_dependency_review/README.md)
replays two compiler-checked local snapshots. A `requirement` row names
the exact parent, dependency and changed range. An `impact` row enumerates
the paths to a changed supplied subject, including paths added or removed.
Direct declarations remain separate. The default v1 protocol is unchanged.
Malformed, missing, duplicate, cyclic or unreachable supplied edges fail
closed. The four-subject bound keeps the path inventory small (#1325–1326).

In the [real fixture](../scripts/project_dependency_review/test_review.py)
`acme.a` requires both `acme.b` and `acme.c`. Both require `acme.d`. We
changed the implementation of D at the same coordinate, then tightened B's
requirement from `^1.0.0` to `=1.0.0`. Both branches reached the changed
leaf, while only B changed its range. A shortest-path summary would have
hidden one affected parent. The [measurement](../scripts/project_dependency_review/diamond-local.json)
returned all five rows in 2,683 bytes against 7,785 for the full receipt.
A 2,048-byte budget forced pagination. Reassembly matched all rows. A stale
manifest or cross-version cursor refused (#1331). The helper explains the
supplied closure. It does not choose upgrades, contact a registry, or infer
behavioral compatibility. It cannot resolve the upstream user's version
conflict on their behalf.

## Can one permitted write release too much?

Yes. An operation budget can allow a single append of arbitrary admitted
length. [AILANG #2591](https://github.com/sunholo-data/ailang/issues/2591)
asks for label-aware controls on multiple output sinks. AILANG's
[trace collector](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/trace/label_scope.go#L3-L26)
already models redaction within dynamic label scopes. Its
[budget frame](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/effects/budget_frame.go)
addresses the separate question of operation accounting.

SEMAPRAX now provides an opt-in [transcript publication policy](HOSTED-COMMAND-BUDGETS-V1.md#compiled-publication-policy)
for the hosted interpreter, native line commands and Core Wasm. Each channel
can be denied independently. The caller can also specify byte ceilings on
stdout, stderr and the combined result. If one fails, neither transcript
is published. Ordinary failure and unmet operation minima retain precedence.
Empty denied channels are allowed. The hosted checks also exercise a false
Boolean return and a four-byte UTF-8 scalar (#1323–1324, #1335–1337).

| Focused comparison | Executions | What was observed |
| --- | ---: | --- |
| Native process adapter | 48 | 12 policies × 2 inputs × Clang `-O0` and `-O2`. Failure exits 2 and withholds output. |
| Native runner hook | 24 | Exact domain, status and empty failed lengths before generic exit translation. |
| Core Wasm under Node | 48 | Four calls per instance, including recovery after denial. Checked status, lengths, bytes and cleared output memory. |

The [shared tests](../tests/useful_data/line_command_io_native.rs) include
unsigned maxima and multiple simultaneous reasons to refuse. Each input has
an independent expected status. A separate local comparison found equal
ordinary C, budgeted C and budgeted Wasm bytes on the previous line-command
fixture with the pre-existing routes. This comparison covers one program. The new policy does not infer information-flow labels,
limit staging memory, prevent a trusted host reading its own memory, or
undo a physical side effect. CLI defaults do not select it.

## When does evidence expire?

[AILANG PR #2828](https://github.com/sunholo-data/ailang/pull/2828) proposes
an advisory when changes affect language, library or teaching surfaces.
[PR #2849](https://github.com/sunholo-data/ailang/pull/2849) records a
platform timing referral. Both were open at review time. We applied the
first lesson to exact trial inputs and kept timings separate from repeatable
result claims (#1338–1339).

The [matched verifier](../benchmarks/cross-language-v1/ailang/repairs/verify_matched.py)
refuses changed binary and driver identities before launching the trial.
With the caller-selected original tools it reproduced the receipt. With
the [later compiled-policy code](https://github.com/wavect/semaprax/commit/8e495ee83)
it refused the earlier receipt. A fresh trial and its replay passed, and
all deterministic fields except the revised compiler identity matched
the prior observation. Latency arrays must be well formed but historical
timings cannot be authenticated by a second run.

## Reproduction and limits

Use [isolated local setup](../benchmarks/cross-language-v1/ailang/README.md#local-setup),
the [matched trial](../benchmarks/cross-language-v1/ailang/repairs/README.md#matched-marker-batching-measurement),
[real dependency fixtures](../scripts/project_dependency_review/README.md#replay-with-real-supplied-packages)
and [VS Code host instructions](../editors/vscode/TECHNICAL.md#checked-quick-fix).
Run one check at a time in a private SSD target with one build job and
one test thread. The two Rust filters passed 17 and 14 cases respectively.
Ten dependency tests, seven distinct repair-driver tests, ten Node tests
and the registered provider host test also passed. The compiler and fixture
tools were local. No full gate, widened changed route, multi-host comparison
or model task evaluation ran.

```sh
cargo test --locked --offline -j1 -p semaprax --test projections editor_buffer -- --test-threads=1
cargo test --locked --offline -j1 -p semaprax --test useful_data line_command_io_native:: -- --test-threads=1
node --test --test-concurrency=1 editors/vscode/test/checked-fixes.test.js editors/vscode/test/editor-buffer.test.js editors/vscode/test/live-diagnostics.test.js
```
