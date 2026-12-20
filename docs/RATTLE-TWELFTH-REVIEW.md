# Independent machine code and production translation checks

Status: focused experiment on the Linux x86-64 release and Core Wasm.

Audience: compiler contributors, tool authors and reviewers.

20 December 2026 · [Prior proof](RATTLE-ELEVENTH-REVIEW.md) · [Reproduction](../proofs/postfix/README.md#independent-backends) · [Hosted workflow](../.github/workflows/opt-independent.yml)

The [previous comparison](RATTLE-ELEVENTH-REVIEW.md) used the Lean demo
to turn an instruction plan into a Linux executable. This review separates
three different questions.

1. Can SEMAPRAX produce all the machine code and ELF metadata itself?
2. Can a different implementation do less work under the same correctness
   specification?
3. What behavior can we establish about the actual v0.10.1 production
   compiler's emitted instructions?

The [clean Linux comparison](https://github.com/wavect/semaprax/actions/runs/50557214475)
at `5488b20ec` rebuilt the pinned processor model and matched all three
published records. The [production-only replay](https://github.com/wavect/semaprax/actions/runs/50558447729)
at `bbc6ef4a2` checked the general theorems, applied them to release
outputs and tested source and binary mutations without fetching Rattle.
Both workflows are manual. Neither run included the repository-wide gate.

## Measured results

The [direct encoder](../proofs/postfix/independent-observations.json)
matched Rattle `exprc` byte for byte on **363 distinct input files**.
That set combines the 356 accepted inputs of the pinned grammar corpus,
the original nine fixtures and two stack-layout probes after deduplicating
by input bytes. A 511-byte file allocates one stack page. A 512-byte
file allocates two. The kernel checked the complete ELF for each file.
Both source layouts had to regenerate the approved bytes before either
side could run. That produced 1,452 successful Linux executions. The
first nine also exercised 18 failed writes across the two compilers.

The [folded target](../proofs/postfix/folded-observations.json) produced
smaller programs and fewer guest steps in all nine pairs. The two
seeds, 1 and 17, gave identical step counts in this sample. The numbers
below use one seed. Every pair also passed native execution and both
write-failure checks. An executable model step is a count in `x86-run`,
not a cycle, a wall-clock duration or a measure of compilation work.

| Expression | Folded bytes | Rattle bytes | Folded steps | Rattle steps |
| --- | ---: | ---: | ---: | ---: |
| Sample | 295 | 371 | 100 | 128 |
| Subtraction | 279 | 355 | 54 | 70 |
| Negative subtraction | 287 | 355 | 77 | 94 |
| Balanced tree | 287 | 380 | 77 | 102 |
| Zero | 279 | 343 | 54 | 66 |
| Depth limit | 287 | 427 | 77 | 123 |
| Multiplication chain | 399 | 538 | 399 | 561 |
| Token limit | 279 | 433 | 54 | 96 |
| Whitespace limit | 279 | 343 | 54 | 66 |
| **Total** | **2,671** | **3,545** | **946** | **1,306** |

The reductions are **24.7% in total file bytes** and **27.6% in total
guest steps**. The folded compiler specializes closed expressions. The
reference compiler computes the expression during guest execution. An
application with unknown runtime operands cannot take this shortcut.

### Input cost on the 356 accepted grammar cases

| Tokenizer | Layout | SEMAPRAX | Rattle | Fewer / tied / more |
| --- | --- | ---: | ---: | ---: |
| cl100k_base | Minimal | 752 | 1,463 | 342 / 14 / 0 |
| o200k_base | Minimal | 750 | 1,463 | 342 / 14 / 0 |
| cl100k_base | Matched spaces | 1,494 | 1,819 | 325 / 31 / 0 |
| o200k_base | Matched spaces | 1,494 | 1,819 | 325 / 31 / 0 |

Matched spacing uses one separator between tokens and a final line feed.
Minimal input retains only required separators. Rattle uses words such
as `sub` where the postfix example uses `-`. Token savings range from
17.9% for matched spacing to 48.6–48.7% for minimal input. The original
nine fixtures reproduced 55 versus 127 minimal tokens and 131 versus
136 space-matched tokens. These are counts of the example languages'
input strings. They exclude compiler implementation, generated files,
proof and agent context. Most grammar cases are small digit pairs, so
these percentages should stay attached to this corpus.

## The two independent targets

Both start with [portable.spx](../proofs/postfix/portable.spx). A digit
loads RAX, `p` saves it, `r` restores a saved word to RCX, and the next
binary operator combines RAX and RCX. Only a pure, closed expression can
use this right-first evaluation. The source limit is 128 bytes, 31 tokens
and eight live postfix operands.

### Direct encoding

[elf.spx](../proofs/postfix/elf.spx) accepts one plan, checks its register
and stack transitions, encodes the instructions, emits the printer and
exit paths and constructs the ELF header and both load segments. It
writes lowercase hex plus LF. The host converts hex to bytes without
adding instructions or data. No Rattle executable, Lean code, linker or
assembly tool participates in this stage. The resulting instruction
sequence deliberately matches the upstream demo's output.

[Independent.lean](../proofs/postfix/Independent.lean) checks the literal
instruction fragments against the reference encoder and proves the
concatenation by structural induction. The code length is at most seven
bytes per tree node. Together with the fixed header and runtime this
discharges the loader's fit condition for the bounded trees. The reference
header function is part of the proof specification. The kernel checks the
entire observed ELF, so a wrong size, stack address or instruction byte
fails even when a native launch would return the same answer.

### Folding closed expressions

[folded.spx](../proofs/postfix/folded.spx) evaluates the validated plan
during compilation. It emits pushes for the signed decimal characters in
reverse order followed by a checked output loop. The syscall number,
descriptor and count all equal one. Two register copies replace repeated
immediate loads. No guest division or sign conversion remains.

[Folded.lean](../proofs/postfix/Folded.lean) establishes that pushing
characters in this order puts the next output byte at the top of the
stack. It proves that the loop emits those bytes in sequence and exits
successfully, then connects the instruction proof to the ELF loader.
The checker must prove a nonempty output, exact file equality, successful
instruction encoding, file fit and stack room for the characters. An ELF
that would print a different number cannot satisfy the source claim.

The two process proofs use [Anthropic's processor and Linux model][linux]
and its [ready-launch assumptions][demo]. These include valid settings
and launch, a fair run, permission for both system calls, open stdout and
a reliable environment in which writes succeed. Linux tests with stdout
redirected to `/dev/full` separately check the error path. This runtime
optimization applies to closed expressions with known outputs. It moves
work into compilation, and gives no general latency guarantee.

## What the production checks establish

The [production observations](../proofs/postfix/production-observations.json)
record nine native executables and nine Wasm modules. The
[production replay](../benchmarks/cross-language-v1/repair_context/production_replay.py)
runs the actual released CLI on canonical modules generated by
[compiler.spx](../proofs/postfix/compiler.spx). Each has a sequence of
named `i64` temporaries and a final result. Both validators supply the
exact ASCII module to one Lean source relation. It checks the spelling
of every instruction and binder, requires backward references and
evaluates the operations with signed overflow checks. Python proposes
the operation list and Lean checks its projection.

### Native C11 and Clang

The [ELF reader](../benchmarks/cross-language-v1/repair_context/native_elf.py)
locates the linked `main` and arithmetic functions in executable load
segments, the signed output format in read-only memory and the `printf`
call target via the PLT relocation. The checker inspects the actual binary,
without substituting a recompiled assembly listing.

[ProductionNative.lean](../proofs/postfix/ProductionNative.lean) follows
two success paths. Six programs set RSI directly after constant folding.
Three initialize a runtime frame and make a chain of checked arithmetic
calls. The depth case adds into successive cells. The multiplication
case uses a specialized multiply by nine. The negation case uses the
subtraction helper specialized to a zero left operand. The validator
checks operand loads, stack offsets, call destinations, helper arithmetic,
non-overflow paths, stores and reloads, the format address, variadic register
setup and zero-return sequence. The signed argument to `printf` must equal
the source result.

This is a restricted x86 instruction model for those Clang shapes. It
assumes a valid System V call frame, an ordinary successful return from
`printf` and the symbol-to-address mapping checked by the reader. It
does not formalize dynamic loading, external libraries, unwind paths,
arbitrary failure branches or the whole host process. The stronger Linux
theorem above applies to the two freestanding example targets.

### Core Wasm

The [Wasm reader](../benchmarks/cross-language-v1/repair_context/production_wasm.py)
checks the section structure, imports, entry point, global and wrapper.
[ProductionWasm.lean](../proofs/postfix/ProductionWasm.lean) checks both
the exact operation encoding and an independent interpretation of the raw
function bytes. The interpreter checks the local declarations, entry and
exit sequences, initializations, stack effects and calls to the admitted
checked arithmetic imports. The model assumes a fresh wrapper invocation
and the specified behavior of those imports. Node executes each module
with the repository's scalar host. The proof covers this byte grammar
and these concrete outputs. An arbitrary Wasm engine or host is outside
the claim.

## General guarantees for the production fragment

[WasmRefinement.lean](../proofs/postfix/WasmRefinement.lean) proves by
induction that the byte interpreter agrees with the source evaluator for
every well-scoped sequence of one to 31 bindings. Digits, checked addition,
subtraction, multiplication and negation are admitted. A binding can use
an earlier value more than once. The proof accounts for the number of
interpreter steps, the local declarations, the result slot and the empty
operand stack between bindings. An overflowing operation returns failure
even if a later binding would otherwise return a constant.

[NativeRefinement.lean](../proofs/postfix/NativeRefinement.lean) proves
that the folded instruction forms recover the source value for every
integer from −2,147,483,648 to 4,294,967,295 inclusive. It checks the
little-endian representation, zeroing, sign extension and zero extension.
It requires the emitted bytes to match that form and both relative
addresses to resolve correctly. The three helper chains are checked
individually by reduction.

The [separate replay](../.github/workflows/opt-refinement.yml) uses
only Lean core for the formal proofs. It checks the published source and
artifact digests, applies the theorems to freshly extracted bytes and
proves an equality between the two backend results for each pair. A
tenth Wasm case repeatedly squares nine, using one temporary twice at each
step. The fifth square overflows. Even changing the starting digit to eight,
which also eventually overflows, must invalidate the original source proof.

The [standalone checker](../proofs/postfix/README.md#checking-a-new-wasm-module)
accepts new source and Wasm pairs without a fixture inventory. These are
translation validation results. They depend on checking the encoding of
each supplied artifact. They do not prove that the Rust compiler, Clang
or any later release always emits an admitted encoding.

## Trust and reproduction

The process logic in `Folded.lean` adapts the upstream [demo proof][proof]
under Apache 2.0. See the accompanying [license](../proofs/postfix/third-party/rattle/LICENSE)
and [notice](../proofs/postfix/third-party/rattle/NOTICE). The release
attestation, Rattle community compiler, CLI build with `--unproved` and
community x86 runner have the [same provenance limits](RATTLE-ELEVENTH-REVIEW.md)
as before. Lean's kernel checks the proof terms. The Python harness,
file extraction and underlying tool and machine assumptions still matter.

[linux]: https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model/x86-user
[demo]: https://github.com/anthropics/rattle/tree/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model/x86-demo
[proof]: https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model/x86-demo/X86Demo/Proofs/Correct.lean
