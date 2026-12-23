# Boundary review (read-only)

Two review views for the Rattle comparison (#1004), derived from the real
SEMAPRAX compiler's JSON for the exact held inputs:

1. **Foreign path** (`foreign_path.py`): one public wrapper → one checked
   scalar forwarder → one guarded Rust import. Shows which caller relies on each
   foreign assumption, what the return guard checks and what it does not,
   compares base and candidate assumption sets, and evaluates host policies.
2. **Target effects** (`effect_diff.py`): for an exact base and candidate,
   per-entrypoint changes to permits, declared effects, reachable host/foreign
   operations, failure sources, cleanup obligations and output publication,
   plus interpreter/native/Core Wasm status. Each change has one stable call path.

Python standard library only. Nothing here changes compiler semantics, adds a
Workspace or publication route, or grants a capability.

## Where each fact comes from

| Fact | Source | Tag |
| --- | --- | --- |
| Call edges, operations, effects, permits, status sources, cleanup plans | `semaprax graph <file>` (module Graph JSON, walked in emitted order) | `static` |
| Wrapper/forwarder shape, parameter order, acyclicity, effect propagation | the same Graph, re-derived for each call | `independently_proved` (source route only) |
| Native / Wasm admission | `semaprax build … --target native\|wasm` into a private temporary directory that is then deleted; the output is never run | `static:compiler_build` |
| Foreign behaviour (effects, callbacks, panics, shared state), return range | LAW-09 `assumptions.json`, bound by exact bytes | `declared`, or `unknown` when not assumed |
| Package, features, lock, target, provider source, adapter | `binding.json`, with every referenced file bound by digest | declared, digest-bound |
| LAW-09 report | `report-expectations.json` or any submitted report | `untrusted_projection`; compared, never promoted |
| Interpreter / native outcomes, physical flush | `observe.py` receipts, accepted only for the current source and compiler digest | `tested` |
| Anything else | not derived | `unobserved` / `unevaluated` / `not_projected` |

`checked_at_runtime` stays empty in every view this module produces. The
review never observes the generated SDK guard (see Limitations).

## Foreign path profile

The review refuses with a stable code, and never passes, on any of these:
`missing_link`, `wrong_link`, `wrong_symbol` (Graph `rust_path` or binding
differs from the request), `parameter_order_changed`, `unsupported_branch`,
`unsupported_statement`, `unsupported_contract`, `unsupported_extra_operation`,
`call_cycle`, `unsupported_signature`, `effect_not_propagated`, `source_drift`,
`stale_review`, `view_digest_mismatch`. The direct route (wrapper → import,
`forwarder: null`) is still admitted.

Every condition carries a `meaning_digest`. `diff_assumptions` reports added,
removed and changed conditions even when the public signature and route are
unchanged. `changed_sections` names exactly which held input or derived section
moved. `verify_current` recomputes the view from the current files and refuses
a stale or edited view.

`evaluate_policy` behaviour:

- `strict` and `theorem_required` always refuse. A submitted report is not
  consulted, even when it claims `foreign_internals_proved: true`.
- `conditional` must name the exact view digest and the same target, and must
  accept every declared condition. An `unknown` condition cannot be accepted.
  The result has `grants: []` and is not transferable to another target, such
  as Wasm.

## Target effects profile

`review_effects` returns complete evidence. `summarize` returns a compact view
with complete per-category counts and a JSON-pointer `ref` into the evidence
for every change. `verify_summary` requires the summary to be exactly what the
evidence implies. `verify_current_effects` recomputes from held inputs before
it shows a previously produced summary. Transcript creation (`may_stage`),
the success-only sealing policy (`terminal-success-only`), the observed outcome
and the physical flush are separate facts.

## Run

From the repository root, build the compiler:

```sh
cargo build --locked -p semaprax --bin semaprax
```

Then run from `benchmarks/cross-language-v1`. The run is non-isolated because
it imports this package from the current directory:

```sh
python3 -m boundary_review --compiler ../../target/debug/semaprax \
  foreign --request boundary_review/fixtures/foreign/request.json
python3 -m boundary_review --compiler ../../target/debug/semaprax \
  effects --base boundary_review/fixtures/effects/base.spx \
  --candidate boundary_review/fixtures/effects/transitive_write.spx \
  --entry fx.main --entry fx.pure
python3 -m boundary_review --compiler ../../target/debug/semaprax \
  observe --source boundary_review/fixtures/effects/transitive_write.spx --target interpreter
```

For the full suite, follow [Native stdout observations](#native-stdout-observations)
below. Build the transcript emitter before running the tests.

If `SEMAPRAX_BIN` is unset, the tests use `target/debug/semaprax` and skip when
it is missing. The provider tests need `rustc` on `PATH` or `RUSTC`. The native
receipts and native admission need the C toolchain the compiler normally uses.
If you build into a private `CARGO_TARGET_DIR`, point `SEMAPRAX_BIN` at it.

## Fixtures

- `fixtures/foreign/forwarder.spx`: `interop.public_add` → `interop.add` →
  `host.add` (`fixture_math::add`). Assumptions and the LAW-09 report are read
  in place from `examples/law-packs/foreign-boundary/`.
- Providers: `rust/honest.rs` (42), the pack's `bad-return.rs` (1042, out of
  range), and two in-range-but-wrong bodies: `rust/wrong_in_range.rs` (21) and
  the pack's `weak-law.rs` (0). The independent oracle is saturating addition.
- `adapter/host_add_guard.rs` is a **hand-written stand-in**. It is not a
  generated adapter and is used only to show that its bytes are bound.
  `Cargo.lock` is likewise a hand-written fixture lock.
- `fixtures/effects/`: base (pure) → `permit_only` (permit, no reachable
  write) → `transitive_write` (`fx.main → fx.emit → stdout_write`) →
  `fail_after_stage` (division by zero after staging).
- `fixtures/stream_v24/`: the Project v24 native-only command from
  `src/project/tests/stdin_stream_command.rs`. Tests canonicalize a temporary
  copy with `semaprax fmt`.

## Native stdout observations

Build the probe from the same checkout and profile as the compiler, from
the repository root. The scalar CLI refusal SPX-B103 stays visible in the
static admission report. The observed adapter identifies the separately
selected native stdout transcript profile, its emitter and the generated C.
Only the observer runs the generated program. The review reads receipts.

```sh
cargo build --locked -p semaprax --lib --bin semaprax
debug="${CARGO_TARGET_DIR:-$PWD/target}/debug"
rustc --edition 2021 -L "dependency=$debug/deps" --extern "semaprax=$debug/libsemaprax.rlib" \
  benchmarks/cross-language-v1/boundary_review/transcript.rs -o "$debug/transcript"
cd benchmarks/cross-language-v1
SEMAPRAX_BIN="$debug/semaprax" SEMAPRAX_TRANSCRIPT_EMITTER="$debug/transcript" \
  python3 -m unittest discover -s boundary_review/tests -t . -v
```

The probe fills its output buffer with nonzero bytes before running and checks
the entire buffer on failure. The interpreter and native receipts apply only
to the executed main entry point. They cannot establish a sibling's behavior.
The closed-pipe control is an adapter observation. It never rewrites the
status of the successful semantic invocation.

## Limitations

- **Selected imports are not reachable through the CLI.** `import rust selected
  fn` requires an authenticated API index (`SPX-B147`), and only the Rust
  library harness constructs one. The fixture uses the indexed, unselected form
  `import rust fn … from "fixture_math::add"`, which selects Graph v52.
- **LAW-09 SDK evidence is not replayed.** `ForeignCallerCertificate`, the
  guarded SDK builder and the conditional strict route are library APIs with no
  CLI. This module reuses the pack's declared assumptions and its report
  projection only as declared or untrusted data.
- **The SDK guard is not observed.** The out-of-range import failure (status
  40909 before result publication) is not observed here.
  `expected_guard_outcome` states what the declared range implies, and
  `guard_outcome_observed` is always `false`. The existing owning gate observes
  it:
  `cargo test --offline --locked -p semaprax-native-rust-interop --lib public_sdk::indexed_tests::indexed_project::guarded_indexed_project_sdk_checks_physical_return_before_semantic_publication -- --exact`
  (with `RUSTC`, `CLANG` and `SEMAPRAX_ARCHIVER` as in the pack README).
- **Provider bodies run outside the SDK.** They are compiled with `rustc` and a
  fixed driver.
- **Binding identities are declared.** The binding's target triple, package and
  features are not verified against a real build. They are bound so that a
  change is visible. The adapter bytes are not authenticated.
- **"Public" means an explicit persistent `@id`.** Project export membership is
  not checked because the foreign fixture is a single source file.
- **Project inputs give call edges only.** `semaprax graph semaprax.toml` emits
  `semaprax.project-semantic-graph.v1` to `v8`, which have declarations and
  cross-file call edges but no bodies, effects or cleanup plans. Another schema is
  refused by name. Project sides report
  `reachable_functions` and list every other fact as `not_projected`. Target
  admission still comes from real builds.
- **The interpreter has no compile-only admission route.** It is `unevaluated`
  unless a receipt exists. Receipts are produced only for single source files.
- **Failure-source comparison uses (lane, producer kind, callee) keys.** It does
  not use revision-scoped expression ids, and it does not distinguish repeats of
  an identical key.
- **Unknown callees stay visible.** A callee that is not a Graph function, an
  import or a `core.*` id is reported as `unresolved`.
- Cost reports separate pinned local tokenizer counts from the byte estimate.
  The tokenizers require the same offline cache as ../repair_context.
  Neither figure measures billed usage.
- The foreign review shares the graph loader and import identities. A missing
  provider remains unknown in the effect summary.

## Separate linked SDK check

The [two-hop SDK review](../../../docs/FOREIGN-LAW-FRONTIER-V1.md#experimental-two-hop-review)
replays retained Project and physical SDK inputs. The Python comparison above
remains a separate read-only fixture. Its output cannot substitute for SDK
evidence. The focused `opt-sdk.yml` workflow runs both physical tests in
sequence and can be dispatched manually.
