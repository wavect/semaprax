# AILANG review III | What happens when an agent acts?

Status: Historical comparison. The [series dates and engine change](AILANG-REVIEW.md#measurement-scope) apply to the pinned results below.

Audience: language designers and benchmark maintainers.

We inspected [development source](https://github.com/sunholo-data/ailang/tree/9fad89efdb6eb53162d8a55c8551a0a13762613b)
and ran the [v1.1.0 release](https://github.com/sunholo-data/ailang/releases/tag/v1.1.0)
at `154bc3aa5df701f331cfe7da7e44038e5060b26a`. The development revision
and measured release differ. The measurements below use the SEMAPRAX
implementation through `65a9496a2` on one Darwin arm64 host. The
[tool setup](../benchmarks/cross-language-v1/ailang/README.md#local-setup)
identifies the release binary, scratch requirements and isolation.
The [first](AILANG-REVIEW.md) and [second](AILANG-SECOND-REVIEW.md)
reviews cover contracts, discovery, mutations, permissions and static budgets.

[Review IV](AILANG-FOURTH-REVIEW.md) revisits the thirteen-marker refusal,
adds an editor Quick Fix, traces shared package dependencies and checks
transcript publication after the operation budgets described here.

## Decide whether to offer a repair

AILANG shares [quick fixes](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/quickfix/quickfix.go#L47-L158)
between interactive tools and the CLI. Its [four-pass loop](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/cmd/ailang/check_fix.go#L56-L99)
checks and writes between passes. This enables progress when fixing a syntax
error exposes another error. The caller must handle a partially changed file.
The [type diagnostic report](https://github.com/sunholo-data/ailang/issues/2618)
also illustrates why source locations and stable diagnostic identities matter.

SEMAPRAX `editor-buffer suggest` checks an entire candidate before returning
original byte spans, replacement text and diagnostic codes. `preview`
regenerates it from the original buffer and requires both hashes. A separate
editor decides whether to apply it. The [rules and limits](CANONICAL-COMMENTS-V1.md#checked-repair-suggestions)
exclude guessed effects, lifted privileges and changes to contracts. AILANG's
[effect stamp logic](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/quickfix/effect_stamp.go)
is useful for discovering a missing annotation. Changing allowed effects
requires a separate decision about what the caller intended.

In the [six paired cases](../benchmarks/cross-language-v1/ailang/repairs/README.md),
both languages handled four incorrect comment markers. With twelve markers,
AILANG changed four and still reported parser errors. SEMAPRAX returned
all twelve edits in 271 `o200k_base` tokens. At thirteen, SEMAPRAX reached
its cap and returned zero edits. With two markers followed by an unrelated
type error, AILANG changed both lines and SEMAPRAX withheld the batch.

For 128 SEMAPRAX typed bindings, suggestions used 1,966 tokens and full
diagnostics used 5,235. Adding a separate preview cost 1,933 more.
One binding cost 147 tokens for the suggestion and 111 for diagnostics.
Short acknowledgments are cheaper when the caller already entrusted a
tool with edits. These response counts exclude requests and CPU time.

## Separate charging from output publication

AILANG's [budget frames](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/effects/budget_frame.go#L95-L144)
check all maxima before charging. The increment depends on membership
in the maximum map, while the minimum check consults a separate map.
In the [eight paired runs](../benchmarks/cross-language-v1/ailang/hosted/README.md),
a minimum-only print emitted a line and then reported zero uses in AILANG.
This also happened inside a helper. Adding an equal maximum passed.

The SEMAPRAX [hosted API](HOSTED-COMMAND-BUDGETS-V1.md) counts each
operation even with an unbounded maximum, verifies all active frames
before mutating any of them and checks minima on normal return. Both
minimum-only cases passed. Under a one-write maximum the second write
failed in both systems. AILANG's first line was already visible. SEMAPRAX
discarded the staged output. This property depends on the transcript
boundary. A physical side effect cannot in general be rolled back.
[Labelled egress policy](https://github.com/sunholo-data/ailang/issues/2591)
is a separate concern. A permitted number of writes says nothing about
whether their contents are appropriate. The comparison exercises hosted
command operations only.

## Distinguish a changed range from a changed dependency

AILANG's [checkpoint dry run](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/cmd/ailang/pkg_checkpoint_refresh.go#L11-L90)
shows changes and an explicit refusal reason even when the refresh cannot
finish. Its [module documentation command](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/cmd/ailang/pkg_docs_module.go#L3-L19)
distinguishes the origin of documentation. The reports on
[diamond resolution](https://github.com/sunholo-data/ailang/issues/2687)
and [package flags](https://github.com/sunholo-data/ailang/issues/2612)
suggest two requirements. Make the project being examined explicit and
compare the selected content as well as requested ranges.

The [local project comparison](../scripts/project_dependency_review/README.md)
holds both inputs and replays checked locks. A changed implementation under
the same `acme.vec` 1.0.0 coordinate and `^1.0.0` range changed the program
root without changing the interface. One complete page used 1,467 bytes
against 4,030 for the full receipt. Changing just the range to `=1.0.0`
produced a declaration change. An unsatisfied `^2.0.0` candidate refused.
A rejected snapshot yields a side-specific refusal and no partial report.
This does not acquire remote dependencies, select an upgrade, solve a
registry diamond or determine behavioral compatibility.

## Make branch coverage falsifiable

AILANG's [engine test](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/testing/engine_parity_test.go#L91-L108)
requires a real failure and at least one VM body. Its
[verification outcomes](https://github.com/sunholo-data/ailang/blob/9fad89efdb6eb53162d8a55c8551a0a13762613b/internal/verification/outcome.go#L41-L60)
also separate missing obligations from verified ones. These distinctions
matter when interpreting the [VM contract report](https://github.com/sunholo-data/ailang/issues/2616).

The [condition comparison](../benchmarks/cross-language-v1/ailang/conditions/README.md)
holds two logical leaves fixed while changing the third and the leap-year
decision. All paths returned 47316. Independent probes and logical masks
alone cannot reveal an eager or always-skipping implementation. Twelve
more programs tested reached, skipped and successful right operands with
both precondition and division failures. All 52 outcomes matched across
AILANG with contract verification and the SEMAPRAX interpreter, native
binary and Core Wasm under Node. The Wasm division failure comes from
the host division helper. This establishes neither general condition
coverage nor AILANG bytecode coverage.

## Focused reproduction

Use a private SSD Cargo target and run one command at a time. The linked
trial directories give the Python, driver and live comparison commands.
The three selections below passed 7, 15 and 1 tests. Sixteen Python tests
passed across the four directories, including real package fixtures.
The full quality gate and the changed route were excluded.

```sh
cargo test --locked --offline -j1 -p semaprax --test useful_data line_command_io_native:: -- --test-threads=1
cargo test --locked --offline -j1 -p semaprax --test projections editor_buffer -- --test-threads=1
cargo test --locked --offline -j1 -p semaprax --test offline_package help_keeps_frozen_package_resolve_usage_and_current_cli_snapshot -- --test-threads=1
```

The [follow-up](OPT-FOLLOW-THROUGH.md#which-checks-can-reject-an-unsafe-assumption)
extends invocation budgets to native and Core Wasm entry points and tests
contract changes with replayed, multi-variable counterexamples.
