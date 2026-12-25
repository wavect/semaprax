# Owned leaf collections v1

Audience: coding agents, compiler contributors and reviewers.

Status: implementation in progress for the remaining runtime portion of #723.
This document records the proposed additive contract; no executable completion
or agent-efficiency result is claimed. The earlier Copy-record implementation
and declaration-only logical JSON schemas do not complete #723.

## Element and storage boundary

The new element is either primitive `string` or an explicitly identified,
monomorphic flat record with one through eight fields, of which one or more are
direct owned `string`/`Bytes` leaves and the rest are direct Copy scalars. The
first tranche stopped at two owned leaves (`SPX-T281` until 2026-12-25). The
record declares its own `@id`. A field may keep its automatic identity, as in
Copy-record collections; renaming such a field changes its identity (`SPX-S112`).
Typed sort keys still need explicit field identities, and so does a record that
a function imported from another module borrows (`SPX-G172`).
SEMAPRAX source spells the text type `string`; `String` below names the
owned runtime representation, not source syntax.

Since 2026-12-25 an owned leaf may also be a `Vec` of one Copy scalar (#3043); see
[records that own a vector](#records-that-own-a-vector).
The scalar set is `i64`, `i32`, `u8`, `usize`, `char`, `f32`, `f64`, and `bool`.
Field names and declaration order do not determine admission. Nested, recursive,
generic, resource, class and borrowed-field elements are
outside this tranche. Existing record invariants remain checked at ordinary
construction. Copy-out duplicates an already checked value exactly.

## Records that own a vector

```semaprax
@id("school.student")
record Student {
    @id("school.student.name") name: string,
    @id("school.student.scores") scores: Vec<i64>,
}
```

`Vec<Student>` admits `vec_with_capacity`, `vec_push`, `vec_len`, `vec_capacity`,
`vec_clear`, `vec_pop`, `vec_reserve_owned`, `vec_replace` and `vec_clone_at`. A loop
reads such rows by their index:

```semaprax
for i in 0usize..vec_len<Student>(students) {
    let one = vec_clone_at<Student>(students, i);
    total += average(one.scores);
}
```

- The field is `Vec<T>` for one Copy scalar, for `string`, or for one flat record of 1 to
  8 Copy scalars and texts. A vector of vectors, of `Bytes`, of variants or of records
  that own anything but texts stays refused (`SPX-T281`): the release and the copy of a
  row go down to the texts in its vector, and no further.
- Every field of such a record declares its own `@id`, as in every
  [record that owns a vector](NESTED-OWNED-COLLECTION-RECORDS-V1.md).
- A vector in a field is one owned leaf, whatever its length: it charges one carrier
  and keeps the bounds of a `Bytes` leaf, so a row of a text and a vector allows
  4,096 rows. Its own capacity is limited like that of any `Vec<T>`.
- `vec_clone_at` copies the leaves in declaration order; the copy of a vector has the
  length and the capacity of the original. When one copy fails with `semaprax.vec.v1`
  code 3, those before it are released and the row is unchanged.
- Push and replace consume the record with its vectors. Replacing, clearing, popping
  or dropping a row releases each of them once.
- `for borrow student in students` and `students[i].name` read the scalars, texts and
  bytes of a row in place. A loop body that names the vector, `average(student.scores)`,
  reads [one copy of the row](LIST-SYNTAX-V1.md#a-vector-in-a-row) in each iteration.
  `students[i].scores.push(x)` and the other changes of a vector in its row are
  `vec_clone_at`, the change and `vec_replace`; no operation writes there in place.
- `vec_sort_owned`, `vec_sort_by`, the uniqueness query, `vec_update_field` and
  iterators (`vec_into_iter`, `for own`) refuse such records. A vector has no order
  that the implicit sort could use.

Native C11 stores the bare address, length and capacity of the vector in the row, 24
bytes, and gives it an authority entry when it leaves the row. Core Wasm stores the
handle of the vector; its byte in the shape of the row is 11 and the tag of the scalar,
or of `i64` for a vector of records of scalars. Where the elements hold texts, the
address in native C11 is that of an owned-leaf vector, whose header names their layout,
and the four bits in Core Wasm are 11. Its texts are copied in order with the row; when
one copy fails, all before it are released.

## Authoring forms and current limits

Write the source type as lowercase `string`. A by-value String parameter is
written `text: string`; it already transfers ownership, so `text: own string`
is refused (`SPX-O002`). Give each record an explicit stable ID, and each field
one when its identity must survive a rename. For example:

```semaprax
@id("example.user")
record User {
    @id("example.user.name") name: string,
    @id("example.user.visits") visits: i64,
}
```

`Vec<string>` is an owning collection. `vec_push<string>(words, text)` consumes
`text`, and `vec_into_iter<string>(words)` transfers its elements to `for own`.
Use the v30 Project profile and `vec_clone_at` when a fresh deep copy is
intended. A `Vec<string>` declaration inside a JSON request schema remains a
schema description unless it is also an admitted executable source carrier.

Bytes construction and copying inside a bounded `while` remain refused with
`SPX-T267`. This includes `bytes_zeroed`, `bytes_copy`, and
`vec_clone_at<Record>` when `Record` contains a Bytes leaf: deep-copying that
element allocates. Construct or copy Bytes before the loop and move the existing
owner through an admitted operation; this tranche does not relax loop allocation
rules.

Source and HIR reconstruct this shape independently from authenticated
declarations. String, the record, and their Vec/iterator carriers remain affine;
no owned leaf becomes Copy. The old two-Bytes-plus-one-scalar record collection,
Copy-record collection, scalar Vec, and public ABI profiles stay unchanged.

Each owned leaf charges the existing 16-byte owned-carrier rate against the
existing 131072-byte carrier envelope. Each Copy field charges one eight-byte
word against the existing 8192-word scalar envelope. Logical capacity is the
minimum of 8192, `floor(8192 / scalar_count)` when nonzero, and
`floor(131072 / (16 * owned_count))`. This gives 8192 for `Vec<string>`, 2048 for
a String-plus-four-scalar record, 4096 for two owned leaves plus one scalar, and
1024 for eight owned leaves.
This is the bound of the contract, and the limit of a vector whose element owns a
`Bytes`. Where every owned leaf is a `string`, the engines
[hold more](OWNED-BOUNDED-VEC-V1.md#how-much-a-vector-holds).
These are carrier-storage charges, not a new bound on the sum of leaf contents.
Ordinary String/Bytes payload, live-owner, runtime allocation and builder limits
remain authoritative. Capacity counts logical elements. No existing envelope
is raised or specialized to a benchmark. Primitive `Vec<Bytes>` stays unchanged.

The four new source operations have distinct stable identities:
`core.vec.clone-at`, `core.vec.replace`, `core.vec.reserve-owned`, and
`core.vec.sort-owned`. Their result/argument contracts below use the existing
`Vec<T>` nominal carrier. Old `vec_get`, `vec_set`, `vec_reserve_exact` and
`vec_sort` keep their old element admission, including legacy owned-record
refusals. New operations may act on the legacy two-Bytes-plus-scalar shape using
its existing physical carrier; this does not rewrite its old operation answers.
Project v27/v29 refuse the new runtime operation/element closure. No second
collection nominal or source-generated privilege is introduced.

## Reads, replacement, and iteration

The existing typed constructors, push, len, capacity and clear admit the new
elements. Push consumes its element. The additive `vec_clone_at<T>` operation
borrows the vector only for that call and returns a fresh owned element: a
clone of each owned leaf in declaration order and unchanged scalar fields.
This is an explicit copy-out contract,
like an owning String map read. It does not return a borrowed record or a view
into a vector generation. Reads therefore cannot introduce escaping element
loans. Existing borrowed-vector parameter loans and overlapping mutation/move
refusals remain enforced by ordinary source/HIR loan analysis.

The additive `vec_replace` stages vector, index, and replacement left to right. Invalid index or
preflight allocation failure leaves the staged owners available to ordinary
failure cleanup. The ordinary grouped call commit transfers the vector and
replacement together. Successful replacement settles the old element exactly
once and publishes one renewed vector. No observer can access a half-replaced
element. Failed deep copy-out settles every partial result without mutating the
source vector. Failure selection remains sticky.

The additive `vec_reserve_owned` uses `max(capacity, len + additional)` semantics, checked
addition and the element-specific capacity bound. Clear drops initialized leaves
in canonical element/field order and retains capacity. Length/capacity are
nonallocating borrowed queries. `vec_into_iter`, `iter_next`, and consuming
`for own` transfer each original element once; early exit/failure settles the
remaining inventory through the existing iterator plan. Indexed nonconsuming
reads use the owned copy-out rule above. Same-owner mutations follow the existing
renewal protocol; ownership cannot be recovered by rebinding a moved value.

## Deterministic ordering

The additive `vec_sort_owned` consumes and returns the same vector, stably ordered by declaration
field order. Primitive String vectors use unsigned UTF-8 byte order, with proper
prefix order and ordinary embedded-NUL behavior. Record String fields use that
same rule. Bytes fields use unsigned byte lexicographic order without UTF-8
validation. Scalars retain existing integer/character/bool and floating total
order, including signed zero and NaN payloads. A sort moves complete owning
carriers and never clones, drops, calls user comparison code, or obtains effects
while comparing. The private representation must keep the leaf's exact owner
identity and current generation. No untyped scalar handle is an owning value.

The interpreter and native C11 merge sorted runs, so `n` rows take about
`n * log2(n)` comparisons. The merge has a second copy of the row words, never of
a payload. Without memory for it, native C11 inserts each row inside the vector;
up to 32 rows it always does. The web host uses the stable sort of JavaScript. All three compare by the same total order, and an
order has only one stable arrangement of a vector, so the result is the same.

Sort is infallible after ordinary argument evaluation and authentication. It
uses the existing row storage and authority entry; it does not allocate a
replacement row array, clone payloads or mint another owner. Core-Wasm host
allocation refusal is therefore not a sort result. A zero result violates the
private host contract and traps instead of selecting a source Vec/3 failure.
The staged source owner transfers once at the canonical infallible call commit.

A scheduler can declare priority, arrival, id, service, deadline in that order
and sort its actual patients. The independently checked codec still binds JSON
wire field names. When business ranking differs from wire/declaration order,
use `vec_sort_by<Row>(rows, "count:desc,path:asc")` as specified in
[Explicit Record Sort Keys v1](EXPLICIT-RECORD-SORT-KEYS-V1.md). Its literal policy
binds exact field identities; it does not change this implicit sort's ordering.
Unrelated catalog records use the same structural admission rule.

## Representations and authority

Native code stores real String/Bytes carriers and scalar slots. Core Wasm uses
ordinary authenticated owning leaf representations and a versioned, bounded
collection carrier; any provider descriptor change needs its own exact replay
and host fixture. Interpreter values retain owned Strings/Bytes and named records.
Every backend uses the same logical capacity, ordered comparison, failure
selection, call commit and cleanup contract. Target allocation layout is not
source or cache authority.

The owning Node fixture versions its opaque handle representation as
`semaprax.test.owned-leaf-authority.v2`. Legacy constructors and move operations
keep generation-zero low-word handles and unchanged import signatures/tags;
additive sort renews a preallocated authority slot with an encoded generation.
Lookup/drop authenticate both forms and reject every consumed generation.
This applies equally to new tag-11 vectors and additive sorting of legacy
tag-10 rows. The fixture sorts whole rows stably in place, compares retained
unsigned String/Bytes payloads without decoded strings or per-comparison
arrays, and guards payload/row/authority allocation and drops during sort.
It is a private host protocol, not a public collection ABI or new source right.

New Project v30 (`language-command-io.owned-data.v1`) may transport owned/borrowed vectors and
owned/borrowed record values through private helpers. Public command roots remain
`fn() -> i64`; effects, grants, argv/stdin/stdout provider limits and old-profile
refusals remain unchanged. Logical schemas become runtime values only after
their independently authenticated runtime shape is admitted. Generated codec
names and synthetic origin grant no permission.

## Executable qualification required

- Independent source/HIR classifiers, source round trips, graph and cache replay;
  hostile nominal/field/origin/type-fact drift; stable refusal of unsupported
  shapes and unchanged old profiles.
- Same-source interpreter, native C11 O0/O2 and strict Core-Wasm success for
  String vectors and heterogeneous records of one through eight owned leaves, all
  scalar widths,
  NUL/Unicode/prefix and multi-key ties, exact NaN bits, empty/full vectors,
  exact/+1 capacities, reserve overflow, get/set bounds and owner renewal.
- Partial construction, get clone, reserve, replacement and iteration failures;
  exact old/new leaf lifetime, zero leaked/double-settled owners, sticky status,
  no partial result publication, active-borrow mutation/move refusal.
- Actual native command composition, complete ShiftSim 15, unchanged LogLens49
  and a structurally unrelated catalog application. Existing meaningful-data,
  raw-whitespace, UTF-8, decimal, diagnostic and public capability requirements
  may not be weakened. TeamDesk912 remains unchanged if included.
- Source reduction is a manual proxy only. Efficiency requires at least five
  matched fresh agent trials per arm per before/after condition, same model,
  prompts and strong idiomatic TS baseline. Report acceptance, turns, net input,
  authored tokens, fixed harness context, conditional accepted-task cost and wall
  time separately; unavailable billed cost is null.

## Accepted application source comparisons

Each pair below used the same generated request and response sources, command
glue, manifest, and acceptance oracle on both sides. Counts cover only the
changed application modules. Bytes include whitespace and comments. Tokens
are Semaprax source tokens from `lexer::lex`, excluding EOF. They measure
program text independently of a model tokenizer or billing.

| Change and measured modules | UTF-8 bytes before → after | Source tokens before → after | Acceptance for each side |
| --- | ---: | ---: | --- |
| Catalog sorts the response record by five named keys, removing the intermediate `SortItem` and second Vec rebuild (`model.spx`, `restock.spx`) | 3,765 → 3,025 | 778 → 632 | 23/23 at C11 O0 and O2 |
| ShiftSim moves worker availability into `Worker.free_at` (`model.spx`, `schedule.spx`) | 13,355 → 14,334 | 2,441 → 2,655 | 15/15 at C11 O0 and O2 |
| ShiftSim removes two unused full scans from the shipped `schedule.spx` | 14,845 → 13,594 | 2,734 → 2,492 | 15/15 at C11 O0 and O2 |

The same module pairs give the following tokenizer counts. Each file was
encoded separately from its exact UTF-8 bytes with tiktoken 0.12.0 and
`disallowed_special=()`, then the file counts were summed. Both local
vocabulary assets matched the SHA-256 digests pinned by tiktoken.

| Changed application sources | cl100k_base before → after | o200k_base before → after |
| --- | ---: | ---: |
| Catalog five-key ordering | 924 → 734 | 923 → 734 |
| ShiftSim worker availability | 3,346 → 3,629 | 3,385 → 3,673 |
| ShiftSim removal of unused scans | 3,745 → 3,419 | 3,776 → 3,447 |

The Catalog pair uses the two original files under
[`catalog_sort_adoption`](../tests/project/standard_library/application_json/owned/catalog_sort_adoption)
and the two corresponding `catalog_*_wrapper.txt` files under
[`string_slot_adoption`](../tests/project/standard_library/application_json/owned/string_slot_adoption).
Both use the same `catalog_order_wrapper.txt` so primitive String slot adoption
does not contribute to the 740-byte reduction.

The worker update compares the application modules from
[`50ed748f4`](https://github.com/wavect/semaprax/commit/50ed748f49f7c6b609095bb8e5fc1fd0f04a4705)
and [`e13c35e26`](https://github.com/wavect/semaprax/commit/e13c35e265b8be3ff300306aa066a20816ab007a).
Both replays used the same current checked command glue to satisfy the
borrowed-aggregate rule. Formatting the later model into canonical order
preserved its byte and token counts. Dispatch lost a parallel Vec and its
`run` declaration shrank by 165 bytes, but both old and new helpers remained in
the measured modules. The 979-byte increase includes those retained helpers.

The separate full-scan comparison starts at
[`023c25954`](https://github.com/wavect/semaprax/commit/023c25954cc9e8b2793aa5ba650ac1648e2dc74b).
The byte-identical `waiting_count` and `next_time` declarations remain in
[the original event oracle](../tests/project/standard_library/application_json/owned/shiftsim_id_validation/original_event_helpers.txt).
Each comparison emitted the authenticated v31 command with
`emit_hir_c_with_stdin_stream_collection_records` and used Apple Clang 21.0.0
on arm64 macOS. Catalog checked status and exact stdout/stderr for its 23 raw
inputs. The frozen ShiftSim runner checked 11 valid and four invalid inputs.
These measurements isolate the named source changes. The accepted source-398
SEM03 trial used a separate six-slot patient representation and its reported
whole-candidate token proxy does not isolate that representation.
