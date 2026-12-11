# Expression-fact arena reachability in authenticated Projects

On December 11, 2026, the public Project loader reached the expression-fact arena from **two** cleanup replay paths. The lexical path matters to [#946](https://github.com/wavect/semaprax/issues/946) because it grows a separate node vector for each function measured here. An estimate based solely on reusable invocation backing misses those allocations.

| Checked-in Project | All node-vector allocations | All requested bytes | Peak live node-vector bytes | Lexical allocations | Lexical requested bytes |
|---|---:|---:|---:|---:|---:|
| calculator-project | 16 | 20,760 | 11,520 | 0 | 0 |
| catalog-scoped-record-successor | 100 | 330,480 | 46,080 | 15 | 45,840 |
| shiftsim-typed-record-successor | 136 | 510,360 | 99,840 | 64 | 237,000 |

The remaining allocations used invocation backing. Two Catalog functions and nine ShiftSim functions used lexical replay. `shiftsim.schedule.run` alone grew its vector ten times, requesting 122,760 bytes cumulatively, including 61,440 bytes for its final allocation. The retained status validator dispatches lexical functions to `lexical_replay::validate_with_index`. Its ordinary driver calls `with_budget`, which can build the arena on the active builder payer. The separate invocation branch calls `invocation::with_backing`. [Status dispatcher](../../../../src/cleanup_plan/replay/expression_facts/receiving/retained/held_status_invocation.rs) · [Lexical dispatcher](../../../../src/cleanup_plan/replay/lexical_replay.rs) · [Ordinary driver](../../../../src/cleanup_plan/replay/lexical_replay/ordinary.rs) · [Fact producer](../../../../src/cleanup_plan/replay/expression_facts.rs)

## Measurement

Each fresh process calls `project::with_authenticated_project` with the original manifest and an empty callback. The two successor fixtures use their checked-in bootstrap modules. A Rust global allocator delegates to `System` and collects native stacks during that call. An allocation counts when the stack contains `Arena::reserve_next` and exactly one of the invocation or lexical dispatchers. The sampler follows returned pointers through deallocation. Peak counts simultaneous live requested bytes for these node vectors, including overlap during replacement. Every tracked allocation was freed and none was reallocated.

The success runs scan every allocation size. Separate runs return a null allocation at one of 36 recorded growth ordinals. Each reached the same allocation prefix, returned `SPX-H006` naming the expected function and released all previously acquired node vectors. These are physical allocator refusals. The measurement does not establish a logical payer floor, the order in which individual keys and payloads drop, or an improvement from sparse storage.

## Provenance and reproduction

The measured default-feature dev rlib had SHA-256 `5687b94f52c9ff827a10010f1f20ec89eaf3cddacda45301fde24ee3be740a33`. The library was built in a shared working checkout during other edits. No clean source revision was recorded for that artifact. The receipt pins the three manifests, all their declared application sources and the checkout sources for their transitive bundled standard dependencies. The measured rlib hash binds the dependency bytes compiled into the binary. [Fixture hashes, allocation-trace digests and refusal ordinals](receipt.json)

The host was macOS 26.5.1 (25F80), Darwin arm64. Homebrew rustc 1.98.0 (`88d9e12ae`, LLVM 22.1.8) and Cargo 1.98.0 (`797e8a9bc`) built the library with one job, dev and test debug information disabled, incremental compilation disabled, and no explicit `RUSTFLAGS`, `CARGO_ENCODED_RUSTFLAGS` or `RUSTC_WRAPPER`. The probe was verified with Python 3.14.2 and Apple LLVM nm 21.0.0. It links the existing dev library with frame pointers enabled for the probe, resolves exact demangled production symbols and adjusts their addresses for ASLR. Missing or ambiguous symbols fail the check. Optimized or stripped builds may lack the required frames.

Run from the repository root with Python 3.11+ and the Xcode command-line tools. Use the existing library when available. The Cargo command builds a comparable dev library on the same toolchain.

```sh
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-target/maintenance}"
CARGO_BUILD_JOBS=1 CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 \
  cargo build --locked --offline -p semaprax --lib
python3 docs/evidence/expression-fact-arena/opt946/measure.py "$CARGO_TARGET_DIR/debug/libsemaprax.rlib"
```

The runner reports the supplied rlib hash, links a temporary executable beside it and verifies fixture hashes, ordered growth-trace digests, peak bytes and exact refusal outcomes. A matching measurement from a different library hash is a new observation. [Runner](measure.py) · [Allocator probe](probe.rs)
