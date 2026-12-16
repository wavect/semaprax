# Scoped ordinary neutral-sequence controls

Status: retained evidence; the recorded scope and qualification below apply.

Audience: compiler contributors, tool authors, and reviewers.

All five existing neutral-sequence selectors passed on arm64 macOS with Rust
1.98.0 build `88d9e12ae178fab0fb5cc050a94da85685d449ea`. The source owner
bindings match the clean checkout at `af09c90183514296972b1965c454c0d02b61c3fa`.
The driver used default features, the existing locked dependencies and a local
`opt892_scope` alias. Each exact original selector ran in a fresh process
on a named 2 MiB test thread. The alias opens the original fixture,
allocator, continuation receiver, old caller selection and source inverse.
The local test arm skips the neutral branch and runs the entire existing
general emitter through the same caller.

| Fixture | Immediate fallback reservations | Shipping reservations | Change |
| --- | ---: | ---: | ---: |
| One suffix | 49,514 | 43,998 | −5,516 |
| Repeated single suffix | 85,921 | 74,889 | −11,032 |
| Two suffixes | 63,112 | 61,750 | −1,362 |
| Repeated eight suffixes | 268,469 | 257,633 | −10,836 |
| Repeated three suffixes with a flat tail | 125,821 | 132,469 | +6,648 |

All numbers are cumulative reservation bytes for the matched caller and
its fixture owners. The two-suffix case requested 112 fewer heap bytes,
and the eight-suffix case requested 224 fewer. The flat-tail control
falls back to the general emitter after checking eligibility and has
identical observed heap requests. Every measurement freed every observed
allocation. The tests preserve exact work cuts and materialization counts,
owner and cache behavior, physical exact and one-short admission with
zero and 128-byte floors, and the complete immediate source inverse.

This verifies the neutral receiver. The original 64 MiB owning application
criterion for #892 remains open.

The [narrower multi-suffix follow-on](successor.md) measures the subsequent
receiver change against this clean predecessor.

## Reproduce

Use the recorded source revision and existing default-feature dependency
archives. `inputs.json` binds the relevant source owners, exact substitutions
and Rust dependency archives. The driver requires the recorded target and
compiler commit. Use a Semaprax scratch directory on the external SSD.

```sh
repo=$(git rev-parse --show-toplevel)
packet="$repo/docs/evidence/opt892-neutral-sequence-20261211"
debug="$repo/target/maintenance/debug"
scratch=$(mktemp -d '/Volumes/Extreme SSD/Semaprax/.maintenance/tmp/opt892-replay.XXXXXX')
objects=$(git -C "$repo" rev-parse --path-format=absolute --git-path objects)
git init --quiet --template= "$scratch/source"
printf '%s\n' "$objects" > "$scratch/source/.git/objects/info/alternates"
GIT_NO_LAZY_FETCH=1 git -C "$scratch/source" checkout --quiet --detach af09c90183514296972b1965c454c0d02b61c3fa
python3 -B "$packet/prepare.py" "$scratch/source" "$scratch/scoped" "$debug"
python3 -B "$packet/compile.py" "$scratch/scoped"
python3 -B "$packet/run.py" "$scratch/scoped"
```

Preparation checks the clean source checkout and the dependency hashes.
The recorded checkout's standalone `build.rs` generates both diagnostic
tables in scratch. The replay verifies their complete hashes and passes
them directly to the linker. The build monitor samples rustc RSS and
device memory pressure, stopping at 7 GiB RSS, elevated memory pressure
or 270 seconds. The link took 52.39 seconds and reached
6,673,920 KiB sampled RSS.
The binary and per-selector log digests are recorded in [receipt.json](receipt.json).
The [five captured logs](logs/) reproduce the reported measurements.

An exact restage reproduced all 13 overlaid source files. Re-running the held
binary from the reproduced stage gave byte-identical logs for all five
selectors. The compiler source owner digests, the 19 direct Rust archives,
the native libraries and both generated diagnostic source tables are bound
in `inputs.json`.
