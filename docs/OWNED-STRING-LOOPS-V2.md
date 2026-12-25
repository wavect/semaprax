# Owned String Loops v2

Audience: language users, agent authors, and compiler contributors.

Status: Partial — an additive bounded profile over
[Owned String Loops v1](OWNED-STRING-LOOPS-V1.md). The focused gates below
own local evidence; they do not establish hosted or public ABI support.

## User calls in loop bodies

A `while` or `for` body may call a monomorphic user function
whose result is a Copy scalar, flat Copy variant, `string` or `Vec<string>`, and whose parameters are Copy
scalars or flat Copy variants, named borrowed byte slices or `str` views, exact
compiler-owned `borrow Vec<T>` values for Copy-scalar `T`, or consumed strings.
[Copy Record Collections v1](COPY-RECORD-COLLECTIONS-V1.md) additively admits a
flat Copy record as a by-value parameter or result of such a call. A
parameter of a function type over Copy scalars, such as `fn(i64) -> i64`,
takes a named function or a closure there: `total += apply(inc, i);`. The
closed read-only effects `process.args.read`, `fs.read`, and
`process.environment.read` are admitted when ordinarily declared and permitted.
So are `process.stdout.write` and `process.stderr.write`, where the called
functions write with the [appends](PRINTLN-V1.md#repeated-writes); a repeated
`stdout_write` or `stderr_write` is `SPX-T269`. Other effectful user calls stay
refused. Body-local Strings stage
left to right and transfer together at the call's commit boundary. Unused
results settle with the iteration. Consuming an outer String without a
recognized same-owner reopen changes loop-entry ownership and is refused
with `SPX-T252`.

A returned `Vec<string>` belongs to the iteration that called the helper. Bind
it with `let`, read it with `vec_str_at` or pass it to a `borrow Vec<string>`
helper. The iteration releases its strings and buffer on normal exit, `break`,
and a later failure:

```text
while round < 3 {
    let parts = split_words(line);
    total = total + total_length(parts);
    round = round + 1;
    0
}
```

A vector made in the iteration may also move into an `own Vec<string>`
parameter, by name or directly from the helper that made it, as in
`std.text.ops.join(split(line, comma), dash)`. The callee then releases it.
Consuming a vector that was bound before the loop keeps `SPX-T252`. A new
vector may [replace](STRING-REPLACEMENT-V1.md#an-owned-vector) an outer
`let mut` binding.

A text element or literal is a direct operand of the borrowed readers and of
`string_from_str`: `str_len_bytes(vec_str_at(parts, i))` needs no `let`.

The source verifier, recursive oracle, HIR resolver, and independent HIR
validator share the signature admission predicates in `src/loop_calls.rs`.
Each `while` body undergoes ordinary type and ownership checking; failures
retain source locations and their ordinary stable diagnostic codes.

## Variants that own a string

`Option<string>`, the `Result` types of
[Owned Prelude Strings v1](OWNED-PRELUDE-STRINGS-V1.md) and a declared variant
without type parameters whose payloads are `string`, Copy scalars or flat Copy
records may be made in a loop body, returned by a call there, passed to an `own`
parameter and consumed by `match own`:

```text
for i in 0..3 {
    match parse(i) {
        Ok(number) => { total += number; }
        Err(message) => { println("{message}"); }
    }
}
```

The value belongs to the iteration. `match own` moves the payload of the active
case into the arm, and the arm releases it. A value that nothing consumed is
released with the body region, guarded by its active case. `break`, `continue`,
`return` and a failure release what is live where they stand. A `while` condition
may consume such a value too, and releases it before the loop decides. These are the
conditional-case transitions and finalizers of straight-line code; no plan
schema, transition or runtime function is added. The loop-entry ownership rule
does not change: consuming a value from before the loop is `SPX-T252`.

`match borrow` reads such a value and leaves it to the end of the body; it may
also read one from before the loop. `Bytes` payloads allocate and stay refused
in loops, as do postfix `?` and replacing a `let mut` variant (`SPX-U105`).

## Matches in loop bodies

A match scrutinee may be a Copy scalar or a variant whose every payload field
is a Copy scalar after concrete type substitution. Payload-free variants and
`Option<i64>` or `Option<u8>` qualify. A preexisting Copy variant binding can
be matched on every iteration and after the loop. Scrutinees evaluate once;
scalar guards and arms follow authored order, with the ordinary match exhaustiveness,
unreachable-arm, field-type, identity, and ownership checks.

Arms may return a Copy scalar or `string`. A String result joins and settles
in the per-iteration region, including on a failing guard or arm. A scalar
match may also form a `while` condition under the separate additive
[String Condition Lifetimes v1](STRING-CONDITION-LIFETIMES-V1.md) rules;
condition temporaries settle before the Boolean selection.

```text
let selected = Option<i64>::Some { value: 7 };
let mut i = 0;
let mut total = 0;
while i < 4 {
    total = total + match selected {
        Option::Some { value: n } => n,
        Option::None {} => 1000,
    };
    i = i + 1;
    0
}
```

[Copy Variant Guards v1](COPY-VARIANT-GUARDS-V1.md) adds scalar-operator guards
on exact cases of these Copy-payload variants. Guarded cases contribute no
coverage: exhaustive unguarded fallback remains required (`SPX-M101`). Calls,
blocks and guarded wildcards/or-patterns are authored by
[General Loop Match v1](GENERAL-LOOP-MATCH-V1.md), including private Copy
variant helper parameters/results and Copy variant arm results. Owned payload
guards retain `SPX-T254`. `match own` consumes a
[variant that owns a string](#variants-that-own-a-string), which `match borrow`
may read; other owned scrutinees remain `SPX-T252`. [Loop Copy Variant Construction v1](LOOP-COPY-VARIANT-CONSTRUCTION-V1.md)
adds direct concrete Copy-scalar variant construction in bodies and otherwise
admitted conditions. Other variant construction, records outside the
[Copy Record Collections v1](COPY-RECORD-COLLECTIONS-V1.md) and owned-leaf
profiles, record updates, postfix `?`,
generic calls outside an existing admitted intrinsic, and write-effect user calls
retain their refusals. This widening changes no graph or CleanupPlan schema:
ordinary match decisions and per-iteration cleanup facts retain their existing
meaning. Loop-entry ownership must still equal successful body-exit ownership.

The borrowed Vec case admits only the compiler-owned identity and the eight
Copy scalars `i64`, `i32`, `u8`, `usize`, `char`, `f32`, `f64`, and `bool`.
Owned/shared Vec parameters and Vec results other than `Vec<string>`, `Vec<Bytes>`, authored elements and
generic wrappers remain refused. Inside loops, use canonical compiler
operations such as `vec_len<T>` and `vec_get<T>`; imported generic aliases do
not become admitted intrinsics.

## Focused gates

`tests/language/owned_string_loops_v2.rs` owns canonical and graph round trips,
user calls, scalar guarded String matches, a repeatedly matched Copy variant,
source ownership refusals, and failing-arm settlement. It compares interpreter
results with native C11 at `-O0`/`-O2` under allocation/free accounting;
literal-only scalar cases additionally execute on the String-settling Core
Wasm profile with repeated calls. Numeric text and nominal variants retain
their backend-specific profiles.

`tests/owned_data/owned_leaf_vec/loop_calls.rs` compares `Vec<string>` results on
the interpreter, native C11 at `-O0`/`-O2` and Core Wasm, and checks that every
allocation is released after success, `break` and mid-iteration failures.

`tests/language/indexed_byte_loops_v2.rs` retains the exact byte-read corpus,
guard-only nonexhaustive variants and malformed patterns, effect/allocation
refusals, and hostile
HIR identity, field, type, and ownership controls. Wrong fields in this corpus
and `tests/language/text_toolkit_v1.rs` use the ordinary `SPX-M104` pattern
diagnostic instead of the former exact-shape admission message.

## Immutable input and borrowed views (#590)

Loop bodies admit repeated `args_len()` and dynamic `arg_utf8(index)` lookups
through the existing immutable invocation snapshot. The caller still declares
and receives `process.args.read`; out-of-range lookups select the existing
`semaprax.command-input.v1` failure, and reads do not mint or recharge roots.

Named borrowed `str` parameters and aliases may be passed to read-only user
helpers. `string_as_str(owner)` and `str_as_bytes(view)` may create local loop
views over exact unprojected named places; ordinary root provenance and loan
replay reject moved owners, temporary borrows, forged operations, and views
used after ownership changes. `file_read_text` and helpers declaring `fs.read`
retain the existing per-invocation file operation and cumulative byte budgets.
No new filesystem or process authority is granted, and `stdin_read` remains
outside loops. Existing single-write restrictions remain unchanged.

`tests/language/loop_command_input_v1.rs` owns canonical/graph and HIR replay,
interpreter command execution with explicit arguments and files, exact native
C11 `-O0`/`-O2` allocation settlement after two successful iterations and late
argument/file failures, source effect/ownership controls, and hostile HIR view
identity/projection/ownership controls. These additions do not establish
ordinary Core Wasm filesystem support or broaden the opaque internal-String
profile's borrowed-carrier support; that profile retains the exact `SPX-W111`
closed-signature refusal for the effectful helper corpus.
