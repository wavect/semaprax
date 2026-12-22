# Dependency order, Git dispatch and packed provider data

Status: Rattle review for the cases described below.

Audience: Compiler contributors and benchmark maintainers.

21 December 2026 · [Previous review](RATTLE-TWENTY-FIRST-REVIEW.md) · [Contributor suggestions](https://github.com/wavect/semaprax/pull/1022#issuecomment-7893355860)

The three Rattle proposals target different costs. This review follows
each cost to a SEMAPRAX operation and checks its observable result.
The [upstream review reply](https://github.com/wavect/semaprax/pull/1022#issuecomment-7902747305)
records the independent checks on the Rattle inputs and algorithms. We
did not reproduce upstream timing or peak memory.

## What becomes ready next

[Rattle #1165](https://github.com/anthropics/rattle/pull/1165) reuses resolved
dependency positions. The interesting constraint is what happens when a
dependency unlocks a lexically early item. Two SEMAPRAX planners require
different answers.

* [#2444](https://github.com/wavect/semaprax/issues/2444) takes the first
  coordinate in the [package lock ready set](../src/package_lock_v3/graph.rs).
  There is exactly one admitted version per identity. A newly ready package
  can therefore immediately precede an older one. The v3 cap is four
  packages. At most six pairwise minimum comparisons disappear from the
  all-independent case.
* [#2447](https://github.com/wavect/semaprax/issues/2447) builds a reverse
  edge list and a prerequisite count per law in the
  [dependency index](../src/assurance_manifest/law_set/dependency_index.rs).
  Here a newly ready law must wait until the entire current group finishes.
  Each edge decrements its dependent's count exactly once. Sorting the
  next group retains byte order without scanning the entire unresolved
  inventory. Digest construction still reads the original prerequisite
  and assumption arrays in their original order.

The [law regression](../tests/workspace/law_set.rs) compares 64 edge sets
in a fixed four-law order across all 15 nonempty selections. It also checks
the 1,024-law chain and then closes the chain into a cycle. The
[package regression](../tests/offline_package/ranges.rs) checks reversed
input, a mid-round unlock, duplicate identity and a cycle.

## Git subprocesses per receipt

[Rattle #382](https://github.com/anthropics/rattle/pull/382) removes shell
dispatch inside dependency traversal. In SEMAPRAX the
[Kernel-0 validator](../scripts/kernel0-accepted-revision-gate.py) used
two Git commands per path per commit, then compared the commits. For
[#2446](https://github.com/wavect/semaprax/issues/2446) it reads each
distinct commit's tree with literal paths and verifies the returned
object IDs in one batch. It compares exact names, modes and IDs. A symlink,
directory, missing object, truncated batch or extra response fails validation.
The receipt's command is never executed.

## Direct provider data emission

[Rattle #392](https://github.com/anthropics/rattle/pull/392) avoids building
an intermediate aggregate for packed bytes. In
[#2445](https://github.com/wavect/semaprax/issues/2445) both trusted carrier
buffers are borrowed for sizing and emission. This removes four payload
clones. The [encoder](../src/wasm/public_generic_provider/data_section.rs)
sizes the data section with the existing signed and unsigned LEB encoders,
then writes the five segments into the module. Its scratch vector holds
one encoded integer at a time. The old path staged a complete data section.

The direct encoder is compared byte for byte with the staged encoder at
payload length, segment count and signed offset boundaries. A pointer
identity test catches accidental cloning. The project harness exercises
deterministic emission, provider replay, drift refusal and zero imports.
This changes no Wasm ABI, target eligibility or proof status.

## Local measurements

These are isolated measurements on an Apple Silicon Mac. The reference
source is [a57f1386c](https://github.com/wavect/semaprax/commit/a57f1386c3a50a5f914b70297d388d233877b133).

| Workload | Previous | Updated | Check |
| --- | ---: | ---: | --- |
| Order the 1,024-law chain | 462.84 ms | 0.553 ms | All 1,024 IDs matched on every call |
| Reconcile 136 files at two commits | 547 Git processes | 6 Git processes | Same validation result |
| Reconcile those files, elapsed time | 2.541 s | 0.0334 s | Three runs per version |

For the first row, both versions of `ordered_closure` ran in one isolated
`rustc -O` harness with only the required index fields and a string error
adapter. Each law after `law0000` required its predecessor. The harness
selected `law1023`, alternated which implementation ran first and took
the median of six calls per version. This measures closure planning alone.
It excludes parsing, proof generation, solvers and Git. The production
workspace tests independently check dependency digests and closure order.

The Git comparison used an unchanged tree at two distinct commits, 131
fixture paths and five other required files. The timer covered validation
of one reconciled receipt and six pending rows. A wrapping counter called
real Git for each invocation, including the two commit identity checks.
Versions ran in old/new, new/old, old/new order. The table gives medians.

A separate check generated locks from the chars, calculator, floats and
meaning examples with calculator requiring chars at exactly 1.0.0. The
previous local library and rebuilt library produced identical 3,206-byte
locks. No end-to-end compiler speedup or peak-memory reduction was measured.
