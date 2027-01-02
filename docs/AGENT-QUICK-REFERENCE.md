# Agent quick reference

Status: public beta reference card. Every `semaprax` code block on this
page is a complete module that `tests/documentation.rs` checks against the
compiler: blocks without an `expect` marker must verify without diagnostics and
already be canonical; blocks with one must produce exactly that diagnostic code.

Audience: coding agents and their operators writing SEMAPRAX programs with a
bounded context window.

Use this card when writing a `.spx` file. It shows accepted syntax, common
diagnostics, and the shortest useful check loop. For explanations, read the
[language tour](LANGUAGE-TOUR.md). [RFC 0001](RFC-0001.md) defines the rules;
the [completion matrix](COMPLETION-MATRIX.md) says what is implemented.

The installed compiler prints this page verbatim with
`semaprax help language all`. For a shorter starting point, use
`semaprax help language`.

## Spend tokens on source, not on dumps

1. Run `semaprax fmt <file> && semaprax run <file>`: `run` verifies first and
   reports what `check` would. Fix the first diagnostic; its `help:` line is
   usually the fix. Plain output is about a third smaller than `--json`. Tests
   should match the stable `SPX-…` code, not message wording.
2. Read a small `.spx` file directly. `semaprax graph <file>` is about 40 times
   larger than source; use it only for the expression tree or cleanup plan.
3. For one declaration, ask `semaprax context <file> <stable-id> --depth 1
   --filters contracts,ownership --max-bytes 4096` and check `truncation`
   ([Agent Context v2](AGENT-CONTEXT-V2.md)).
