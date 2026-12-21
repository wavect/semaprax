# Which editor and SDK claims can an agent check?

Status: Comparative review.

Audience: compiler authors, build engineers and agents selecting local tools.

21 December 2026 · [Reproduction](../benchmarks/cross-language-v1/ailangcore/README.md) · [Local evidence](../benchmarks/cross-language-v1/ailangcore/local.json) · [Upstream source](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/README.md)

An agent facing a broken build needs to know which command actually
works, which inputs failed, and whether a replacement package or adapter
changes the program's assumptions. AiLangCore exposes these seams clearly
through a modular SDK and a separate VM. We checked them against a
published release, then added a compiler response and four local review
tools to SEMAPRAX. This study concerns **AiLangCore/AiLang**. The earlier
[Sunholo AILANG work](AILANG-SEVENTH-REVIEW.md) covers a different language.

## What was tested

We inspected the default `develop` checkout at `4d7b14311bff60a00511b48781fe965795a8fd64`,
the [beta.58 release](https://github.com/AiLangCore/AiLang/releases/tag/v0.0.1-beta.58)
and its bundled macOS ARM64 runtime. We checked the archive digest before
extraction. The [runtime pin](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/sdk-runtime.toml) specifies AiVM
0.0.1-rc.9. The source checkout, packaged files, public launcher and
individual bytecode entry points answer different questions.

| Question | Observation on this Mac |
| --- | --- |
| Which version does the user see? | The archive was beta.58. The root README still referenced beta.33. The packaged launcher printed `ailang 0.0.1-dev`. |
| Does agent discovery work? | `agent list` exited 0 and named six clients. The [implementation](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/cli/Agent/agent.aos) lists names. This does not test installations. |
| Can the public driver check a target? | `doctor . --target nonexistent` returned `CLI001`, unknown command, exit 2. That rejected the verb before assessing the target. |
| Can the public driver check the parser? | `parse-check good.aos` also returned `CLI001`. The private command payload existed and ran directly. |
| What did the private parser establish? | A valid binding and a binding missing its name both returned success. An unclosed block produced `AILANG022` and an absent file produced `AILANG007`. |
| Which error is visible? | With a good input followed by two broken inputs, only the first broken filename appeared. Reversing the broken files changed that filename. |

The [command manifest](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/manifests/commands.toml) lists ten commands.
The archive contained seven individual command payloads. Five names
overlapped. A dispatcher can implement commands itself, so counting files
cannot establish that another command is missing. The live refusals above
are the evidence for the two specific invocations.

The [new SEMAPRAX compatibility probe](../scripts/surface_audit/CLI_COMPAT.md)
tests a caller-selected executable against an expected version. It checks
live help, accepted and rejected requests, exact source association,
framing, exit behavior and selected diagnostic bytes. The eleven probes
produced a 3,905-byte report or a 352-byte summary. A stale tool or
unexpected response refuses the check. The user must still trust the
selected executable. This local exercise does not certify a release,
validate all commands or attest the build host.

## Language and compiler design

**Source and identity.** AiLang's [node syntax](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/SPEC/IL.md) makes
child order and required attributes explicit. [Validation](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/SPEC/VALIDATION.md#required-structural-rules)
requires a name for a binding and treats generated node IDs as
compilation-local metadata. The [parser command](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/cli/ParseCheck/parse_check.aos)
checks for a program root and stops on failure. Its missing-name result
is consistent with a separate validation stage. We made no inference
about acceptance by the whole AiLang compiler. SEMAPRAX keeps readable
source and uses persistent declaration IDs for cross-revision work.
Its triage positions identify inputs within one exact request. An
expression position alone never identifies the same code after an edit.

**Evaluation and linking.** AiLang specifies [left-to-right order](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/SPEC/EVAL.md)
and an explicit environment. Its [object format](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/SPEC/AIBCO.md)
assigns module-qualified symbols, collects functions before lowering
and links in deterministic module order. These choices make forward
references and reproducible artifacts easier to reason about. A module
path also changes when code moves. For dependency review we use named
subjects with exact digests and keep paths through the dependency graph
separate from checkout locations. Linker order and dependency review
order serve different purposes.

**Self-hosting and execution.** AiLang places its compiler and command
logic in AiLang source, while AiVM executes bytecode. The
[self-host build](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/scripts/build-ailang-selfhost.sh) can use installed
or previous workers. [PR #200](https://github.com/AiLangCore/AiLang/pull/200)
addresses dynamic call lowering and [#202](https://github.com/AiLangCore/AiLang/pull/202)
addresses build pressure. The [job selector](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/scripts/lib/selfhost-jobs.sh)
uses logical CPU count with an explicit cap. A CPU count cannot guarantee
memory headroom. Here the implementation work ran in parallel, while
compilers, local SDK probes and tests ran one at a time under a memory
monitor. No self-host bootstrap, machine-code equivalence proof or
cross-platform speed comparison was attempted.

## Find every affected input without reading every message

The new [`check --triage-json`](DIAGNOSTIC-WRITER-V1.md#batch-triage)
checks up to 32 independent sources. It preserves all errors and warnings
as counts, with the code and byte range of the first error or, for a
successful input, the first warning. It groups adjacent equal summaries.
Every source still undergoes parsing and semantic analysis. The digest
covers the exact request including whitespace. A session maintains
failure status even when a later frame succeeds.

The [file reader](../scripts/target_review/TRIAGE.md) maps runs back to
argument positions. It can check one index again for all messages and
rechecks every input before printing. For example, the repeated case
returned `[[4],[8,2,0,"SPX-T202",[48,55]],[4,1,0,"SPX-P201",[49,49]]]`.
Four sources were clean, eight had two name errors each, and four had
one syntax error each. Selecting index 6 recovered both unknown names.
A caller can distinguish twenty errors from twelve failing files.

### Local token costs

Each cell gives o200k_base / cl100k_base tokens. All modes received the
same UTF-8 array in a given row. Counts cover input and output separately
and include output newlines. The full batch also returns verified
revisions, while verdicts retain all diagnostic details.

| 16 sources | Request | Full batch reply | Verdict reply | Triage reply |
| --- | ---: | ---: | ---: | ---: |
| Clean | 353 / 353 | 1,840 / 1,823 | 90 / 90 | 61 / 60 |
| Repeated errors | 353 / 353 | 2,108 / 2,091 | 1,115 / 1,103 | 97 / 96 |
| Scattered errors and warnings | 393 / 393 | 2,152 / 2,135 | 957 / 944 | 257 / 255 |

For repeated errors, one triage exchange used **450 o200k tokens** versus
**1,468** for the verdict, a 69.3% reduction. A follow-up using the
selected source and `--brief-json` added 20 input and 48 reply tokens,
bringing the total to 518. With scattered errors the corresponding totals
were 650, 1,350 and 718. The file reader can also be launched separately
and pays for a fresh batch when it does so. Request complete verdicts
first when all messages are needed.

AiLang's private syntax success cost 14 o200k tokens and the first syntax
failure cost 26. Those invocations received local filenames and produced
a single parser outcome. We did not combine those numbers with stdin
source costs or calculate a cross-language savings percentage.

## Trust boundaries and project handoff

| Upstream design and open question | SEMAPRAX action and measured result |
| --- | --- |
| [Target packages](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/Docs/Target-Packages.md#external-tool-requirements) distinguish run and publish tools. [#189](https://github.com/AiLangCore/AiLang/issues/189) tracks resolution. | [Target review](../scripts/target_review/README.md) validates scope, ordered rows and aggregate status. It distinguishes missing profiles, unavailable profiles and failed tools. A missing profile compressed from 730 to 211 bytes and retained three unobserved roles. |
| [Worker capabilities](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/compiler/worker_catalog_capabilities.aos) group syscalls by prefix. [#188](https://github.com/AiLangCore/AiLang/issues/188) asks how native adapters should relate to packages. | [Adapter review](../scripts/capability_inventory/ADAPTERS.md) compares exact imports, failure and ownership contracts, interface permits and authority. Replacing `platform.token.release` with `platform.token.audit` changed three permission fields even on an uncalled finalizer. The comparison took 2,062 bytes or 598 compact. |
| [Package guidance](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/Docs/AiLang-Packages.md#L95-L156) discusses commit pins. [Local restore](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/src/cli/Package/local_restore.aos#L69-L125) and the [repository lock](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/ailang.lock.toml) show local names, versions and paths. | [Dependency handoff](../scripts/project_dependency_review/HANDOFF.md) checks an existing lock against supplied Subject-v3 packages. A four-package diamond retained both routes to the shared leaf. A relocated copy matched. A freshly locked replacement at the same version failed replay. The 2,978-byte receipt produced a 521-byte listing. |

A tool profile describes observations by a particular host. The ordinary
SEMAPRAX CLI here could not acquire the requested offline profile. The
new reviewer exposes that limitation without asserting that Clang, Node
or Rust is absent. It never searches PATH or executes a tool named in a
report. The adapter review covers the documented v10 and v25 graph
shapes. A compatible declaration cannot establish a trusted publisher or
a correct implementation. A package receipt neither restores dependencies
nor grants execution permission to any tool they contain.

## What remains outside the comparison

At inspection there were [nine open issues](https://github.com/AiLangCore/AiLang/issues)
and [no open PRs](https://github.com/AiLangCore/AiLang/pulls). The recent
[release payload](https://github.com/AiLangCore/AiLang/pull/196),
[restored tool](https://github.com/AiLangCore/AiLang/pull/197) and
[beta.58 sync](https://github.com/AiLangCore/AiLang/pull/203) changes
are reasons to inspect packaged behavior independently of development
code. The [self-hosting task](https://github.com/AiLangCore/AiLang/issues/191)
and [handoff](https://github.com/AiLangCore/AiLang/issues/187) give context
to the split between current sources and release assets.

AiLang's [Wasm matrix](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/Docs/Wasm-Limitations-And-Matrix.md) distinguishes
CLI, browser and full-stack host behavior. Its [target and runner model](https://github.com/AiLangCore/AiLang/blob/4d7b14311bff60a00511b48781fe965795a8fd64/Docs/CLI-Target-Runner-Contract.md)
also separates artifact format from execution environment. Neither a
successful doctor check nor a package manifest proves those runtime
capabilities. [Wasm](https://github.com/AiLangCore/AiLang/issues/10),
[native AOT](https://github.com/AiLangCore/AiLang/issues/11),
[numeric coverage](https://github.com/AiLangCore/AiLang/issues/184),
[async fan-out](https://github.com/AiLangCore/AiLang/issues/56) and
[sample completion](https://github.com/AiLangCore/AiLang/issues/162)
are separate workstreams upstream. Their issue status alone does not
establish defects. This experiment measured local command behavior and
diagnostic traffic. It cannot rank native execution, Wasm, numeric
accuracy, concurrency, self-hosting completeness or model success rates.

## OPT issues

- [#2198](https://github.com/wavect/semaprax/issues/2198) Validate exact compiler doctor observations before summarizing
- [#2199](https://github.com/wavect/semaprax/issues/2199) Bind native adapter review to exact compiler import contracts
- [#2200](https://github.com/wavect/semaprax/issues/2200) Separate blocked target checks from unobserved requirements
- [#2201](https://github.com/wavect/semaprax/issues/2201) Freeze a verified local project dependency handoff
- [#2202](https://github.com/wavect/semaprax/issues/2202) Distinguish adapter retargeting from authority expansion
- [#2203](https://github.com/wavect/semaprax/issues/2203) Detect per-target regressions across compatible doctor runs
- [#2204](https://github.com/wavect/semaprax/issues/2204) Preserve diamond paths and enforce complete supplied dependencies
- [#2205](https://github.com/wavect/semaprax/issues/2205) Replay compact adapter mismatches without granting permissions
- [#2206](https://github.com/wavect/semaprax/issues/2206) Bound target feedback and omit host-specific details
- [#2207](https://github.com/wavect/semaprax/issues/2207) Replay a dependency handoff after checkout relocation
- [#2208](https://github.com/wavect/semaprax/issues/2208) Validate adapter review with live compiler and policy drift fixtures
- [#2209](https://github.com/wavect/semaprax/issues/2209) Exercise target readiness with live and hostile doctor evidence
- [#2210](https://github.com/wavect/semaprax/issues/2210) Give agents a bounded dependency handoff listing
- [#2211](https://github.com/wavect/semaprax/issues/2211) Test portable dependency handoffs against silent changes
- [#2212](https://github.com/wavect/semaprax/issues/2212) Add request-bound compiler triage for batches of standalone sources
- [#2213](https://github.com/wavect/semaprax/issues/2213) Exercise the published AiLangCore SDK against its command manifest
- [#2214](https://github.com/wavect/semaprax/issues/2214) Compress adjacent diagnostic summaries without losing multiplicity
- [#2215](https://github.com/wavect/semaprax/issues/2215) Compare multi-source rejection and recovery with AiLang parse-check
- [#2216](https://github.com/wavect/semaprax/issues/2216) Support interactive triage without widening editor modes
- [#2217](https://github.com/wavect/semaprax/issues/2217) Measure repeated, scattered and clean diagnostic traffic
- [#2218](https://github.com/wavect/semaprax/issues/2218) Differentially test triage against full compiler diagnostics
- [#2219](https://github.com/wavect/semaprax/issues/2219) Reproduce target, adapter and dependency decisions end to end
- [#2220](https://github.com/wavect/semaprax/issues/2220) Give agents a bounded file-list reader for checked triage
- [#2221](https://github.com/wavect/semaprax/issues/2221) Publish an evidence-based AiLangCore comparison and roadmap
- [#2222](https://github.com/wavect/semaprax/issues/2222) Recover full evidence for a selected diagnostic in a batch
- [#2223](https://github.com/wavect/semaprax/issues/2223) Probe a supplied CLI for version and help drift before agent use
- [#2224](https://github.com/wavect/semaprax/issues/2224) Require live diagnostic behavior behind advertised SDK commands
- [#2225](https://github.com/wavect/semaprax/issues/2225) Bind a compact SDK compatibility result to live probes
