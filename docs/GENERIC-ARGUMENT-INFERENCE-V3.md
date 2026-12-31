# Generic Argument Inference v3

Status: implemented private profile; **HOSTED GREEN** under the
[accepted v0.4.0 release baseline](RELEASE-0.4.0-STATUS.md).
Public generic ABI and support promotion remain separately gated.

Audience: compiler contributors and reviewers.

Historical local witness: fifteen language checks, six direct inference/precheck
checks, five graph mapping checks, three private ProgramRoot replays and three
owned runtime corpora passed. Interpreter, native O0/O2 and Core Wasm agreed on
success, failure cleanup and evaluation-once probes. These counts describe that
local execution, not a new test run or the current evidence ceiling.

V3 adds nested omitted-call result evidence and inference inside admitted
generic functions. It keeps [v2](GENERIC-ARGUMENT-INFERENCE-V2.md)'s
substitution domains, value and ownership rules, concrete instance closure,
and [forwarding contract](GENERIC-EXPLICIT-FORWARDING-V1.md).

## Nested calls

A generic call without an authored type vector can provide evidence for an
enclosing call. The compiler derives its complete vector from its own arguments,
then substitutes that vector into its declared result type. It never executes
the call or treats the declared result as evidence that its arguments, effects,
contracts, or ownership are valid. Those checks still happen once in the
ordinary verification and resolution path.

The outer evidence walk shares its 4,096-node budget and 128-level depth limit
with nested omitted calls. Each visited call expression counts as one node;
its inspected argument expressions consume the same remaining budget at the
next depth. An explicitly typed or monomorphic call continues to supply its
declared result without inspecting its arguments for inference. Ordinary
checking still visits all arguments, including nested omitted calls there.

A typed vector constructor supplies its vector type. For example,
`map(vec_of<i64>(1, 2), increment)` and
`map(vec_with_capacity<i64>(0usize), increment)` both infer `map<i64>`
for an `i64` increment function. The evidence walk authenticates the
constructor expansion and charges one node for its allocation and one
per push in addition to the constructor. Ordinary checking still visits
the items in source order. The allocation or an item can fail before the
callback runs.

A lexical callable binding or an eligible monomorphic, effect-free scalar
function reference supplies its callable signature. The solver matches each
parameter and the result structurally, preserving conflicts and requiring a
complete vector. A lexical binding shadows a function with the same name.
Ordinary checking still determines callable validity and argument ownership.

A field of a named value supplies its declared type, so `count(team.scores)` is
`count<i64>(team.scores)` when the field is a `Vec<i64>`. A field of a traversal row
supplies none, because the row lends some fields under another type.

An operation of the language supplies its result where the call alone decides it:
an element `items[0]` of a vector of plain data, a length, or a scalar such as
`string_len(text)`. So `larger(items[0], items[1])` needs no type argument.

## Symbolic forwarding

A generic caller may omit the callee's complete vector when argument facts
uniquely determine every slot. In HIR, a symbolic result is identified by the
caller's persistent declaration identity and parameter index. An index from a
foreign owner or outside the caller's parameter list cannot be converted into
a caller type argument. Callee parameters are solved in declaration order;
source spelling does not establish owner identity.

The inferred vector must satisfy the existing explicit forwarding predicate.
Permutation, repetition, differing arity and admitted concrete arguments retain
their exact meaning. Inference adds no composite symbolic mapping operands,
constraints or implicit ownership conversion.

Before concrete template checking, the source forwarding precheck derives
omitted vectors from lexical type facts and authenticates them just as it does
explicit vectors. Function parameters seed that environment; scoped bindings
must be derived from declared or supported static type facts. Unknown facts do
not justify a guessed vector. A shadowing declaration removes the previous
binding even when its replacement type cannot be derived. The row of a traversal
of a `Vec` of scalars or of a type parameter has the element type, and a position
is `usize`. Other loop binders hide the outer fact. Pattern binders first
hide the outer fact in their own arm. A by-value `Option::Some` supplies
the payload type. A complete record pattern supplies the declared scalar
and direct parameter types after substitution, including aliases in nested
patterns. The walk shares a 4,096-field budget across a pattern and stops
at 128 record levels. A missing, repeated or unknown field, mismatched
record or duplicate binding publishes no record facts. A borrowed owner
does not become a by-value argument. Unknown facts still require explicit
type arguments. Ordinary pattern checking continues to reject shadowing. The precheck traverses at most
128 lexical expression levels and rejects omitted generic calls left beyond
that boundary, while existing explicit mappings retain their ordinary check. The unchanged call graph still rejects direct,
indirect and transitive generic cycles. Every existing admitted substitution is
checked, including combinations not reached by the entry point.