4. In an unfamiliar Project, start with `semaprax doc <project-dir>
   --max-bytes 4096`: modules, signatures, effects and contracts within the
   budget; an `omitted:` line names dropped detail. `semaprax doc <path>
   --contracts` prints signatures and contracts without bodies. Locate a declaration with `semaprax query
   <project-dir> --id <stable-id>`; use `--calls <stable-id>` for callers. Then
   request a bounded neighborhood with `semaprax context <project-dir>
   <stable-id> --direction both --depth 1 --max-bytes 2048 --max-nodes 16`.
   Use `--json` only when you need exact revision and relationship fields.
   After an edit, `semaprax test <project-dir> --coverage` lists functions and
   branches no test ran. `semaprax properties <file> --strict` samples each
   function inside its `requires` ranges and reports incomplete or failed
   samples ([Property Tests](PROPERTY-TESTS-V1.md)). Add `--brief` for a
   deterministic compact bulk JSON projection with the same sampling, status
   and stderr. `--max-bytes` still bounds the full report first.
   To [sample a generic function](PROPERTY-TESTS-V1.md#sample-a-generic-function),
   use `properties <file> --instance <template-id> i64,bool --strict`.
   Repeat `--instance` for another concrete type vector.
   A [flat record](PROPERTY-TESTS-V1.md#optional-inputs) can mix required
   and optional integer, boolean and text fields. Check `counterexample`
   for the record literal that reproduced the failure. For all-boolean
   records, `properties <file> --guided <stable-id> --strict` can cover
   every combination, including absent optional fields. Check `complete` and
   the exit status.
5. Ask for narrow help: `semaprax help <command>`, `semaprax help language
   topics`, `semaprax help language <topic>`, `semaprax help diagnostic
   <SPX-code>`, or `semaprax help shapes <kind|stable-id|path#stable-id>`.
   For libraries, start with `semaprax help library`, then request an exact
   module, name or stable ID, or search with `semaprax help language
   find:<word>:0`, which also names the compiler-owned functions;
   `author:find:<word>:0` searches authoring routes. Neither
   searches syntax: that is `help language <topic>`. Request
   the next page only when needed. Use `help all`,
   `help language all` or `help library all` for an explicit full export.

`?name` in place of an expression is a hole: `check`
reports its expected type and the bindings and functions that fit as `SPX-T235`,
and nothing runs until it is filled ([Typed Holes](TYPED-HOLES-V1.md)).
`check <file|project> --type-detail` adds, under a type mismatch, the steps that set the
expected type and what fits it ([Type Detail](TYPE-DETAIL-V1.md)).

The source-only `fused-construction-v1` opt-in is `run <file> --profile
fused-construction-v1 --managed-bytes N`, or `build` with those flags and
`--target native|wasm`; the caller account is required. SPX-F130 locates the
failed shape rule; legacy counts of at most 32 rows use the ordinary route
([contract](FUSED-SOURCE-PROFILE-V1.md)).

`fmt` and single-file `patch` preserve `//` comments. Workspace transactions
do not promise that, so put durable intent in stable `@id` names, contracts,
and tests.

A workspace `SPX-G171` refuses a static admission forecast or a live compiler
acquisition; passing the first does not prove the second. Keep the required
behavior and existing caps. A smaller reachable program or a compiler
improvement lowers use; splitting the same reachable source into more modules
does not. Otherwise report the exact source, compiler revision and complete
diagnostic. Requested/remaining bytes identify the first refusal, not the total
needed.

## A complete file

```semaprax
module app.hello;

@id("app.main")
fn main() -> i64
{
    42
}
```

One `module dotted.name;` per file, first. A single file may omit it and is
then named after itself ([rule](DECLARATION-SUGAR-V1.md#a-file-without-a-header)).

Give every declaration except `main` an `@id("dotted.stable.name")`. Without
it the compiler warns `SPX-S103`; a function rename then changes its identity.
`run` calls such a function; `interpret --function`, failure-site and trace
reports, Projects and exports need the explicit `@id`.

The entry point is exactly `fn main() -> i64`. There is no other signature. `run` prints
its value and exits 0 only in a file without effects; in a file with any
effect, also the one of `println`, the value is the exit status (`0..=255`)
and is not printed: end such a `main` with `0`. In a single file `println` and `eprintln` need no `permit`
or `uses` line; `fmt` writes them out, and rewrites other short forms too.

- Return types have no ownership qualifier: write `-> string` or `-> Vec<T>`,
  never `-> own string` or `-> own Vec<T>` (`SPX-P106`). In function signatures,
  `own` and `borrow` qualify parameters; the result type determines ownership.
- A parameter of a vector, map, record, variant, `Option` or `Result` that owns
  data may omit the mode: `own` where the body gives the value or a part of it
  away (returns, binds, stores, changes or passes it to an `own` parameter),
  else `borrow`; `str` is `borrow str`. `fmt` writes it. Not for `Bytes`, `T`
  or a signature without a body.
- A function body is statements (`let`, assignment, `if`, `while`, `for`,
  `unsafe`) and one final expression without `;`, which is its value. Loop
  bodies and statement `if` branches need none. Intermediate Copy scalars admit
  `expr;`; other discarded results need a binding (`SPX-T315`).
  `fn log(n: i64) { … }` declares no result; its body ends without a value or
  with `;`.
- A function can end with `return value;` or guard with
  `if condition { return value; }`. For `break`, `continue`, guard boundaries
  and pending qualification, see `help language detail:exits`.

Let `fmt` lay out the file. The canonical form also spells out the short
forms below.

Source blocks, delimiters, unary chains, and expression trees may nest at
most 128 levels; `SPX-P207` asks you to extract a named helper. Each `+` of
a flat sum nests one level and each `else if` two; use a loop or a `match`.
A function with too many branches and owned values gets the same code.

For exact unsigned integers beyond `i64`, depend on `std.int.decimal = "^0.1.0"`
with profile `owned-data-api.v1`: `add`, `subtract` (nonnegative result),
`divide` (nonzero divisor) and `compare` work on canonical decimal strings,
`digits` admits untrusted ASCII and `canonicalize` strips leading zeros;
malformed inputs fail checked contracts. It is a partial alloc package for the
interpreter and native C11, with no public BigInt or Core Wasm ABI
([catalog](STANDARD-LIBRARY-CATALOG.md#stdintdecimal)).

### Bounded recursion

Give the call a base case and a decreasing argument; a precondition bounds the
depth. `decreases n`, also after a `while` condition, names the `i64` that gets
smaller: `check --lint` and `properties` report where it does not. This returns 55.

`forall i in a..b: p` and `exists i in a..b: p` state `p` for every index of a
range, or for one; `forall x in items: p` runs over a list. They stand in
`requires`, `ensures`, `invariant` and `assert(…)`, run on every engine and in
`properties` as a loop, and a false `forall` names the index: `contract:
ensures forall i in 1..result.len(): result[i - 1] <= result[i] in app.sorted`,
`arguments: i = 2, …`. An empty range is true for `forall`, false for
`exists`; in front of `&&` or `||` write the quantifier in parentheses. The
verdict reports such a clause as sampled, never as proved. `result` is a
number or a list of numbers; a local that the condition reads has its type in
its `let`. See [quantifiers](WHILE-LOOPS-V1.md#quantifiers).

```semaprax
module demo.recursion;

@id("demo.triangular")
fn triangular(n: i64) -> i64
    requires n >= 0 && n <= 100
    ensures result == n * (n + 1) / 2
    decreases n
{
    if n == 0 { 0 } else { n + triangular(n - 1) }
}

@id("app.main")
fn main() -> i64
{
    triangular(10)
}
```

### Parsing command arguments

Parse with `string_to_i64(text)` or `arg_i64(0usize)`. Missing or invalid
arguments yield `None`. Bind before exiting inside an argument (`SPX-T312`).
`let n = match … { Some(n) => n, None => { eprintln("bad"); return 2; }, };`
also works as `limit = match …;`.
Use `usize_from_i64(n)`, `i64_from_usize(k)`, `1usize` for indexes (`SPX-T208`).
Check `let arg: string = arg_utf8(i);` with `arg == "--upper"` or
`arg.starts_with("--")`.

## Scalars and literals

- `i64`: `42`; default, checked overflow.
- `i32`: `42i32`; no implicit widening.
- `u8`: `255u8`.
- `usize`: `3usize`; lengths and indices.
- `f64`, `f32`: `1.5`, `1.5f32`.
- `bool`: `true`, `false`.
- `char`: `'a'`, `'\n'`, `'\u{2603}'`.
- `string`: `"text"`; owned UTF-8; compares by content and byte order.
- `str`: `str"text"` is static borrowed UTF-8; or `string_as_str(binding)`.
- `[u8; N]`: `[97u8, 98u8]`; `array_as_slice(binding)` gives `Slice<u8>`.
- `Bytes`, `Slice<u8>`: no literal; owned bytes and borrowed view.

`n: usize` needs `n < 5usize` (`SPX-T208`). Join strings with `+`. Casts such as
`x as i64` (truncates) are checked, never wrap and need a declared operand type
([Casts](CASTS-V1.md)). `c as i64` is `i64_from_char(c)`, the scalar value.

## Control flow, mutation, contracts, effects

Conversions: widening `i64_from_u8`, `i64_from_i32`, `usize_from_u8`; checked
`u8_from_i64`; `char_from_u8` takes any byte value (not code points);
`char_from_i64` takes `0..=0x10FFFF` except `0xD800..=0xDFFF`, NUL included
(qualification pending). Out of range: `semaprax.convert.v1` code 1. Every
engine runs them. Scalar Wasm exports admit `f64_from_i64` and refuse
`i64_from_f64` (`SPX-W116`).
`%` takes i64, i32, u8 and usize; a zero divisor fails, and so does signed
`MIN % -1`.

```semaprax
module app.convert;

@id("app.main")
fn main() -> i64
{
    let total = 10;
    let count = 4usize;
    let average = f64_from_i64(total) / f64_from_i64(i64_from_usize(count));
    i64_from_f64(average * 10.0)
}
```

`semaprax run convert.spx` prints `25`.

```semaprax
module app.flow;

permit { clock.read }

@id("flow.digit_sum")
fn digit_sum(value: i64) -> i64
    requires value >= 0
    ensures result >= 0
{
    let mut remaining = value;
    let mut total = 0;
    while remaining > 0 {
        total = total + remaining % 10;
        remaining = remaining / 10;
        0
    }
    total
}

@id("flow.classify")
fn classify(value: i64) -> i64
{
    match value { 0 => 0, -1 | -2 => -9, n if n < 0 => -1, _ => 1, }
}

@id("flow.tick")
fn tick(value: i64) -> i64
    uses { clock.read }
{
    value + 1
}

@id("app.main")
fn main() -> i64
    uses { clock.read }
{
    let mut acc = digit_sum(98765);
    acc = acc + classify(-2);
    if acc > 0 { tick(acc) } else { 0 - acc }
}
```

- As a value, `if` needs `else`; `else if` chains work. As a statement,
  `if c { x += 1; }` needs neither `else` nor a value.
- `for i in 0..n { total += i; }` counts in `i64`; write
  `0usize..vec_len<T>(v)` for `usize`. Bounds are evaluated once; `a..=b`
  includes `b`. `+=`, `-=`, `*=`, `/=`, `%=` assign
  ([Range For](RANGE-FOR-V1.md)). `for line in string_lines(text) { … }` reads
  a call or a list literal whose type the file declares.
- `for ch in text { … }` visits each `char` of a `string` or `borrow str` name
  without consuming it. Read `string_len(text)` before the loop, not in it
  ([Text For](TEXT-FOR-V1.md)).
- `loop { … break; }`, `if let Some(v) = o { … } else { … }`, patterns `0..=9` (own arm, no `|`)
  and literals `0xff`, `1_000` work. `if let` mixes with `else if` and admits
  exits; for `while let` write `loop { if let Some(v) = o { … } else { break; } }`.
  `let Some(n) = arg_i64(0) else { return 2; };` goes on with `n`, also with `Ok`
  ([Pattern Sugar](PATTERN-SUGAR-V1.md)). `const LIMIT: i64 = 10;` is a module
  constant without calls ([Declaration Sugar](DECLARATION-SUGAR-V1.md)). `match name
  { "a" | "b" => 1, _ => 0, }` matches text, `apply(|x| x * 3, 5)` takes its
  types from `apply`, and a method may take a bare `self`
  ([Call Sugar](CALL-SUGAR-V1.md)).
- Bindings are immutable unless `let mut`. Assignment is a statement
  (`x += 1;`, `point.x = 5;`). Scalar and `string` parameters and an `own` `Vec`,
  `Map` or `Set` take it too: `v.push(x);`.
- `requires`/`ensures` lines sit between signature and body; `result` names
  the return value. They are checked at run time. `ensures` cannot read an
  `own` parameter that the body returns (`SPX-O101`).

`@id("add.commutes") law commutes(a: i64, b: i64) requires a > 0 { add(a, b) == add(b, a) }`
states a fact over calls; `semaprax test` and `properties` sample it
([File Laws](FILE-LAWS-V1.md)).

Effects: the module lists `permit { … }`, and every function that performs
or calls into an effect declares `uses { … }`. In a single file a function
without a `uses` gains the permitted effects it needs.

- A statement `match` may have arms without a value:
  `match o { Some(n) => { total += n; }, None => bad += 1, }`; `()` and `{}`
  do nothing; a block arm needs no `,` ([Pattern Sugar](PATTERN-SUGAR-V1.md)).

Replacing a `let mut` string releases the old owner after the RHS succeeds;
active views prevent it ([replacement](STRING-REPLACEMENT-V1.md)).

A by-value `match` on a scalar or Copy variant may yield a flat Copy record
(1-8 scalar fields) or a Copy variant, and arms that each end in `Ok`,
`Err`, `Some` or `None` may build a declared `Result<i64, string>`, or that
each build one tuple or record of scalars and `string`; for other aggregates (`SPX-T258`) extract scalars, then construct with `if`. Arms and `if` branches may
yield `string`; only the selected one is built.

Generic templates reject lexical exits (`SPX-T226`): move `break`, `continue`
and early `return` into a monomorphic function.

A `while` condition is a `bool`, checked before every iteration. Loop bodies
admit a bounded profile of operations, calls and aggregates: see
`help language detail:loops`. Moving an outer owner there is `SPX-T252`.

## Records, variants, classes

```semaprax
module app.data;

@id("data.point")
record Point {
    @id("data.point.x")
    x: i64,
    @id("data.point.y")
    y: i64,
}

@id("data.shape")
variant Shape {
    @id("data.shape.dot")
    Dot,
    @id("data.shape.box")
    Box {
        @id("data.shape.box.width")
        width: i64,
        @id("data.shape.box.height")
        height: i64,
    },
}

@id("data.counter")
class Counter {
    @id("data.counter.value")
    value: i64,

    @id("data.counter.bumped")
    fn bumped(self: Counter, amount: i64) -> Counter
{
        Counter { value: self.value + amount }
    }
}

@id("data.area")
fn area(shape: Shape) -> i64
{
    match shape { Shape::Dot {} => 0, Shape::Box { width: w, height: h } => w * h, }
}

@id("data.first_positive")
fn first_positive(left: i64, right: i64) -> Option<i64>
{
    if left > 0 { Option<i64>::Some { value: left } } else { if right > 0 { Option<i64>::Some { value: right } } else { Option<i64>::None {} } }
}

@id("data.checked_div")
fn checked_div(left: i64, right: i64) -> Result<i64, i64>
{
    if right == 0 { Result<i64, i64>::Err { error: 1 } } else { Result<i64, i64>::Ok { value: left / right } }
}

@id("app.main")
fn main() -> i64
{
    let mut origin = Point { x: 1, y: 2 };
    origin.x = origin.x + 1;
    let moved = origin with { y: 10 };
    let shape = Shape::Box { width: moved.x, height: moved.y };
    let counter = Counter { value: 1 };
    let picked = match first_positive(0, 4) { Option::Some { value: v } => v, Option::None {} => 0, };
    let divided = match checked_div(8, 2) { Result::Ok { value: v } => v, Result::Err { error: code } => code, };
    area(shape) + counter.bumped(1).value + picked + divided
}
```

- Give every field and case its own `@id`; the last may omit its `,`. A case
  without payload is declared `Name,` and written `Type::Name {}`
  or `Type::Name`.
- Where the function result or `let x: T` declares the type, write `Some(v)`,
  `None`, `Ok(v)` or `Err(e)`; elsewhere `Option<i64>::Some { value: v }`.
  Patterns take `Some(v) =>` and `None =>`
  ([Prelude Shorthand](PRELUDE-SHORTHAND-V1.md)). Generic calls spell type
  arguments: `identity<i64>(4)`.
- `match` consumes `Option<string>` and `Result<i64, string>`. Use `match borrow`
  to read a named value. For `?` and `SPX-T218`, see `help language detail:outcomes`.
- Generic functions take every scalar for `T`, and `string` and plain records
  when they only pass values on.
- `record … with { field: value }` is immutable update.
- Owned String/Bytes records, record loops and record Vecs have exact
  admitting profiles, some pending: `help language detail:records`, `author:copy-record-vec`, `author:owned-data`.

- Import every type you name with `use type`, also nested types, factory
  results, patterns and constructors: `help language detail:imports`.

- Classes hold fields and `fn name(self: Class, …)` methods, called as
  `value.method(args)`. `class Dog : Animal` inherits; `super.method()`
  dispatches to the parent. A class of Copy scalars
  is replaced whole like a Copy record: `c = c.bumped(1);`. `Option` and
  `Result` carry a record or class of scalars and texts; one with a text is
  matched before a loop, and its arms yield `i64`, `bool` or nothing.

```semaprax
module app.rules;

@id("rules.status")
variant Status {
    @id("rules.status.todo")
    Todo,
    @id("rules.status.doing")
    Doing,
    @id("rules.status.done")
    Done,
}

@id("rules.seats")
record Seats {
    @id("rules.seats.limit")
    limit: i64,
    @id("rules.seats.used")
    used: i64,
}
    requires limit >= 1
    requires used <= limit

@id("rules.open")
fn open(status: Status) -> bool
{
    match status { Status::Todo {} | Status::Doing {} => true, Status::Done {} => false, }
}

@id("app.main")
fn main() -> i64
{
    let mut seats = Seats { limit: 3, used: 1 };
    seats.used = 2;
    let status = Status::Doing {};
    if (open(status) && status != Status::Done {}) { seats.used } else { 0 }
}
```

- `==` and `!=` compare payload-free variants, `Option<i64>` and Copy types
  declared `record P : Eq {` or `variant V : Eq {`; otherwise `SPX-T207`, so `match`. In a body `a == b`
  also compares two lists of scalars or `string`. Parenthesize a
  condition or contract ending in `Type::Case {}`.
- `requires` after a record declares effect-free `bool` field invariants,
  re-checked by literals, `with` and assignments (`SPX-C101`/`C102`). Generic
  records refuse them. For the single-file exception on flat records with
  string fields, see [record invariants](RECORD-INVARIANTS-V1.md#record-invariants).

## Ownership and resources

`SPX-H006` loan-work refusal names the function: split into helpers, not files
or higher limits. For loop named-slice refusals, bind the view before the
helper call and pass its name; keep its owner alive through last use.
A named view keeps its string borrowed until its block ends: before
`s = s + "x"`, read it as `let n = { let view = string_as_str(s); f(view) };`.

```semaprax
module app.resources;

@id("resources.token")
resource Token {
    @id("resources.token.drop")
    drop trivial;
}

@id("resources.inspect")
fn inspect(token: borrow Token) -> i64
{
    1
}

@id("resources.consume")
fn consume(token: own Token) -> i64
    ensures result == 1
{
    inspect(token)
}

@id("app.main")
fn main() -> i64
{
    0
}
```

- An `own T` parameter consumes its argument, so using it again is `SPX-O101`.
  A `borrow T` parameter reads it. Resources declare `drop trivial;` or
  `drop import "host.symbol";`.
- `check` and plain `run` accept resource declarations; native lowering
  (`build`, `run --native`) rejects them with `SPX-B104`, Wasm with `SPX-W111`.

### Byte buffers and borrowed traversal

- `bytes_zeroed_bounded(requested, 131072usize)` allocates `requested` bytes.
  Operand two is a literal <=131072 (`SPX-T271`), charged in full. A larger
  request fails before allocation: `semaprax.byte-buffer.v1` code 2
  (`capacity_exceeded`). Bind before filling; allocate outside bounded loops.
  A host without memory: `semaprax.allocation.v1` code 1.
- Buffer chains: `bytes_zeroed` requires a literal `usize` capacity;
  `bytes_set` takes the prior link, `usize` index, and byte. A bound chain
  freezes for borrowed reads. Re-opening a named binding is `SPX-T271`; a
  literal index >= capacity is `SPX-T272`; a computed one fails before writing
  with `semaprax.byte-buffer.v1` code 1
  ([rule](OWNED-BOUNDED-BYTE-BUFFER-V1.md)).
- `buffer = bytes_set(buffer, index, value)` is same-owner replacement, the
  only `bytes_set` in a bounded `while`. There `bytes_zeroed`, `bytes_copy` and
  `vec_clone_at` on Bytes-bearing records are `SPX-T267`; borrowed views cannot
  cross replacement (`SPX-T265`).

`for byte in view { body }` visits an immutable named `Slice<u8>` (from
`str_as_bytes`, `bytes_as_slice`, `array_as_slice` or `byte_range`), each `byte`
a `u8`; the owner stays frozen, also through subrange aliases. `continue`
advances; `break` and `return` leave. Nested byte loops may use views named
before the outermost one. Computed or mutable views, views declared inside,
item mutation/shadowing and mixed source-for nesting are refused. Executable
qualification is pending
([Byte Slice For v2](BORROWED-BYTE-SLICE-FOR-TRAVERSAL-V2.md)).

### Consuming scalar iterators

`vec_into_iter<T>(values)` moves a scalar vector into a non-Copy `Iter<T>`.
`iter_next<T>(iterator)` consumes it and returns `IterStep<T>`: `match own` on
`IterStep::Done {}` and `IterStep::Yield { item, rest }`, where `rest` owns the
remaining iterator; reuse is an ownership error. Private helpers may consume and
return iterators and steps, with one scoped generic `T` and scalar callbacks
([Generic Iterator Helpers v1](GENERIC-ITERATORS-V1.md)). Explicit
`IterStep<T>::Done {}` works without a vector. Owned items, lazy adapters and
public iterator signatures are separate work. For `for own`, see
[Owning Iterator Loops v1](OWNING-ITERATOR-LOOPS-V1.md),
[Owning Iterators v1](OWNING-ITERATORS-V1.md) and [closures](CLOSURES-V2.md).

## Session protocols

```semaprax
module app.checkout;

@id("checkout.session")
session protocol "checkout-v1" {
    states { Idle, Open, Committed, Failed }
    initial Idle;
    terminal Committed cleanup {}
    terminal Failed cleanup {}
    on Idle begin: send BeginRequest via "checkout.begin" -> Open;
    on Idle abort: fail Unit -> Failed;
    on Open commit: send CommitRequest via "checkout.commit" -> choice { committed: Committed, refused: Failed };
    on Open lost: fail Unit -> Failed;
}

@id("checkout.begin")
fn begin() -> i64
{
    1
}

@id("checkout.commit")
fn commit() -> i64
{
    2
}

@id("app.main")
fn main() -> i64
{
    0
}
```

- A `session protocol` is a state machine: `states`, `initial`, `terminal S
  cleanup { op, ... }` entries, and `on <state> <label>: <kind> <Payload>
  [requires capability cap.name] [consumes resource] [via "<function-id>"]
  -> <state> | choice { label: state, ... };` with `kind` one of `send`,
  `receive`, `call`, `return`, `cancel`, `timeout`, `fail`.
- It is checked and erased, granting no authority (`"authority":"none"`).
  `SPX-K1xx` verifies the graph (unknown state, duplicate label, one-branch or
  duplicate-labeled choice, outgoing transition on a terminal, non-terminal
  dead end or without `cancel`/`timeout`/`fail` escape, terminal without
  cleanup) and bounded reachability.
- `via` binds a transition to a monomorphic function of the same module by
  `@id` (`SPX-K104`). With `via`, a `requires capability` name must be in that
  function's `uses` (`SPX-K105`); without it the projection says
  `"capability_binding":"unattributed"`.
- Projections: source graph `semaprax.graph.v48`, Workspace/Package graphs
  `.v2`, `context --filters session_protocol`, Architecture Claims
  (`protocol_realizers_bound`), Assurance Manifest v1, `semaprax doc`, `query
  --kind session_protocol`
  ([Session protocol types v1](SESSION-PROTOCOL-TYPES-V1.md)).

## Static borrowed UTF-8 literals

`str"..."` is an immutable `borrow str`; ordinary `"..."` owns a String (borrow
it with `string_as_str(owner)`). Neither converts to the other. Aliases and
borrowed-text calls follow existing loans.

```semaprax
module app.static_text;

@id("app.measure")
fn measure(text: borrow str) -> i64
{
    str_len_bytes(text)
}

@id("app.main")
fn main() -> i64
{
    let key = str"é\u{0}";
    measure(key)
}
```

Empty, NUL, Unicode and escapes keep their bytes; no interpolation, mutable
alias, aggregate storage, borrowed return or view escape. A literal holds at
most 65536 decoded bytes (`SPX-T314`), as do the combined static/owned literals
and format templates of selected HIR (`SPX-H006`). Public scalar/text/data
adapters, String arenas and selected-final-UTF8 certificates refuse the static
root; template/Project execution qualification is pending. See `help language
author:static-utf8` and the
[contract](STATIC-BORROWED-UTF8-LITERALS-V1.md).

## Strings and bytes

`string_from_f64(x)`, `x.to_string()` and `{}` print the shortest text that reads
back, as Python's `repr` (`7.5`, `1e+20`); `{:.6}` prints `7.500000`. NaN is `NaN`.
`string_to_upper(text)` and `string_to_lower(text)` change
ASCII letters only ([case and float text](STRING-PLUS-V1.md#case-and-float-text)).

`str_byte_at(text,index)` returns `Option<u8>`; match `Some`, then `i64_from_u8`.
`std.bytes.get_or`: `useful-data.v1` (`help library std.bytes.get_or`).

`f"id={n}"` and `string_format("id={}", n)` fill literal templates:
`help language author:literal-format`, pending gates there.

`text: string` transfers ownership; `text: own string` is `SPX-O002`. Pass
`string_as_str(text)` to `text: borrow str` before consuming `text`. Reads
(`string_len(text)`, `text < n`) may stand beside a live view; moves and
changes may not.

```semaprax
module app.bytes;

permit { process.stdout.write }

@id("bytes.count_a")
fn count_a(text: borrow str) -> usize
{
    let view = str_as_bytes(text);
    let length = byte_len(view);
    let mut index = 0usize;
    let mut hits = 0usize;
    while index < length {
        hits = match byte_get(view, index) { Option::Some { value: byte } => if byte == 97u8 { hits + 1usize } else { hits }, Option::None {} => hits, };
        index = index + 1usize;
        index < length
    }
    hits
}

@id("app.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let greeting = string_concat("banana", "!");
    let borrowed = string_as_str(greeting);
    let hits = count_a(borrowed);
    let written = stdout_write(str_as_bytes(borrowed));
    if hits == 3usize && written == 7usize && string_len(greeting) == 7 { 0 } else { 1 }
}
```

- [Tuples](TUPLES-V1.md) of 2 to 4 scalars or strings: `(1, 2)`,
  `let (a, b) = pair();`, `t.0`, `(a, b) = (b, a);`.
- `a + b` and `text += more` join and consume strings; a `str` is copied
  ([String Plus](STRING-PLUS-V1.md)). In a loop, copy an outer
  view once before it (`SPX-LINT011`).
- [Method Calls](METHOD-CALLS-V1.md) on a spelled `string`, `str` or `Vec<T>`:
  `s.contains(x)`, `s.starts_with(x)`, `s.is_empty()`, `v.len()`, `v.push(x);`.
  No `s.len()`: `string_len(s)` is bytes, `string_len_chars(s)` characters.
- `string_as_str` borrows a named binding for `borrow str` or
  `str_as_bytes`; literals and calls are `SPX-T266`.
- `string_take(name)` moves a live named String once its views end; computed
  or projected operands and contracts refuse
  ([transfer](OWNED-STRING-TRANSFER-V1.md), `help language author:string-take`,
  qualification pending).
- Byte functions take `borrow Slice<u8>`. Get one from `str_as_bytes(view)`,
  `array_as_slice(array_binding)`, or `bytes_as_slice(bytes_binding)`.
  A standalone [view helper](INLINE-BYTE-VIEWS-V1.md) can return a slice
  into a named input. Bind the result with `let part = view_prefix(input);`.
- `string_from_utf8(input: borrow Slice<u8>) -> string` (`core.string.from_utf8`)
  copies strict UTF-8 into a detached owner, keeping NUL/BOM/noncharacters.
  Malformed input: `semaprax.convert.v1` code 1.
- For buffer allocation, replacement and failure codes see `help language ownership`.

```semaprax
module app.buffer_loop;

@id("app.main")
fn main() -> i64
{
    let mut buffer = bytes_zeroed(3usize);
    let mut index = 0usize;
    let mut value = 65u8;
    while index < 3usize {
        buffer = bytes_set(buffer, index, value);
        index = index + 1usize;
        value = value + 1u8;
        0
    }
    let view = bytes_as_slice(buffer);
    if byte_len(view) == 3usize { 0 } else { 1 }
}
```

- `stdout_write(slice)` needs both `permit { process.stdout.write }` and
  `uses { process.stdout.write }` and returns the `usize` byte count.
- `println(text)` ([Println](PRINTLN-V1.md)) writes a line with the permit
  and effect of `stdout_write`; a file may omit both, `fmt` adds them.
  Repeats, also in loops, to 65,536 bytes a run. Output appears when the
  run ends; a failed run writes nothing. Web too.
- `run` interprets `main`; `--native` selects C11. `--json`,
  `--max-steps` and `--max-bytes` bound reports/execution. Exact
  A file with any effect is a command: `main` is its exit status. Arguments
  follow `--`; any failed run exits 1.
- Network and filesystem calls need exact capabilities and an injected
  provider: `help language detail:io`.
- Recursion stops at 256 frames with a capacity report, except a direct
  [self tail call](SELF-TAIL-CALLS-V1.md) in a scalar function without effects
  or `ensures`; otherwise use `while`.

### Scalar text operations

| Function | Behavior |
| --- | --- |
| `string_substring(s, start, end)` | Owned string from clipped half-open scalar bounds. Reversed gives empty. Also `s.substring(start, end)` |
| `string_char_at_or(s, i, fallback)` | Owned one-scalar string or full fallback when absent. Also `s.char_at_or(i, fallback)`. Inputs evaluate left to right |
| `string_strip_prefix(s, x)`, `string_strip_suffix(s, x)` | Borrow text and literal, return owned string after removing one matching prefix or suffix; miss or empty leaves text unchanged. Also `s.strip_prefix(x)`, `s.strip_suffix(x)` |

## Compiler-owned functions

| Function | Signature |
| --- | --- |
| `string_len`, `string_len_chars` | `(s: string) -> i64` bytes / scalars |
| `string_is_empty` | `(s: string) -> bool` |
| `string_concat` | `(a: string, b: string) -> string` consumes both |
| `string_format` | `(literal, fields...) -> string` with up to 32 fields |
| `string_starts_with`, `string_contains` | `(s: string, other: string) -> bool` |
| `string_from_char` | `(c: char) -> string` |
| `string_from_i64`, `string_from_usize` | `(value) -> string` canonical decimal |
| `string_slice` | `(s: string, start: i64, end: i64) -> string` UTF-8 byte boundaries |
| `string_find` | `(s: string, needle: string, from: i64) -> i64` first byte offset >= `from`, or `-1` |
| `string_split(s, sep)`, `string_lines(s)`, `string_words(s)` | `Vec<string>`; `s.split(x)`, `s.lines()`, `s.words()` at runs of whitespace |
| `string_scalar_at(s, i)`, `string_byte_offset(s, i)` | `i64` code point or UTF-8 byte offset at scalar ordinal `i`. Only the offset includes the end. Missing gives −1 |
| `string_find_scalar(s, c, i)` | `i64` ordinal of `char` c at or after scalar ordinal i, or −1. Also `s.find_scalar(c, i)` |
| `string_count(s, part)` | `i64`; `s.count(x)`, without overlap |
| `string_join(v, sep)`, `string_ends_with`, `string_repeat`, `string_replace`, `string_pad_left`/`_right`, `char_is_{digit,alpha,alnum,whitespace,upper,lower}(c)` | provided |
| `string_to_i64`, `string_to_f64` | `(s: string) -> Option<i64>` optional `-`, then digits only / `Option<f64>`, also of `1.5e-7` |
| `string_trim` | `(s: string) -> string` trims ASCII whitespace |
| `json_parse(text)` | `Result<Json, string>` |
| `string_byte_at` | `(s: string, index: i64) -> i64` byte `0..=255` |
| `file_read_text` | `(path: borrow str) -> string` whole UTF-8 file, at most 1 MiB; needs `fs.read` |
| `string_compare` | `(a: string, b: string) -> i64` `-1`/`0`/`1` in bytewise order |
| `map_*`, `set_*` | Owned `Map<K,V>` / `Set<K>`; see String-keyed maps |
| `string_as_str` | `(binding: string) -> borrow str` |
| `str_len_bytes`, `str_is_empty` | `(s: borrow str) -> i64` / `bool` |
| `str_starts_with`, `str_contains` | `(s: borrow str, other: borrow str) -> bool` |
| `str_as_bytes` | `(s: borrow str) -> Slice<u8>` |
| `byte_len` | `(v: borrow Slice<u8>) -> usize` |
| `byte_get` | `(v: borrow Slice<u8>, i: usize) -> Option<u8>` |
| `str_byte_at` | `(s: borrow str, i: usize) -> Option<u8>` |
| `str_char_at` | `(s: borrow str, offset: usize) -> char` checked byte offset |
| `byte_range` | `(v: borrow Slice<u8>, start: usize, end: usize) -> Slice<u8>` |
| `bytes_copy` | `(v: borrow Slice<u8>) -> Bytes` |
| `bytes_zeroed` | `(count: usize) -> Bytes` literal capacity |
| `bytes_zeroed_bounded` | `(requested: usize, bound: usize) -> Bytes` exact dynamic length, literal bound |
| `bytes_set` | `(b: own Bytes, i: usize, v: u8) -> Bytes` write-once chain |
| `bytes_as_slice` | `(b: borrow Bytes) -> Slice<u8>` |
| `array_as_slice` | `(a: borrow [u8; N]) -> Slice<u8>` |
| `stdout_write`, `stderr_write` | `(v: borrow Slice<u8>) -> usize` |
| `args_len` | `() -> usize` |
| `clock_read` | `() -> i64` ms since 1970, one value per run; needs `clock.read` |
| `arg_utf8` | `(i: usize) -> borrow str` |
| `stdin_read` | `() -> own Bytes` |
| `file_read` | `(path: borrow Slice<u8>, length: usize, max: usize) -> own Bytes` |
| `file_write_new`, `file_write_atomic` | `(path: borrow Slice<u8>, length: usize, data: borrow Slice<u8>, data_length: usize) -> usize` |
| `file_stat`, `file_create_dir`, `file_remove` | `(path: borrow Slice<u8>, length: usize) -> usize` |
| `file_list` | `(path: borrow Slice<u8>, length: usize, max: usize) -> own Bytes` |
| `box_new<T>` | `(value: T) -> Box<T>` for an explicit admitted Copy scalar |
| `box_get<T>` | `(value: borrow Box<T>) -> T` Copy read |
| `box_into_inner<T>` | `(value: own Box<T>) -> T` consumes |

`string_format("id={}", 3)` consumes String without JSON escaping.
Exact grammar/gates: `help language author:literal-format`.

See `help language detail:numeric` for integer and float functions,
`help language detail:value-examples` for formatting and JSON, and
`help language detail:boxes` for Box constraints.

Conditions admit String owners, temporaries and checked
[borrowed predicates](BORROWED-STRING-PREDICATE-CONDITIONS-V1.md); a loop
appends with `out += piece;`, and consuming the enclosing owner is `SPX-T252`.

## Command-line programs

`eprintln` is `println` on stderr; `print`/`eprint` add no newline.

A single file is a command when it has an effect: `semaprax run lines.spx -- data.txt
< input.txt`, `--native` for C11. `println` and `eprintln` need no lines; every
other effect is written once, as `permit { … }` below `module`; a function
needs no `uses { … }`, and `fmt` leaves out the one it can derive:

| Effect | Gives |
| --- | --- |
| `process.args.read` | `args_len()`, a `usize`; `arg_utf8(i)`, a `str`; `arg_i64(i)`, an `Option<i64>` |
| `process.stdin.read` | `stdin_text()`, all of standard input as `string`; `stdin_read()`, as `Bytes` |
| `fs.read` | `file_read_text(path)`, a UTF-8 file as `string`; `file_status(path)`, 0 when it can be read; `file_read_text_or(path, fallback)` |
| `clock.read` | `clock_read()`, milliseconds since 1970 |

```semaprax
module app.lines;

permit { fs.read, process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }

@id("app.lines.text")
fn text() -> string
    uses { fs.read, process.args.read, process.stdin.read }
{
    if args_len() == 1usize { { let _if1 = arg_utf8(0usize); file_read_text(_if1) } } else { stdin_text() }
}

@id("app.lines.main")
fn main() -> i64
    uses { fs.read, process.args.read, process.stderr.write, process.stdin.read, process.stdout.write }
{
    if args_len() > 1usize { { let _if2 = "usage: lines [file]\n"; let _if3 = string_as_str(_if2); stderr_append(str_as_bytes(_if3)) }; 2 } else { let lines: Vec<string> = { let _if15 = text(); string_lines(string_as_str(_if15)) }; let mut sum = 0; let mut bad = 0; for line in lines { match string_to_i64(string_trim(string_from_str(line))) { Option::Some { value: n } => { sum = sum + n; 0 }, Option::None {} => { bad = bad + 1; 0 }, }; 0 } { let _if8 = string_concat(string_format("lines: {} sum: {}", vec_len<string>(lines), sum), "\n"); let _if9 = string_as_str(_if8); stdout_append(str_as_bytes(_if9)) }; if bad > 0 { { let _if11 = string_concat(string_format("{} lines are not numbers", bad), "\n"); let _if12 = string_as_str(_if11); stderr_append(str_as_bytes(_if12)) }; 1 } else { 0 } }
}

@id("app.lines.string_lines")
fn string_lines(text: borrow str) -> Vec<string>
{
    let whole = string_from_str(text);
    let length = string_len(whole);
    let mut lines = vec_with_capacity<string>(8usize);
    let mut room = 8;
    let mut made = 0;
    let mut start = 0;
    while start < length {
        let found = string_find(whole, "\n", start);
        let end = if found < 0 { length } else { found };
        let stop = if end > start && string_byte_at(whole, end - 1) == 13 { end - 1 } else { end };
        if made == room { lines = vec_reserve_owned<string>(lines, usize_from_i64(room)); room = room + room; }
        lines = vec_push<string>(lines, string_slice(whole, start, stop));
        made = made + 1;
        start = end + 1;
        0
    }
    lines
}

@id("app.lines.stdin_text")
fn stdin_text() -> string
    uses { process.stdin.read }
{
    let input = stdin_read();
    string_from_utf8(bytes_as_slice(input))
}
```

`nums.txt` lines `4`, ` 5 `, `x`, `10`: `lines: 4 sum: 19`, `1 lines are not
numbers` on stderr, exit 1; two arguments: usage, exit 2.

- The value of `main` is the exit status, `0..=255` (`SPX-F116` outside it); by
  habit 2 is a usage error. `return 2;` leaves early.
- Limits of one run: stdin and arguments 16 MiB together (exit 2); stdout and
  stderr 16 MiB together, also on the web; a file 1 MiB, its path relative and below
  the current directory. A failed run keeps what it printed, names the
  reason on stderr and exits 1; a missing file is such a failure unless
  `file_status(path)` was asked first (2: no such file).
- `SPX-T269`: a loop condition cannot write.
  [Text Toolkit](TEXT-TOOLKIT-V1.md),
  [Transcript rules](BOUNDED-STDOUT-TRANSCRIPT-V1.md).

For declared inputs and comparisons see `help language detail:test-inputs`.
For web inputs and lint rules see `help language detail:command-checks`.

Build: `semaprax build lines.spx --target native -o <fresh-path>`, no
`--profile`; `SPX-I307` wants a fresh output. Projects: `semaprax new <dir>
--template source-command-file-text` (`source-command.v1`, native by default;
[V26](PROJECT-MANIFEST-V26.md), [V28](PROJECT-MANIFEST-V28.md),
[Tests](PROJECT-NATIVE-TEST-V1.md)); stdin in chunks: `--template
stdin-stream-data` ([Stream](BOUNDED-STDIN-STREAM-V1.md)); ASCII patterns:
`semaprax help library std.pattern`.

For arguments see `help language scalars`, for grants `help language projects`
and for native packages and patterns `help language detail:commands`.

Pure single-file `run`: `semaprax.interpret.v1`, then internal Strings for owned
`string` parameters/results (`SPX-F102`). Both refuse: ordinary diagnostic.
Retry JSON `schema`: `semaprax.interpret.internal-strings.v1`. Permit-selected
command/stdout skip fallback. [Strings](INTERPRETER-INTERNAL-STRINGS-V1.md).

## String-keyed maps

A local variant with at most seven Copy scalar fields across all cases also works as a map value.
Write `let mut shapes: Map<string, Shape> = {};`, `shapes["a"] = Shape::Circle
{ r: 1.0 };` and `match shapes["a"] { … }`. The [map syntax](MAP-SYNTAX-V1.md)
expands to a map of positions and two vectors. A variant cannot be a key.

`Map<string, Map<string, i64>>` counts by two keys: `m[k] = {};` adds a group,
then `m[k][w] = m[k].get_or(w, 0) + 1;`. Visit it with `for k in m.keys()` and
`for (w, n) in m[k]`. A group is no value of its own
([limits](MAP-SYNTAX-V1.md#nested-maps)).

`Map<string, i64>` counts or sums by text key. Create it with `let mut counts
= map_new<string, i64>(capacity);`. Then `counts[key] = value;` inserts or
replaces, `counts = map_add(counts, key, delta);` inserts or adds, and
`counts[key]` reads. A missing key stops the program; use
`map_get_or(counts, key, 0)` where it is expected. `for (key, value) in counts
{ … }` and `for key in counts { … }` visit copies in ascending key order; the
body cannot assign `counts` (`SPX-T284`). There is no `counts[key] += n`
([Map Syntax](MAP-SYNTAX-V1.md)).

| Function | Signature |
| --- | --- |
| `map_new` | `(capacity: usize) -> Map<string, i64>` at most 1,048,576 entries |
| `map_add`, `map_set` | `(m: own Map<string, i64>, key: string, n: i64) -> Map<string, i64>` add to / replace |
| `map_get_or` | `(m: Map<string, i64>, key: string, default: i64) -> i64` |
| `map_has` | `(m: Map<string, i64>, key: string) -> bool` |
| `map_len` | `(m: Map<string, i64>) -> usize` |
| `map_key_at`, `map_value_at` | `(m: Map<string, i64>, i: usize) -> string` / `i64` in key order |

```semaprax
module app.tally;

@id("app.main")
fn main() -> i64
{
    let text = "b a c a";
    let size = string_len(text);
    let mut counts = map_new(16usize);
    let mut start = 0;
    while start < size {
        let found = string_find(text, " ", start);
        let end = if found < 0 { size } else { found };
        counts = map_add(counts, string_slice(text, start, end), 1);
        start = end + 1;
        0
    }
    let mut best = 0usize;
    let mut index = 0usize;
    while index < map_len(counts) {
        best = if map_value_at(counts, index) > map_value_at(counts, best) { index } else { best };
        index = index + 1usize;
        0
    }
    let top = map_key_at(counts, best);
    if string_compare(top, "a") == 0 && map_len(counts) == 3usize { map_get_or(counts, "a", 0) } else { -1 }
}
```

- Maps and sets move through explicit `own` parameters, results and bounded
  monomorphic record fields; `borrow` parameters permit reads. Collections
  are never Copy. Invariant-bearing or generic records stay outside this profile.
- `Map<K,V>` keys are `string`, `i64`, `bool`; values are String or any Copy
  scalar. `map_new<i64,string>(8usize)` spells them, or the declaration does:
  `let mut m: Map<i64,string> = map_new(8usize);`. Other calls take them from a
  parameter or local declared as a map: `m = map_set(m,1,"one");`,
  `m = map_remove(m,1);`, `map_has(m,1)`. `fmt` prints the explicit calls.
  `map_add` needs `i64` values and checks overflow. A `char` key or value is its
  text in a map of `string`: `counts[c] = counts.get_or(c, 0) + 1;`.
- `Set<K>` uses `set_new<K>(capacity)`, `set_insert<K>(set,key)`,
  `set_remove<K>(set,key)`, `set_has<K>(set,key)`, `set_len<K>(set)`,
  `set_key_at<K>(set,index)`. Mutations consume and return the collection;
  reads borrow it. Missing removal and repeated set insertion succeed. On a
  set of a declared type, `s.add(key);`, `s.remove(key);`, `s.contains(key)`,
  `s.len()` and `s.is_empty()` are these calls.
- Key order is unsigned UTF-8 bytes, signed `i64`, or `false` before `true`.
  String keys/values are copied on insertion; String read results are fresh
  owners. Other typed maps/sets use `semaprax.map.v2` with the same codes.
  See [String Collections v2](STRING-COLLECTIONS-V2.md).
- Keys are borrowed; the map copies a key when it inserts it. `while index <
  map_len(counts)` is a valid loop condition.
- A new key beyond the capacity, an index at or past `map_len`, a capacity
  above 1,048,576 (65,536 for a set or another map), and an overflowing
  `map_add` fail with `semaprax.map.v1` or `.v2` codes 1-4.
- Rank entries by repeated scans; the first of equal values has the smallest
  key. String `<`, `<=`, `>`, `>=` compare unsigned UTF-8 bytes.
  [String Collections v1](STRING-COLLECTIONS-V1.md) owns the rules.

## Lists and iterators

`grid[r][c]` reads a cell of a declared `Vec<Vec<T>>`.

`[19, 23]`, `v[i]` and `v[i] = 5;` work where the source declares the element
type (`let v: Vec<f64> = [1.5];`); an index is a `usize` or an `i64`, which fails
below zero, and `[1u8]` stays a
byte array ([List Syntax](LIST-SYNTAX-V1.md)). `fmt` prints `vec_of<T>`,
`vec_get<T>` and `vec_set<T>`. `vec_of<T>()` is empty; items run once left to
right with exact capacity. `vec_of` is reserved (`SPX-P220`); generated owner
capture/forgery is `SPX-T318` (`help language author:vec-constructor`,
qualification pending).

```semaprax
module app.vec;

@id("app.main")
fn main() -> i64
{
    let values = vec_of<i64>(10, 32);
    let mut total = 0;
    for item in values {
        total = total + item;
        0
    }
    if vec_len<i64>(values) == 2usize { total + vec_get<i64>(values, 0usize) - 10 } else { -1 }
}
```

A list of Copy scalars is a `Vec<T>`, and every `vec_*` call spells `T`.
For `vec_len<T>(make())`, the parser [names the returned vector](DECLARATION-SUGAR-V1.md)
for the duration of the call. Bind a conditional result to a local before
borrowing it (`SPX-O118`). `v.push(x);` on a
`let mut v` makes room, up to 16777216 scalars or 1048576 texts; `vec_push<T>`,
`vec_set<T>` and `vec_clear<T>` return the next vector, and `vec_push<T>` beyond capacity fails
(`vec_reserve_exact<T>(v, n)` grows). Move the finished vector into an
immutable binding before traversing it.

A stack: `v.push(x);`, `let x = v.pop();` or `v.pop();`, `v.last()` and
`v.first()`, also of cases, trees and `Option<S>`: `while let Some(t) =
stack.pop() { match t { … } }`.
`v.pop()` is the element wherever a value stands and fails on an empty vector;
`while let Some(x) = v.pop() { … }` ends there ([Vec Pop](VEC-POP-V1.md)).

`vec_sort<T>(values)` consumes and returns a Copy-scalar vector in ascending
order, floats by IEEE total order; owned payloads such as Bytes are rejected
([Copy Scalar Sort v1](COPY-SCALAR-SORT-V1.md)).

`for name in names { … }` reads each element of a `Vec<string>` as a `str` view
([Range For](RANGE-FOR-V1.md)). `names` is a parameter or local with a spelled
type; annotate the result of an imported function:
`let names: Vec<string> = split(line, comma);`. `vec_str_at(names, i)` reads one
element, takes no type argument, and replaces `vec_get`.
`string_from_str(vec_str_at(names, i))` makes an owned copy.

A table is a `Vec<Vec<T>>` for a Copy scalar `T`. Each call spells the row type:
`vec_cell<Vec<i64>>(grid, r, c)` reads a cell, `vec_row_len<Vec<i64>>(grid, r)`
gives a row's length, and `grid = vec_replace<Vec<i64>>(grid, r, row)` replaces
a row. `vec_clone_at<Vec<i64>>(grid, r)` copies a row out to change it. See
[Nested Vec v1](NESTED-VEC-V1.md).

`for item in values { body }` borrows a named `Vec<T>` binding of the eight Copy
scalars, snapshots the length and freezes `values` (a `let mut` vector qualifies
while the body neither assigns nor moves it, else `SPX-T284`); the body result is
discarded and the item immutable. Loops over vectors nest in each other, in
`while` and in range loops. Computed iterables, owned elements and
consuming traversal are outside this form
([Vec For Traversal v1](OWNED-BOUNDED-VEC-FOR-TRAVERSAL-V1.md)).
`break`/`continue` use the
[lexical profile](LEXICAL-STRUCTURED-EXITS-V1.md); `continue` advances once.

For traversal of a borrowed byte slice, see `help language ownership`.

`for item in items { sum += item.price; }` reads a `Vec` of records in place;
`item.name` of a `string` field is a `str` view. The record needs its own `@id`.

A `Vec` stores a variant whose cases carry only Copy scalars, at most 7 values
over all cases: `let shapes = [Shape::Circle { r: 1.0 }, Shape::Rect { w: 2.0,
h: 3.5 }];`, `shapes.push(x);`, `shapes[i] = x;`, `match shapes[i] { … }`,
`for s in shapes { … }`. It is not sorted or made unique. `Option` of a Copy
scalar is stored too: `let mut memo: Vec<Option<i64>> = [None; 50];`,
`memo[i] = Some(v);`, `match memo[i] { Some(v) => …, None => … }`. So is a
recursive variant of scalars and nodes of itself: `let mut trees: Vec<Tree> =
[];` for `variant Tree { Leaf { value: i64 }, Node { left: Tree, right: Tree } }`.
`[Dir::Up; n]` repeats a case.

`for borrow row at index in rows { body }` is that scoped row view, `at index`
optional (qualification pending): `help language detail:record-traversal` and
`help language author:record-traversal`.

For `vec_into_iter` and `IterStep`, see `help language ownership`.

## Habits from other languages: diagnostic examples

`vec_of` requires one explicit element type.

<!-- expect: SPX-P220 -->
```semaprax
module bad.constructor;

@id("bad.main")
fn main() -> i64
{
    let values = vec_of(1);
    0
}
```

<!-- expect: SPX-T312 -->
```semaprax
module bad.exit_guard;

@id("bad.main")
fn main() -> i64
{
    let mut index = 0;
    while index < 2 {
        index = index + 1;
        if index == 1 { continue; } else { 7 };
        0
    }
    index
}
```

An exit guard is a statement boundary. Write `else { 0 }` for its normal
arm; move useful work into the following statements. Binding the guard or
adding an operator still crosses a value boundary.

Each block below shows a common first attempt. Its marker names the expected
diagnostic; the following text gives the fix. Parser and source-verifier
diagnostics repeat that fix in `help`; other messages name the accepted form.
Read the diagnostic first, then return here if needed.

<!-- expect: SPX-P106 -->
```semaprax
module app.habit;

@id("app.main")
fn main() -> i64
{
    return;
}
```

A return needs a value: write `return 42;` or use the tail expression `42`.

<!-- expect: SPX-P203 -->
```semaprax
module app.habit;

@id("app.main")
fn main() -> i64
{
    let mut x = 0;
    if x == 0 { x = 1; }
}
```

Statement `if` may omit `else` and branch values. The enclosing function
still needs its result: add `x` after the `if` as the block's tail expression.

<!-- expect: SPX-T232 -->
```semaprax
module app.habit;

@id("app.main")
fn main() -> i64
{
    let a: i32 = 5;
    0
}
```

Integer literals are `i64` unless suffixed: `let a: i32 = 5i32;`.

<!-- expect: SPX-U101 -->
```semaprax
module app.habit;

@id("app.main")
fn main() -> i64
{
    let i = 0;
    i = i + 1;
    i
}
```

Declare mutable bindings with `let mut i = 0;`.

<!-- expect: SPX-T263 -->
```semaprax
module app.habit;

permit { process.stdout.write }

@id("app.main")
fn main() -> i64
    uses { process.stdout.write }
{
    let text = "hi";
    let written = stdout_write(str_as_bytes(text));
    0
}
```

`str_as_bytes` needs a borrowed `str`: use
`str_as_bytes(string_as_str(text))` and bind the `Slice<u8>` before a loop
carries it. Loop bodies also admit named views over one named String owner,
`let view = string_as_str(line); let bytes = str_as_bytes(view);`, kept alive
through the last use
([Owned String Loops v2](OWNED-STRING-LOOPS-V2.md#immutable-input-and-borrowed-views-590)).
`string_as_str(record.text)` and deeper String field paths, rooted in a live
named own/borrow record without invariants, also work, fused or not, without
clone or move; literal, temporary, call and constructor roots are refused
(qualification pending,
[Projected String Views v1](PROJECTED-STRING-VIEWS-V1.md)).

Two borrowed `str` views compare with `==`, `!=`, `<`, `<=`, `>`, `>=` by UTF-8
bytes, without cloning or normalizing. A literal, a named `string` or a field
`p.name` beside a `str` is lent (qualification pending,
[Borrowed Str Equality v1](BORROWED-STR-EQUALITY-V1.md)).

Convert bytes with `u8_from_i64` then `char_from_u8`, code points with
`char_from_i64`.

## Habits from other languages: diagnostic index

`check <file> --json` attaches a [checked `fix`](DIAGNOSTIC-EDITS-V1.md) where one
edit is certain; `fix <file> --apply <source-sha256>` applies them.

| You wrote|Code|Fix|
| ---|---|---|
| vec_of missing type/reserved name/oversized expansion|SPX-P220|Use vec_of<T>(items), one admitted type and existing bounds; vec_of is reserved|
| forged constructor/generated owner capture|SPX-T318|Reparse canonical vec_of source; use an explicit Vec chain to read intermediate owners|
| test reads without a declared input|SPX-P131|add the named `@given_…` below the test's `@id`, and its effect to `uses`|
| native cleanup refusal postcheck|SPX-B104|Check cleanup; String-condition scalar match “parent is not canonical”: backend bug|
| function ends with statement `if`|SPX-P203|add the result after it, e.g. x|
| return; without a value|SPX-P106|return 42; or the tail expression 42|
| local named result|`SPX-S109`, `SPX-T201`|With `ensures`: rename binding/uses to outcome (fmt does so otherwise)|
| owned/aggregate/borrowed statement result|SPX-T315|Bind explicitly; intermediate Copy scalar expr; admitted|
| tuple of unknown element types|SPX-P106|let t: (i64, i64) = (x, y); nested or 5+: declare a record|
| Option::Some { value: 1 } with undeclared type|SPX-T221|let x: Option<i64> = Some(1); or Option<i64>::Some { value: 1 }|
| index + 1 when index: usize|SPX-T208|Default i64; index + 1usize|
| unsuffixed i32|SPX-T232|Suffix: 5i32|
| 4i64|SPX-P003|Write 4 (default i64); suffixes: i32/u8/usize|
| i64 max+1 / parenthesized MIN negation|SPX-P003|Literal: -9223372036854775808/-2147483648i32; spaces trivia, parens separate; -MIN/MIN÷-1 overflow|
| "n=" + 5|SPX-T250|"n=" + string_from_i64(5)|
| literal/String as str arg|SPX-T205|Static str"text"; or bind String and pass string_as_str(s)|
| exit guard has nonzero/owning/view normal arm or is bound|SPX-T312|Bare statement guard; exact else { 0 }; move useful work after it|
| conversion type error|SPX-T205|i64_from_f64(3.0) or usize_from_i64(1)|
| effect in `uses` without module `permit`|SPX-E101|`permit { clock.read }` below the `module` line, listing every effect used|
| effectful call without `uses`|SPX-E102|`uses { clock.read }` between signature and `{`, in each caller up to main, plus module `permit`|
| dependency `std.text = "^9.9.9"` or unknown name|SPX-J121|Bundled std.* = "^0.1.0" (`help library` lists names; `add` does not check them); others need [dependency-sources]|
| excess conversion args|SPX-T204|One: f64_from_i64(1)|
| float Map key/Set element|SPX-T274|Keys string/i64/bool; values String/Copy|
| implicit helper ownership|SPX-O001|own/borrow; results move|
| String/collection record|SPX-T309|IDs; acyclic monomorphic; own/borrow; no invariants|
| record method|SPX-T203|get(point) or class; no record methods|
| shadowed binding|SPX-T209|Fresh name; `_` may repeat|
| assign immutable|SPX-U101|let mut|
| bool main|SPX-T104|i64; CLI 0 succeeds|
| reuse after own|SPX-O101|Callee borrow or fresh value|
| plain match on an owned Option/Result that is borrowed or imported|SPX-O111|write match own load(n) { Ok(v) => v, Err(e) => 0, }; match borrow r for a borrowed name; one arm per case, no _ or guard|
| struct/enum/static|SPX-P104|record/variant/const|
| missing arm comma|SPX-P106|Arm commas; last arm/field/case comma optional|
| ternary expression|SPX-P106|if c { a } else { b }|
| break / continue without semicolon|SPX-P106|Use break; or continue; in the nearest enclosing loop|
| x as i32, or x of undeclared type|SPX-P106|Suffix literals; let n: i64 = …; n as f64|
| Rust/JS closure outside a call|SPX-P201|fn(x: i64) -> i64 { x + 1 }|
| use std::io;|SPX-G170|Built-ins need no import; std.*: Project dependency + stable-ID import|
| resolved-core builder ledger refusal|`SPX-G171`|Preserve behavior/caps; record source, requested/remaining/floor and compiler stage. Reduce source or optimize its compiler owner. Ledger bytes are not RSS/peak; do not infer unknowns.|
| factory import lacks exact type|SPX-G172|Directly import exact/nested exposed type identities (help); inference grants no import authority|
| noncanonical Project source|SPX-G170|semaprax fmt <manifest>; blocked discovery: semaprax fmt --manifest <manifest>, then retry|
| blank line between module and use in a Project source|SPX-G170|Project sources must be canonical, single files need not be: semaprax fmt <project-dir>|
| interpreter: source-command.v1/v28 Project|SPX-F102|Interpreter lacks argv/files; semaprax build <manifest> --target native -o <fresh-path>; run in Project dir. Tests: semaprax test <project> --target native [Tests](PROJECT-NATIVE-TEST-V1.md)|
| explicit fused source account or selection refused|SPX-F130|Use the exact source-only fused-construction-v1 shape with main() -> i64 and explicit managed bytes 1..=1073741824; refusal has no ordinary fallback|
| output exists|SPX-I307|Fresh --output; no overwrite; remove only confirmed own artifacts|
| f()? in main; `?` while an owned string made earlier or passed in is live|SPX-T218|Result-only, main matches. With strings: apply `?` before creating the owned value, take borrow str parameters, or match each Result|
| match or if let arm yields an owned record or a Vec|SPX-T258|if let Some(n) = o { return Row { name: "a", n: n }; } then the other value as the tail; or let arms yield scalars and build the value with a plain if|
| loop body assigns the Vec its `for` reads; record row used whole|SPX-T284|Collect into a second Vec and use it after the loop; read a field of the row|
| native backend refuses a verified file|SPX-B103|A backend limit, not a source error: the message names the shape or the missing profile. Network and provider I/O need a Project profile: help language detail:io|
| --target web --export in a file with a string function|SPX-W115|Add --profile internal-strings-v1 and export only functions with i64/bool parameters and result; text is printed by main, built without --export|
| --profile internal-strings-v1 or text-toolkit-v1 --export of a function taking or returning string|SPX-W111|Export an `@id` function with at most 8 i64/bool parameters and an i64/bool result|
| list literal of undeclared type|SPX-T262|let v: Vec<f64> = [1.5]; or vec_of<f64>(1.5); bytes [1u8, 2u8]|
| fn f() { 1 }|`SPX-P106`, `SPX-P105`|fn f() -> i64 { 1 }; omit the type only without a value|
| a[0] on bytes or an undeclared list|SPX-P106|byte_get(array_as_slice(a), 0usize) (Option<u8>); let v: Vec<T> = … then v[0]|
| Some(1), None with undeclared type|`SPX-T203`, `SPX-T202`|let x: Option<i64> = Some(1); or Option<i64>::Some { value: 1 }|
| s.len() on string|SPX-T203|string_len(s) counts bytes, string_len_chars(s) characters; see Method Calls|
| str_as_bytes/nested string_as_str|`SPX-T263`, `SPX-T266`|Named String: str_as_bytes(string_as_str(text)); bind loop-carried slices beforehand|
| Bytes allocation capacity: loop/cycle, per-value or full-path bound|SPX-T267|Follow the diagnostic's named limit; reduce complete allocation/input-read demand or per-value capacity. Keep Bytes allocation/copy and allocating calls out of ordinary while/cycles; nonallocating updates may fill a live owner where equivalent. Drops do not refund cumulative limits. Separate finite scratch/fused routes need their own proof/profile and qualification; help grants no admission. [Bytes](OWNED-BOUNDED-BYTE-BUFFER-V1.md)|
| writes in a loop condition, or repeated in a file whose main does not print|SPX-T269|println may repeat when main prints, also in a loop or recursion; otherwise write once per path; stdout+stderr ≤65536 bytes; v28 direct appends ≤1 MiB|
| string_as_str("literal")|SPX-T266|let s = "literal"; string_as_str(s)|
| variant List, record Option or another built-in type name|SPX-S113|Rename it, e.g. MyList; a sequence is a Vec<T>, or a variant whose case names it again|
| tree, linked list or expression; record that holds itself|`SPX-T217`, `SPX-T215`|variant Tree { Leaf, Node { left: Tree, key: i64, right: Tree } }; other fields: string, Copy scalars or records of them; an arm gets a string field as str. [Recursive Variants](RECURSIVE-VARIANTS-V1.md)|
| println(a, b)|SPX-T203|println("{} {}", a, b); one value alone is println(a)|
| read_file, fs_read_utf8, getenv|SPX-T203|file_read_text(path); env_get_or("NAME", "fallback") with run --allow-env NAME|
| {:x}, {0}, {:?}, {:8.3} in string_format|SPX-T204|{}, {:.2}, {:>6}, {:<4}, {:05}: string_format("{:.2} {:>6} {:<4}{:05}", 19.987, 42, 7, 7)|
| largest<bool>(true, false) when body uses a > b|SPX-T208|largest<i64>(1, 2) works; bool has no > operator|
| fn first<T>(items: Vec<T>)|SPX-T224|Generic parameters are scalars by value: per type, items: borrow Vec<i64>|
| Map<K, V> with V an Option, a variant with owned payloads or a record of another module|SPX-T274|For optional scalars use missing keys. For owned payloads store case numbers and keep the data separately.|
| grid[r][c] on Vec<Vec<i64>>|SPX-T281|vec_cell<Vec<i64>>(grid, r, c); vec_row_len<Vec<i64>>(grid, r)|
| payload/generic ==|SPX-T207|Match, or opt a non-generic Copy record or variant into `: Eq`; only `Option<i64>` is admitted among generic variants|
| invalid/duplicate pattern binding|SPX-M104|Fresh unique local; result is reserved; record/variant payloads: field: fresh_alias; keep field names unchanged|
| payload in or-pattern|SPX-M105|Payload-free only; split payload arms|
| String/int/invalid Vec|`SPX-T001`/`SPX-T281`|String/scalars; explicit Copy Vec<T>; authenticated imports|
| bad [modules]|SPX-J100|2–16 sorted sources; one bounded nonentry test module: entry="app", sources=["a.spx","b.spx"], tests=["app.tests"] [Manifest](PACKAGE-MANIFEST-V1.md)|
| generic while call|SPX-T252|`f<i64>(x)` with a Copy-scalar signature, or vec_len<T> [While](WHILE-LOOPS-V1.md)|
| rejected while helper|SPX-T252|Borrow compiler Copy-scalar Vec<T>; return scalar/flat Copy variant/string/Vec<string>|
| outer owner changes in while|SPX-T252|Keep outer ownership|
| Bytes+usize renewal/input views|`SPX-T252`/`SPX-T265`|Pure nongeneric call; whole same-type owner return; whole named independent Slice/str borrows [renewal hook](IO-LINES-V1.md#cursor-transitions), executable gate pending|
| Vec capacity >16777216|SPX-T282|Reduce vec_with_capacity<T>; Vec cap [Vec](OWNED-BOUNDED-VEC-V1.md)|
| lookalike Vec wrapper|SPX-T283|Exact std.collections.vec.* ID only [Vec](OWNED-BOUNDED-VEC-V1.md)|
| function: >256 shared loans|SPX-H006|Fewer loans; fixed cap [Loans](SHARED-LOAN-PLAN-V1.md)|
| function: >4096 loan points|SPX-H006|Simplify; admitted helpers|
| function: >4096 CFG edges|SPX-H006|Simplify; admitted helpers|
| loan work >1000000|SPX-H006|Less work; fixed cap|

## Web applications

`semaprax webapp app.spx -o out [--title "Shop"]` generates a REST API,
storage, browser and server validation, dashboard, forms, details and
searchable, sortable, filterable paged lists. Omit `main` and `@id`.

```spx webapp
module shop;

variant Tier {
    Free,
    Pro,
}

record Customer {
    name: string,
    tier: Tier,
    seats: i64,
}
    requires string_len(name) >= 2 && string_len(name) <= 80
    requires seats >= 1

record Order {
    customer_id: i64,
    total: f64,
    paid: bool,
}

fn customer_large(tier: Tier, seats: i64) -> bool
{
    seats >= 100 || tier == Tier::Pro {}
}

fn order_status(paid: bool) -> string
{
    if paid { "paid" } else { "due" }
}
```

- Stored records get `/api/<snake_name>` and server-assigned `id`. Use
  `string`, `i64`, `f64`, `bool`, `char` or payload-free variants. Record
  `requires` clauses validate rows. `customer_id: i64` selects a Customer.
  Missing targets fail and deleting a referenced row returns 409.
- Outside reserved conventions, scalar `fn <entity>_<name>(…)` computes
  `<name>`. Match row fields by name and type. Use `time_entry` or `timeentry`.
- Use `let`, `if`/`else`, `match` (`A {} | B {}` joins payload-free cases),
  enum `==`, arithmetic, comparisons, `&&`, `||`, `!`, `string_len` (bytes),
  `string_len_chars`, `string_is_empty`, `string_contains`, `string_starts_with`,
  `string_concat`, `string_from_i64`, `string_from_char`, `str_*` over
  `string_as_str` and helpers. No `i64` to `f64` cast. Use a recursive helper. See `SPX-WA102` type, `SPX-WA103` expression, `SPX-WA105` uncalled function.

Use pure snake_case functions and direct literals. Paired view and summary records are display-only. Use plain text, never HTML.

- `fn task_view(title: string) -> TaskView` needs `title: string`.
  Optional `subtitle` and `badge` are strings and `highlight` is bool.
  Non-account forms preview valid, permitted drafts locally.
- `fn task_form() -> TaskForm` pairs each stored field with a unique string
  literal label in record order. No account forms.
- `fn task_summary(count_rows: i64, count_stage_open: i64, sum_points: i64) -> TaskSummary`
  needs `title: string` and `value: i64`, optionally `detail: string` and
  `highlight: bool`. Count readable rows, enum cases or true flags
  (`count_active`), or sum stored i64 fields. No account summaries.
- `fn task_action_complete(title: string, points: i64, stage: Stage) -> Task`
  may use `requires` or return a typed subset via `TaskChanges`.
  For non-account rows, POST `{}` to
  `/api/task/1/actions/complete` with session and CSRF. The server checks
  permissions and the resulting row.

- Unique `fn customer_key(email: string) -> string { email }` accepts any
  scalar key. Join fields with `string_concat`.
- `fn order_state_step(from: State, to: State) -> bool` guards workflow
  changes. Rows start in the first case.
- Computed rollups over referencing rows take `count_<child>` or
  `count_<child>_<bool field>` as i64, or `sum_<child>_<number field>`,
  e.g. `fn customer_spent(sum_order_total: f64) -> f64`.
- `<entity>_constraint_name(fields, other_<entity>_<field>) -> bool`
  (optional `_name`) checks distinct row pairs on incoming changes.
- `<entity>_migrate_<field>(old_<field>: type) -> type` takes no parameters
  for a default. Review then restart with `--migrate`. The server validates
  the whole state and saves prior bytes.
- `fn member_account(email: string, active: bool) -> bool { active }`
  selects Member accounts, login first, write-only `password`. Start with
  `--setup` only on trusted loopback. Access is unrestricted until a password
  exists. POST the first account with a password of at least 8 bytes,
  then sign in.
- `fn <entity>_can_read` / `_can_write(…) -> bool` take row fields,
  `me: i64`, `my_<account field>`. Defaults `can_read`, `can_write` or
  `can_write_<name>` cover entities matching their fields (e.g. `member_id: i64`).
  Most specific wins. Definite denial hides New. Unknowns allow the form.
  The server checks the proposed row.

Run in the background with `node out/server.mjs [--port N] [--data DIR]
[--setup] [--migrate]` until killed. Self-tests need no setup.
Run `semaprax fmt app.spx && semaprax webapp app.spx -o out --title "Shop" &&
node out/server.mjs --self-test-offline` for deterministic in-memory runtime
checks with no data directory, listener, or child. `--self-test [--data DIR]`
remains the real loopback-server check and full acceptance remains mandatory.

`semaprax webapp app.spx --api` lists GET/POST `/api/<entity>`,
GET/PUT/DELETE `/api/<entity>/<id>`, GET `/api/<entity>/<id>/history`,
`?format=csv`, GET `/api/audit`. With accounts POST `/api/session` with
`{"login":"alex","password":"example1"}` (or use the login field name).
DELETE `/api/session` to sign out.
Sign-in is rate limited. Before **every mutation**, GET `/api/session/csrf`,
retain its cookie and send its JSON `token` as `X-CSRF-Token` (refresh after sign-in).

## Projects

`semaprax.toml` beside `src/`; canonical tables or frozen one-line-per-key v1.

```toml
schema = "semaprax.manifest.v1"

[package]
name = "calculator"
version = "0.1.0"

[modules]
entry = "calculator.app"
sources = ["src/app.spx", "src/core.spx", "src/tests.spx"]
tests = ["calculator.tests"]

[exports]
web = ["calculator.add"]

[dependencies]
std.num = "^0.1.0"
```

Ordered tables, blank lines, one-line arrays, no comments.
SPX-J100: first mismatch. Frozen v1: six ordered lines.
Unknown/reserved: SPX-J120. `[package] profile`: boundary carriers.
Bundled std.*: 0.1.0; unknown packages/ranges: SPX-J121; separate resolution.
`[targets] matrix = ["wasm32"]`: native refuses, SPX-J122.
[Tables](PACKAGE-MANIFEST-V1.md); [frozen v1](PROJECT-MANIFEST-V1.md).

Immediately after `module`: `use function @id("calculator.add") from calculator.core as add;`. For several same-kind imports from one module, write `use function from calculator.core { "calculator.add" as add, "calculator.sub" as sub };`; `fmt` expands the group to ordinary imports.
Noncanonical source: SPX-G170; `semaprax fmt <dir>`.
`entry`: main module. V1: Copy scalars; profiles add carriers. SPX-G174:
Keep aggregates local unless the profile admits them.
But without a `profile`, `check`, `run [--native] [-- <arg>...]`, `test`,
native and web builds take effects, every type and generics between modules,
also of `std.*`; `permit` in the entry module covers all
([rules](PROJECT-PROGRAM-V1.md)).

Test `main`: 0 passes. Each fn test_<name>() -> i64 runs alone.
Only cases with declared inputs need an explicit `@id`.
In those, `assert(cond);` and `assert_eq(a, b);` return their position when
false; end with `0`, then `fmt`. Elsewhere use `requires`/`ensures`.
Failures: ID/outcome, clause, both values. Projects interpret; v26/v28
need authenticated native roots: `semaprax test <project> --target native`.
[Bounds](PROJECT-NATIVE-TEST-V1.md); [cases](PROJECT-TEST-CASES-V1.md).

Start with `help library` for the module index; exact lookup:
`help library <module|name|stable-id>`.
Library search: `help language find:<word>:0`, then pages.
Use `help library all` only for an explicit full offline
[catalog](STANDARD-LIBRARY-CATALOG.md) export. Import IDs/dependencies.
Vec: `owned-data-api.v1`, `std.collections = "^0.1.0"`, exact
std.collections.vec.* IDs, explicit Copy-scalar type args. Mutators transfer/return
owners; no public/generic ABI.

`doctor --profile` only reports support. See [source command limits](PROJECT-MANIFEST-V28.md).

`new <dir> --template stdin-stream-data`/`project-scaffold`: v27,
`language-command-io.stream-data.v1`; main/command fn() -> i64.
V27 admits immutable `borrow Vec<T>` for all eight Copy scalars
(`i64`, `i32`, `u8`, `usize`, `char`, `f32`, `f64`, `bool`);
pure `main`/test closures may interpret without
authority, stdin provider, or command adapter. Web/Wasm/npm refuse v27.
`stdin-stream-text` stays v25
for private owned-String helpers. v24/v25 retain closed helper boundaries.
[V27](STREAM-DATA-COMMAND-V1.md).

V29: private Copy records/Vec<R>; v30 language-command-io.owned-data.v1:
private Vec<string>/flat owned-leaf records. Vec schema grants no carrier.
`text: string` consumes; `text: own string`: SPX-O002. Push consumes;
for own: vec_into_iter. Bytes allocation/copy or Bytes-record clone in while:
SPX-T267. `help language author:owned-data`,
[v29](STREAM-DATA-COMMAND-V2.md), [v30](STREAM-OWNED-DATA-COMMAND-V1.md).
[Owned-leaf gate](../examples/owned-leaf-command-project/README.md): pending.
For own renews outer Row Vec: `out=vec_push<Row>(out,item)`. Rederived
immutable-empty literal-index clone refusal skips unreachable copy charges;
no loop allocation/refund.
[Renewal](CONSUMING-OWNED-RECORD-VEC-RENEWAL-V1.md).

V31: private records/admitted Vecs, scoped field reads; qualification pending.
Details: `help language detail:field-views`;
`help language author:record-field-views`.

For `vec_sort_by`, `vec_update_field` and `vec_unique_by` see
`help language detail:record-operations`.

`lock semaprax.toml --write`: identity/source/interface/targets/capabilities;
--verify checks; --compare <base.lock>: breaking interfaces (CI nonzero).
Ranges: ^/~/=. `resolve semaprax.toml --target native64 --cache <dir> --write`
pins targets; --verify checks. Build links no dependencies.
`lock --contracts --verify`: SPX-J132 when contracts differ from
`semaprax.contracts.lock`; restore them, do not re-lock unasked
([Contract Lock](CONTRACT-LOCK-V1.md)).
[Lock](PROJECT-LOCK-V1.md); [resolution](PROJECT-DEPENDENCY-RESOLUTION-V1.md).

`run f.spx --allow-write out --allow-env N` permits `fs.write` below `out/`
and `process.environment.read` for `N` only. Use `file_write_atomic` and
`env_get_or("N", "none")`. `--allow-read d` covers `d/`. Missing grants exit 2.

For a [host UUID](HOST-RANDOMNESS-V1.md), permit `random.read` and call
`host_uuid_v4()`. The Unix CLI needs `run f.spx --allow-random 16` for one
UUID. `host_random_bytes(n)` uses the same budget.

## JSON documents and cursors

Strict JSON: `std.data.json.scan = "^0.1.0"`, profile `useful-data.v1`.
Call `strict_end(input, 32usize, policy)` by ID first: 0 allows duplicate names,
1 rejects decoded duplicates. Success = input length; larger values encode
error offset. Navigation/numbers borrow bytes. `std.data.json.query`
decodes strings. See [scan](STRICT-JSON-SCAN-V1.md), [query](JSON-STRING-QUERY-V1.md).

`json-codec` derives checked source from authenticated Project records.
`author:json-owned-request`: `owned-request.v1`/`stream-owned-request.v1`;
≤8 `Vec<string>` identifiers, ≤256 `Vec<Row>` rows. Stable-ID flat Row: one
String identifier, 0–6 `i64`/`u8`/`usize`/`bool` fields, each with an ID,
in any order. ASCII identifiers are unique, 1–16 letters/digits/`_`/`-`;
nonempty rows need an identifier. Encoders borrow vectors, accept `output_limit`.
`json_<Request>_owned_decode` returns independent Strings: release normalized
Bytes after decode. Stream errors use raw offsets before Ready, normalized
offsets afterwards. Owned runtime is private `owned-data-api.v1` or native v30; v29 Copy views
retain source lifetime. Qualification/#724 pending.

Typed source: `author:json-request-response`, [ShiftSim](../examples/shiftsim-typed-record-successor/README.md).
Combined candidate:

```sh
cd examples/shiftsim-typed-record-successor
semaprax json-codec . --plan codec-plan.json --output codecs.candidate.json
```


Single-codec profiles:

```sh
cd examples/shiftsim-typed-record-successor
semaprax json-codec . --source src/request.spx --type shiftsim.request \
  --output src/request.generated.spx --profile stream-owned-request.v1
semaprax json-codec . --source src/response.spx --type shiftsim.report \
  --output src/response.generated.spx --profile bounded-collection-response.v1 \
  --max-string-bytes 16
```

For single codecs, derive both outputs from the unchanged bootstrap; replay each
against that revision with exact path/record ID/profile/bounds before copying either output.
Installing one generated module first changes the revision; edits remove evidence.
CLI leaves source/manifests untouched. Tests: `standard_library::application_json::owned::catalog_scoped_records::`.

`author:json-nested-response`: `bounded-nested-response.v1` requires both
`--max-string-bytes 1..64` and `--max-array-items 1..256`. Acyclic records:
depth 8, ≤64 expanded paths, 1..8 fields, up to two expanded Vec fields of Copy scalars
or flat rows with ≤2 Strings. Primitive `Vec<string>` refuses SPX-J180 in v1.
Additive `bounded-nested-response.v2` reads those slots using
`vec_str_at(values, at)` within named `borrow Vec<string>` helpers; its
`nested_response_v2` APIs and `nested-response-v2` identities are distinct.
The same caps and independent caller profile/loan checks remain authoritative.
`json_Root_nested_response_encoded_len(value: borrow Root)` preflights all fields;
`json_Root_nested_response_encode(value: borrow Root, output_limit: usize)` returns
`Encoded { text }` or `Refused { required }`. `usize::MAX` signals string/array
or 131072-byte output bounds exceeded. Allocate output only after complete preflight,
in declaration order, without clones. Owners retain runtime bounds;
The request 264 new-String census does not limit this response selector.
No capability/profile/decoder/business mapping.
See [nested response v1](APPLICATION-JSON-NESTED-RESPONSE-V1.md) and
[String-vector response v2](APPLICATION-JSON-NESTED-RESPONSE-V2.md).

`author:collection-records`: v31 `Report { rows: Vec<Row> }`;
`author:nested-outcomes`: v32 nested success/error carriers. Import signature
roots (SPX-G172). [Private layouts](PRIVATE-NOMINAL-LAYOUT-CLOSURE-V1.md) may be
inferred; authored child names need imports. Bind variant payloads with
`match own`; keep each match-arm comma **inside** its closing brace. Aggregate
results require an independently admitted finite collection outcome;
ordinary String/general variant joins do not gain that authority.

Stream Ready owns its payload: `Outcome::Ready { value } => match own value`,
then exact `OrderRequest { configuration, lines, urgent }`, then owning match
on configuration; do not retain a borrowed Ready byte slice. Consume owners once;
views stay within owner lifetime;
no dummy owners. Success/stderr/status:
`examples/stream-nested-order-json-project/src/app.command.spx`.
Normalizer `Ready { bytes, length }` passes exactly
`byte_range(bytes_as_slice(bytes), 0usize, length)` while bytes remains live.


## Detailed profile rules

Exact topics name `help language detail:<slug>` to retrieve one complete section
below. `help language all` retains this appendix and every compiler-checked
example; lookup does not change admission or qualification status.

### JSON profile details

One immutable authored revision per bundle. Project
admission checks before publishing original schemas,
candidate sources and exact receipts. Install through ordinary source/managed
authority; receipts grant none. See [codec plans](APPLICATION-JSON-CODEC-PLAN-V1.md).

Nonstream `utf8-owned-request.v1` requires canonical
`--max-string-bytes 1..64` decoded bytes; empty/duplicate/Unicode/NUL values
are allowed, arrays remain 0..8/0..256, including rows with no identifiers.
External borrowed input ≤65,536 bytes; internal owned Bytes views ≤131,072.
Source field names stay ASCII. See `author:json-utf8-owned-request`.

Decoded rows: `vec_field<Patient>(request.patients,index,"priority")`.
String borrows retain the named Vec through last use. Response encoding
of `Report { assignments: Vec<Assignment>, metrics: Metrics }` supplies no
request decoding/business mapping. Checked helpers; caller's admitted
Project profile controls runtime. Qualification pending.

### Record profile details

- Monomorphic acyclic records may own String/Bytes, Copy scalars and nested
  records. Pass with `own` or `borrow`; results own their leaves. Generic,
  resource/view/class and most invariant-bearing String records are `SPX-T309`;
  see [String records](OWNED-STRING-RECORDS-V1.md).
- Whole-subtree binding (source implementation; qualification pending):
  `match own packet { Envelope { left, right, sequence } => sequence, }`
  moves each named record child without recursively unpacking it. Include every
  field exactly once; `_` cannot hide an owned subtree. The scrutinee must be a
  named unprojected owner with no live descendant loan. Complete hidden children
  still count toward limits; `match borrow` keeps recursive patterns.
  See [owned subtree patterns](NESTED-OWNED-RECORD-DESTRUCTURING-V2.md).
- Finite record loops (source implementation; qualification pending): an
  effect-free, parameter-free i64 function may use `let mut i = 0;` immediately
  before `while i < N`, with literal `N` in 1–32. Each body constructs one fresh
  immutable monomorphic record, then discards one owning record match and ends
  in `0`. Its single guard-free arm first increments that exact counter by one;
  branch tails may continue, break, return or complete normally. Extra arm
  statements, counter shadowing and nested loops refuse. Actual allocations
  still obey the existing 32-event/2 MiB limits. See
  [the exact admitted shape](FINITE-OWNED-RECORD-DISCARD-LOOPS-V1.md).
- Copy-record Vec admits identified flat records with 1–8 Copy fields. Project
  v30 adds `Vec<string>` and flat records with one or more direct owned
  String/Bytes fields, or `Vec` of a Copy scalar or Copy record, `@id` on all; copy
  such a row with `vec_clone_at` to read its vector. User records need `@id`; ask
  `help language author:copy-record-vec` or `help language author:owned-data`.
  See [Owned Leaf Collections v1](OWNED-LEAF-COLLECTIONS-V1.md).

### Loop body details

Loop bodies admit Copy-scalar operations, string literals and `string_*` calls. User
calls declare read-only input or stdout/stderr write effects; take Copy scalars,
flat Copy variants,
borrowed byte slices, named `str`, compiler-owned `borrow Vec<T>` of Copy
scalars, consumed strings and `Vec<string>`; and return scalars, flat Copy
variants, strings or `Vec<string>`. Class methods qualify alike when the class has
only Copy scalar fields. Each iteration releases what it owns.
Matches over Copy scalars or Copy-scalar-payload variants may yield strings
or flat Copy variants, which may be constructed there. A new `Result`, `Option`
or variant with a `string` payload may be made, returned by a call and consumed
by `match` there; one from before the loop may not.
[Copy record collections](COPY-RECORD-COLLECTIONS-V1.md) add flat Copy record
construction, projection and private by-value helpers.
[Any record of Copy scalars](WHILE-LOOPS-V1.md#copy-records-and-generic-calls)
can be built and updated: `p = p with { x: i };`. Other aggregates need
admission; moving an outer owner is `SPX-T252`. Conditions settle temporary
Strings first ([condition lifetime](STRING-CONDITION-LIFETIMES-V1.md)). Copy
variant guards admit checked bool calls/blocks and case/wildcard/or patterns,
need an unguarded fallback and cannot consume an outer owner
([guard profile](GENERAL-LOOP-MATCH-V1.md)). Generic calls such as
`best = larger<i64>(i, best, i > best);` need Copy-scalar type arguments,
parameters and result; spell `vec_*<T>`; other generic calls are `SPX-T252`.

### Network and filesystem details

- TCP: `net_connect`, `net_send`, `net_recv`, `net_stream_stdout`, `net_wait`,
  `net_close` need `permit`/`uses` of `network.connect`, `network.read`,
  `network.write` and an injected provider. A direct `net_recv` in `while` is
  `SPX-T270`; call a helper that receives and returns Copy state. [Network I/O v1](BOUNDED-LANGUAGE-NETWORK-IO-V1.md).
- `file_read` / `file_write_new` require explicit `fs.read` / `fs.write` and an
  injected [Filesystem I/O v1](FILESYSTEM-IO-V1.md) provider. Paths are bounded
  relative byte prefixes; writes create new files without overwriting.
  [Filesystem I/O v2](FILESYSTEM-IO-V2.md) adds stat, sorted immediate-name listing,
  mkdir, removal and atomic replacement. Only stat/list accept empty paths for
  the injected root. `std.fs` composes typed Path, FileInfo and Reader/Writer.

### Box profile details

Boxes allocate uniquely; authored `record Box<T>` stays inline. Owned payloads,
public generic ABI and shared ownership remain outside [Box v1](OWNED-BOUNDED-BOX-V1.md).

### Scoped record traversal details

`for borrow row at index in rows { body }` adds a scoped field-only row view
for a named vector, unchanged by the body, of an admitted Copy record or flat
owned-leaf record. Omit `at index` when no index is needed. Scalars copy; `row.text` and
`row.bytes` borrow their stored String/Bytes until the iteration ends. The whole
vector stays frozen through the loop, including Copy-only reads. A flat
owned-leaf row may also be lent whole, only as a direct argument to an ordinary
`borrow` parameter of its exact record whose effect-free helper reads just
Copy scalar fields and returns a Value Copy scalar; every other use of the row stays refused. Qualification
is pending; see `help language author:record-traversal`,
[Scoped Record Vec Traversal v2](SCOPED-RECORD-VEC-TRAVERSAL-V2.md) and
[Scoped Record Row Loan v1](SCOPED-RECORD-ROW-LOAN-V1.md).

`for item in items` means the same for a parameter or local with a spelled type;
`fmt` prints `for borrow item in items`. The vector may be `let mut`. The record
needs its own `@id`, its fields only for use by another module. One to eight
fields are admitted, each a Copy scalar, `string` or `Bytes`, or a `Vec` of a Copy
scalar or record: a body that names `row.scores`, such a `Vec`, reads one copy of the row,
`let copy: Row = vec_clone_at<Row>(rows, index);`, which `fmt` prints.

### Earlier-row field queries

`rows[i].field` is that `vec_field` read where `Row` owns a text or bytes.
An explicit `vec_field<Row>(rows,index-1usize,"field")` may read an earlier row
inside the loop when guarded by `index > 0usize`; its usual bounds and loan
rules apply. `row.field` always reads the current row snapshot.

### Project field-view details

V31 language-command-io.collection-record.v1: private typed records/admitted Vec;
entry/command fn() -> i64. `vec_field<Row>(value.items,index,"field")`: live named
Vec path; `index` is `usize`; literal field (SPX-T310).
Copy returns by value; String/Bytes return nonescaping borrow str/Slice<u8>.
End views before moving/replacing/sorting/pushing/reserving/clearing roots;
temporary/call roots and escaped/stale views refuse.
`str_as_bytes(vec_field<Row>(value.items,index,"text"))` fuses reads;
`string_as_str(value.inner.label)` keeps the live record path. Avoid vec_clone_at
for queries: it clones owners. These reads apply only in v30/v31/v32, not public ABIs;
gate pending: [scoped reads](SCOPED-VEC-FIELD-READS-V1.md).

### Record import visibility details

- Import every type you name from a function signature, including nested
  types and factory results. A private inferred signature may retain hidden
  layout facts; it does not let you name that type, its cases or siblings in
  annotations, patterns or constructors. Use an explicit `use type` for those.
  With `std.pattern.make`, add
  `use type @id("std.pattern.matcher") from std.pattern as Matcher;`
  `SPX-G172` names the missing type identity.

### Numeric functions

| Function | Signature |
| --- | --- |
| `i64_bit_and`, `i64_bit_or`, `i64_bit_xor` | `(a: i64, b: i64) -> i64`; the operators `&`, `\|`, `^`, `~`, `<<` and `>>` mean these functions on declared `i64` operands ([precedence](NUMERIC-FUNCTIONS-V1.md#bit-operators)) |
| `i64_bit_not` | `(value: i64) -> i64` |
| `i64_shl`, `i64_shr`, `i64_ushr` | `(value: i64, count: i64) -> i64` left / arithmetic right / logical right; a count outside `0..=63` fails with `semaprax.convert.v1` code 1 |
| `i64_min`, `i64_max` | `(a: i64, b: i64) -> i64` |
| `i64_abs` | `(value: i64) -> i64`; the minimum value fails with `semaprax.arithmetic.v1` code 8 |
| `i64_from_char` | `(value: char) -> i64` scalar value; never fails |
| `f64_sqrt`, `f64_floor`, `f64_ceil`, `f64_trunc`, `f64_abs` | `(value: f64) -> f64`; never fails; the root of a negative value is NaN |

### Native commands and patterns

Source-library CLI (`source-command.v1`, v26): empty web exports, exact
`[command]` main ID, `argv-utf8+file-text.v1`, sorted capabilities, `native64`.
V26 also builds Web, Wasm and npm packages with
`matrix = ["native64", "wasm32"]`. Test with `semaprax test . --target native`.
For cases with declared inputs see `help language detail:test-inputs`. V28 `source-command.resource-output.v1` keeps file quotas with 1 MiB
Strings, authenticated text borrows and combined staged output ([V26](PROJECT-MANIFEST-V26.md),
[V28](PROJECT-MANIFEST-V28.md), [Tests](PROJECT-NATIVE-TEST-V1.md)). Starter: `semaprax new <dir> --template
source-command-file-text` pins `std.int.decimal = "=0.1.0"`; import
`canonicalize`, `add`, `divide` by the IDs from `help library std.int.decimal`,
build with `--manifest-path semaprax.toml --target native --output app`.

ASCII patterns: `[dependencies]` `std.pattern = "^0.1.0"`, `owned-data-api.v1`;
import `std.pattern.matcher`/functions by ID. `semaprax help library std.pattern`
gives imports/escapes/renewal. One `Matcher`: `compile` before observers;
pass its returned owner to `full-match` on independent named inputs.
Check `result-valid` before packets; captures are input byte offsets.
Searches may refuse at the work limit; no general regex/Unicode.
`std/packages.json` `api` is catalogue conformance only.

### Test inputs and comparisons

Fake test inputs, between `@id` and `fn`: `@given_file("p", "t")`,
`@given_env("N", "v")`, `@given_stdin("t")`, `@given_args("a")`,
`@expect_stdout("t")`, `@expect_stderr("t")`, `@expect_file("p", "t")`. More
answers run in combinations, up to 64 per test.
For a single-file test using `clock.read`, add `@given_clock("123")` for one
fixed Unix time in milliseconds. Use the interpreter or native target.
Interpreter only:
`@expect_called("file_read p")`, `@expect_not_called("c")`,
`@expect_followed_by("c", "d")`, `@expect_call_count("c", "2")`. Run
`semaprax test <file.spx|project> [--target native|wasm]`;
`--boundary-answers` tries empty, largest, missing and non-UTF-8 inputs
([declared inputs](PROJECT-TEST-CASES-V1.md#declared-inputs)).
`test before.spx --against after.spx` runs the tests of the first file in both
and reports the first effect call or result that differs; `test <file.spx>
--from-recording <recording.json>` prints a recorded run as a test
([compare](PROJECT-TEST-CASES-V1.md#compare-two-versions)).

### Guard returns and lexical exits

- A function may also end with `return value;`, guard with
  `if condition { return value; }`, or end in `if … else` or `match`, whose arms
  give a value or return ([acyclic returns](ACYCLIC-GUARD-RETURNS-V1.md)). The
  [lexical exits](LEXICAL-STRUCTURED-EXITS-V1.md) profile (qualification
  pending) admits `break;`, `continue;` and `return value;` as direct
  function/loop/control-block tails, such as `if done { break; };`. An exit
  guard is a statement boundary: with a normal arm use exact `else { 0 }`
  (its `;` is optional before another statement or the tail). A final `;`
  before `}` is `SPX-P106`; a next item starting with an operator is
  `SPX-T312` and one starting with `(` is `SPX-P202`, so bind it with `let`. Binding or extending a guard, a nonzero,
  bool, owning or borrowed normal arm, or an exit through general initializers,
  arguments, aggregate fields, return operands, closures, unsafe or yields
  functions is `SPX-T312`. A direct `match …;` statement may carry an exit when
  its normal result is Copy scalar (qualification pending). Nothing follows an
  unconditional exit. `continue` advances a source `for` exactly once; both
  target the nearest loop (`SPX-T313`). `return` keeps the declared result type
  and owning transfer (`SPX-T103`/`SPX-O104`). Public unit/bottom values
  remain closed. See `help language author:lexical-exits`.
- A `let` or assignment can use an `if` or `match` with exactly one arm giving a
  value when the others exit. See [returning arms](ACYCLIC-GUARD-RETURNS-V1.md#a-let-whose-other-arms-leave).

### String payloads and error propagation

- `Option<string>` and `Result<i64, string>` carry messages; any Copy scalar may
  pair with `string`. `match` and `if let` consume them (`match borrow` reads a
  named value); parameters take `own` or `borrow`, also chosen from the body; `?` propagates the same error
  type, also inside `return Ok(f(n)?);`, but not in a loop. Not in fields or Project
  signatures, nor `?` while an owned `string` made earlier or passed in is live
  (`SPX-T218`): apply `?` first, or take `borrow str`. In a function that returns
  `Result<string, i64>`, `let v = f(n)?;` of a `Result<i64, i64>` has neither limit
  ([Owned Prelude Strings](OWNED-PRELUDE-STRINGS-V1.md)).

### Formatting fields and JSON values

| Function | Signature |
| --- | --- |
| `string_format` | `(literal, fields...) -> string`; literal-only template, up to 32 fields; `{}`, `{:.2}`, `{:>8}`, `{:<8}`, `{:-^8}`, `{:08}` |
| `json_parse(text)` | `Result<Json, string>`; `v["user"][0]`, `v["n"].as_i64()`, `v["n"] = 3;`, `v.push(x);`, `println(v)`, `let v: Json = {"a": [1]};` ([JSON Value](JSON-VALUE-V1.md)) |

### Web command inputs and lint rules

- On the web: with only argument, stdin, `fs.read`, environment, clock and output effects,
  `--target web` builds; load it with `instantiateBytes(bytes,
  { args: ["a"], stdin: "text", files: { "a.txt": "text" }, env: { NAME: "value" }, clockMs: Date.now() })`.

`check FILE --lint`: `SPX-LINT010` environment text reaches an output,
`SPX-LINT013` unchecked input becomes a path, host, URL or command
(`@audit("reason")` before the one-call statement accepts it), `SPX-LINT019` an
effect that nothing needs, `SPX-LINT020` a literal argument that a `requires`
refuses, `SPX-LINT021` a value replaced before it is read ([rules](LINT-V1.md)).

### Sorting, updating and checking record vectors

`vec_sort_by<Row>(rows,"priority:desc,arrival:asc")`: 1..8 unique literal keys,
one admitted flat monomorphic record (SPX-T311). Consumes Vec; stable
ties/payload owners. End loans first. Descending swaps operands (signed MIN safe).
vec_sort_owned keeps declaration order. [Sort](EXPLICIT-RECORD-SORT-KEYS-V1.md).

`vec_update_field<Row>(rows,index,value,"count")`: consume/renew Vec, write one
exact Copy scalar. Last arg: literal field name. Invariant-free flat
owned-leaf records only (SPX-T320); usize index, exact RHS type. End field loans. No leaf clone/capacity change. Gate pending:
[contract](OWNED-RECORD-SCALAR-FIELD-UPDATE-V1.md), `help language author:update-field`.

`vec_unique_by<Row>(rows,"id")` -> bool: duplicate check on one literal String or
i64/i32/u8/usize/bool/char field; named own/borrow record Vec (SPX-T319).
Borrows rows; preserves keys/order/generation. Floats, Bytes, paths
and temporaries refuse. [Uniqueness](BORROWED-RECORD-FIELD-UNIQUENESS-V1.md).

## Where the rules live

For an application-defined exit status, select Project v24 profile
`language-command-io.stream.v2` with the same `argv-utf8+stdin-stream.v1` input
and an explicit command `fn() -> i64`. Return a status from 0 through 255;
status 2 may accompany your own stderr diagnostic and empty stdout. Build with
`semaprax build --manifest-path semaprax.toml --target native --output app` and run
that binary. Out-of-range results or checked execution failures discard staged
output and produce the generic adapter diagnostic with status 2. Project v23
keeps its Bool status 0/1 mapping. [Streaming command exit status
v1](BOUNDED-STDIN-COMMAND-EXIT-V1.md) owns selection and the verification boundary.

For owned String helpers and `string_slice`/`string_trim` in a streaming native
project, select Project v25 `language-command-io.stream-text.v1` with the same
input and i64 command. [Stream Text Command v1](STREAM-TEXT-COMMAND-V1.md) owns
its limits; v23/v24 retain their older text/helper refusals.

- [RFC 0001](RFC-0001.md): language and toolchain contract.
- [Source spellings](SOURCE-SPELLINGS-V1.md): the shorthand later compilers
  keep accepting.
- [RFC 0002](RFC-0002-ALGEBRAIC-DATA.md): records, variants, generics,
  matching, `Option`, `Result`.
- [RFC 0003](RFC-0003-CLEANUP-AND-RESOURCE-ABI.md): ownership and cleanup.
- Bounded references for [explicit mutation](EXPLICIT-MUTATION-V1.md),
  [field mutation](FIELD-MUTATION-V1.md), [while loops](WHILE-LOOPS-V1.md),
  [bounded Vec `for` traversal](OWNED-BOUNDED-VEC-FOR-TRAVERSAL-V1.md),
  [refutable match](REFUTABLE-MATCH-V1.md), [string operations](STRING-OPS-V1.md),
  [owned string loops](OWNED-STRING-LOOPS-V1.md),
  [text toolkit and command-line programs](TEXT-TOOLKIT-V1.md),
  [string-keyed maps](STRING-COLLECTIONS-V1.md),
  [owned string views](OWNED-STRING-BORROWED-VIEW-V1.md),
  [indexed byte data](PORTABLE-INDEXED-BYTE-DATA-V1.md),
  [command I/O](BOUNDED-LANGUAGE-COMMAND-IO-V1.md), and
  [class inheritance](CLASS-INHERITANCE-V1.md).
- [Using the SEMAPRAX CLI](CLI-GUIDE.md) for every command's scoped help.

Copy records can contain direct non-generic payload-free variant fields. Variant
fields with payloads or generic arguments still have no executable record layout;
use separate scalar observations or keep that variant outside the record.

[toolkit]: TEXT-TOOLKIT-V1.md
[transcript]: BOUNDED-STDOUT-TRANSCRIPT-V1.md
[v7]: PROJECT-MANIFEST-V1.md#additive-project-manifest-v7-line-command-profile
[v26]: PROJECT-MANIFEST-V26.md
[native-tests]: PROJECT-NATIVE-TEST-V1.md
[v28]: PROJECT-MANIFEST-V28.md
[stream]: BOUNDED-STDIN-STREAM-V1.md
[internal-strings]: INTERPRETER-INTERNAL-STRINGS-V1.md
[manifest]: PACKAGE-MANIFEST-V1.md
[while]: WHILE-LOOPS-V1.md
[renewal]: IO-LINES-V1.md#cursor-transitions
[vec]: OWNED-BOUNDED-VEC-V1.md
[loans]: SHARED-LOAN-PLAN-V1.md

The reviewed [Catalog paired plan](../examples/catalog-scoped-record-successor/codec-plan.json)
selects both request and response modules with their existing bounds. Derive the
whole bundle twice from the unchanged bootstrap and compare all bytes before
staging its complete source inventory, as in the
[installation workflow](../examples/catalog-scoped-record-successor/README.md).
A bundle is read-only evidence; it does not publish a workspace generation.
