# Kernel-0 lowering and complete Wasm files

There are two results of different strength. For Kernel-0 programs (`i64` and `bool`),
also [with prints of literals and numbers](#every-program-with-prints), there are
theorems about all programs, and a check that a file is the module they speak of. For
programs with [assignments, loops and early exits](#programs-with-loops) there is one
as well, about each run that ends. For these statements the source evaluator `say` is
itself the definition of the meaning; nothing connects it with another semantics of
the language. It also defines which bytes a print writes. The second result is [about
one file at a time](#one-file-at-a-time): Lean evaluates that file and its module and
compares them. Both approaches can handle self tail calls. Neither result proves
the Rust compiler correct. Both rest on these assumptions, which are not proved:

1. The arithmetic and contract imports in the JavaScript behave as in the
   [arithmetic model](../wasm-arithmetic/Host.lean), and the print imports as listed in
   [Assumptions about printing](#assumptions-about-printing).
2. The Wasm engine accepts the module and executes it as the [machine
   model](core/Machine.lean) says, with enough memory and stack.
3. The compiler reads the source text as the program that the text spells in the
   Lean model. The per-file proofs compare tokens, the others the whole canonical text.
4. The Lean kernel is right. The axioms are `propext`, `Classical.choice` and
   `Quot.sound`.

The general result for Kernel-0 covers every **finite evaluation derivation** of the
[Kernel-0 syntax](../../docs/SEMANTIC-KERNEL-V1.md). It quantifies over
the function table, binding environment, expression and initial operand
stack. A separate validator checks concrete source and module bytes
against that same model. [`Bridge.Certified`](core/Certified.lean)
requires [symbolic agreement](Agreement.lean), [independent execution](core/Joint.lean)
and a [structural proof](core/SIMULATION.md) for all functions and branch arms.

## How far this is from a proved compiler

[#2528](https://github.com/wavect/semaprax/issues/2528) asks for a proof about all
programs that the compiler accepts, on each target it claims. This is the state:

| Obligation | Proved | Missing |
| --- | --- | --- |
| Source semantics | `i64`, `bool`, calls, contracts and prints of literals and numbers. For assignments and loops the evaluator `say` is the definition | Records, variants, text values, arrays, ownership, generics, effects, agents. The language has no formal semantics as a whole |
| Lowering | A Lean lowering for these programs, right for each of them that ends | Self tail calls, and the overflow checks that a plain build omits. The Rust code: each module is compared with the Lean lowering or run in Lean |
| Termination | Programs without assignments, loops and recursion come to an end | Nothing is said about a program that does not, nor that a loop ends |
| Failure status | Arithmetic codes 1 to 8 and contract codes 1 and 2. A refused call depth is excluded by ranks or named as the other outcome | Output over 16,777,216 bytes, the statuses of allocation, text and host calls |
| Memory | [Literal tables](../wasm-literals/README.md) that nothing writes to | Loads, stores, frames, allocation, cleanup |
| Runtime and engine | Nothing. They are the assumptions above | A model of the JavaScript, and an engine with its own proof |
| Core Wasm | The rows above | All other modules, among them those with several exports |
| Darwin arm64 | Single linked functions, in the `darwin` directories beside this one | A lowering for more than one function shape, clang and the C runtime |
| Linux and Windows | Nothing | All |

Text values are finite work ([plan](#plan-printing)), and so are the omitted checks:
a proof that the interval of an operand contains each of its values. A semantics of the whole language and a proof of the Rust
code, clang and the engines are research without a known end. Until then each file
needs its own check.

## What is proved

1. [Eval](Eval.lean) evaluates integers, booleans, variables, all checked
   arithmetic and comparisons, unary operators, lazy connectives, conditionals,
   lets and calls. The argument rules preserve order and stop on the first
   fault. The model uses the [arithmetic ABI](../wasm-arithmetic/Host.lean).
2. [Bindings](Bindings.lean) proves simultaneous closing commutes with
   contracting the innermost binder. [Source](Source.lean) constructs
   `Kernel0.Steps` from a closed expression to its value or a
   `Kernel0.FaultRedex`. The existing small-step relation has no numeric
   status. The refined evaluation carries the arithmetic code or the
   failed kind of contract.
3. [Lower](Lower.lean) compiles the table and proves simulation.
   A successful evaluation pushes one value above the original operand
   stack. A call consumes arguments in reverse stack order and enters
   the callee with the ordinary parameter order and an empty operand
   stack. A failure propagates through the unexecuted suffix.
4. [Execute](Execute.lean) runs symbolic instructions independently of
   the evaluation derivation. Every finite run gives the same answer for
   all sufficiently large nesting budgets. This implies uniqueness of
   both stack and environment evaluation results. [Check](Check.lean)
   returns a derivation with each source result, including failures.
   Exhaustion or a missing premise yields no certificate.
5. [Encoding](Encoding.lean) assigns typed local slots, checks the
   operand types of both branches, selects arithmetic imports and
   comparison opcodes and encodes signed and unsigned immediates.
   [Module](Module.lean) constructs the type table in first-use order,
   all imports, functions, global, export, local declarations, instruction
   bodies, depth guards and entry wrapper. [Render](Render.lean)
   independently prints the canonical source from the same function
   table and validated names.
6. [Scalar Wasm execution](core/README.md) starts from the raw module
   and checks the final depth and every import event. The source,
   symbolic stack, decoded machine and Node must agree on the return
   value or exact fault.
7. [Decoded instruction simulation](core/SIMULATION.md) applies to any
   function table satisfying the structural relation. It follows
   source evaluation through calls, including a possible refusal at
   depth 257. Concrete certificates rule out that refusal. For checked
   call graphs whose longest path fits the runtime budget, the
   [ranked proof](core/Ranked.lean) does so without a measured run.
8. [Executable lowering](core/Build.lean) checks source admission and
   generates an instruction image. [Totality](core/Total.lean) derives
   a finite source evaluation, source steps and an eventual matching
   export for every accepted program with a checked rank budget.
   The file theorem adds one premise, equality of the independent
   decode with the generated image. Both hold for a plain and for a
   certified build.
9. [Complete file serialization](codec/README.md) discharges that
   decoder equality for every successful invocation of the Lean
   writer. A [single-input verifier](codec/README.md#verify-another-file)
   also compares the bytes with the Rust build and can return them
   after the source, runtime and constructive checks pass.
10. [Resource bounds](total/README.md) derive writer success from
    admission and numeric conditions, with no supplied encoding or
    static-validation premise.

## Run one check at a time

Use absolute paths to a trusted SEMAPRAX CLI, Node with WebAssembly and Web
Crypto, Lean 4.34.0, Python 3.11 or newer and an existing private scratch
directory. Run from the repository root.

```sh
export SPX NODE LEAN
"$PY" -I -B proofs/kernel-stack/test_reify.py -v
"$PY" -I -B proofs/kernel-stack/test_artifacts.py -v
"$PY" -I -B proofs/kernel-stack/test_replay.py -v
PATH="$(dirname "$NODE"):$PATH" "$PY" -I -B proofs/kernel-stack/core/test_trace.py -v
"$PY" -I -B proofs/kernel-stack/replay.py \
  --compiler "$SPX" --lean "$LEAN" --node "$NODE" --scratch "$SCRATCH" \
  --verify proofs/kernel-stack/receipt.json
```

Omit `--verify` for a fresh local receipt on stdout. Binary hashes and
tool names are part of the receipt. A locally rebuilt tool can change
the receipt even when every program has identical semantics.

The receipts of the [writer](codec/README.md), the [total check](total/README.md) and
the recursive programs pin each other. For another compiler write all of them again,
one Lean process after the other:

```sh
"$PY" -B proofs/kernel-stack/refresh.py \
  --compiler "$SPX" --lean "$LEAN" --node "$NODE" --scratch "$SCRATCH"
```

For one local input add `--source /absolute/path/example.spx` and omit
the corpus receipt. Optionally add `--artifact /absolute/path/app.wasm`
to require exact equality with a separately held file. Replay always
rebuilds. No receipt is written on refusal. See the [recursive
example](cases/countdown.spx) and [lazy example](cases/lazy.spx).

## Admission and evidence

[Replay](replay.py) invokes `fmt --check` and `graph` on one private copy and
builds it twice, with `build --target wasm --certify` and with `build --target
wasm`. With `--certify` every `i64` operation is a call of its host import. The
checks of the serialized source model, the changed inputs and the guard edits use
that module. The plain module computes inline. Lean checks that it decodes to the
image that the lowering generates for the same source, that its measured outcome
is that of every finite source evaluation, and, with a rank, that it terminates.
Both modules must give the same outcome and depth in Node. A file given with
`--artifact` must equal one of the two.
[Reification](reify.py) resolves graph-v10
identities to typed parameters, de Bruijn slots and table ordinals.
[Artifact validation](artifacts.py) checks the complete envelope and
type-checks the instruction stream before running the unmodified module
with its exact, template-checked JavaScript in Node. The Lean program
uses literal source bytes, module bytes and observed results. It checks
the positive cases and changed inputs by ordinary kernel reduction.
The proof inventory disallows extra axioms beyond `propext`,
`Classical.choice` and `Quot.sound`.

The replay profile requires an ASCII scalar module with a zero-argument function named `main` returning `i64` and no effects or
ownership. The entry can have any stable ID. A function without `@id` has the
identity `auto:<module>.<name>`, and the renderer prints no line for it. The renderer supports initial let chains in each function
with distinct local and parameter names, and a restricted identifier
and integer spelling grammar. Arbitrarily nested lets are covered by
the symbolic theorem. Input source is bounded to 64 KiB, the Wasm file
to 1 MiB. Replay uses 256 units of fuel separately for rendering,
encoding, derivation height, symbolic nesting and decoded execution.
Those measures differ from the actual Wasm call-depth counter.
The runtime depth-limit status
is outside the arithmetic theorem and fails admission.
The model lowers every call to a call. The compiler now lowers a
[direct self tail call](../../docs/SELF-TAIL-CALLS-V1.md) to a loop,
so replay refuses such a module. The next section covers the source meaning
of that loop. [One file at a time](#one-file-at-a-time) covers modules with loops.

## Self tail calls

[SelfTail](SelfTail.lean) models the loop that replaces a direct self tail
call. `selfTail` states, for every Kernel-0 program, function, argument list
and finite result, that the loop has the result exactly when the ordinary
function body has it. The result is a value or the first fault.
`selfTailCall` carries this to a call expression. `assign_simultaneous` proves
that popping the evaluated arguments into the parameters, last one first, sets
all parameters at once.

This file is a theorem about the model. It does not read a Wasm or C file, and
replay still refuses a module with such a call. The function itself must have
no contract (`Bare`), but functions that it calls can have one. The file covers
`i64` and `bool` without `match` and `return`, and says nothing about depth limits
or endless loops. The file is not part of the replay receipts. Check it alone:

```sh
cat proofs/kernel0-lean/Kernel0.lean proofs/wasm-arithmetic/Host.lean \
  proofs/kernel-stack/Eval.lean proofs/kernel-stack/SelfTail.lean \
  > "$SCRATCH/SelfTail.lean"
"$LEAN" -j1 "$SCRATCH/SelfTail.lean"
```

The last three lines must name no axiom except `propext`, `Quot.sound` and
`Classical.choice`.

## Contracts

A function can have any number of `requires` and `ensures` clauses. The model
of a function, `Fun` in [Eval](Eval.lean), holds them as `bool` expressions
beside the body. A postcondition reads the result through index 0, and the
parameters follow.

1. `Checks` evaluates clauses in source order. The first false clause stops the
   call with `Fault.contract 1` for `requires` and `Fault.contract 2` for
   `ensures`. A fault inside a clause is the arithmetic fault of that clause.
   `Enter` runs the preconditions, the body and the postconditions, in the
   callee, after the depth guard. A clause can call functions.
2. `kernel` in [Source](Source.lean) translates such a program into the
   unchanged Kernel-0. A false clause becomes a division by zero, because
   Kernel-0 has no other way to stop. The small-step theorem is about this
   translation. `kernelPlain` proves that a function without clauses
   translates to itself.
3. The structural relation, simulation, rank bound, totality, writer and
   resource theorems hold for functions with clauses, in both builds. Calls in
   clauses count for the rank. The compiler emits a clause as its condition and
   a conditional call of `spx_contract_fail` with 1 or 2.
4. The status is part of each theorem. An observation of a false clause is the
   domain `semaprax.contract.v1` with the same code.

Contracts need no new assumption about the host. `spx_contract_fail` was in the
model for the depth limit and always throws. The model now also accepts the
codes 1 and 2. The corpus has [a successful program](cases/contracts.spx)
with another entry ID, [a false precondition](cases/requires.spx) and
[a false postcondition](cases/ensures.spx).

The theorems do not say that a contract is true. They say that the module
checks it where the source does and stops with the same status.

## Inline arithmetic

A plain build computes `i64` add, subtract, multiply, divide, remainder and
negate inside the module and calls the import only for a fault.

1. [Inline](core/Inline.lean) states the emitted tests as functions of 64-bit
   words. `binary` and `unary` prove for all operands that a test holds exactly
   when the import fails, with the listed code, and that otherwise the inline
   result is the result of the import.
2. [Blocks](core/Blocks.lean) lists the instructions of both forms. A `Way` is
   either the import or the first of three scratch locals.
3. [BlockRuns](core/BlockRuns.lean) proves for all operands that the
   instructions leave the source result or stop with the arithmetic code of the
   source, never with a trap, and change no live binding.
4. [Allocate](core/Allocate.lean) and [Build](core/Build.lean) take the way and
   place the scratch locals after all bindings, in functions with `i64`
   arithmetic in the body or a clause only. `Build.image P main true` is the image of a plain build.

The simulation, totality, writer and resource theorems hold for both images.
Their statements have one more implicit argument, `inline`, and no new
assumption. The symbolic stack model, its byte encoder and the receipts of
`--certify` cover the certified form only.

## Plan: printing

Nothing in this section is proved. It is the plan for a program that writes text
with `print` and `println`. Module facts are from builds of
`println("Hello, world!")` (957 bytes) and `println(string_from_i64(n))`.

### What changes in the module

One use of text changes the lowering of the whole module, not one instruction.

| | Scalar module (proved) | Module with text |
| --- | --- | --- |
| Function result | On the operand stack | Written with `i64.store` to an address in the first parameter. The function returns an `i32` status |
| Fault | The import throws at once | A status, `br` to one exit, cleanup, then the entry wrapper turns the status into a throwing import call |
| Contract codes | 1 and 2 | 9 and 10 |
| Globals | Depth | Frame pointer from 131,072 down, depth, depth failure flag |
| Memory | None | One, exported as `__spx_byte_memory`, with a data segment at 196,608 |
| Imports | 7 | 12 for a literal, 19 with `string_from_i64` |
| New instructions | | `block`, `br`, `unreachable`, `drop`, `i32.sub`, `i64.load`, `i64.store`, width conversions and more comparisons |

So the simulation, the writer and the static checks need a second layout. The
source evaluation, the call ranks and the arithmetic blocks carry over.

### The model

1. **Source.** Values gain text, a list of bytes that is valid UTF-8, of at most
   16,777,216 bytes. Expressions gain a literal, concatenation,
   `string_from_i64` and a write to standard output or standard error. `Eval`
   gains an input and an output list of written bytes, because order matters.
   Faults gain "output over budget" (`semaprax.command-output.v1`, 1) and "text
   too long" (`semaprax.runtime.v1`, 3). Kernel-0 has no text and no
   effects. Its small-step theorem would hold for the scalar part only, or
   Kernel-0 needs an extension.
2. **Memory.** A total function from addresses below the fixed size to bytes, with
   `load` and `store` that trap out of range. The proof needs that a store
   changes only its 8 bytes, that a frame lies between the frame pointer and its
   caller's frame, and that no store reaches the data segment.
3. **Text carriers.** Text is an `i64`: the length in the low 32 bits and a root
   in the high 32 bits. A root below 2³⁰ is an address. A root with bit 31
   set is a token of the host's table. The relation between a source text and a
   carrier says that the root resolves to exactly these bytes.
4. **Ownership.** Each token is dropped exactly once, also on a fault. The
   cleanup flags are locals, so this is an invariant over locals and the
   table. Without it the proof cannot exclude the limit of live entries.
5. **Observation.** Outcome, depth, import events and the written bytes of both
   streams. After a fault both streams are empty.

### Host functions that become assumptions

This is the cost. Each arithmetic import has a specification that all replays
compare with Node. The functions below would be assumed in the same way: a Lean
function states the behavior, and nothing proves that the JavaScript has it.
`T` is the table from tokens to bytes, `next` the next token, `M` the memory and
`W` the bytes written so far. `bytes c` resolves the carrier `c` in `T` or `M`.
It is undefined for an unknown token, another length or a range outside the
memory, and the import then throws an error that is no language status.

| Import | Assumed behavior |
| --- | --- |
| `spx_bytes_copy c` | If `bytes c = b`: `T[next] := b`, returns the carrier of `next` and the length of `b`, `next := next + 1` |
| `spx_bytes_as_slice c` | If `bytes c` is defined: returns `c`, no change |
| `spx_bytes_drop c` | If `c` is a token of `T` with its length: removes it. Returns nothing |
| `spx_output_write_v1 c f` | If `bytes c = b` and the length of `W` and `b` together is at most 16,777,216: appends `b` to `W` for stream `f mod 2`, returns 0. If it is more: returns 72, no change |
| `spx_string_from_i64_v1 n` | Allocates the decimal digits of the signed `n`, with `-` for a negative number and no leading zero |
| `spx_string_concat_v1 a b` | If `bytes a` and `bytes b` are valid UTF-8: returns 0 if their lengths add up to more than 16,777,216, otherwise allocates `bytes a ++ bytes b`. Both inputs stay in `T` |
| `spx_format_step_v1 op a b` | For format strings: 0 copies `a`, 1 joins `a` and `b`, 2 and 3 allocate the signed and unsigned digits of `a`. Returns 0 if there is no room |

Four more assumptions are about the host as a whole:

1. **Room.** An allocation succeeds if `T` has fewer entries than its limit (16,
   and 64 in a module with format strings, both can be set lower), tokens are
   below 2³¹, and the engine has memory. The entry limit and the token limit can
   be proved from the source for a program with bounded calls. Free memory cannot,
   so the theorem has to say "or the call ends with
   `semaprax.allocation.v1`, 1".
2. **No interference.** Between two imports nothing else changes `M` or `T`. The
   exported memory makes this a claim about the caller.
3. **Publication.** The wrapper of `semaprax_main` in the JavaScript clears `W`
   before the call and publishes it only if the call returns. This code is
   outside the module, so "the user sees these bytes" rests on it.
4. **Decimal digits** are those of the JavaScript `BigInt.toString`. The
   interpreter and the native build have their own conversion.

The first four imports and assumptions 1 to 3 are enough for literals. The other
imports of such a module are never called, and the proof can show that
from the instructions.

### Order of work

1. Memory, the second function layout and the status exit for scalar programs
   only, with no new assumption. This is most of the work.
2. Literals: four imports, assumptions 1 to 3. This proves "Hello, world!".
3. `string_from_i64` and concatenation: two imports, assumption 4.
4. Format strings: `spx_format_step_v1` and its helper functions.

## Printing literals and numbers in the scalar layout

The compiler has this module shape (`src/wasm/print_calls.rs`). A module whose
only texts are printed keeps the scalar layout and calls two imports with the
literal in a constant. The second function layout of the plan above is then not
needed for such a program.

[One file at a time](#one-file-at-a-time) and [Every program with
prints](#every-program-with-prints) cover such modules. The scalar `replay.py`, the
codec and the total proof refuse a program that prints.

### Which programs qualify

The compiler decides for the whole program. All of these must hold, otherwise it
emits the module with texts.

1. Every value has a scalar type, apart from the arguments of print statements.
   There is no declared record or variant, no import and no used generic
   function. All calls are of functions of the program or scalar conversions.
2. Each print is a statement: `print`, `println` or their standard error forms.
   Its value is not used.
3. Each argument is built from literals, `string_from_i64`, `+`, and
   `string_format` with `{}` on `i64`.
4. The only permits are for writes to standard output and standard error.
5. All literals together have at most 65,536 bytes.
6. The build is the default Web package.

### Module shape

Only these parts differ from the scalar module.

| Section | Content |
| --- | --- |
| Type | One more signature, `(i64, i32) -> ()`, directly after the signature of `spx_contract_fail` |
| Import | `env.spx_print_literal_v1`, index 7, and `env.spx_print_i64_v1`, index 8. Both are always there |
| Function | Unchanged, but the first defined function has index 9 |
| Code | See below. No memory, data segment or second export |

A print statement is these instructions, in this order:

1. For each number, from left to right: its expression, then `local.set` of a
   local of its own.
2. For each piece, from left to right. Neighbouring literals are one piece, and
   an empty literal is none.
   - Literal: for each 8 bytes and for the rest, `i64.const word`,
     `i32.const count`, `call 7`. The first byte is in the lowest bits of the
     word, and unused bits are 0. The count is 1 to 8, plus 16 for standard error.
   - Number: `local.get`, `i32.const stream`, `call 8`. The stream is 0 for
     standard output and 1 for standard error.
3. `i64.const 0` and `local.set` for the byte count, which nothing reads.

So a print is a `let` for each number and a `let` of a call that returns 0. A
print inside an argument writes its bytes first, as with a text. The pieces are
not observable: the output of a failed call is dropped, and the budget counts
the same bytes. The call depth counts the frames of the program as written.

### Assumptions about printing

These are assumptions, not proved facts. The proof is about the calls that
the module makes and their arguments. Nothing proves that the JavaScript behaves
like this. The tests compare it with the interpreter.

`W0` and `W1` are the bytes staged for standard output and standard error since
`semaprax_main` was called.

1. **Literal.** `spx_print_literal_v1(word, count)` with `n = count mod 16` from 1
   to 8 and `s = count / 16` equal to 0 or 1: if the lengths of `W0` and `W1` and
   `n` add up to at most 16,777,216, it appends the lowest `n` bytes of `word` to
   `Ws`, the lowest byte first, and returns.
2. **Number.** `spx_print_i64_v1(value, s)` with `s` equal to 0 or 1 does the same
   with the decimal digits of the signed `value`: ASCII, with `-` for a negative
   number, without a leading zero. These are the digits of `BigInt.toString`.
3. **Budget.** If the bytes do not fit, both throw `semaprax.command-output.v1`,
   code 1, and the throw ends the call of `semaprax_main`.
4. **Nothing else.** Neither import changes another part of the state, calls the
   module or ends in another way. In particular the engine has memory for the
   staged bytes.
5. **Publication.** The wrapper of `semaprax_main` in the JavaScript empties `W0`
   and `W1` before the call. After a return `output()` gives exactly their bytes,
   after a throw it gives none.

Assumptions 1 to 4 are of the same kind as those about the seven present
imports. Assumption 5 is new: this code is outside the module. The assumptions
of the plan about tokens, drops and memory access are not needed.

## One file at a time

[print](print/) is a second proof beside that of Kernel-0. This part covers programs with
statements: prints of literals and `i64`, assignments, `while` and `for` over a range,
`break`, `continue`, `return`, and self tail calls, which the module runs as a loop. The
values are still `i64` and `bool`. A module has seven imports, or nine when it prints.

### What is proved

[Say](print/Say.lean) gives a program a meaning: the result and the bytes written on
each stream, in order. The numbers of a print are evaluated before its bytes are
written. [Page](print/Page.lean) compares the tokens of the source text with the
program. [Heard](print/Heard.lean) decodes a module and executes it, with the print
imports as assumed above.

For all programs:

- `quiet_eval`: when a program has no assignment, loop or early exit, `quiet` gives it
  as a Kernel-0 program in which each print only evaluates its numbers. Both have
  the same result, and `source_steps` gives the small-step result.
- `say_more` and `perform_more`: more fuel changes neither a result nor its output.
- `perform_reset`: the depth that an earlier call left has no influence.

For one file, `Heard` is proved for the module of a build with `--certify` and for the
one of a plain build:

- the tokens of the source file are those of the program, apart from a `permit` or
  `uses` line that the source leaves out and the compiler adds,
- for every larger fuel the source has the stated result, and the decoded module
  returns it or ends with its status, from every initial depth,
- the bytes that the module writes on each stream are those of the source, and
  the output read by a caller is empty after a fault.

`main` has no input, so this covers every run of the file. These are the limits:

- It is an evaluation of that file in Lean, not a simulation theorem. The next sections
  describe the simulation for files that match the computed image.
- For a program with an assignment, a loop or an early exit, `say` is itself the
  definition of the meaning. Nothing connects it with the rules of Kernel-0. For the
  others `kernel` says that `quiet_eval` applies.
- That the compiler reads two texts with the same tokens alike is assumed, and so is
  the list of tokens in `Page.lean`. A function identity and a text literal are one token.
- That the module is valid Wasm is checked by the engine in Node. The decoder is
  strict about sections and instructions, but the model checks types only of the
  values that a run meets.
- The fuel is 4096. With 2 GB for Lean a run can have about a hundred turns of a loop
  with ten operations. A longer run is refused.

### Every program with prints

`every_program` in [Every](print/Every.lean) is about all programs without assignments,
loops, early exits and recursion. They can have prints, contracts, calls, `let` and
`if`. Its one premise is `isImage P main inline true file = true`: the decoded file
equals `image P main inline`. [Speak](print/Speak.lean) defines `image`, a lowering
written in Lean, and refuses a program that is not typed or whose calls can nest more
than 256 deep. The conclusion for each such program and file:

- The source comes to an end, with a result and output of `say` for all larger fuel.
- The result is that of Kernel-0 for the program without its output, by `Eval` and by
  small steps.
- The module comes to an end from every initial depth and for all larger fuel, returns
  that value or ends with that status, and writes the same bytes on each stream. This
  needs an output within the budget of the imports.

Neither program nor module is run for this. [Follow](print/Follow.lean) proves the
simulation by induction on the fuel of `say`, with the arithmetic called or inline.
It takes the arithmetic from the scalar proof. `every_finite` is the same with
recursion, apart from the end: if `say` has a result, the module agrees or refuses a
call that is too deep.

### Programs with loops

`every_ending` in [Every](print/Every.lean) admits assignments, `while`, `for`, `break`,
`continue` and `return` in addition. The premise is `isImage P main inline ranked file
true = true`, where `image` with this last argument also has these statements. The
conclusion for each such program and file: if `say` has a result for some fuel, the
module comes to an end from every initial depth and for all larger fuel, with that
value or status and the same bytes on each stream, within the budget of the imports.
When the calls have ranks there is no other outcome. With recursion the module can also
refuse a call that is too deep.

In the simulation a block can end with a branch. The state after it has new values for
the bindings of the block around it, and those of the parameters stay. A turn of a loop
costs `say` one unit of fuel, so the induction covers the turns. A `return` keeps its
value in the local of the result and leaves the block that the compiler puts around
the body.

This theorem needs a run that ends. That a loop ends is not proved, and a program that
does not end has no result in `say`, so nothing is said about its module. `quiet` and the
rules of Kernel-0 have no loops: `say` is the only meaning here.

### What the theorems do not say

- The compiler's lowering is Rust, not a Lean function. That it gives `image` is checked
  for each file by computing both, and proved for none in advance. Another choice of
  locals or instructions in the compiler makes the check fail, even if it is right.
- The premise is about the program that `reify.py` reads from the graph. The check of
  the source tokens is a separate one for each file.
- For a self tail call, the checker proposes a loop in a function without
  effects or postconditions. A wrong proposal fails the image comparison.
  The [receipt checker](codec/README.md#check-a-module-without-the-compiler)
  shares the loop simulation for individual exports.
- A plain build omits an overflow check that can never fail
  ([ranges](../../src/wasm/ranges.rs)). The [interval proof](codec/RANGES.md)
  covers the skip decision for expression trees given sound leaf bounds.
  Binding discovery is still an assumption. In a plain `for` step,
  [the simulation](print/Follow.lean) uses the loop's strict comparison
  directly. Both integers fit signed 64 bits and the counter is below
  the limit, so adding one cannot overflow. The plain image uses
  `i64.add` there. Other omitted checks can still produce a
  `plainDiffers` proof. In that case only the single-file evaluation
  applies to the plain module. A build with `--certify` keeps every check.

The fuel is no obstacle. It only cuts off an evaluation, and both sides are stated for
all sufficiently large values.

### Check a file

```sh
"$PY" -I -B proofs/kernel-stack/print/replay.py \
  --compiler "$SPX" --lean "$LEAN" --node "$NODE" --scratch "$SCRATCH" \
  --source /absolute/path/example.spx
"$PY" -B proofs/kernel-stack/print/test_print.py -v
```

It also applies the theorems of the last sections when one fits. With `--unrun` it
applies only that, and refuses a file that has none. This is for a run that is too long
for Lean. Without `--source` it checks [the cases](print/cases), and also that a module with one
changed letter writes something else, that a print with count 0 has no result, and
that a source with one more token is not the program. There is no stored receipt.
The [check of a receipt](codec/README.md#check-a-module-without-the-compiler) uses the same
library for single exports, without the compiler.
It refuses, among others:

1. A graph with a value outside `i64` and `bool`, except in the exact expression that
   the compiler makes from a print statement: the text, its views and the write.
   No expression can read the count that a print returns.
2. A literal with other characters than printable ASCII, tab, newline and carriage
   return.
3. JavaScript that differs from the pinned text of such a package, and a run in
   Node with another result, output or list of import calls.
4. A source with parentheses that the order of the operators does not need, a function
   with `decreases`, and a permit that the compiler adds to an existing line.

### Standalone quoted prints (#3180)

With `let n = 7`, the shorthand `println("{n}")` prints 7. A tree
that prints three literal characters would produce different output
from the same source. The [token check](print/Page.lean) reserves
standalone quoted fields for templates. A shorthand format must
actually consume a value, so `println("{{}}")` remains four literal
braces. In a join such as `"{n}" + string_from_i64(n)` the quoted
part stays literal.

The checker admits a conservative subset of standalone literals
containing braces, including `{}`, `{1}`, `{n: 1}` and `{"a": 1}`.
A doubled name alone in `println("{{n}}")` lowers to a string argument
outside the integer profile. The language prints `{n}`. The checker
refuses the competing trees. A doubled name beside an integer capture
and an explicit `string_format("{{n}}")` are representable.

The [focused test](print/test_print.py) checks [competing trees](print/TemplateChecks.lean)
and uses the same Lean library for the [compiler case](print/cases/templates.spx).
Run it with absolute paths to the compiler, Node and Lean.

```sh
SPX="$SPX" NODE="$NODE" LEAN="$LEAN" "$PY" -IB \
  proofs/kernel-stack/print/test_print.py Live.test_template_spelling
```

On `9ae2e95f5` with the updated reader, Lean 4.34.0 checked all four
sets of conflicting trees, the token match and both image theorems.
The interpreter and the plain and certified Node runs returned zero
and printed the same four lines, `7`, `{n} 7`, `{n}7` and `{} {n: 1} {1}`.
The run checked the source and images on disk. It skipped the separate
fuel-bounded execution in Lean.

### Guarded increments in the plain image (#3179)

The [counter fixture](print/cases/step.spx) prints its loop variable
on a half-open range. It calls the same function for an empty range
at the signed maximum, one step from maximum minus one to maximum,
and three steps starting at two. Run just this case from the root with

```sh
"$PY" -IB proofs/kernel-stack/print/replay.py \
  --compiler "$SPX" --lean "$LEAN" --node "$NODE" --scratch "$SCRATCH" \
  --unrun --source "$PWD/proofs/kernel-stack/print/cases/step.spx"
```

With compiler `69fdf137d` and proof sources at `a8106dc8c`, Node
returned zero with output `items: 9223372036854775806\n2\n3\n4\n`
and empty stderr on both builds. Lean 4.34.0 checked the source tokens
and applied `every_ending` to **both** decoded images. The fixture
requires `plainEnding`. Changing the unique step byte from 0x7c
(add) to 0x7d (subtract) failed the image test in Lean. The altered
module is never executed. The initial pass still counts the addition
when reserving three scratch locals in the plain function. The certified
step still calls the arithmetic import.

| Build | SHA-256 of app.wasm |
| --- | --- |
| Certified | `43f36a103652e24ab61e3fadde57908ec9856229046f7b78e006eb1a1d4ce6a0` |
| Plain | `e85bf274809568cb5febab533caf1f0054e8506a9071543f680b5400ee912f61` |

The theorem assumes a terminating source evaluation. This check skipped
the separate fuel-bounded Lean execution. It does not remeasure the
historical corpus or prove that Rust emits a matching image for every
loop. It used the proof files from disk. The checker embedded in the
measured compiler predates these edits.

### Self tail calls in a complete module (#3186)

For each candidate function, the draft lowering emits a branch back to
the start of the body. It checks the preconditions on each pass. The
rank calculation counts the calls left in this draft, including those
in argument expressions. The simulation requires a complete match to
the decoded file. If the remaining calls form a cycle, the unranked
theorem retains the possibility of a depth refusal.

The [fixture](print/cases/tail.spx) runs Euclid's algorithm and sums
the integers from 300 down to 1. Its second loop takes more turns
than the call depth limit of 256. To check the fixture alone, set
`SPX`, `LEAN`, `NODE` and `TMPDIR` as above and run

```sh
"$PY" -IB proofs/kernel-stack/print/test_print.py Live.test_self_tail_images
```

With compiler `dae13ad59` and proof sources at `c17138c2e`, Node
returned 45150 and printed `21` followed by a newline on both builds.
Lean 4.34.0 checked the source tokens and applied the ranked
`every_ending` theorem to each module. Omitting both loop indices
or changing the first loop to a block failed the image test in
each build. Only the original modules ran in Node.

| Build | SHA-256 of app.wasm |
| --- | --- |
| Certified | `292a553c7e56122ef5b023f98e8a2f7bc0a65c44665e5717da222e9e81f318d4` |
| Plain | `639d9f398e6aaf0ab49d47375390ba92534e090768cf7748ea274d12f994f03e` |

This result assumes a terminating source evaluation. It skips the
separate evaluation in Lean and does not change the historical counts below.

### Division by a positive literal (#3187)

For a positive integer literal on the right, a signed division or
remainder can neither divide by zero nor encounter the minimum
integer divided by minus one. The [plain image](print/Speak.lean)
uses `i64.div_s` or `i64.rem_s` in that position. The
[simulation](print/Follow.lean) recovers positivity from the source
evaluation, proves agreement for every signed dividend on the operand
stack and propagates an earlier fault before reaching the operation.
Scratch allocation still uses the checked draft. The certified module
continues to call the arithmetic imports.

In the [fixture](print/cases/quotients.spx), the certified trace
records −3 for −7 divided by 2 and −1 for the remainder by 3. Then
`n / d / 2` fails while evaluating the left operand, with `d = 0`.
Both builds reported arithmetic status 4. Neither published the staged
output. Lean checked the source tokens and applied `every_program` to
both decoded files. Swapping either of the first two signed operations
in the plain module failed the image test. Those mutations did not run.

| Build | SHA-256 of app.wasm |
| --- | --- |
| Certified | `44ffe1cc01e85cecab7505a3638750d66682a1aa2ef93505e62d6807b1cb17e5` |
| Plain | `891acd880c09913abcb6a9af878a5efa2d726b4cc0663e46f0caf94add550713` |

This used compiler `4577b8ea6`, the proof files at `052288b0c` and
Lean 4.34.0. With the same tool variables as for the self tail calls, run

```sh
"$PY" -IB proofs/kernel-stack/print/test_print.py Live.test_quotient_images
```

The check skips separate fuel-bounded execution in Lean. The divisor
must be a positive literal for this rule. An interval inferred from a
binding can justify other raw operations in Rust that still fail the
plain image test.

### Addition and subtraction of zero (#3429)

For a literal zero on the right, the plain image now emits the same raw
`i64.add` or `i64.sub` as the compiler. Both operands still execute in
order. The Lean proof derives the right value from its successful evaluation
and proves that the machine step preserves every signed left value and
the surrounding frame. An earlier failure still prevents the step. The
certified image keeps the arithmetic import. Nonzero and unknown right
operands keep the earlier addition and subtraction rules.

In [neutral.spx](print/cases/neutral.spx) the two print calls stage the
signed maximum. The final division by zero fails on the left of another
addition, selecting arithmetic status 4. Neither output stream publishes
anything. The checker requires both unaltered modules to match the
ranked theorem and rejects replacing either of the first two raw operations
with multiplication. The mutated bytes never execute.

On arm64 macOS the following two cases passed with the local compiler
built for the profiling check at 7c103c865, Node 24.15.0 and Lean 4.34.0.
The runner skips the separate fuel-bounded execution in Lean. The common
proof library is shared between these cases. No general interval inference,
Rust emission or target conformance theorem follows.

```sh
"$PY" -IB proofs/kernel-stack/print/test_print.py Live.test_neutral_images Live.test_quotient_images
```

### Conditional boundaries in quoted source (#3188)

In the [conditional fixture](print/cases/chain.spx), the statement
`x = 3;` follows the entire `if … else if …` chain. The first
branch sets `x` to 1. Moving the last assignment into the second
branch would make the result 1. At `d11dc5b2c`, the interpreter
returned 3 and the graph placed the assignment after the chain.
The source reader accepted both trees for the same tokens.

The [reader](print/Page.lean) now bounds each unbraced alternative
to its conditional. An explicit block can hold further statements.
If all earlier arms return, the final guard can still pass control
to the remainder of the block. The same boundary keeps an operator
following an unbraced conditional outside its final arm.

The [kernel checks](print/BranchChecks.lean) show that both trees
have images and their evaluations give 3 and 1. Each now requires
its own spelling. Additional cases cover early returns and the
scope of an addition. To repeat the focused check with the same
tool variables as above, run

```sh
"$PY" -IB proofs/kernel-stack/print/test_print.py Live.test_else_if_boundaries
```

With compiler `d11dc5b2c` and the updated proof files on disk, both
Wasm builds returned 3 in Node and satisfied `every_ending`. This
exercise covers the token relation for these cases. It does not
prove that every source text has a unique reading.

### Subtraction after two valued branches (#3193)

Consider the body below with `x` set to 2⁶².

```spx
if true { 0 } else { let z = 1; 0 } - x * 2
```

Both branches have a value. The multiplication in `0 - (x * 2)`
overflows before subtraction. If the two zeroes were omitted, the
conditional would be a statement and the next expression would be
`(-x) * 2`, which returns the signed minimum. The interpreter at
`d11dc5b2c` reported status 3 for the first spelling and returned
−9223372036854775808 for the second.

At `b25a0d133` the [reader](print/Page.lean) accepted the second
tree for the first spelling. It now consumes an optional unused zero
only at the end of a loop body. The same focused command as in #3188
checks [both spellings](print/BranchChecks.lean), the value and image
of the statement tree, plus loop bodies with and without the legacy
zero. This rules out that interpretation of the valued conditional.
It does not certify the overflowing program.

### What it brings

Run with `semaprax-168a195c3` on 305 distinct valid files of the probe rounds; several
are versions of one program. 36 have only constructs of the model, and 25 of these
are proved. The other 11:

| Reason | Files |
| --- | ---: |
| Run too long for 2 GB, or for a limit of 100 seconds for each Lean file in this count | 5 |
| Source text: `decreases` (2), `assert_eq`, extra parentheses, an added permit | 5 |
| Ends at the call depth limit, which the source meaning does not have | 1 |

The theorems about every program apply to 33 of the 36: `every_program` to 19,
`every_finite` to 5 and `every_ending` to 9. The other three have self tail calls. With
`semaprax-a3d31f576` the certified module of each of the 33 is equal to `image`, and the
plain one of 26. The other 7 omit a check.

The other 269 files use other types or library functions. The plan for them:

Counted by script over `graph` output of 163 valid single-file probe programs from
seven probe rounds. "Inside" means that every construct has a model.

| Proof covers | Inside, of 163 | Share |
| --- | ---: | ---: |
| `replay.py` | 2 | 1.2% |
| Literals, scalar layout | 4 | 2.5% |
| Literals and numbers, scalar layout | 9 | 5.5% |
| Second layout, with the same source forms | 9 | 5.5% |
| Second layout and text values | 12 | 7.4% |
| Second layout, text values and records | 24 | 14.7% |

Two of the 9 programs use recursion that is not a tail call. The theorem about
finite evaluations covers them, but the receipt check refuses a call cycle, so it
would certify 7.

The second layout brings nothing more until values other than `i64` and `bool`
are modeled. It is needed for all of those, so the scalar layout postpones it and
does not replace it.

## Limits

The unranked simulation assumes a finite derivation. It gives no
termination guarantee for arbitrary recursive programs, no equivalence
proof for parsing or graph projection, and no theorem about the real
Wasm engine, native code, memory, effects, ownership or cleanup.