Neither the source precheck nor HIR evidence collection checks or evaluates
expressions speculatively. A binding's type grants no permission to reuse a
moved owner. Argument evaluation and staging remain left to right; ownership
transfers at the same checked boundary as an explicit call.

## Declared result evidence

The local extension in #3819 consults the expected type only after every
argument has supplied consistent evidence and some parameters remain
unknown. A direct function body tail may use the declared return type.
A direct initializer may use the declared type of its own `let` or
`let mut`. For example, `let xs: Vec<i64> = with_capacity(2usize);`
selects the same specialization as `with_capacity<i64>(2usize)`.

Both passes identify the exact call node in the caller's body, including a
zero-argument call. A bounded lookup inspects up to 4,096 statements and
child edges for local declarations. Source and HIR unify the result
independently, retaining the usual parameter ownership and admission
checks. A mismatched carrier, conflicting binding, missing slot or exhausted
lookup cannot justify an omitted vector. The usual `SPX-T225` applies.
Explicit vectors keep their existing checks. This rule does not propagate
an expected type through a parent call, a branch or an assignment. It does
not extend signature admission on its own.

## Generic Option constructors

The private constructor profile in #3837 accepts two pure factory shapes.

```spx
@id("infer.none") fn none<T>() -> Option<T> { Option<T>::None {} }
@id("infer.some") fn some<T>(v: T) -> Option<T> { Option<T>::Some { value: v } }
```

The function and parameter names are arbitrary. A single parameter of the
type system ranges over `i64`, `i32`, `u8`, `usize`, `char`, `f32`, `f64` and
`bool`. The body is a block with no statements and one direct constructor.
The empty case takes no arguments. The populated case forwards its single
by-value parameter unchanged. HIR checks the prelude case and field identities,
the parameter owner and index, the source of the value and the ownership mode.
Every admitted substitution is checked. A string or owned payload, a different
expression for the field, or additional computation falls outside this profile.

`let a: Option<bool> = none();` and the direct tail of a function returning
`Option<i64>` both determine the payload of `none()`. A bare `let a = none();`
still requires a type. The constructor profile grants no public aggregate ABI support.

## Generic matches on Copy inputs

A pure function can inspect a by-value `Option<T>` and return a scalar.
The first argument supplies the matched value. Other arguments can pass
scalars, including a fallback of type `T`. The match must be the whole
body with explicit unguarded cases. Both arms are checked for every
admitted payload. The Some binding may supply evidence to a nested call.

```spx
@id("infer.identity") fn identity<U>(value: U) -> U { value }
@id("infer.choose") fn choose<T>(x: Option<T>, fallback: T) -> T {
    match x {
        Option::Some { value: item } => identity(item),
        Option::None {} => fallback,
    }
}
```

For a flat Copy record, the sole parameter can be a record of `T` and
the function returns `T`. The declaration must have one type parameter,
one to eight scalar or parameter fields and no invariant. The single
by-value pattern binds every field. The admitted concrete arguments are
`i64` and `bool`. HIR checks both substitutions against the field declarations,
then authenticates every binding in its own arm. The interpreter checks the
concrete field inventory before exposing any value. This does not admit
these records as vector elements.

```spx
@id("infer.cell") record Cell<T> { @id("infer.cell.value") value: T, }
@id("infer.contents") fn contents<T>(cell: Cell<T>) -> T {
    match cell { Cell { value: item } => identity(item), }
}
```

## Graph, roots and replay

No new graph schema is needed. Inferred identity forwarding retains v34;
nonidentity mappings select v35 from the checked symbolic template. Graph
mapping is associated by structural expression path, not by a search for equal
concrete types. Identity and swapped mappings remain different even when both
specialize to `<i64, i64>`. Unused templates retain their symbolic mapping facts.

Canonical source keeps the authored omission. Exact graph and ProgramRoot
replay rederive meaning from that retained source. Equivalent concrete instance
facts do not make explicit and inferred source revisions interchangeable.
Edited or reminted symbolic owners, indices, mappings and instance identities
fail the existing independent replay checks.

## Focused evidence

The named Linux inference selector exercises:

```sh
cargo test --locked --offline -p semaprax --lib generic_inference
cargo test --locked --offline -p semaprax --test language generic_argument_inference
cargo test --locked --offline -p semaprax --test language generic_function_hostiles_are_stable_and_fail_closed
cargo test --locked --offline -p semaprax --test ir graph_generic_mapping
cargo test --locked --offline -p semaprax --test workspace inferred_generic_instance
cargo test --locked --offline -p semaprax --test owned_data generic_owned_function_runtime::inference
```

Public generic descriptors and signatures remain separately gated. The accepted
v0.4.0 baseline supersedes the former local-only release status; it does not
establish public support or evidence for later code changes. Historical local
counts and any exact workflow records retain their original execution scope.
