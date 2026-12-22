# Information-flow comparisons

## Imported summaries and wide signatures

[Review XXV](../../../../docs/AILANG-TWENTY-FIFTH-REVIEW.md) uses the current
[adapter build](../../../../scripts/graph_review/LINKED-REVIEW.md#run-one-question),
absolute tool paths, private scratch space, the pinned AILANG executable
below and Python 3.13 with tiktoken 0.12.0. Cache both `o200k_base` and
`cl100k_base` before offline reproduction. Run one command at a time.

```sh
D=benchmarks/cross-language-v1/ailang/ifc
"$PYTHON" -I -B "$D/interfaces.py" --ailang "$AILANG" --scratch "$SCRATCH" > "$SCRATCH/imports.json"
"$SPX" test "$D/interfaces-project"
"$PYTHON" -I -B "$D/interfaces_compare.py" --ailang "$AILANG" --adapter "$SPX_LINKED_HIR" --scratch "$SCRATCH" > "$SCRATCH/paired.json"
"$PYTHON" -I -B "$D/wide.py" --adapter "$SPX_LINKED_HIR" --scratch "$SCRATCH" > "$SCRATCH/wide.json"
cmp "$D/interfaces-local.json" "$SCRATCH/paired.json"
cmp "$D/wide-local.json" "$SCRATCH/wide.json"
```

The first command captures the AILANG input files, exported summaries and
diagnostics. The paired driver runs the upstream checks again and verifies
both SEMAPRAX report forms with a fresh project projection. The wide driver
constructs its source in scratch and compares every witness to an independent
single-leaf review. The stored captures bind local binaries and driver files.
If builds differ, compare two fresh runs with identical tools and inspect
the individual counts and decisions.

## Nested field checks

[Review XXIV](../../../../docs/AILANG-TWENTY-FOURTH-REVIEW.md) compares
twelve nested flows and measures a separate nine-by-four matrix. Use the
[adapter build](../../../../scripts/graph_review/LINKED-REVIEW.md#run-one-question),
Python 3.13, tiktoken 0.12.0, an offline `o200k_base` cache and the pinned
Darwin arm64 AILANG executable below. Use absolute paths and private scratch.
Run each command separately.

```sh
D=benchmarks/cross-language-v1/ailang/ifc
"$PYTHON" -I -B "$D/nested.py" --ailang "$AILANG" --scratch "$SCRATCH" > "$SCRATCH/upstream.json"
"$PYTHON" -I -B "$D/nested_compare.py" --ailang "$AILANG" --adapter "$SPX_LINKED_HIR" --scratch "$SCRATCH" > "$SCRATCH/nested.json"
"$PYTHON" -I -B "$D/nested_interpreter.py" --compiler "$SPX" --adapter "$SPX_LINKED_HIR" --scratch "$SCRATCH" > "$SCRATCH/samples.json"
cmp "$D/nested-local.json" "$SCRATCH/nested.json"
cmp "$D/nested-observations.json" "$SCRATCH/samples.json"
```

The first command keeps every upstream program and diagnostic. The comparison
reruns those programs, checks every verdict and independently reconstructs
the expected matrix counts. The interpreter driver executes private copies
of a digest-pinned pure fixture, with the selected argument returned by an
observer. A rebuild can change tool digests and token counts. For a different
build, compare repeat captures from the same tools and examine the individual
results before drawing conclusions.

## Field selection and variant cases

[Review XXIII](../../../../docs/AILANG-TWENTY-THIRD-REVIEW.md) covers
sixteen paired static checks and fifteen pairs of interpreter observations.
Use the [adapter build](../../../../scripts/graph_review/LINKED-REVIEW.md#run-one-question),
Python 3.13, tiktoken 0.12.0, an offline `o200k_base` cache and the pinned
Darwin arm64 AILANG release below. Set absolute paths for executables
and private scratch. Run each command separately.

```sh
D=benchmarks/cross-language-v1/ailang/ifc
"$PYTHON" -I -B "$D/structured.py" --ailang "$AILANG" --scratch "$SCRATCH" > "$SCRATCH/ailang-fields.json"
"$PYTHON" -I -B "$D/structured_compare.py" --ailang "$AILANG" --adapter "$SPX_LINKED_HIR" --scratch "$SCRATCH" > "$SCRATCH/fields.json"
"$PYTHON" -I -B "$D/structured_interpreter.py" --compiler "$SPX" --adapter "$SPX_LINKED_HIR" --scratch "$SCRATCH" > "$SCRATCH/observations.json"
```

The first driver retains complete sources and checker diagnostics. The
second independently repeats those probes, checks every SEMAPRAX decision
and required boundary count, then replays individual and batch receipts.
The third executes only closed callers derived from the digest-pinned
[pure fixture](structured.spx) using the supplied SEMAPRAX interpreter.
The [comparison](structured-local.json) and [observations](structured-observations.json)
are local evidence. Tool hashes and encoded token counts can vary across
builds. Repeat in the same environment to compare receipt bytes.

## Linked calls and callbacks

[Review XXII](../../../../docs/AILANG-TWENTY-SECOND-REVIEW.md) pairs twelve
release checks with argument policies on checked SEMAPRAX subjects.
Build the [local adapter](../../../../scripts/graph_review/LINKED-REVIEW.md)
and use the pinned AILANG binary below. Use Python 3.13 with tiktoken
0.12.0 and the offline `o200k_base` cache. Use absolute paths.

```sh
D=benchmarks/cross-language-v1/ailang/ifc
set -- --ailang "$AILANG" --scratch "$SCRATCH"
"$PYTHON" -I -B "$D/linked.py" "$@" > "$SCRATCH/probes.json"
"$PYTHON" -I -B "$D/linked_compare.py" "$@" --adapter "$SPX_LINKED_HIR" > "$SCRATCH/comparison.json"
```

The first command retains AILANG sources and diagnostics. The second runs
the release checks itself, validates each decision and count, replays full
receipts against fresh projections, and checks both batches against the
individual results. [Local output](linked-local.json) includes the case
order, byte and token counts, policy objects, tool pins and receipt digests.
Comparisons across builds should allow for changed hashes and token counts.

## Filesystem information-flow comparison

[Review XXI](../../../../docs/AILANG-TWENTY-FIRST-REVIEW.md) compares
release type checks with local, opt-in graph review. These are two
separate experiments. Neither executes the checked programs.

## AILANG v1.2.0

Use the [Darwin arm64 release](https://github.com/sunholo-data/ailang/releases/download/v1.2.0/darwin.arm64.ailang.tar.gz)
and the [matching source tree](https://github.com/sunholo-data/ailang/tree/4d26ca1c8be4acb2f28fc7c1ecf2c6538d0d829d).
Use absolute paths to a trusted Python 3.13 environment with `tiktoken`,
the binary, source tree and private scratch directory. The [driver](measure.py)
checks the release hash, exact version, two pinned upstream probes, custom
examples, diagnostic identity, source bytes and driver hashes. It uses
the [sandboxed release runner](../integers/measure.py) with
[network access disabled](../integers/run.sb). Each check runs in a new
directory. No release binary is downloaded by the driver.

```sh
D=benchmarks/cross-language-v1/ailang/ifc
set -- --ailang "$AILANG" --upstream "$UPSTREAM" --scratch "$SCRATCH"
"$PYTHON" -I -B "$D/measure.py" "$@" > "$SCRATCH/ailang.json"
"$PYTHON" -I -B "$D/measure.py" "$@" --verify "$SCRATCH/ailang.json"
```

The measured full JSON including LF had 6,439 bytes and SHA-256
`09d4a8681e0207c9ce66d382385688f0d0838554e1e8a559a94218cb5624deb2`.
Replay compares the entire receipt byte for byte. It contains the
source text for all eight checks.

## SEMAPRAX

[egress.py](egress.py) uses a local SEMAPRAX compiler, the same Python
environment and the pinned offline `o200k_base` cache. Set absolute
paths. It creates temporary modules and selectors under private scratch.

```sh
"$PYTHON" -I -B "$D/egress.py" --compiler "$SPX" --scratch "$SCRATCH"
```

The nine cases check the classification, argument role, call paths and
branch polarity. Three paired comparisons rotate order over three trials
each. A fresh process generates full evidence. A second process replays it
and prints a 1,024-byte brief. The driver requires the expected decision
and changes, stable full and brief bytes and a matching full digest with
zero omitted routes. Median times include process startup. Timing and
token counts for digests can vary with the machine and toolchain.
[Local results](local.json) are observations from one host.
