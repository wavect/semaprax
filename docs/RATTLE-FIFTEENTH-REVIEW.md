# Machine instructions in the released native compiler’s output

Status: Comparative review.

Audience: compiler and agent tooling contributors.

20 December 2026 · [Previous experiment](RATTLE-FOURTEENTH-REVIEW.md) · [Lean rules](../proofs/postfix/NativeISA.lean) · [Linux replay](../.github/workflows/opt-native-isa.yml)

The packed expression compiler can emit its own tiny Linux executable.
Users of `semaprax build --target native` get a different program. The
released compiler translates a module into C, invokes Clang and links a
runtime. This experiment examines those linked bytes and times those
files against the unmodified Rattle `exprc` example.

## What Lean checked

The [earlier translation validator](RATTLE-TWELFTH-REVIEW.md#native-c11-and-clang)
recognizes the successful paths in nine release binaries. It assigns
meanings to instruction patterns. This time the arithmetic instructions
and immediate loads must also decode and have the expected register effects
in the [upstream x86 model](https://github.com/anthropics/rattle/blob/3237c1496bb7566637d2bacf51c67d8c984d4e56/x86-model/x86-demo/X86Demo/Proofs/Instructions.lean).

The [replay](../benchmarks/cross-language-v1/repair_context/native_isa.py)
regenerates each module from the original expression and requires the same
source, executable and earlier proof digests. It extracts the actual `main`
and helper bodies from executable ELF segments. A Lean `Effect` proof pairs
portable instruction decoding with `Sets` for all incoming register files.
No concrete register snapshot is assumed.

| Path | Register operations on the validated path | Result |
| --- | --- | ---: |
| Six constant results | Load RSI with a sign-extended immediate, zero-extend ESI or clear ESI | −21, 5, −5, −7, 0, 1 |
| Depth | Start RDX at 9. Load ESI with 5 through 9 and add each to the prior result. | 44 |
| Multiplication | Start ESI at 729 and multiply RSI by 9 into RAX thirteen times. | 1,853,020,188,851,841 |
| Token limit | Start ESI at 1 and negate RSI twenty-eight times. | 1 |

Every case also proves that the XOR before the variadic call clears EAX
and preserves RSI and memory. For the six folded cases, `Arguments`
composes the two adjacent instructions using the x86 `Computes` relation.
It establishes RSI and RAX together for every incoming register file
and memory, including every choice of unspecified flags.
The call’s signed displacement must resolve to the `printf` PLT entry.
The three helper binaries each contain four additional matches for the
same XOR and call prefix on diagnostic paths. Checking only the prefix
would allow the wrong instruction to stand in for the one used for output.

Each `releaseResult` witnesses one integer for the generated module,
the native validator and the register calculation. The separate parse
and projection proofs connect that module to the original expression.
The replay changes the first operand opcode, the entry byte and the call
target, and changes the arithmetic opcode wherever a helper is present.
Lean must check the corresponding refusal for each change.

### Where the processor proof stops

`DataPath` composes the arithmetic operations at their register interfaces.
The [success-path validator](../proofs/postfix/ProductionNative.lean)
still accounts for stack cells, calls, status branches, stores, reloads
and signed range checks. The processor proof does not show that the
hardware follows each branch or delivers every intermediate value across
those calls. The ELF reader, dynamic loader, C runtime and `printf` also
remain outside that proof. The result applies to these nine files from
v0.10.1. The separate [Linux process theorem](RATTLE-FOURTEENTH-REVIEW.md#proof-obligations)
covers the freestanding expression target.

## Direct Linux comparison

The [initial run](https://github.com/wavect/semaprax/actions/runs/50564179386)
used the same nine cases as the release translation experiment. All
eighteen executables printed exactly the expected signed decimal line,
returned zero and wrote nothing to stderr. The [comparison](../benchmarks/cross-language-v1/repair_context/release_pair.py)
checks both sets of ELF digests before timing. Rattle’s example CLI was
built with `--unproved` from the [pinned sources](../proofs/postfix/exprc.sha256).
Its observed behavior is empirical evidence.

| Input across nine programs | Bytes | cl100k_base | o200k_base |
| --- | ---: | ---: | ---: |
| Postfix files supplied to the SEMAPRAX translator | 234 | 64 | 64 |
| Expressions supplied directly to Rattle `exprc` | 316 | 136 | 136 |
| Generated modules supplied to `semaprax build` | 2,594 | 1,162 | 1,162 |

The short symbolic notation used 52.9% fewer tokens than Rattle’s
word-based notation on these files. Spacing varies. The earlier
[matched-space comparison](RATTLE-FOURTEENTH-REVIEW.md#input-token-cost)
controls for that difference on a larger corpus. The generated module
requires 8.54 times as many tokens as the Rattle expression. An agent
can send 64 tokens and have the local translator produce the module.
If the agent must read or generate those modules, the 64-token figure
understates its cost. These figures exclude prompts, command lines,
compiler implementation, proofs and traces.

| Measurement | Rattle `exprc` | SEMAPRAX v0.10.1 native |
| --- | ---: | ---: |
| Combined ELF file bytes | 3,545 | 145,176 |
| Median of nine round medians | 137.455 µs | 400.061 µs |
| Faster case-rounds | 81 | 0 |

Each round warmed both binaries once per case. The [raw observations](../proofs/postfix/native-isa-launches.json)
contain 648 timed launches, alternating ABBA BAAB and BAAB ABBA by case.
The shared recorder calls A `direct` and B `folded`. In this experiment A
always means Rattle and B always means the release compiler’s output,
including the three programs with runtime calls. Each case contributes
the difference between two four-launch medians. Taking the median over
cases, then rounds, gives **+261.119 µs** for SEMAPRAX in the first run.

The elapsed interval includes process creation, startup, printing, pipe
capture and exit. It excludes compilation. Rattle emits a freestanding
binary. The release executable dynamically links libc and uses `printf`.
The 40.95-fold file size ratio excludes external libraries. These
measurements cannot isolate arithmetic throughput or establish the
cost of any one library. Repeating nine inputs on one host yields nine
distinct programs per compiler, even after hundreds of launches.

## Replication and trust

The [second job](https://github.com/wavect/semaprax/actions/runs/50564569051)
at `9b2aa7a39` added the composed register proof. The rebuilt modules,
both sets of binaries, stdout and token counts matched the first job
exactly. In this [second sample](../proofs/postfix/native-isa-replication.json),
Rattle won all 81 case-rounds again. The medians were 194.482 µs for
Rattle and 480.002 µs for SEMAPRAX. The paired difference was +286.147 µs.
Both runs used hosted Ubuntu x86-64 workers. The prior packed target’s
timings belong to a different experiment.

Both jobs used Lean 4.33.1 and a digest-verified [upstream proof build](https://github.com/wavect/semaprax/actions/runs/50552410901).
The [deterministic record](../proofs/postfix/native-isa-observations.json)
comes from the second job. It lists the source modules, per-file digests,
instruction offsets, intermediate values and axiom inventories. Each set
of raw timings is bound to the same comparison digest. The
[manual workflow](../.github/workflows/opt-native-isa.yml) rebuilds the
upstream proof from source. The [offline report](../benchmarks/cross-language-v1/repair_context/release_report.py)
recounts both archived samples and checks fresh replay evidence when
given a transcript. [Reproduction commands](../proofs/postfix/README.md#production-register-proofs-and-direct-benchmark)
are available alongside the proof.
