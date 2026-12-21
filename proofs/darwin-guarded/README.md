# Guarded division on one linked Darwin arm64 wrapper

This experiment targets the exact `app.guarded` source in
`benchmarks/cross-language-v1/thera/cases/guarded.spx`. It checks the linked
wrapper produced by the recorded Apple arm64 toolchain. The wrapper calls the
unchanged production C emitted from checked source, with a private driver that
exposes the helper and observes its status and result. It is not a general
proof of the compiler, all generated callers, other toolchains or targets.

With preinstalled dependencies and a private Cargo target, build the emitter
and run the replay serially:

```sh
rustc --edition=2021 -L "dependency=$CARGO_TARGET_DIR/debug/deps" \
  --extern "semaprax=$CARGO_TARGET_DIR/debug/libsemaprax.rlib" \
  proofs/darwin-guarded/emit.rs -o "$SCRATCH/guarded-emit"
"$PY" -I -B proofs/darwin-guarded/replay.py \
  --helper "$SCRATCH/guarded-emit" --clang "$CLANG" --lean "$LEAN" \
  --scratch "$SCRATCH" > "$SCRATCH/guarded.json"
```

All tool and scratch paths must be absolute. The replay requires the exact
reviewed Mach-O layout and image digest; another compiler, SDK, or link layout
fails closed. `--verify` reruns against an earlier byte-identical receipt. The
Lean file establishes the source-level ordering; its axiom inventory is in
the receipt. The linked checker models five disjoint input/depth cases,
register and stack restoration, output publication, status construction and
the signed division instruction. In the zero-divisor case the division
instruction must not be reached. Overflow reports arithmetic code 5; a depth
failure wins before either operation. The solver must determine every branch;
unknown and unsupported instructions refuse. Mutations invert the zero guard
and alter the threshold, and must fail the symbolic checks. Concrete boundary
replays compare source-verified interpreter envelopes and native output with
an independent signed-division oracle.

Trust includes the checked source/graph projection, handwritten A64 decoder
and model, Lean, Z3, ABI, status push, valid initialized nonoverlapping memory,
loader and dynamic imports. Status push and memory contracts are assumptions;
the proof does not cover the full runtime, instruction fetch, failure of
those assumptions, or other emitted binaries. A nonzero replay exit means no
receipt is certified.
