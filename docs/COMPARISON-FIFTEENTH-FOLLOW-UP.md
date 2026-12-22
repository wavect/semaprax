# Cross-project follow-up XV

Status: Follow-up study of selected workloads.

Audience: Compiler contributors and benchmark maintainers.

This pass revisits [Vera edit sessions](VERA-SESSION-REVIEW.md), the
[standalone editor](../scripts/editor_lsp/README.md), [Intent-style repair
checks](../scripts/verification_audit/BOUNDARY-DELTA.md) and the [previous
Wasm proof](COMPARISON-FOURTEENTH-FOLLOW-UP.md). All new measurements
compare SEMAPRAX paths. There is no fresh competitor timing or model trial.

## How much code must an agent resend? · #2793 and #2795

Inserting a comment above one function and changing another function
near the end of a file used to resend the unchanged functions between
them. The two existing multi-edit options require equal character counts
or equal LF counts. This edit changes both.

[Anchored packing](../scripts/graph_review/MULTI_EDIT.md#sparse-edits-across-line-shifts)
matches unique lines that remain in order. It falls back to the original
packet if the alternative exceeds its bounds or fails to save bytes.
Existing readers can continue using `--multi`. New readers accept the
three schemas through the same decoder in cold, persistent and batched
preview. Every packet identifies the exact baseline.

The [trial](../benchmarks/cross-language-v1/vera/anchored_trial.py)
uses the eight identity functions from the Vera comparison. Each row starts
from the same saved source. It counts serialized request packets with their
schema, baseline digest, offsets and LF. The numbers exclude the initial
source transfer, session envelope, replies, compiler work and model thinking.

| Edit | Prior bytes | Anchored bytes | Prior o200k | Anchored o200k | Decision |
| --- | ---: | ---: | ---: | ---: | --- |
| Change one body | 78 | 78 | 43 | 43 | Clear |
| Change first and last bodies | 100 | 100 | 55 | 55 | Clear |
| Add a Unicode comment and edit both bodies | 980 | 135 | 367 | 69 | Clear |
| Add the comment and break the last result | 976 | 132 | 365 | 67 | Refuted |
| Remove a precondition and edit both bodies | 866 | 128 | 329 | 65 | Review |
| **Total** | **3,000** | **573** | **1,159** | **299** | |

The [receipt](../benchmarks/cross-language-v1/vera/anchored.json) records
80.9% fewer bytes and 74.2% fewer `o200k_base` tokens. The `cl100k_base`
count fell from 1,164 to 304. This small corpus deliberately includes
three line shifts. The other two packets stayed byte-identical.
Cold, warm and graph-batched previews produced identical full decisions
and receipts. Removing `requires true` left compatible contracts and a
proved body, but removed a proof obligation, so the review flag stayed.

The mixed-packet test rejects an invalid or stale second candidate before
graph compilation. The first candidate cannot advance the session
version. A valid retry then succeeds. A separate control rejects a changed
decoder identity. Randomized tests exercise 120 Unicode and repeated-line
pairs, including reordering and unterminated final lines.

## Which editor messages survive a rejected edit? · #2792

In a standalone buffer a newer edit that splits a UTF-16 surrogate pair
can invalidate synchronization. An old diagnostic would remain visible
even while the server refused further relative edits. Push clients now
receive a warning and an empty diagnostic list for the affected URI. The
list omits a version because the rejected source was never checked.
Further invalid edits cannot repeatedly clear the same publication.

Framed tests cover immediate and debounced connections, stale versions,
conflicting saves, peers and full replacement recovery. Pull clients
receive no unsolicited diagnostic lists. Module groups continue to own
their combined reports.

## Did the original call get past its own guard? · #2794

The [recursive regression](../scripts/verification_audit/test_boundary_delta.py)
uses a boolean function whose guard calls itself at false when invoked at
true. The inner postcondition fails. Checking only the function identity
incorrectly treats the outer invocation as admitted.

The [repair check](../scripts/verification_audit/result_challenges.py)
now compares the typed arguments as well. If the failure belongs to
another invocation it checks the original guard separately. The false
input is repaired. The true input remains `unverified_repair` and supplies
no alternate-result coverage. The strict replay returns exit 1.

## Can one admission check establish both Wasm guards? · #2791

The [terminal theorem](../proofs/wasm-select/HOST.md) previously required
separate evidence that both guard slices decoded. Lean now derives that
fact from translation admission. It recovers the caller bytes from the
decoded instruction sequence and the helper bytes from the checked
lowering. The only remaining premise of `SelectorHost.bound` is successful
source and module admission.

Replacing the caller trap with `nop` prevents extraction. Replacing the
helper trap still permits extraction but fails stack decoding. Both altered
modules produce no modeled trace at **every** initial depth and either host
response. The [five-module replay](../proofs/wasm-select/host.json)
retains 330 Node observations. The accepted profile still assumes the
specified host behavior, decoder and execution model. [#2528](https://github.com/wavect/semaprax/issues/2528)
tracks the remaining production proof.

## Verification scope

64 focused tests passed across the editor, proof session, repair and
host suites. Lean 4.34 checked the emitted fixtures. Both trial receipts
reproduced byte for byte with the existing direct compiler build and
private scratch on the external SSD. No full quality gate ran.
