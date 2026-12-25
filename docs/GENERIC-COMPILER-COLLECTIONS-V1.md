# Generic Compiler Collections v1

Status: implemented private profile; **HOSTED GREEN** under the
[accepted v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).
Source/HIR/graph, ProgramRoot and all-engine runtime checks also have retained
historical local witnesses. Public generic ABI and support remain separately gated.

Audience: compiler contributors and reviewers.

Private effect-free functions may declare one explicit type parameter and pass
compiler-owned `Box<T>` and `Vec<T>` through parameters and results.
That parameter is instantiated with exactly `i64`, `i32`, `u8`, `usize`, `char`,
`f32`, `f64`, or `bool`. Local Box/Vec intrinsic composition behind scalar
signatures uses the same profile. Owned elements, nested collections, inference,
and public aggregate ABI declarations remain outside this profile.

Source verification checks all eight substitutions. HIR separately checks
compiler-owned nominal and scoped parameter identities, intrinsic calls,
materialized bodies, and canonical cleanup plans. Box v1 and Vec v1 keep their
allocation, borrowing, generation-transfer, failure, and lexical-settlement
rules; this profile adds no runtime ABI or prelude contract.

Focused evidence belongs to `language::generic_collections_next` and
`owned_data::generic_owned_function_runtime::collections`. The latter exercises
all eight scalar substitutions across interpreter, native C11 O0/O2, and
Core-Wasm with repeated execution, lexical drop, consuming calls, and all Vec
operations. Its Wasm fixture host rejects stale and duplicate owner settlement and requires
zero live allocations after each invocation. Native probes count every
Box/Vec malloc, calloc, realloc, and free; success and precondition/capacity
failure preserve result sentinels, sticky status, and zero live allocations.
Current release evidence follows the accepted baseline above; historical local
execution is not independently relabeled as a hosted run.

The runtime corpus additionally exercises nested intrinsic producer staging, generic
contract failure and Vec capacity failure. Native allocation accounting and
result sentinels, and Wasm generation-aware handle accounting, remain checked
across four repeated invocations per profile. Existing Box/Vec runtime checks
also passed in the historical local corpus. Release acceptance does not add
public support, broader physical-host coverage, or evidence for later code.

The private Project HIR linker also retains exact bounded collection signatures.
An attempted selected public Box result now reaches the unchanged Public Scalar
Export Profile v1 and rejects with SPX-W115 (generic templates or instances are
not admitted). The former SPX-H006 was an earlier private-linker rejection, not
the public signature contract.

[Generic Iterator Helpers v1](GENERIC-ITERATORS-V1.md) extends this private
profile to the existing `Iter<T>` and `IterStep<T>` carriers and consuming
protocol, including callbacks and explicit step reconstruction. It preserves
the earlier Box/Vec contract and keeps public signatures separately closed.

## Loop exits in collection helpers (#3050)

The body of a generic collection helper may use `break`, `continue` and
`return` inside a loop, under the [ordinary lexical exit rules](LEXICAL-STRUCTURED-EXITS-V1.md).
Each concrete instance owns its loop targets, including the step on a
`continue` in a `for` loop. Early returns still check the postconditions.
This extension does not admit exits in contracts, closure bodies or arbitrary
expression operands. The focused case is
`generic_borrowed_vectors::a_generic_vector_loop_can_skip_stop_and_return`.

## Helpers over whole vectors (#3050)

A private helper with one type parameter, one or more `borrow Vec<T>` or
`own Vec<T>` parameters and a scalar or `Vec<T>` result also accepts `string`
and flat Copy records and variants that a vector can store. For example,
`fn size<T>(items: borrow Vec<T>) -> i64 { i64_from_usize(vec_len<T>(items)) }`
can count text or records. A call requests an additional check of the body
with its concrete element type. A borrowed vector stays with the caller.
Passing a vector on as a result requires ownership. A callback, standalone
element parameter or element result stays under the scalar collection rules.
The focused case is `generic_borrowed_vectors::vector_helpers_accept_text_and_plain_rows`.

## Delegated command output (#3050)

A whole-vector helper may use `process.stdout.write` to call an ordinary
function that prints. Its `requires` and `ensures` stay pure. The ordinary
checks still require the effect on each caller and the module permit.
Each materialized instance must have exactly the effects of its template.
Only the command interpreter admits these instances. The pure interpreter
and the bounded stdout transcript profile keep their existing restrictions.
Direct formatting inside a template and additional host effects remain
outside this extension. The focused case is
`generic_borrowed_vectors::a_vector_helper_can_delegate_output_under_its_contract`.

## Records that own a vector (#3050)

A private record such as `record Box2<T> { items: Vec<T>, n: i64, }` can
own one or more vectors of its single parameter. Other fields may hold
`i64` or `bool`. The usual field and owned-leaf cleanup limits apply.
This profile excludes invariants and nested vector fields.

The same program can construct `Box2<i64>` and `Box2<bool>`. Both refer
to the authored record and field identities. Each concrete type key includes
the record identity and its argument. The graph and canonical source retain
the template. The focused case is
`generic_borrowed_vectors::one_record_template_owns_vectors_of_two_distinct_types`.
