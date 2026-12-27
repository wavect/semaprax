# Checked Literal Format v1

Audience: coding agents, compiler contributors and reviewers.

Status: partial. Focused local checks passed. The [decision on #719](evidence/opt-legacy-20261227/README.md#final-opt-decisions-for-pr-3038)
retains the dedicated operation. The ordinary-HIR helper remains private.
Full qualification is outstanding.

`string_format(template, values...) -> string` is a compiler-owned operation.
`template` must be an actual source string literal. Its decoded UTF-8 is at most
65,536 bytes and contains at most 32 sequential `{}` fields. `{{` emits `{`;
`}}` emits `}`. Other braces are errors. The number of fields must equal the
number of dynamic arguments. The permitted argument types are `i64`, `u8`,
`usize`, `bool`, and owned `string`; the result is owned `string`. The name and
stable identity `core.string.format.literal.v1` are reserved.

A `str` value is a source spelling of its copy, `string_from_str(value)`
([a view where a `string` is declared](STRING-PLUS-V1.md#a-view-where-a-string-is-declared)).
A precision or a width, as in `{:.2}` and `{:>8}`, is a source spelling that the
parser replaces with `{}`
([case and float text](STRING-PLUS-V1.md#case-and-float-text)).
For example, `string_format("{}: {{}}", 7)` produces `7: {}`. The source
formatter preserves the ordinary call spelling. The graph projects the
dedicated `literal_format` node with its decoded raw `template` and dynamic
`args`, and the HIR cache uses additive expression tag 33. The retained HIR
keeps dynamic child identities at their original source argument indexes
(starting at one because the template is source argument zero). It stores no
parsed recipe; validation reparses the template, checks the children
and fixed result, and cached-module restoration independently resolves the
synthetic source before Project replay binds it to canonical authored source.

The scanner reserves twice the template byte length plus 65 piece slots
before scanning. Counting makes one pass without allocating. Both Wasm
workers validate the template and field count before staging arguments.
After the grouped commit they scan those same bytes again, consuming one
piece at a time without building a vector. The first emission error stops
the walk. The scanner reservation and guard count stay unchanged.
Callers that need the complete sequence use the count to allocate exactly one vector slot per piece, then walks
the same bytes again under the same reservation. This extra linear pass
avoids growing a 65-piece vector to 128 slots. Plain fragments borrow their
source bytes. Only fragments with doubled braces need decoded storage,
allocated at their exact decoded byte length. This reservation covers the
scanner alone. A future ordinary typed helper still needs its own expansion
accounting.

The iterative cleanup builder borrows the checked argument types. Each
`String` parameter takes ownership and the scalar parameters pass by value.
The builder retains the per-write reservation order of the synthetic
parameter identities without constructing their text. The recursive plan
oracle still constructs the complete parameter vector for comparison.

Each construction of the moving-operand set now reserves one conservative
tree node on the active compiler ledger before inserting a new direct owned
String place, as for `string_take`. A repeated expression identity adds no
charge. On a 64-bit target with an eight-byte shared expression ID this is
208 bytes per new key, or 6,656 bytes for 32 such fields. This is a budget
allowance. A leaf can hold several keys. A tight budget can now refuse the
inventory before insertion. Legacy traversal scratch and the initial concat
inventory remain outside this charge.

Dynamic arguments evaluate once from left to right. Every scalar is captured
before the next argument runs. Each owned String enters its canonical
CallArgument epoch; one complete CallCommit transfers the group before the
first rendering allocation. A direct owned String Place argument transfers its
existing generation rather than initializing the ordinary String-read clone.
Cleanup construction, independent replay, interpreter, native C11 and Wasm
all derive this exception from the dedicated source-bound operation; ordinary
String reads retain their prior cloning behavior. If a later dynamic argument
fails, the already staged prefix settles through the ordinary pre-commit exit.
A private worker constructs the empty accumulator,
then each literal or converted field, then joins each piece in source order.
If a helper fails, it drops the accumulator, current piece and every remaining
owned argument before the ordinary failure cleanup. The selected failure is
sticky and no partial result is published. The worker creates no source
function, capability, provider, or public String ABI.

Native programs that report a failed allocation do not need the worker. They
write digits, literals and owned texts into the result with one allocation, and
read a view, a slice or a literal argument where it is, unless a later argument
could end its owner. In this profile a direct `string_from_char(c)` field
also snapshots its one to four UTF-8 bytes when the argument runs, including
a one-byte NUL. The field needs no allocation or separate owner. A failed
allocation for the joined output still reports `semaprax.string-format.v1`
code 1. A separately bound character conversion still makes a String and
can report `semaprax.allocation.v1` before the call. Profiles that account
for individual allocations keep their original constructors and worker.

Both Wasm profiles reuse one typed field plan for snapshots and failure
cleanup. The field order and scalar locals are checked against the arguments
and scratch layout. Owned strings are checked against their canonical call
argument carriers. Native staging looks up each owned string by call,
ordinal and exact value expression. It requires a single unprojected String
leaf and retains that slot's value and flag. Both backends still check the
whole grouped commit before rendering.

The aggregate Wasm host adds one format-only private import,
`spx_format_step_v1`. It returns zero for checked String allocation refusal;
the generated worker then releases its owned inputs and reports
`semaprax.string-format.v1/1`. Existing byte and String imports retain their
prior behavior. The selected standalone String arena uses its existing
fallible allocation imports and the same worker recipe. The authenticated
selected closure binds its format-status handling once: checked worker refusal
is internal status 34 and requires a recorded arena capacity cause after all
owners settle; conversion status 21 retains its existing separate meaning.
Non-format profiles do not admit status 34. Its default owner
census additionally charges three worker handles per active function containing
formatting, before the existing call-path bound. Workers in the same function
cannot overlap: dynamic children finish before rendering, which calls no
source functions. Modules without formatting retain their prior owner bound.
Each emitted worker failure guard also charges its three scratch drops and
all staged String argument drops to the existing 262,144 cleanup-action bound.
The browser host recognizes that exact private import in the authenticated
module and admits up to 64 live owned byte entries for this selected shape, so
all 32 owned fields and the worker's scratch owners fit. Earlier modules keep
their 16-entry host bound, and a program that can hold more values gets a
[derived limit](WASM-SCALAR-EXPORTS-V1.md#live-owned-values). An explicit smaller host limit remains a checked
resource policy and can trigger `semaprax.string-format.v1/1` after commit.

The first admission is monomorphic ordinary functions, including blocks,
branches, loops and contracts where existing String profiles allow the
operation. Generic templates and closure bodies are refused. Runtime
templates, named or positional fields, width/precision, floats, locale,
traits, JSON escaping and implicit coercion are outside this version.

The focused gate is `cargo test --locked -p semaprax --test language
checked_literal_format -- --nocapture`, followed by the full quality profile.
It covers canonical and graph round trips, refusals, left-to-right staging,
native allocation failure, repeated standalone Core-Wasm settlement, and
aggregate Wasm host allocation refusal and reentry. The `literal_format`
unit selectors additionally cover raw-template cache tag 33, independent source
and synthetic-AST replay, malformed ownership/commit proofs, and private worker
cleanup census.

## Local qualification

At source revision `b2269e0d3f919ebf9638cb7fbdd372e8b8683880`, all eight
focused language tests and all nineteen `literal_format` library tests
passed. The same emitted C11 probe produced identical O0 and O2 observations
for success, pre-commit failure, and worker allocation failure after commit.
The standalone Core Wasm and aggregate Wasm tests exercised allocation refusal
and reentry. `scripts/quality.sh full` stopped at `fmt-check` on existing
formatting differences in `src/source_reflows/ci_inputs/successor_fronts.rs`.

The eight language tests also passed in a later local rerun on macOS arm64.
The retained language test executable had SHA-256
`4ffaa4cf9604ba758510f5bba1bcb5d7c91a4e23982e42b581ab5950c90dc165`.

OPT-719 proposed replacing the dedicated HIR node and backend worker with
an independently authenticated private monomorphic helper expressed using
ordinary typed HIR. The following trials evaluate that proposal.

The private `continuous_format_expansion_` library tests take one fresh
source module through the first planning pass. They admit a single direct
format tail in the bounded pure profile with direct parameter reads and at
least one owning String. The original source image moves into the ordinary
helper program before any loan or cleanup attachments exist. A single
enclosing budget covers the census, index insertion, signature, generated
body, caller, origin map, replacement function directory and the ordinary
planning and validation debits. Independent cleanup replay settles back to
that budget. The selected inventory builder also pays its physical requests
and one unit per reported work step. Only the expansion interval is compared
against its own cumulative heap requests. The whole invocation also records
allocations through destruction, without claiming physical coverage of every
frontend or validation allocation.

The tests compare each private image with a separately resolved source
expansion and require the grouped transfer before execution. The worker
still uses an explicit identity in a disposable index. Publication requires
a distinct generated identity and authentication for arbitrary admitted
sites, including nested and effectful arguments. Ordinary concat allocation
failures still have a different status domain from the dedicated operation.
No public graph, cache or backend selects this trial.

### Application comparison

Each pair used the same local macOS arm64 `semaprax-full` compiler. Its
SHA-256 was `92066a187bdca4beeecc142ea7ab99124c85676c480904b186d981eabda0fcee`.
The concatenation arm restored just the earlier renderer expressions in a
temporary copy of each project. LogLens used the `loglens.report` body from
`403c261e2^`. ShiftSim used the command and declared-test expressions from
`1667a4538^`, and both arms were canonicalized and installed through
`semaprax-full new` with the same codec plan and collection-record command
profile.

| Application | Exact result across both arms | Concatenation binary SHA-256 | Checked-format binary SHA-256 |
| --- | --- | --- | --- |
| LogLens selected-file | Both declared native tests passed in each arm. The [unchanged driver](../experiments/selected-file-input/loglens/tests.mjs) observed identical exit status, stdout, and stderr for all 207 invocations. | `5a2a243599bcc9fd356be9a2118c7b61844c7a96232d918f2d734ee09a204976` | `30bb2619a0e138af6ffec58e588664b02f43f50022476ab7c0801c4145b9d248` |
| ShiftSim typed record | All three declared typed native tests passed in each arm. The [original 15 cases](../benchmarks/event-sim-tokens-v1/acceptance/corpus.json) produced identical exit status, stdout, and stderr, including the escaped-input and leading-whitespace cases. | `3a821baf726a6a8ab414a4e119437d68a13becb1ed9b66a3daebd174fbb70419` | `981d7bf04246be721a67bd81882401739cd062e28c90c7fb0409ea5574477423` |

The changed LogLens source file measured 10,771 bytes with concatenation and
9,207 bytes with nine checked-format calls. The two changed ShiftSim files
measured 6,858 and 6,829 bytes respectively, with two checked-format calls
in the latter.


### Matched source token counts

The native LogLens recheck at `0533102dd` passed all 33 historical cases
and all 16 SPEC boundary checks in each arm. A fresh native ShiftSim
qualification with compiler source `138ec8772` reproduced the two binary
hashes above and all 15 original results in each arm. The matched inputs
differed only in `loglens.spx` and in ShiftSim's `src/app.spx` plus
`src/tests.spx`.

| Application | Acceptance in each arm | `cl100k_base` | `o200k_base` |
| --- | ---: | ---: | ---: |
| LogLens | 49/49 | 3,449 → 3,056 | 3,445 → 3,052 |
| ShiftSim | 15/15 | 1,738 → 1,730 | 1,780 → 1,772 |

Counts sum the complete changed files, tokenized individually with pinned
`tiktoken==0.12.0` and cached vocabulary tables. These are static counts for
manually matched sources. Live authoring and provider billing remain unmeasured.
