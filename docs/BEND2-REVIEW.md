# Bend 2 on laws, proof checking and edit cost

Status: Comparative review, 26 December 2026.

Audience: language designers, compiler developers and benchmark maintainers.

[Bend 2 source](https://github.com/bendlang/bend/tree/6dda2093ab084e21529e1906b3d0e55b8b5ebe50) · [SEMAPRAX source](https://github.com/wavect/semaprax/tree/322668b6baf245d0c18f6b7a6d9972780f051ccd) · [Review request](https://github.com/wavect/semaprax/issues/3079)

When an agent edits a function, which command checks that the original law
still holds? Bend gives the proof its own entry point. In SEMAPRAX the
command and its flags decide whether an unresolved law can pass. We read
the upstream documentation and the SEMAPRAX source. The experiments below
come from an earlier benchmark. Neither compiler was run for this review.

## Which claim was checked?

The [Bend guide in the README](https://github.com/bendlang/bend/blob/6dda2093ab084e21529e1906b3d0e55b8b5ebe50/README.md)
places specifications in `LAWS.bend` and implementations of their proofs in
`PROOF.bend`. Its example proves a statement by induction and rewriting.
The proposed workflow checks the proof entry after an edit. Checking some
other entry does not show that the intended theorem was included.

| Question | Bend 2, as documented | SEMAPRAX at the reviewed revision |
| --- | --- | --- |
| What does the author supply? | A proposition and a proof term. The guide describes explicit type annotations and no general tactic search. | A [file law](FILE-LAWS-V1.md) can call pure functions under a guard. The compiler can establish some propositions by reasoning about bodies. Separate [induction tools](LIST-INDUCTION-V1.md) cover specific shapes. |
| Can a sample pass without proof? | The proof entry requires the theorem's proof to check. | An undecided law with successful samples can pass ordinary `test`. Use `test --fail-undecided` on the whole interpreter suite to require a decision. A proved returning-value claim can still leave runtime faults open. |
| What does the kernel see? | [The verdict kernel](https://github.com/bendlang/bend/blob/6dda2093ab084e21529e1906b3d0e55b8b5ebe50/bend2/bendtt.lean) checks translated terms. Upstream excludes parsing and translation from its proof. | [Wasm certification](../proofs/kernel-stack/codec/README.md) checks an artifact under stated assumptions for admitted exports. The ordinary law report supplies no such artifact theorem. |
| What runs in parallel? | The README distinguishes native and GPU targets and flags experimental shared atomic arrays as unsafe. | [#3078](https://github.com/wavect/semaprax/issues/3078) tracks simultaneous source calls. A model of scheduling alone establishes no execution speedup or authority to launch work. |

For a code review, keep the intended property fixed across both versions.
A proof of sortedness alone accepts a function that always returns an empty
list. [LAW-16](BEND2-LAW-BENCHMARK-V1.md) also requires permutation with
multiplicity. Its transfer task similarly requires the intended balance
changes as well as conservation.

## What can a warm check skip?

The [Bend changelog](https://github.com/bendlang/bend/blob/6dda2093ab084e21529e1906b3d0e55b8b5ebe50/CHANGELOG.md)
lists `bend-cache` as a separate tool. Its
[cache guide](https://github.com/bendlang/bend/blob/6dda2093ab084e21529e1906b3d0e55b8b5ebe50/tools/bend-cache/README.md)
describes recording which definitions a check read. Unchanged reads permit
a skip for `--check-only`. The authors recommend an uncached final check.
The verdict kernel still checks everything.

SEMAPRAX has [dependency-aware proof work](https://github.com/wavect/semaprax/issues/385)
and [affected test selection](PROJECT-TEST-SELECTION-V1.md). Selecting a
smaller set of tests answers a different question from reusing a checked
proof. A fair edit experiment compares unchanged reruns, unrelated edits,
changed callees and rejected signature changes. Record the selected law IDs,
proof decisions and failure statuses before interpreting elapsed time. An
omitted or undecided obligation cannot count as a faster proof.

## What the earlier measurements support

[Issue #392](https://github.com/wavect/semaprax/issues/392) records evidence
through SEMAPRAX `7985e4be1`. The [benchmark](BEND2-LAW-BENCHMARK-V1.md)
pins Bend `947db722640c86247849343657bf2f7ef01cb7f1`, a different revision
from the one reviewed above. Each retained capsule identifies its own inputs
and tools.

* The Boolean agent campaign used ten paired trials in its second profile.
  Nine pairs were fully accepted and one Bend candidate failed. It retained
  provider token and cost events. The first profile stopped after exceeding
  its requested budget and stays separate. A count of accepted pairs cannot
  establish a token advantage.
* The matched Boolean Project edit recorded thirty ordinary checks per
  language and state. Both rejected a provider signature change. The
  separate Bend verdict measurements cover a different phase. This experiment
  did not demonstrate incremental cache reuse.
* Five original checked-`u32` cells lacked an equivalent SEMAPRAX domain at
  the measured revisions. Neither the Boolean trials nor the guarded-`i64`
  programs replace those cells.

A new comparison should charge the prompt, implementation, proof text,
diagnostic feedback and all repairs to the same model budget. Keep cold
checks, cached checks, verdicts, compilation and execution separate. The
published samples do not settle current compiler speed, GPU throughput or
model cost on a larger project.
