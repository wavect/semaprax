# Memory for Wasm kernel certificates

Status: Design with partial proof coverage.

Audience: Compiler contributors and proof authors.

Design for [#3067](https://github.com/wavect/semaprax/issues/3067), steps 3 and 5.
The [receipt checker](WASM-KERNEL-RECEIPT-V1.md#one-copy-projection) has
separate routes for one closed Copy projection and
[three closed matches](WASM-KERNEL-RECEIPT-V1.md#three-closed-matches)
behind a scalar signature. It also checks [two closed entry functions](#two-closed-entry-functions).
The remaining steps below are proof obligations. No public text, list,
pointer or aggregate arguments or results are covered.

## Why Copy needs a frame first

A scalar signature says little about storage inside the module.
[Internal Copy record admission](../src/wasm/scalar_exports/internal_copy_record.rs)
allows some records behind a scalar export. The [dispatcher](../src/wasm.rs)
selects aggregate lowering for authored aggregates and concrete variants.
In the [aggregate emitter](../src/wasm/aggregate.rs), `ConstructRecord`
writes fields through an expression pointer. `ConstructVariant` writes a tag
and the selected payload. `TryOption` reads aggregate storage and can stage
a residual. Even `emit_scalar_export_wrapper` sets aside a result slot on
the shadow stack, calls a status-returning function and retrieves the result.
Check public selection separately for each form. An internal constructor
does not entail a public export for its type.

Thus the source relation can use a fixed tuple of words, but a theorem
about these emitted bytes needs loads, stores and mutable globals. Erasing
the memory section in a checker would prove a different program. A new
scalarizing backend could avoid memory only by also replacing the call
convention and proving its emitted code. The shorter path uses existing
bytes and proves a frame before adding heap allocation.

[Layout::read](../src/wasm_receipt.rs) still marks modules with memory or
data as uncertified at build time. The memory-free checker stays separate.
[`CoreBytes.Codec.scanned`](../proofs/kernel-stack/codec/Statements.lean) reads sections 1, 2, 3, 6, 7 and 10 only, with one
specific global. [`CoreBytes.Op`](../proofs/kernel-stack/core/Wire.lean) has
no memory operations. [State](../proofs/kernel-stack/core/Machine.lean)
and [perform](../proofs/kernel-stack/print/Heard.lean) carry neither
page contents nor a heap cursor. The existing `callsExport` takes an
arbitrary prior depth. That quantifier cannot stand for an arbitrary
prior memory image.

## One closed Copy export

The [CopyExport tests](../proofs/kernel-stack/codec/test_certificate.py)
exercise the exact `aff.first` source, a changed field projection and a
changed result load with a fresh module digest. The checker compares the
normalized graph against a fixed digest. Lean compares the source bytes
and the export name and relates execution to constructing and projecting
a one-field source value in
[CopyExport.lean](../proofs/kernel-stack/memory/CopyExport.lean).

The scanner consumes sections 1, 2, 3, 5, 6, 7 and 10 in order with no
trailing bytes. It checks the signature table, seven imports, one private
page, three mutable i32 globals, one named export and four framed bodies.
The wrapper at index 10 calls worker 7. The main worker and wrapper at
8 and 9 are checked as opaque bytes. Their execution is outside the proof.

| Private range | Use in the successful call |
| --- | --- |
| `[65528, 65536)` | Wrapper reserves eight bytes and passes the result address to the worker |
| `[65512, 65520)` | Worker constructs the temporary record |
| `[65520, 65528)` | Worker copies the record into the binding, then reads the field |

[CopyWorker.lean](../proofs/kernel-stack/memory/CopyWorker.lean) models the
worker instructions, including admission and the common epilogue. The
wrapper model admits one exact instruction sequence. It checks for room,
passes the input and result address, restores the stack, checks status
and loads the result only on success. Under the
[one-call assumptions](WASM-KERNEL-RECEIPT-V1.md#one-copy-projection), the
result equals the source field, all globals return to their initial values
and every byte outside these three slots is unchanged. The worker's separate
refusal probes do not establish an exported trap or error-code theorem.

[CopyCapture.lean](../proofs/kernel-stack/memory/CopyCapture.lean) holds
the 940-byte witness from compiler `1339664d6` and eight one-byte mutations.
The checker reads the supplied module independently of that witness.
Extending this result to another declaration requires a new proof of its
source relation, layout and emitted behavior.

## Closed sum workers

The [SumExport cases](../proofs/kernel-stack/codec/test_certificate.py)
use `Option<i64>::Some`, `Result<i64, i64>::Err` and the authored
`Choice::Full`. The latter requires the exact declaration of `aff.choice`
with `Empty` first and `Full` second, carrying one i64 named `value`.
[SumExport.lean](../proofs/kernel-stack/memory/SumExport.lean) gives each
source its own constructor and match semantics. It uses the same scanner
and wrapper as the record projection. Worker 7 must have the exact 238-byte
body specified by [SumWorker.lean](../proofs/kernel-stack/memory/SumWorker.lean),
including its locals and final end. This check is independent of the
source and graph checks. A different worker cannot use this theorem.

| Private range | Use in the successful call |
| --- | --- |
| `[65480, 65496)` | Zero both words, write the i64 payload at offset 8, then publish the four-byte tag 1 |
| `[65496, 65512)` | Copy the constructed value into the local binding |
| `[65512, 65528)` | Copy the binding to the match site and read the selected payload |
| `[65528, 65536)` | Publish the scalar result to the wrapper |

Each copy loads both words before storing either. The initial fill
defines the four padding bytes read with the tag. The unsigned check
rejects tags at least 2 with internal status −1. Here the tag is 1, so
the equality test selects the payload arm. The worker returns status 0
and restores the stack and live call counter. The wrapper restores its
own stack and loads the result. The separate worker probes for depth and
stack exhaustion exercise status 18 outside the fresh-call assumptions.
They do not give an exported failure or trap theorem.

For [one fresh call](WASM-KERNEL-RECEIPT-V1.md#three-closed-matches), the
48-byte worker frame and eight-byte result slot are the only bytes that
may change. The result holds for arbitrary initial page contents. It
assumes exclusive access to one private page, the prescribed initial
globals, no re-entry or asynchronous mutation, a valid instantiated
module and enough engine stack. No allocation, memory growth, later
call or alternative constructor is covered.

## Proposed claim and trust boundary

Use a distinct checker profile with a named theorem and explicit host
assumptions per export. Begin with a fresh, successfully instantiated
instance and one call. Quantify over all admitted inputs, permitted host
allocation decisions and source evaluations that end. For all sufficiently
large evaluator fuel, execution of the **original module bytes** must
produce the related scalar result or the same checked failure including
its code. For a resource failure require a witness to the exact failed
allocation or admission check reached in evaluation order. Give such a
result a separate claim when the source evaluator has no corresponding
resource event. Never use an unrestricted “or allocation failed” disjunct.
A proof of termination, including any depth bound, is a separate theorem.

* Keep evaluator fuel exhaustion and unsupported decoding distinct from
  a WebAssembly trap, a returned status and an import that raises a
  designated error. An unexpected trap on a related input falsifies the
  claim. Prove the emitted bad-scalar guard traps on malformed Boolean
  arguments when that ABI is added. Do not recover a numeric code from a
  bare trap. In `emit_wrapper`, distinguish arithmetic import calls, the
  invalid-tag trap, import 6 followed by `unreachable`, and the success
  load. Prove which paths are reachable and what the host observes.
* Assume the engine validates and implements the selected Core Wasm
  instructions with sufficient engine stack. A failed instantiation is
  outside the call theorem. Model guest `memory.grow` failure explicitly.
  Restrict the first theorem to the exact existing scalar import types,
  names and order, with the documented arithmetic and failure semantics,
  no memory access, re-entry or asynchronous mutation. Refuse extra
  imports, including unused providers, until individually specified.
* If an emitted module exports memory, either refuse it or authenticate
  that exact export and require an exclusive host lease from instantiation
  through return. State this assumption in the claim. Even then the
  observation covers the call result, status and specified output only.
  It promises neither secret erasure nor indistinguishable memory contents.
  Exclude printing initially. A later extension must preserve the stream
  and budget conditions of `Tallies` and `Fitting`, including failure paths.

## Byte and state obligations

1. **Read the file.** Add a separate Lean scanner over bounded raw bytes.
   Require exact section order and consumption, decodable immediates,
   signatures, one defined unshared memory32 with verified limits, every
   global's type, mutability, initializer and index, the precise wrapper
   and all exports. Reject a start function, tables, indirect calls,
   imported memory, extra state, passive segments and unknown opcodes.
   Decode every reachable function and helper, including both arms of
   branches. Compare with independently generated code, layouts and call
   indices. Check the source tokens, declaration identities, field order
   and case order in Lean. Receipt data, Python candidates, compiler
   layouts and hashes supply no proof of those facts.
2. **Instantiate and execute.** Use a byte-addressed store of
   `pages × 65536` bytes, initially zero, indexed globals, locals, operand
   and control stacks and a trace of allocation answers. Apply only the
   checked active data image in order. Thread state through calls, returns,
   branches, failures and traps. For each load or store add the unsigned
   i32 address to the decoded offset in natural numbers, check the entire
   width before access, and use little-endian bytes. Model actual wrapping
   arithmetic used to compute operands separately. Validate alignment
   immediates without assuming misaligned loads trap. A failed access traps
   without a partial store. A successful grow appends zero pages and returns
   the old size. Failure returns i32 `-1` and leaves the store unchanged.
3. **Relate storage to values.** Partition the store into disjoint live
   frame intervals, a literal interval if present, initialized list cells
   and unallocated space. Derive their endpoints from the decoded program
   and prove bounds and non-overlap. Track which fields are initialized.
   Relate only active payloads and live fields, prove padding cannot affect
   an observation, and preserve all unrelated live bytes across writes.
   A copied reference grants read access to the same immutable object.
   Mutable frame storage has a unique writer, with no escaping reference.
   A stale pointer left in a dead slot establishes no right to read.
4. **Compose calls.** Prove the prologue, depth charge, result slot,
   postcondition checks, cleanup and wrapper separately. The first
   selected failure stays selected. A failed call cannot publish a result.
   Prove stack restoration on every recoverable exit against
   [shadow_stack.rs](../src/wasm/aggregate/shadow_stack.rs) and
   [call_admission.rs](../src/wasm/aggregate/call_admission.rs).
   For repeated calls prove an entry invariant from the prior exit,
   including cursor reset, preserved literal bytes, inaccessible old cells
   and arbitrary stale frame bytes. Exclude reuse after traps unless
   independently proved. A fresh-instance theorem cannot justify reuse.

The induction invariant should relate the source environment and
continuation in [`sayBody`](../proofs/kernel-stack/print/Say.lean) to a
target frame, stack and heap at each expression boundary. For proposed
memory values extend the source evaluator with mathematical pairs, tagged
sums, sequences of UTF-8 bytes and finite lists of integers. Define their
operations independently of addresses. Use a separate allocation trace
for the resource theorem. For example, a list relation can be defined by
structural recursion on the source list as follows.

```text
ListAt(M, live, p, [])       := p = 0
ListAt(M, live, p, h :: xs)  :=
  p ≠ 0 ∧ p ∈ live ∧ cellRange(p) ⊆ initialized(M)
  ∧ read64le(M,p) = bits64(h) ∧ read32le(M,p+8) = length(xs)+1
  ∧ (let q = read32le(M,p+12)
     (q = 0 ∨ q < p) ∧ ListAt(M, live, q, xs))
```

Here `live` contains exactly this invocation's allocated cell starts.
Prove preservation under a disjoint frame write, successful growth,
fresh cons and sharing. At reset, retire the entire set and establish the
entry relation again. Never infer membership from plausible bytes alone.

## Standalone frame lemmas

[`Frame.lean`](../proofs/kernel-stack/memory/Frame.lean) isolates the first
memory obligations. It has no project imports. The Copy worker uses its
byte lemmas. To check the file by itself from the repository root,
use Lean 4.34.0 with `lean -j1 proofs/kernel-stack/memory/Frame.lean`.
Require a successful exit, no proof holes and all six printed axiom
inventories within the allowance below.

| Lemma | Obligation in this model |
| --- | --- |
| `byte_bounds` | Every one of the eight addressed bytes lies inside the designated frame, page extent and memory32 address space |
| `refused` | A rejected access yields no word and a rejected store preserves the entire byte function |
| `load_store` | Storing and reloading any 64-bit pattern succeeds at an admitted slot, for arbitrary prior bytes |
| `byte_isolation` | Every byte outside the designated frame is preserved |
| `load_other` | Loading a disjoint slot returns the same observation after a store |
| `two_fields` | Writing two disjoint slots in order preserves both values |

The model adds a 32-bit base and 32-bit immediate as natural numbers.
It stores bytes from least to most significant. Independent byte probes
pin the order. The examples include the final legal word at 4 GiB, an
effective address that would wrap to zero in i32 arithmetic, and a
one-byte overlap that silently changes the adjacent word. The overlap
example explains why a proof of containment alone is insufficient.

The caller supplies the frame, page count and slots. Their agreement with
the decoded module and the source declaration remains to be proved. The
backing byte function is total. Only checked accesses observe it. A
failure of `Fits` includes the case where a slot is inside memory but
outside its frame. Such a failure refuses a proof and does not imply a
Wasm trap. These lemmas establish neither frame allocation nor a theorem
about a compiler, byte decoder, source program or export.

### Copy records and tagged slots

[CopyFrame.lean](../proofs/kernel-stack/memory/CopyFrame.lean) extends
the frame model with two adjacent i64 slots and a separate layout for a
four-byte tag, four padding bytes and one optional i64 payload. It assumes
an exclusive live frame and the layout, byte order, case numbering and
initializer outcomes named there. It proves round trips, preservation of
unrelated bytes and refusal on invalid tags, missing payloads and incomplete
initialization. A false readiness flag prevents old bytes from serving as
a new value. The proofs leave the initial fill, instruction decoding,
ownership and execution of emitted code open. No memory-bearing export
receives a certificate on the strength of these lemmas.

To check the thirteen new axiom inventories with Lean 4.34.0, set
`SCRATCH` to an empty directory outside the checkout and run from
`proofs/kernel-stack/memory`.

```sh
lean -j1 -o "$SCRATCH/Frame.olean" Frame.lean
LEAN_PATH="$SCRATCH" lean -j1 CopyFrame.lean
```

## Step 3 beyond the closed projection

1. Capture the ordinary compiler output for a two-`i64` record constructed
   from scalar expressions and projected to one scalar in `main`. Include
   a noncommutative use of the fields and a failing first initializer.
   Inventory the actual wrapper, imports, locals, globals, alignment and
   offsets. Refuse any additional helper until covered.
2. Add the separate scanner and state transition relation above, initially
   without data segments or growth. First prove a scalar constant through
   the aggregate wrapper. Then prove construction and projection using an
   independently computed [Wasm32 record layout](../src/aggregate_layout.rs).
   Keep source evaluation left to right even if the storage order differs.
   For [small copies](../src/wasm/aggregate/stored_copy.rs), prove that
   loads precede stores even on overlap. Refuse `memory.copy` until the
   proof has snapshot semantics for overlapping ranges.
3. Generalize the closed matches to input-dependent case selection.
   Cover the other constructors and both arms. Derive discriminants, alignment,
   payload offset and field positions from the declaration and compare to
   the [variant layout](../src/variant_layout.rs). Prove the tag is valid
   before projecting a field, that the inactive payload cannot be observed
   and that a match executes only its selected arm. Prove propagation and
   its residual destination separately before admitting `?`.
4. Only after independent replay, extend admission in `wasm_receipt.rs`,
   the [checker](../proofs/kernel-stack/codec/certificate.py), its exported
   file inventory and the CLI report together. Keep the old profile's
   scanner unchanged. A missing theorem or unsupported form must leave
   the affected export uncertified.

## Step 5 read-only values

**Borrowed text.** Start with `BorrowedUtf8Literal` and
`OwnedUtf8Literals::intern` in the aggregate emitter. Check the actual
data segment against the canonical source's UTF-8 bytes after decoding
escapes, with no normalization or terminator. Reproduce interning and
empty-literal handling, the 65,536-byte pool cap and the selected base
(default 196,608). The i64 carrier packs the offset high and the byte
length low, both unsigned 32-bit fields. Require the complete half-open
range inside the authenticated pool, including zero-length ranges.
Prove all writes miss it. Compare by bytes, even for equal strings at
different addresses. Prove the exact [predicate helper](../src/wasm/aggregate/str_helpers.rs)
used by [equality](../src/wasm/aggregate/str_equality.rs), including both
carrier checks before a length shortcut. Refuse a host-token route.
A byte length is not a character count. Substrings require valid UTF-8
boundaries before becoming texts. Owned strings, host handles, cloning,
joining, reference counts and their allocation failures need another model.

**Immutable lists.** Start with the [closed list emitter](../src/wasm/aggregate/list_ops.rs)
and [source limit](../src/immutable_list.rs). Nil is zero. Each fresh
16-byte cell holds an i64 head at +0, u32 length at +8 and i32 tail at
+12. Prove the heap starts at the selected shadow-stack top, cells are
aligned, and every nonzero tail names an earlier cell of this invocation.
Its length is one smaller. This permits shared tails and rules out cycles.
Prove the actual Nil code safe, including the discarded load at address
8 during cons. Uncons constructs a tagged aggregate in a frame and needs
the step 3 proof. No cell is mutated or freed while a tail can name it.

Evaluate head then tail. Check length 8,192 before allocating (internal
status 19 on overflow), reserve the final 16-byte address, and check
capacity before stores (status 20 on exhaustion or failed growth).
Relate these internal codes to the actual wrapper and host observations.
The closed-list emitter compares `cursor >>u 16` with `memory.size`.
For a 16-byte aligned cursor, `ListExport.growth_exact` proves that this
fragment requests growth exactly when the whole cell would exceed capacity.
It covers 65,536 pages without forming a wrapping i32 byte count. The final
address guard is separate. A bound on one list's length does not bound
the number of allocated cells. The complete checked trace below starts
with a fresh instance and makes one request.
Defer mixed [Web list blocks](../src/wasm/aggregate/list_memory.txt),
mutable vectors, host fallback and externally supplied lists.

### What the standalone models establish

[TextPool.lean](../proofs/kernel-stack/memory/TextPool.lean) assumes an
authenticated interval and its initial bytes. It packs address and byte count,
checks the entire range before either equality operand can be used, and
relates equality to the bytes even at different addresses. A store in a
disjoint frame leaves the read unchanged. This leaves data-segment decoding,
interning, UTF-8 boundaries and the emitted comparison helper to verify.

[ListCell.lean](../proofs/kernel-stack/memory/ListCell.lean) assumes an
fixed, exclusive bump arena of one to 65,536 pages. Its usable end is
`min(pages * 65536, 4294967280)`. Below 65,536 pages this is the physical
end. On the final page, publishing a cell at 4,294,967,264 advances the
cursor to 4,294,967,280. The last 16 bytes remain unused because advancing
once more would wrap the cursor. The `ListAt`
relation requires live cells, strictly descending links and agreement between
stored lengths and the remaining sequence. A successful cons preserves
previous roots, so two lists can share a tail. Reset retires all prior cells.
At 8,192 elements the length refusal precedes the capacity decision. The model
combines two adjacent metadata stores in one little-endian word. The
split-store and instruction proofs below explain when that is valid.

[ListSequence.lean](../proofs/kernel-stack/memory/ListSequence.lean) builds
a list from up to 8,192 already evaluated words under the same fixed-capacity
assumptions. Space is measured to the usable end, including when a
sequence fills the last page. With enough space, the cursor advances by
exactly 16 bytes per word and every existing root stays readable. From reset with three pages,
8,192 cells starting at 65536 fill the heap. The next cons selects status 19.
Starting one cell later leaves room for 8,191 cells and the next cons selects
status 20. Both refusals preserve the entire heap. This standalone proof
assumes the cell model and does not expand certificate admission.

[ListGrowth.lean](../proofs/kernel-stack/memory/ListGrowth.lean) models a
single growth decision. Length refusal wins even at a full cursor. With
room, the result consumes one cell and no page. At the end of memory,
denial leaves the heap unchanged. A grant extends by exactly one page,
zeros its bytes, preserves every earlier root and makes room for the new
cell. The grant from 65,535 to 65,536 pages is included. Once the cursor
reaches the reserved slot, even a willing host cannot extend the arena.
The model classifies a request using the fixed-capacity
operation before retrying it on the enlarged heap. It assumes exclusive
access and does not model a host that can mutate memory during growth.

[ListConsStores.lean](../proofs/kernel-stack/memory/ListConsStores.lean)
checks a finer model of the fixed-heap operation. The first four-byte
length load is in bounds even at Nil. After the eight-byte head store,
the second length read gives the same answer. The separate little-endian
length and pointer stores have exactly the same effect on every byte
as the packed metadata store. The outcome and entire heap agree on
success and both refusal paths for any related tail.

[ListStep.lean](../proofs/kernel-stack/memory/ListStep.lean) connects
this byte-level result to both responses in the growth model. It proves
that after an allowed one-page extension the new head denotes the
extended sequence and earlier roots still denote the same lists. These
are component models. They assume the mapping from Wasm to memory
operations and do not authenticate a pointer supplied by an outside host.

[ListUncons.lean](../proofs/kernel-stack/memory/ListUncons.lean) assumes
exclusive access, a valid heap and a root related by `ListAt`. All 24 result
bytes must fit in memory and lie outside the published interval
`[start, next)`. The model clears three eight-byte slots even for Nil.
For a nonempty list it writes a four-byte tag at offset 0, the eight-byte
head at 8 and the four-byte tail pointer at 16. The pointer comes from
cell offset 12. Both padding lanes stay zero regardless of old contents.
All other bytes, shared roots, heap bounds and the cursor survive. Refusal
of an overlapping or out-of-bounds frame marks a failed proof obligation.
This component adds no receipt or instruction decoding.

### Two closed entry functions

The [checker](../proofs/kernel-stack/codec/read_only.py) loads these models
for two exact sources. Each uses a fresh instance without re-entry.
The [examples and verdicts](WASM-KERNEL-RECEIPT-V1.md#two-closed-entry-functions)
distinguish the entry function from the literal module's memory export.

- [LiteralExport](../proofs/kernel-stack/memory/LiteralExport.lean) reads
  the sections of the 718-byte module and decodes the worker's carrier.
  The active segment initializes four bytes at 196608 in four pages.
  The length comes from the low word. The wrapper restores the stack
  pointer to 131072 and returns the result stored in `[131064, 131072)`.
  The hostile example changes é to è while preserving length and valid UTF-8.
- [ListExport](../proofs/kernel-stack/memory/ListExport.lean) checks an
  850-byte module and models both responses to its one growth request.
  Success adds a page to the initial zeroed page. The trace includes the
  head at 65536, length at 65544 and zero tail at 65548. The cursor advances
  to 65552 and the remaining globals are restored. Denial preserves the
  initial globals and memory and reaches the failure import with code 20.
  Separate hostile examples change the head from 42 to 43 and replace
  the unsigned greater-than-or-equal comparison with strict greater-than.

All three negative cases recompute the receipt digest. The broader models above
still need refinement for other programs. To check the component proofs,
run from `proofs/kernel-stack/memory` with Lean 4.34.0 and an empty absolute
scratch directory.

```sh
export LEAN_PATH="$SCRATCH"
lean -j1 -o "$SCRATCH/Frame.olean" Frame.lean
lean -j1 -o "$SCRATCH/TextPool.olean" TextPool.lean
lean -j1 LiteralExport.lean
lean -j1 -o "$SCRATCH/ListCell.olean" ListCell.lean
lean -j1 ListExport.lean
lean -j1 ListSequence.lean
lean -j1 ListUncons.lean
lean -j1 -o "$SCRATCH/ListGrowth.olean" ListGrowth.lean
lean -j1 -o "$SCRATCH/ListConsStores.olean" ListConsStores.lean
lean -j1 ListStep.lean
```

Run `node ../codec/list_capacity.mjs /path/to/app.wasm` on the singleton
built from the [receipt example](WASM-KERNEL-RECEIPT-V1.md#two-closed-entry-functions).
The unmodified module must return 42. A separate copy capped at one page
must call the failure import with 20 and then trap. A third, memory-free
probe supplies the cursor and page count as parameters to the emitted
shift and comparison. It checks both sides of page boundaries and three
full-memory inputs without allocating 4 GiB. Only the original module
is submitted for positive certification.

For the same 850-byte input, run
`node ../codec/list_step.mjs /path/to/app.wasm`. The harness takes all
113 bytes from the first length read through cursor publication and puts
them in a worker block with the same local indices and branch depths.
It supplies the head and tail as arguments, sets the discarded Nil length
to 8,192 and allows at most three pages. It reads back 16,383 cells across
both frontier examples and checks that the refused operation changes
neither bytes nor cursor. This exercise runs the original fragment in a
synthetic module. It cannot certify the module or prove general emission.

Run `node ../codec/list_uncons.mjs /path/to/app.wasm` on that same
850-byte sample. The driver checks the module's SHA-256 and extracts the
70-byte uncons fragment. It runs the instructions in a synthetic worker
with stale result bytes, Nil and two roots sharing a nonempty tail.
The comparison covers both pages, including padding outside the narrow
stores. Changing the tail load from +12 to +8 returns the length instead.
An overlapping frame destroys the source cell. These controls provide
engine observations only and do not extend certificate admission.

### Connecting allocation and extraction to the checked machine

[Allocation](../proofs/kernel-stack/memory/ListConsAction.lean.inc) factors
the closed worker after its two literal initializers. The remaining 113
bytes and their action are the same fragment for every input. Assume an
empty operand stack, an active worker, an exclusive valid arena, an
evaluated head in local 7, a related tail in local 8 and the cursor in
global 3. A length of 8,192 selects status 19 even at the last cursor.
A shorter list there selects 20. Both exits change only the status local
and exit flag.

[The allocation theorem](../proofs/kernel-stack/memory/ListConsRoots.lean.inc)
relates the action on a fitting cell to the complete heap after all three
stores. Local 6 receives the old cursor, global 3 advances by 16 and all
previous roots remain readable. Pages and growth count are unchanged.

#### Growth

When the short tail passes the cursor guard but there is no room, the
aligned cursor equals the physical end. There must be fewer than 65,536
pages. The [growth action](../proofs/kernel-stack/memory/ListGrowAction.lean.inc)
checks the actual request for one page and compares its result with the
memory32 failure sentinel. The number of earlier growth attempts is
arbitrary. Either answer increments that count once. Denial selects 20,
keeps all globals, memory and pages, and exits before the stores.

The [write log](../proofs/kernel-stack/memory/ListGrowLog.lean.inc) must
contain only stores within the current memory. This holds initially and
survives allocation, extraction and growth. A counterexample shows why a
valid cursor alone is insufficient. A stale record for byte 65,536 on a
one-page heap would make log replay expose a nonzero byte at the start
of the second page. Wasm growth requires this byte to be zero.

Under this invariant, [a grant](../proofs/kernel-stack/memory/ListGrowRoots.lean.inc)
exposes a zero-filled page. The three stores produce the same bytes as
extending the arena and then publishing one cell. The new state satisfies
the same bounds, preserves every old root and makes the new root readable.
This includes the grant from 65,535 pages. The certified program still
starts at one page and makes exactly one request. The component theorems
do not establish that the compiler selects these fragments for every list.

#### Extraction

[The standalone action proof](../proofs/kernel-stack/memory/ListActionRoots.lean.inc)
relates the `uncons.act` in the closed checker to the list model.
Its starting state has an arbitrary stack, globals, previous write history
and growth count. Execution has not exited. Local 6 holds a valid list
pointer. Eight bytes above the value of local 2, the entire 24-byte result
frame must fit in memory and be disjoint from published cells. These
conditions establish that the address addition cannot wrap. The two
temporary locals receive the pointer. Neither branch changes the stack,
other locals, globals, pages or growth count.

The [write correspondence](../proofs/kernel-stack/memory/ListActionBytes.lean.inc)
covers any store width and keeps the loads in their actual order. The
[action](../proofs/kernel-stack/memory/ListAction.lean.inc) uses four-byte
stores for the tag and tail, eight bytes for the head and three eight-byte
clears. The composed theorem relates the entire resulting memory to the
frame model. It retains all live roots, including shared tails.

Run in `proofs/kernel-stack/memory` with Lean 4.34.0 and an empty scratch
directory. [The driver](../proofs/kernel-stack/memory/list_action.py) puts
the private definitions in one module, including the complete checker
file and omitting only the models’ duplicate imports.

```sh
export LEAN_PATH="$scratch"
lean -j1 -o "$scratch/Frame.olean" Frame.lean
lean -j1 -o "$scratch/ListCell.olean" ListCell.lean
python3 -IB list_action.py > "$scratch/Action.lean"
(cd "$scratch" && lean -j1 Action.lean)
```

This checks both fragments at the local indices used by the closed worker.
The compiler must still establish valid initial roots, the local layout,
frame separation and agreement between source selection and these bytes.
The proof does not admit any new certificate or prove the external engine.

## Minimum acceptance matrix

Each row requires a named theorem, a checked source and exact emitted
module, a rejected byte edit with refreshed receipt digest, and the printed
axioms of every exported theorem. Allow only `propext`, `Classical.choice`
and `Quot.sound`. Preserve existing hostile cases. Use focused compiler,
independent Lean and engine checks on the same bytes. An engine trace can
falsify a model but cannot discharge its proof obligations.

| Stage | Positive witness | Must fail or remain outside the claim |
| --- | --- | --- |
| Frame | Constant through the real wrapper, then two fields with distinct values | Changed result offset, stack restore, memory minimum, import index or store width |
| Copy cases | Both tags, distinct payloads, inactive arm would fail | Swapped tag, wrong field, skipped guard, residual before its proof |
| Literal | Empty and repeated texts, embedded NUL, multibyte text, unequal lengths | Changed UTF-8 byte, forged length or base, write into the pool, unproved host helper |
| Closed list | Nil, shared tail, head and tail extraction, page crossing | Tail at +8, wrong tag, stale pointer, changed heap reset |
| Resources | Length exactly at limit, next cons refused, growth success and forced failure | Wrong status or order, cursor advanced on failure, partial cell published |
| Reuse | Two successive calls after success and recoverable failure | Stale frame result, leaked depth, changed literal, post-trap reuse without proof |

For a changed source or file, first demonstrate ordinary receipt drift
rejection. Then refresh only the transport metadata and require the
independent semantic or layout check to reject the altered witness.
Use an explicit growth-answer trace for allocation failures when the
engine cannot deterministically reproduce them. Label those cases as
model evidence. None of these stages grants authority over other exports,
general heap safety or native execution.
