# Scoped #904 owning tests

The arm64 macOS run used Rust 1.98.0
(`88d9e12ae178fab0fb5cc050a94da85685d449ea`), default features and the
existing locked dev dependencies. The recorded owner hashes match
`8b705374faec25ec811897cf7f7072079cd37d25`. The three files defining
the 17 historical selectors also match their complete bytes at
`fcc9ae0ad98c5782d97388242681d0872d0fadb5`. The packet binds the
scoped source owners and five unchanged reference owners. The binary
hash identifies the measured local image.

All 11 selected historical tests passed. The five tests using
`run_public` emitted 113 reference account receipts covering full,
exact, short, zero, floor and sticky-refusal paths. The original
[selector inventory](historic-selectors.tsv) lists all 17 definitions
and their file hashes. The recorded [test receipt](runtime-results/receipt.json)
includes the status and log digest for each of the 11 executed definitions.
Replaying the held binary reproduced every status and the complete
paired receipt. Ten log digests matched. The custody test's expected
caught-panic output included the new thread ID.

The unchanged 392-byte `calls64` fixture completed both HIR passes on
the original 67,108,864-byte primary account with a zero floor. The
primary account charged 47,536,210 bytes. The separately financed
268,435,456-byte reference account completed all eight calls and
charged 9,762,916 bytes and 2,890,614 work units. Neither account
recorded a refusal. The current frame was 144 bytes with alignment 8.
Fourteen requests acquired 494 slots in total. The observed 12,099,852
bytes of requested backing were all freed. [Paired receipt](runtime-results/calls64-paired-receipt.json)
and [owning log excerpt](runtime-results/calls64-paired-excerpt.txt).

Four more historical selectors passed in a separate scoped image. They
exercise the complete recursive validator on forged cached types and
late arm failures, scalar constructor contexts against both complete
validators, guarded variant exhaustiveness and order, and borrowed-arm
release and generic publication against the saved frame-reuse
validator. [Semantic receipt](semantic/receipt.json).

The original arm-context whole-source inverse also passed in a
standalone image. It exercised the complete Main44 fixture methods,
both #913 ingress adapters, the complete declared-history reader, and
the original negative assertions. The readers authenticated physical
current sources and archives and retained their file-identity checks.
The hostile supplied source caused the expected caught panic.
Preparing and linking the standalone image took 0.95 seconds and
peaked at 479,117,312 bytes of resident memory. It reused only the
existing `sha2`, `serde_json`, and `libc` dependencies.
[Custody receipt](custody/receipt.json).

All 17 historical selectors passed across four scoped images. The
frame/dispatch inverse ran through the complete physical final-input
reader. Both source inverses authenticated the V24 overlay and archive
before row selection. The original selector checked all three predecessor
lengths and digests, rejected already-restored bytes and single-byte
drift for each row, and checked the frame and storage shapes. The
standalone link took 2.37 seconds with 741,195,776 bytes of peak resident
memory. It reused the existing `base64`, `flate2`, `sha2`, `serde_json`,
and `libc` dependencies. [Frame receipt](frame/receipt.json).

The separate frozen matched-image runner still requires 66 records
from each of its two historical images. Both base commits are present
locally. An isolated Git index and object directory on the SSD
reproduced both pinned patched trees, checked their nine source
bindings each, and inverted the old observation overlay back to the
complete original driver. The local Semaprax storage and compiler caches
held Rust 1.98.0. The required Rust 1.97.1 toolchain and frozen test images
were unavailable. [Frozen source proof](frozen-source-proof.json).
The original-cap application refusals in the parent evidence still
apply.

## Reproduce the scope

Use the Semaprax repository and an existing verbose Cargo production
library log from the same toolchain, locked default features and dev
profile. The log can come from a prior `cargo rustc --locked --offline
--lib -vv` using the repository's existing dependency target. The
replay command reuses those Rust and native dependency paths and runs
one direct `rustc` invocation. The checkout and scratch directory for
this experiment were on the external SSD.

```sh
packet=docs/evidence/opt903-loan-release-20261113/opt904-scoped
python3 "$packet/replay.py" verify

scratch="/Volumes/Extreme SSD/Semaprax/.maintenance/tmp/opt904-replay"
python3 "$packet/replay.py" link --scratch "$scratch" --cargo-log "$cargo_log"
python3 "$packet/replay.py" run --scratch "$scratch"

semantic_scratch="/Volumes/Extreme SSD/Semaprax/.maintenance/tmp/opt904-semantic-replay"
python3 "$packet/replay.py" link --suite semantic --scratch "$semantic_scratch" --cargo-log "$cargo_log"
python3 "$packet/replay.py" run --suite semantic --scratch "$semantic_scratch"

custody_scratch="/Volumes/Extreme SSD/Semaprax/.maintenance/tmp/opt904-custody-replay"
python3 -B "$packet/custody/replay.py" link --scratch "$custody_scratch" --cargo-log "$cargo_log"
python3 -B "$packet/custody/replay.py" run --scratch "$custody_scratch"

frame_scratch="/Volumes/Extreme SSD/Semaprax/.maintenance/tmp/opt904-frame-replay"
python3 -B "$packet/frame/replay.py" verify
python3 -B "$packet/frame/replay.py" link --scratch "$frame_scratch" --deps target/maintenance/debug/deps
python3 -B "$packet/frame/replay.py" run --scratch "$frame_scratch"
```

`prepare` and `metadata` produce the same overlay in their own fresh
scratch paths. `prepare` performs no compilation. `link` and `run`
use the same scratch path. Runtime logs and regenerated receipts stay
under that path.

[The stage edit list](stage-edits.json) records the exact scratch-only
changes against the [original source digests](bound-sources.json).
It selects the retained fixture bodies and the existing observation,
financing, and exhaustive payer arms through a local
`opt904_scope` alias. The source custody readers still read the exact
original source bytes. The runner invokes each selected body in a
fresh process. The [stage proof](stage-proof.json) records the
unchanged account, lease, dispatcher and funded skeleton owners
used by the original fixtures. Global `cfg(test)`, Cargo test gates,
and application invocations are outside this run.

The [semantic overlay](semantic/stage-edits.json) applies after the
financed overlay and opens the complete retained recursive, owned,
and prior frame-reuse validators. Its [additional source
digests](semantic/bound-sources.json) bind those activation changes.

The [custody inventory](custody/source-owners.json) binds whole
original helper files and the exact complete function regions it
compiles. Those regions sit beside the original inputs in scratch
so their relative `include_str!` paths still read the complete
original files. The held-file readers use the real repository root.
The original test body gains only its standalone entry visibility.

The [frame inventory](frame/source-owners.json) binds the selector and
the physical readers in the source epoch recorded in the receipt. The
replay uses the same #913 ingress and exposes the complete test-gated
lexical-join reader in scratch. The real repository supplies the compiled
reader modules and held-file inputs. The replay checks the hashes of
the five existing dependency archives before linking. The direct Rust
invocation samples process-group RSS against a 2.5 GiB limit and stops
after 90 seconds. The selector has its own 2 GiB and 180-second limits.
