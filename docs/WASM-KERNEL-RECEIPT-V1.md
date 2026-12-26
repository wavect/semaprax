# Wasm Kernel Receipt v1

Status: Implemented for the profiles described below.

Audience: Wasm users, compiler contributors and certificate reviewers.

`semaprax build <file> --target wasm --certify` writes `app.wasm.receipt.json`
beside the module. The receipt is a claim. [certificate.py](../proofs/kernel-stack/codec/certificate.py)
checks it with Lean, without the compiler. This page states the two formats, what a
successful check proves, and what the reader must trust. The
[codec README](../proofs/kernel-stack/codec/README.md#check-a-module-without-the-compiler)
has the commands. `semaprax certificate explain app.wasm` shows the claim beside a
module without a proof, and `semaprax certificate verify app.wasm --checker
certificate.py --lean LEAN --scratch DIR --python PYTHON` starts that checker.
Use an absolute path for `PYTHON`. Omitting `--python` selects `python3` on
the search path. The compiler adds nothing to the verdict. `semaprax certificate export-checker DIR` writes the files of
the checker to a new directory, with `SHA256SUMS`, and prints the digest of that list.
They are those of the revision that this compiler was built from. A reader who does not
trust the binary compares them with `proofs/` in the repository.

The [memory proof plan](WASM-KERNEL-MEMORY-PLAN.md) describes the additional
obligations for Copy records, variants, borrowed texts and immutable lists.
The linear-memory profiles cover [one Copy projection](#one-copy-projection),
[three closed matches](#three-closed-matches) and
[two closed entry functions](#two-closed-entry-functions).

## Receipt

One JSON object on one line, schema `semaprax.wasm-kernel-receipt.v1`, with exactly
these fields. A duplicate, missing or additional field is refused.

| Field | Content |
| --- | --- |
| `schema` | `semaprax.wasm-kernel-receipt.v1` |
| `module` | `sha256` (64 hexadecimal digits) and `bytes` (length) of the Wasm file |
| `exports` | A nonempty array with one row per export, in export section order |
| `source` | The source text, with its comments, as `semaprax fmt` writes it |
| `graph` | The semantic graph of that source, with distinct node identities |

A row is `{"name", "status": "claimed"}` or `{"name", "status": "uncertified",
"reason"}`. The build runs no proof, so it never writes `certified`. The checker
decides for itself: it can certify a row that the compiler left `uncertified`, and the
reverse. `semaprax_main` is the function `main`. `spx_scalar_` and hexadecimal digits
name the function whose identity has these UTF-8 bytes.

The receipt holds data only. The checker writes the Lean text. Names must match
`[a-zA-Z0-9_.-]+` before they reach it, all other values become numbers, and Lean
checks the source text and the file. For each memory profile, Python
also compares the entire normalized graph with a fixed reference.

## Report

One JSON object on one line on standard output, schema
`semaprax.wasm-kernel-verification.v4`.

| Field | Content |
| --- | --- |
| `module` | As in the receipt, compared with the file |
| `source` | `sha256` of the source text; `compared` is `matches` with `--source`, else `not compared` |
| `claim` | What is proved and assumed, in words, or `null` if no proof ran |
| `lean` | `version`; `library`, the SHA-256 of the Lean library in use; `axioms`; `replayed`; or `null` |
| `exports` | `{"name", "status": "certified", "ends"}`, or `uncertified` with a `reason` |

`ends` is `proved` if the theorem says that the run ends for every argument list, and
`not claimed` if it is about each run whose source run ends. If the proof is about
single exports, a certified row has four more fields: `function`, the identity;
`calls`, the identities of all functions that it can reach; `host`, the host functions
that these can call; and `depth_limit`, `can be reached` if the run can also end with
the failure for a call more than 256 deep, else `not reached`.

| Exit | Meaning |
| ---: | --- |
| 0 | Every export is `certified` |
| 3 | The receipt fits the module, but an export is `uncertified` |
| 1 | Refused: another module, a changed receipt, or a proof that fails. Standard output is empty |

## What `certified` proves

### The whole file

If the entry is the only export and every function is in the profile, Lean checks
these theorems about the literal bytes of the file and of the source:

| Theorem | Statement |
| --- | --- |
| `printed` | The functions render to exactly the source text of the receipt |
| `exactFile` | The same functions compile to exactly the bytes of the file |
| `automatic` | `main()` has a source result. From each sufficient fuel on, and at every incoming call depth, the run of those bytes ends with that value or failure code |

The report lists `semaprax.arithmetic.v1` codes 1–8 for checked arithmetic
and `semaprax.contract.v1` codes 1 and 2 for false `requires` and `ensures`
clauses. A function has `i64` and `bool`
values, no effects, no recursion and at most 255 nested calls. The source has no
comments. A file with one goes the next way.

### One binary floating-point operation

A module with one named scalar export can use the
[binary f64 profile](../proofs/kernel-stack/float/README.md). Its complete
canonical source declares two functions with explicit identities, in either
order. One applies a single `+`, `-`, `*` or `/` to its two `f64` parameters,
using each once in either order. The other is `main` returning a nonnegative
`i64` literal. The build still reports the floating-point function as
`uncertified`. Only the independent checker can change that verdict.

Lean checks the rendered source and the hexadecimal export name, scans the
actual module, and follows the wrapper's direct call to a distinct worker.
Both signatures, local declarations and instruction sequences must match.
For every pair of 64-bit inputs and every incoming depth the modeled call
returns the engine's result bits in source operand order. It writes
depths 0, 1, 0 and reaches no host function. A changed arithmetic opcode
or operand order fails the check even after the receipt digest is updated.

The report names the selected WebAssembly instruction and opcode.
The proof assumes that instruction's IEEE 754 behavior, including the
exact non-NaN result bits and WebAssembly's permitted NaN choices for
this invocation. Floating division by zero follows `f64.div` and does
not signal an integer division failure. The proof does not derive IEEE
arithmetic, guarantee identical NaN representations across runs, prove
uncalled bodies or cover JavaScript number conversions. The default
`semaprax_main` export continues to use the integer profile.

### One Copy projection

The Copy profile requires one exact source spelling for `aff.first` in module
`aff.core`. The function binds `Pair { left: value }` to `pair` and returns
`pair.left`. Its only parameter and result are `i64`. The file also defines
`aff.main` returning zero. The only export is
`spx_scalar_6166662e6669727374`. The build marks it `uncertified` because
the module has memory. Only the independent proof can certify it.

From `proofs/kernel-stack/codec`, use an empty absolute directory for
`SCRATCH` and absolute paths to Lean 4.34.0 and its `leanchecker` for
`LEAN` and `LEANCHECKER`. This extracts the exact source from the
[CopyExport regression](../proofs/kernel-stack/codec/test_certificate.py)
and compares it with the receipt during verification. The matching test
is `CopyExport.test_first_is_certified_with_fresh_replay`.

```sh
python3 -B -c 'from test_certificate import CopyExport; print(CopyExport.SOURCE, end="")' > "$SCRATCH/case.spx"
semaprax build "$SCRATCH/case.spx" --target wasm --certify --export aff.first -o "$SCRATCH/web"
python3 -I -B certificate.py --module "$SCRATCH/web/app.wasm" \
  --receipt "$SCRATCH/web/app.wasm.receipt.json" --source "$SCRATCH/case.spx" \
  --lean "$LEAN" --scratch "$SCRATCH" --replay "$LEANCHECKER"
```

For one call after successful instantiation, every 64-bit input returns
unchanged. The theorem permits arbitrary starting bytes on one private
page. It requires the initial shadow stack, live call count and sticky
depth flag to be 65536, 0 and 0. The call restores all three, reaches no
host import and preserves all bytes outside `[65512, 65536)`. This assumes
exclusive access, no re-entry or asynchronous writes, a validating engine
and sufficient engine stack. The report gives `ends: proved` for this call.

Python checks a digest of the normalized graph against a fixed reference.
Lean checks the exact source and name and scans the actual module. Changing
the graph projection or changing the final load offset and recomputing the
module digest fails verification. The [memory plan](WASM-KERNEL-MEMORY-PLAN.md#one-closed-copy-export)
details the byte checks. This theorem covers neither general graph
semantics nor another record, the uncalled `main`, arbitrary incoming
globals, allocation failure or the JavaScript bindings.

### Three closed matches

Each source below defines `aff.first(value: i64) -> i64` in `aff.core`,
constructs one private value and matches it. The selected arm returns its
payload. The wildcard arm returns zero and cannot be reached in these
programs. A separate `aff.main` returns zero and is never called.

| Fixture | Constructor | Selected pattern |
| --- | --- | --- |
| `option` | `Option<i64>::Some { value: value }` | `Some(kept)` |
| `result` | `Result<i64, i64>::Err { error: value }` | `Err(kept)` |
| `choice` | `Choice::Full { value: value }` | `Choice::Full { value: kept }` |

Use the [SumExport fixtures](../proofs/kernel-stack/codec/test_certificate.py)
with the same directory and tool settings as the Copy example. Choose
`option`, `result` or `choice` for `KIND`. Use a fresh directory for each
case so that the receipt and source stay together.

```sh
KIND=option
python3 -B -c 'import sys; from test_certificate import SumExport; print(SumExport.SOURCES[sys.argv[1]], end="")' "$KIND" > "$SCRATCH/case.spx"
semaprax build "$SCRATCH/case.spx" --target wasm --certify --export aff.first -o "$SCRATCH/web"
python3 -I -B certificate.py --module "$SCRATCH/web/app.wasm" \
  --receipt "$SCRATCH/web/app.wasm.receipt.json" --source "$SCRATCH/case.spx" \
  --lean "$LEAN" --scratch "$SCRATCH" --replay "$LEANCHECKER"
```

All three require the same 1052-byte module and sole export
`spx_scalar_6166662e6669727374`. Each has its own exact canonical source
and normalized graph digest. Lean checks the source, symbol, sections
and bodies. The private page leaves the build receipt `uncertified`.
Only successful verification gives `certified` with `ends: proved`.

For one call on a fresh instance, every i64 input returns unchanged.
The private page may start with arbitrary contents. Bytes outside
`[65480, 65536)` are preserved. The three globals start and finish at
65536, 0 and 0. No host call or failure is reached. This requires a
valid, successfully instantiated module, exclusive execution without
re-entry or asynchronous writes, sufficient engine stack and faithful
execution of the modeled wrapper and worker. The
[worker proof](WASM-KERNEL-MEMORY-PLAN.md#closed-sum-workers) covers
these constructor and pattern pairs only. It gives no guarantee for
`None`, `Ok`, `Empty`, propagation with `?`, other variants, repeated
calls or the JavaScript bindings.

### Two closed entry functions

The [ReadOnly examples](../proofs/kernel-stack/codec/test_certificate.py)
use a fresh instance per call. Each proof checks the canonical source,
`semaprax_main` and every module byte. Python separately compares the
normalized graph. Both build receipts start with uncertified rows.

| Fixture | Independent verdict | Boundary |
| --- | --- | --- |
| `literal` | `string_len(str"é\u{0}x")` returns 4 | The two-byte character, NUL and final byte all count. The exported memory remains uncertified, so the checker exits 3. |
| `list` | The singleton head is 42 if the next page is granted | On denial, the wrapper reaches `env.spx_contract_fail(20)` without writing memory. The checker exits 0 for this one-export file. |

Run from the codec directory with the Copy example's tool settings and
a fresh scratch directory. Set `KIND=literal` for the partial verdict.

```sh
KIND=list
python3 -B -c 'import sys; from test_certificate import ReadOnly; print(ReadOnly.SOURCES[sys.argv[1]], end="")' "$KIND" > "$SCRATCH/case.spx"
semaprax build "$SCRATCH/case.spx" --target wasm --certify -o "$SCRATCH/web"
python3 -I -B certificate.py --module "$SCRATCH/web/app.wasm" \
  --receipt "$SCRATCH/web/app.wasm.receipt.json" --source "$SCRATCH/case.spx" \
  --lean "$LEAN" --scratch "$SCRATCH" --replay "$LEANCHECKER"
```

Assume validation and successful instantiation with the declared imports,
exclusive access from initialization through return or failure, sufficient
engine stack and the modeled instructions and growth response. No host
write through the memory export is allowed. The failure claim stops at the
import. Neither proof covers later calls or arbitrary text and list programs.
See the [memory plan](WASM-KERNEL-MEMORY-PLAN.md#two-closed-entry-functions)
for the checked memory effects.

### Single exports

The integer and Boolean checker proves a theorem for each export whose
function and all its callees are in the profile
([Entries.lean](../proofs/kernel-stack/codec/Entries.lean)).

| Theorem | Statement |
| --- | --- |
| `functions` | The code of each certified function in the file is what the function compiles to, and it calls certified functions and host imports only, also in a branch that is not taken |
| `printed` | The declaration of each certified function stands in the source text of the receipt as whole lines, and no other line declares a function of that name |
| `exported0`, `exported1`, … | `Computes`, for each certified export |

`Computes` says, for every list of machine words of the parameter types: the call of
that export ends, at every incoming call depth, and from each sufficient fuel on. If
each word for a `bool` is 0 or 1, it ends with the value or failure code of the source
call with these arguments. Otherwise it ends with a trap.

What this needs from the rest of the file, and where it comes from:

| Needed | Status |
| --- | --- |
| No uncertified function is reached | Proved (`functions`). A body that the decoder does not read also has no outcome in the model, so a run that reached one would contradict `Computes` |
| Nothing runs before the call, and there is no memory, table or additional global to change | Proved: a file with a start function, memory, table, element, data or custom section, other imports or other globals is refused |
| The call depth that other code left behind | Proved: the export resets it, and the theorem holds for every depth |
| The engine accepts the file | Assumed. The types inside uncertified functions are not checked |
| No host function calls an export before it returns | Assumed |

Both this profile and the statement profile below check the lexical
boundaries of each unquoted passage in [Lean](../proofs/kernel-stack/codec/Entries.lean)
(#3201). A line that looks like a complete function inside a multiline
string cannot supply a certified declaration. The scanner follows
escapes, character literals and line comments. It rejects a second
module or a duplicate function name even when the name follows
whitespace or a line comment. For safety, a passage ending inside a
literal or between `fn` and its name is ineligible. A complete unrelated
string containing a function name can remain outside the proof.

The other source text is not proved to be a valid program. A changed byte in an
uncertified function is refused by the digest. With a receipt for the changed module,
the certified exports are certified again, because nothing is said about that function.

### Assignments, loops, early exits, prints and recursion

A function outside that profile can still be in the one of
[Say.lean](../proofs/kernel-stack/print/Say.lean): `let mut`, assignments, `while`,
`loop`, `for` over a range, `break`, `continue`, `return`, prints of literals and
`i64` values, and calls that can form a cycle. Its export has weaker theorems
([Statements.lean](../proofs/kernel-stack/codec/Statements.lean)). A Kernel-0 function
keeps the theorem above if the module has no prints.

| Theorem | Statement |
| --- | --- |
| `functions` | As above, for the compiler of these forms |
| `printed` | The tokens of each certified declaration in the source text of the receipt spell the function. A comment or another line break in it does not count |
| `exported0`, … | `Agrees`: for every list of machine words, if the source call with these arguments ends, then the call of the export ends with the same value or failure code, and has written the same bytes to each stream. A word for a `bool` other than 0 or 1 gives a trap |
| `ends0`, … | `Ends`: the source call ends for every argument list. Only with `ends: proved` |

| `ends` | For |
| --- | --- |
| `proved` | Nonrecursive functions with at most 255 nested calls. Every loop must be a counted `for` with a protected limit and counter or pass one of the checks below |
| `not claimed` | The others. The checker does not search for a proof that they end. A source run without an end has no statement |

For an assignment, the token reader checks that the target has an
in-scope `let mut` declaration. This holds for both `x = e` and
`x += e` and the other compound forms. A write in a range loop
can use a mutable outer local. The loop variable and parameters
are read-only. [Source checks](../proofs/kernel-stack/print/Page.lean)
include erasing just the three letters of `mut` while keeping the tree
and all offsets fixed (#3185). This check covers the selected
declaration. It does not establish that the whole file type-checks.

Prints depend on the names visible at the call site. The independent
source reader scans the entire receipt source for declarations and
aliases that could bind a print primitive or a formatting helper (#3195).
It also checks the selected passage for local bindings. For example,
adding a user function named `println` after the selected function
prevents a proof that treats its `println` call as a built-in. A name
inside a comment or literal does not declare a function. The check is
conservative. A possible binding can exclude a print even outside its
actual scope, and an unterminated literal can exclude all primitive
prints. Other declarations need not belong to the certified subset.

The [one-turn check](../proofs/kernel-stack/codec/README.md#a-loop-that-must-leave-on-its-first-turn)
admits a `while` or `loop` body ending in
`break` or `return`, optionally preceded by bindings, expression statements,
assignments or prints. A final conditional must qualify on both arms.
The guard may be false and a checked fault still counts as an end. The
checker retains the proof obligations for every reachable callee and for
writes to the counter and limit of an enclosing `for`. A reachable
`continue` leaves termination unclaimed. The [increasing counter
check](../proofs/kernel-stack/codec/README.md#an-increasing-i64-counter)
permits fallthrough only for the exact body of `while x < K { x += 1; }`
where `x` is the innermost i64 binding and `K` an i64 literal. A zero
step, another target or a protected binding fails the check. The
[example](../proofs/kernel-stack/codec/counter.spx) pairs a terminating
counter with one that can run forever.

A function with a [large frame](SELF-TAIL-CALLS-V1.md#functions-with-a-large-frame)
counts as several nested calls. The model counts one for each call, so such a function
and its callers are `uncertified`, and Lean refuses their code.

Recursion can reach the limit of 256 nested calls. The source model has no limit, so
the theorem says that the run agrees or is refused with that failure, and the row has
`depth_limit: can be reached`.

A call of the function itself as its last step is a jump to the start of the function
([self tail calls](SELF-TAIL-CALLS-V1.md)). The compiler of `functions` makes the same
loop, and the theorem is about the call that the source has. Such a call goes no deeper,
so a function without other recursion has `depth_limit: not reached`. That the calls come
to an end is `not claimed`.

A value that is an `if` can have blocks with `let`. In an operand, an argument or a
condition such an `if` is outside. Such an export is `uncertified` with this reason, and
so is one whose source text the model does not read as the function of the graph.

If a certified function prints, the module has two more imports, and this is assumed:

- they write the digits or the bytes that they are given, in this order, and do
  nothing else, up to 16,777,216 bytes in one call. No statement covers more output;
- the generated JavaScript publishes these bytes after a return, and none after a
  failure.

The replay checks the JavaScript runtime bytes independently. For a print
module it replaces the single embedded module digest with `@` before hashing.
For a silent scalar module it checks the runtime template digest and compares
the emitted file byte for byte with that template after substitutions. The
loader can report allocation failure when the host runs out of memory while
staging or publishing output. As with engine stack exhaustion, the theorem
assumes sufficient host resources.

## Trusted base

- The Lean 4.34.0 kernel, with at most the axioms `propext`, `Classical.choice` and
  `Quot.sound`. Another axiom is refused. With `--replay`, `leanchecker` of the same
  release gives every declaration to the kernel again, in an empty environment and
  without the elaborator. It is the same kernel, not a second one.
- `certificate.py` and the modules that it imports: that they put the bytes of the
  file and of the source into the theorems. Python and SHA-256.
- The definitions that the theorems use: the
  [source semantics](../proofs/kernel0-lean/Kernel0.lean), the
  [renderer](../proofs/kernel-stack/Render.lean), the
  [decoder](../proofs/kernel-stack/core/Decode.lean) and the
  [machine](../proofs/kernel-stack/core/Machine.lean). For single exports also `scan`,
  `callExport`, `Computes` and `excerpt` in
  [Entries.lean](../proofs/kernel-stack/codec/Entries.lean). For the exports with
  statements also `say` in [Say.lean](../proofs/kernel-stack/print/Say.lean), the token
  reader in [Page.lean](../proofs/kernel-stack/print/Page.lean), the reader of the
  events in [Heard.lean](../proofs/kernel-stack/print/Heard.lean), and `callsExport`,
  `Agrees`, `Ends` and `quotes` in
  [Statements.lean](../proofs/kernel-stack/codec/Statements.lean).
  The binary f64 profile uses the scalar scanner, the
  [instruction model](../proofs/kernel-stack/float/Machine.lean) and
  [source renderer and execution relation](../proofs/kernel-stack/float/Exports.lean).
  For the memory profiles, trust each normalized graph reference and comparison,
  the [byte model](../proofs/kernel-stack/memory/Frame.lean),
  [worker semantics](../proofs/kernel-stack/memory/CopyWorker.lean) and
  [closed source, scanner and wrapper semantics](../proofs/kernel-stack/memory/CopyExport.lean).
  The matches additionally use the [sum worker](../proofs/kernel-stack/memory/SumWorker.lean)
  and its [source and execution relation](../proofs/kernel-stack/memory/SumExport.lean).
  The two entry functions use the [literal scanner and wrapper](../proofs/kernel-stack/memory/LiteralExport.lean)
  with [borrowed byte ranges](../proofs/kernel-stack/memory/TextPool.lean),
  or the [list instruction model](../proofs/kernel-stack/memory/ListExport.lean)
  with [immutable cells](../proofs/kernel-stack/memory/ListCell.lean).
- For the scalar host, its seven imports do what the
  [host model](../proofs/wasm-arithmetic/Host.lean) says, and the engine runs the file
  as the machine model says, with enough memory and stack.

Not in the base: the SEMAPRAX compiler, the graph, the receipt, Node.

## Not claimed

- That the source in the receipt is the one that you mean. `--source FILE` compares
  the two texts and refuses a difference.
- Anything about an `uncertified` export.
- Who built the file, or that a build can be repeated.
