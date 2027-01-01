# SEMAPRAX examples

Audience: newcomers to the language and contributors looking for a minimal
subject to point a command at.

Status: this index records what each committed example demonstrates and which
command was observed to succeed on it. It is not a status claim.
[Completion matrix](../docs/COMPLETION-MATRIX.md) is the status authority, and
each row's reference owns the exact admission rules.

New here? Read the [documentation entry point](../docs/index.md) first, then
work through the executable [quickstart](../docs/QUICKSTART.md). The
[CLI guide](../docs/CLI-GUIDE.md) covers the commands used below.

## Build an app from this checkout

Use the compiler and examples from this checkout together. Each guide
lists its own tools and local checks. A good first experiment is to start
ticket 2 and then finish ticket 1. The old reply must leave ticket 2 waiting.

- **Browser and server.** Start with the [local tracker](request-web/README.md#run-the-full-stack-tracker).
  Edit `examples/request-web/tracker.spx` to change the forms, actions and
  server behavior. Keep the account-free demo on private loopback.
  [List its actions](../scripts/graph_review/VERIFY-ACTIONS.md#try-it)
  without installing a solver. To see how one missing guarantee can
  allow two answers, try [reserving stock](../scripts/graph_review/VERIFY-ACTIONS.md#check-several-fields-together).
- **Rust.** [Call the shared reducer](request-web/README.md#call-the-same-reducer-from-rust)
  from a Cargo package. The caller selects `requests.step` from
  `examples/request-web/requests.spx`. For a calculation that lives in a
  Rust file, [write it inside `semaprax!`](../crates/semaprax-inline/README.md#write-functions-directly-in-rust).
  For the reverse direction, [grant a trusted Rust callback](../crates/semaprax-inline/README.md#start-with-rust-callbacks).
- **Animation and simulation.** [Drive one checked update](frame-input/README.md)
  from browser frames or a Rust host, and replay the recorded frames.
  The source is `examples/frame-input/frame.spx`.
- **Android and iOS.** Use the same `requests.spx` with
  [Swift and Kotlin bindings](mobile-bindings/README.md#generate-once-for-both-platforms).
  The [demo apps](mobile-bindings/README.md#build-the-demo-apps) in
  `examples/mobile-bindings` provide native screens. Look for **Ticket 2
  complete** on the Android emulator or iOS Simulator. Physical device
  installation and distribution signing are separate steps.

- **Support triage.** [Send a screenshot and selected pages](media-support/README.md)
  from `examples/media-support` to an explicitly granted recording adapter.
- **Event dashboard.** [Select a terminal, child and TCP stream](event-dashboard/README.md)
  in `examples/event-dashboard` with a checked rotating scheduler.
- **Request tracing.** [Trace a browser order](checked-trace/README.md)
  through a loopback service in `examples/checked-trace`.
- **Browser agent.** [Run two checked turns](browser-agent/README.md)
  from `examples/browser-agent` with an explicit browser host grant.
- **Large downloads.** [Fold arbitrary HTTPS bytes](https-fold/README.md)
  in `examples/https-fold` without staging a file. For event streams use
  `examples/sse-client` and the [SSE provider](../docs/SSE-CLIENT-V1.md).

## How to read the tables

`semaprax` below means the standalone CLI. From a checkout you can substitute
`cargo run --locked -p semaprax --` for it; the [quickstart](../docs/QUICKSTART.md)
covers installing it. A few rows need the private `semaprax-full` toolchain
CLI instead, and say so.

- `check` verifies a single `.spx` file or a `semaprax.toml` manifest.
- `run` executes the entry `main` and prints the returned `i64`. The observed
  value is shown as `→ 42`.
- `test` runs a project's declared test modules.
- `graph` emits the deterministic semantic graph; `context` answers bounded
  queries about one declaration. `graph` succeeded on every `.spx` file listed
  in the original command tables. `context` was exercised on `examples/meaning.spx`,
  `examples/ownership.spx` and `examples/refutable_match.spx` only.
- `build` emits a target package into a directory you name with `-o`.

Every command and result in the tables below was executed locally against the
standalone `semaprax` CLI on macOS arm64. That is local evidence for one
host and one build. It is not hosted, release, or cross-platform evidence, and
the repository's own gates in [quality gates](../docs/QUALITY-GATES.md) remain
the authority on what is covered.

## Start here

| Example | Teaches | Command (observed) | Reference |
| --- | --- | --- | --- |
| `examples/meaning.spx` | `requires`/`ensures` contracts on a two-function module; the fixed subject of the graph and revision snapshots in `tests/examples.rs` | `semaprax run examples/meaning.spx` → `42` | [RFC 0001](../docs/RFC-0001.md) |
| `examples/calculator.spx` | Six arithmetic and boolean functions with stable `@id` identities; the subject shared by the web and Rust projections below | `semaprax run examples/calculator.spx` → `42` | [RFC 0001](../docs/RFC-0001.md) |
| `examples/control_flow.spx` | `let` bindings and `if` used as a value-producing expression | `semaprax run examples/control_flow.spx` → `42` | [RFC 0001](../docs/RFC-0001.md) |

## Language basics

| Example | Teaches | Command (observed) | Reference |
| --- | --- | --- | --- |
| `examples/net_http_get.spx` | The six `net_*` operations composing a plain-TCP HTTP/1.1 `GET`: connect, piecewise `net_send`, `net_wait` readiness, `net_stream_stdout` into the bounded transcript, close. `main` returns `0` without touching the network; `fetch` executes only through the hosted network seam or the native network profile (no CLI command yet) | `semaprax run examples/net_http_get.spx` → `0` | [Bounded Language Network I/O v1](../docs/BOUNDED-LANGUAGE-NETWORK-IO-V1.md) |
| `examples/http_app_routing.spx` | A typed route/handler dispatch profile over a closed `i64` route-code domain: bounded request-line and `Content-Length` header parsing, five routes (health, echo, not-found, method-not-allowed, malformed) exercised against five literal HTTP/1.1 request byte arrays standing in for a deterministic fixture transport, no sockets | `semaprax run examples/http_app_routing.spx` → `0` | [HTTP Application Routing v1](../docs/HTTP-APPLICATION-ROUTING-V1.md) |
| `examples/effects.spx` | A module-level `permit` set with a function that declares `uses { clock.read }` | `semaprax run --native examples/effects.spx` → exit status `42`, no output | [RFC 0001](../docs/RFC-0001.md), [Capability Manifest v1](../docs/CAPABILITY-MANIFEST-V1.md) |
| `examples/classes.spx` | A class with a field and two methods, one of them returning a new instance | `semaprax run examples/classes.spx` → `42` | [Class Inheritance v1](../docs/CLASS-INHERITANCE-V1.md) |
| `examples/inheritance.spx` | A three-level class hierarchy with method override, `super` dispatch and an upcast binding | `semaprax run --native examples/inheritance.spx` → `6` | [Class Inheritance v1](../docs/CLASS-INHERITANCE-V1.md) |
| `examples/strings.spx` | String literals and structural string equality, nothing else | `semaprax run examples/strings.spx` → `1` | [RFC 0001](../docs/RFC-0001.md) |
| `examples/string_ops.spx` | The `string_concat`, `string_len` and `string_is_empty` intrinsics | `semaprax run examples/string_ops.spx` → `7` | [String Operations v1](../docs/STRING-OPS-V1.md) |
| `examples/string_ops_v2.spx` | `string_starts_with`, `string_contains`, `string_len_chars` and `string_from_char` over non-ASCII text, including astral-plane input | `semaprax run examples/string_ops_v2.spx` → `7` | [String Operations v1](../docs/STRING-OPS-V1.md) |
| `examples/iterator-operations.spx` | `map`/`filter`/`fold` over `Iter<T>` with owned `for` loops and scalar closures | `semaprax run examples/iterator-operations.spx` → `1` | [Owning Iterators v1](../docs/OWNING-ITERATORS-V1.md), [Generic Iterator Operations v1](../docs/GENERIC-ITERATOR-OPERATIONS-V1.md) |
| `examples/lazy-iterator-adapters.spx` | Bounded lazy fused `map`/`filter`/`fold` adapters over `Iter<T>` (`first_if`, `map_filter`, `filter_fold`, `map_fold`) with owned `for` loops and `IterStep` dispatch | `semaprax run examples/lazy-iterator-adapters.spx` → `1` | [Owning Iterators v1](../docs/OWNING-ITERATORS-V1.md), [Bounded Lazy Iterator Adapters v1](../docs/BOUNDED-LAZY-ITERATOR-ADAPTERS-V1.md) |

`semaprax capability-manifest examples/effects.spx` lists `clock.read` with its
[status on each target](../docs/CAPABILITY-MANIFEST-V1.md#language-effects-and-targets).
A program that checks can still get no manifest: an effect with a name of its
own, such as `audit.write`, is refused with `SPX-K202`.

## Scalar types

| Example | Teaches | Command (observed) | Reference |
| --- | --- | --- | --- |
| `examples/integers_i32.spx` | `i32` arithmetic, negation, comparison and the near-minimum value, alongside an `i64` result | `semaprax run examples/integers_i32.spx` → `7` | [RFC 0001](../docs/RFC-0001.md) |
| `examples/bytes_u8.spx` | `u8` literals, division and subtraction, a `u8` record field, and a `requires` clause guarding saturation | `semaprax run --native examples/bytes_u8.spx` → `7` | [RFC 0001](../docs/RFC-0001.md) |
| `examples/chars.spx` | `char` literals including an escape, `char` ordering, and a `char` record field | `semaprax run --native examples/chars.spx` → `7` | [RFC 0001](../docs/RFC-0001.md) |
| `examples/floats.spx` | `f64` and `f32` arithmetic, unary negation, and float-typed record fields | `semaprax run examples/floats.spx` → `7` | [RFC 0001](../docs/RFC-0001.md) |
| `examples/useful_data_usize_v1.spx` | Target-independent `usize` arithmetic and `%`, driven by mutable locals | `semaprax run examples/useful_data_usize_v1.spx` → `0` | [Portable Indexed Byte Data v1](../docs/PORTABLE-INDEXED-BYTE-DATA-V1.md) |

## Data and matching

| Example | Teaches | Command (observed) | Reference |
| --- | --- | --- | --- |
| `examples/record_rules.spx` | Record invariants checked at every literal, `with`, and field assignment; `==` on payload-free variants; `A {} \| B {}` case or-patterns | `semaprax run examples/record_rules.spx` → `212` | [Record Invariants v1](../docs/RECORD-INVARIANTS-V1.md) |
| `examples/records.spx` | Nested records, out-of-order field initialization, and nested `with` update expressions | `semaprax run --native examples/records.spx` → `42` | [RFC 0002](../docs/RFC-0002-ALGEBRAIC-DATA.md) |
| `examples/refutable_match.spx` | Refutable `match` over `i64`, `u8` and `char` with or-patterns, guards, binding arms and `_` | `semaprax run examples/refutable_match.spx` → `-5` | [Refutable Match v1](../docs/REFUTABLE-MATCH-V1.md) |

## Mutation and loops

| Example | Teaches | Command (observed) | Reference |
| --- | --- | --- | --- |
| `examples/explicit_mutation.spx` | `let mut` locals and reassignment at both `i64` and `i32` widths | `semaprax run examples/explicit_mutation.spx` → `500016` | [Explicit Mutation v1](../docs/EXPLICIT-MUTATION-V1.md) |
| `examples/field_mutation.spx` | Assignment to record and class fields, including inside both arms of an `if` | `semaprax run --native examples/field_mutation.spx` → `96` | [Field Mutation v1](../docs/FIELD-MUTATION-V1.md) |
| `examples/while_loops.spx` | Two `while` loops with their loop-continuation expressions, over mutable locals | `semaprax run examples/while_loops.spx` → `41` | [While Loops v1](../docs/WHILE-LOOPS-V1.md) |

## Expressive standalone examples

These programs combine contracts, mutation, loops, records, variants,
classes, strings and bytes in small domains. Use the run command shown for
each example. The `--native` flag selects the native route for programs
that need it.

| Example | Teaches | Command (observed) | Reference |
| --- | --- | --- | --- |
| `examples/math_algorithms.spx` | GCD, LCM, primality, Fibonacci, factorial and digital root with `requires`/`ensures`, `let mut` and `while` | `semaprax run examples/math_algorithms.spx` → `42` | [RFC 0001](../docs/RFC-0001.md), [Explicit Mutation v1](../docs/EXPLICIT-MUTATION-V1.md), [While Loops v1](../docs/WHILE-LOOPS-V1.md) |
| `examples/expression_evaluator.spx` | `variant Op`/`UnaryOp`, `record Pair`, `Option`/`Result` pipelines, scalar `match` and a `while`-driven Fibonacci fold | `semaprax run examples/expression_evaluator.spx` → `42` | [RFC 0002](../docs/RFC-0002-ALGEBRAIC-DATA.md), [Refutable Match v1](../docs/REFUTABLE-MATCH-V1.md) |
| `examples/banking_ledger.spx` | `record Account`, `class Portfolio` with methods, `variant TxKind` dispatched to `bool`, `Option`/`Result` over `i64` and interest compounding via `while` | `semaprax run --native examples/banking_ledger.spx` → `42`; the interpreter route does not admit record-typed signatures, `with` update, or Copy variants and fails closed on `SPX-F102` | [Class Inheritance v1](../docs/CLASS-INHERITANCE-V1.md), [Field Mutation v1](../docs/FIELD-MUTATION-V1.md) |
| `examples/text_analytics.spx` | `string_concat`/`string_len`/`string_contains`, `borrow str` views, `str_as_bytes`/`byte_len`/`byte_get` word-count and palindrome via indexed `while` | `semaprax run examples/text_analytics.spx` → `42` | [String Operations v1](../docs/STRING-OPS-V1.md), [Portable Indexed Byte Data v1](../docs/PORTABLE-INDEXED-BYTE-DATA-V1.md) |
| `examples/terminal_events.spx` | A `variant TerminalEvent` decoded from a bounded transcript on granted standard input, with length, count, tag and end checks before any output | `printf 'semaprax.terminal-events.v1\nu0:\ne0:\n' \| semaprax run examples/terminal_events.spx` → `up`, `end` (expected output, not yet observed) | [Terminal Events v1](../docs/TERMINAL-EVENTS-V1.md) |
| `examples/terminal_app.spx` | One running program that waits for terminal events, keeps a line and a key count, and redraws after each event | Needs a host session; `cargo test --locked -p semaprax --test useful_data terminal_app:: -- --test-threads=1` (not yet observed) | [Terminal Events v1](../docs/TERMINAL-EVENTS-V1.md#run-an-application-between-events) |
| `examples/order_lifecycle.spx` | `variant Status`/`Decision`, `record Line`, `class Inventory` with resource tracking, `Result` validation and batch `while` loops | `semaprax run examples/order_lifecycle.spx` → `42` | [RFC 0002](../docs/RFC-0002-ALGEBRAIC-DATA.md), [Field Mutation v1](../docs/FIELD-MUTATION-V1.md) |

## Ownership, resources and cleanup


These three declare a `resource`. All three verify, but `run` does not reach a
result: on this CLI build each reports
`error[SPX-B104]: native resource lowering requires lifecycle declarations and the verified cleanup ABI`.
Treat them as `check`, `graph` and `context` subjects.

| Example | Teaches | Command (observed) | Reference |
| --- | --- | --- | --- |
| `examples/ownership.spx` | `own` and `borrow` parameter modes, a `drop trivial` resource, and an `ensures` clause over a borrow-then-consume pipeline | `semaprax check examples/ownership.spx` → `verified …` (`run` fails with `SPX-B104`) | [RFC 0003](../docs/RFC-0003-CLEANUP-AND-RESOURCE-ABI.md) |
| `examples/lifecycle.spx` | A resource whose `drop` names an imported finalizer, plus the `interface`/`permits`/`effects`/`failure`/`consumes` declaration that supplies it | `semaprax check examples/lifecycle.spx` → `verified …` (`run` fails with `SPX-B104`) | [RFC 0003](../docs/RFC-0003-CLEANUP-AND-RESOURCE-ABI.md) |
| `examples/native_callable.spx` | The smallest owned-resource identity function; the subject for a native-callable bundle | `semaprax build examples/native_callable.spx --target native-callable --function example.token.identity -o /absolute/out/callable` → `built native-callable bundle …` | [Native Callable ABI v3](../docs/NATIVE-CALLABLE-ABI-V3.md), [RFC 0004](../docs/RFC-0004-NATIVE-CALL-SETTLEMENT.md) |

## Session protocols

A `session protocol` declaration is checked and erased: it lowers to nothing
on either backend and grants no authority, so `run` reaches the ordinary
result below without any `SPX-B104`-style restriction.

| Example | Teaches | Command (observed) | Reference |
| --- | --- | --- | --- |
| `examples/session_protocol.spx` | A declared `session protocol` state machine (`states`, `initial`, `terminal … cleanup { … }`, `send`/`fail` transitions with a `choice` branch and two `via`-bound functions) | `semaprax run examples/session_protocol.spx` → `0` | [Session/protocol types v1](../docs/SESSION-PROTOCOL-TYPES-V1.md) |
| `examples/session-endpoint.spx` | A reference-service session endpoint with checked expiry behavior | `semaprax check examples/session-endpoint.spx` → `verified …` | [Session/protocol types v1](../docs/SESSION-PROTOCOL-TYPES-V1.md) |

## Projects and manifests

Each directory here is a multi-file project rooted at its own `semaprax.toml`.
Pass the manifest or the directory, not a source file. `check`, `test` and `run` all accept it,
and `build` accepts it too — `--target web` needs no `--export` list because
the manifest's `web_exports` already selects the surface.

| Example | Teaches | Command (observed) | Reference |
| --- | --- | --- | --- |
| `examples/matrix-product` | Multiply floating-point matrices and vectors through checked, strided views | `semaprax test examples/matrix-product` → 14 declared checks passed | [Matrix products](matrix-product/README.md) |
| `examples/calculator-project` | Project schema v1: three modules, cross-module `use function @id(...)`, a `tests` module and six `web_exports` | `semaprax test examples/calculator-project/semaprax.toml` → `project tests passed`; `run` → `42` | [Project Manifest v1](../docs/PROJECT-MANIFEST-V1.md) |
| `examples/native-law-project` | Project schema v2 with explicitly selected native law declarations alongside executable source and tests | `semaprax check examples/native-law-project` → verified Project | [Native Law Declarations v1](../docs/NATIVE-LAW-DECLARATIONS-V1.md) |
| `examples/config-validator-project` | Project schema v2 under the `useful-text-consumer.v1` profile: four modules over borrowed UTF-8 input | `semaprax test examples/config-validator-project/semaprax.toml` → `project tests passed`; `run` → `0` | [Project Manifest v2](../docs/PROJECT-MANIFEST-V2.md), [Useful Text Consumer v1](../docs/USEFUL-TEXT-CONSUMER-V1.md) |
| `examples/binary-frame-project` | Project schema v3 under the `useful-data.v1` profile: indexed byte data with a checksum and magic-number check | `semaprax test examples/binary-frame-project/semaprax.toml` → `project tests passed`; `run` → `0` | [Project Manifest v3](../docs/PROJECT-MANIFEST-V3.md), [Portable Indexed Byte Data v1](../docs/PORTABLE-INDEXED-BYTE-DATA-V1.md) |
| `examples/json-integer` | Read an exact signed integer from decimal or exponent notation | `semaprax run examples/json-integer` → `42` | [Exact JSON integers](json-integer/README.md) |
| `examples/json-pointer` | Locate a nested JSON value and measure its original token | `semaprax run examples/json-pointer` → `2` | [JSON Pointer](json-pointer/README.md) |
| `examples/integer-columns` | Read a signed field from each interleaved record | `semaprax run examples/integer-columns` → `42` | [Integer columns](integer-columns/README.md) |
| `examples/first-match` | Search with a predicate and check the returned position | `semaprax run examples/first-match` → `1140` | [First match](first-match/README.md) |
| `examples/effectful-list` | Map and filter with separately authorized callbacks | `semaprax test examples/effectful-list` | [Effectful map and filter](effectful-list/README.md) |
| `examples/json-column` | Read a numeric column directly from JSON | `semaprax run examples/json-column` → `0` | [Numeric columns](json-column/README.md) |
| `examples/ordered-aggregation` | Combine duplicate keys, transform and filter in key order | `semaprax run examples/ordered-aggregation` → `0` | [Ordered aggregation](ordered-aggregation/README.md) |
| `examples/indexed-updates` | Combine updates to the same destination in order | `semaprax run examples/indexed-updates` → `0` | [Indexed updates](indexed-updates/README.md) |
| `examples/dense-solve` | Solve a small linear system with a residual check | `semaprax run examples/dense-solve` → `1005167` | [Dense solve](dense-solve/README.md) |
| `examples/cash-flows` | Discount a series and bracket a rate with an iteration limit | `semaprax run examples/cash-flows` → `0` | [Cash flows](cash-flows/README.md) |
| `examples/bounded-deque` | Use a ring buffer as a queue or stack with checked capacity | `semaprax run examples/bounded-deque` → `42` | [Bounded deque](bounded-deque/README.md) |
| `examples/base64url-project` | Encode and validate unpadded Base64url | `semaprax check examples/base64url-project` | [Base64url](base64url-project/README.md) |
| `examples/byte-search-project` | Find byte sequences and split binary fields | `semaprax check examples/byte-search-project` | [Byte search](byte-search-project/README.md) |
| `examples/sorted-multiset` | Combine sorted integer vectors while preserving multiplicities | `semaprax check examples/sorted-multiset` | [Sorted multisets](sorted-multiset/README.md) |
| `examples/std-num-ratio-consumer` | Import four signed ratio rounding functions from `std.num` | `semaprax check examples/std-num-ratio-consumer` | [Ratio rounding](std-num-ratio-consumer/README.md) |
| `examples/ratio-rounding-project` | Round signed ratios with four integer policies | `semaprax test examples/ratio-rounding-project/semaprax.toml` → `project tests passed` | [Rounding](ratio-rounding-project/README.md) |
| `examples/signed-decimal-project` | Distinguish invalid syntax and out-of-range signed integers | `semaprax test examples/signed-decimal-project/semaprax.toml` → `project tests passed (1 named cases)` | [Signed decimal](signed-decimal-project/README.md) |
| `examples/unicode-cursor-project` | Validate UTF-8, translate byte and scalar offsets and search by code point | `semaprax test examples/unicode-cursor-project/semaprax.toml` → `project tests passed` | [Unicode cursor](unicode-cursor-project/README.md) |
| `examples/source-command-project` | Package Manifest v1 under `source-command.v1`: a native decimal CLI with bundled `std.int.decimal` imports and explicit file, argv, stdout and stderr capabilities | `semaprax build examples/source-command-project --target native --output /fresh/path/decimal-command`; run the binary from this directory with `digits` → `333333333333333333333333` | [Project Manifest v26](../docs/PROJECT-MANIFEST-V26.md) |
| `examples/spxgrep-project` | Project schema v4 under `useful-data-command.v1`: a `command` entry with a single declared `process.stdout.write` capability | `semaprax test examples/spxgrep-project/semaprax.toml` → `project tests passed`; `run` → `0` | [Project Manifest v4](../docs/PROJECT-MANIFEST-V4.md), [Bounded Stdout Transcript v1](../docs/BOUNDED-STDOUT-TRANSCRIPT-V1.md) |
| `examples/spxgrep-native-command-project` | Project schema v5 under `useful-data-command.v2`: the same command shape with a declared `input` contract and four capabilities | `semaprax test examples/spxgrep-native-command-project/semaprax.toml` → `project tests passed`; `run` → `0` | [Project Manifest v5](../docs/PROJECT-MANIFEST-V5.md) |
| `examples/frame-payload-project` | Project schema v8 under `owned-data-api.v1`: an `SPX1` frame decoder returning owned `Bytes`, `Option<Bytes>` and `Result<Bytes, i64>`, with a nine-case `corpus.json` | `semaprax test examples/frame-payload-project/semaprax.toml` → `project tests passed`; `run` → `0` | [Public Owned Data API v1](../docs/PUBLIC-OWNED-DATA-API-V1.md), and the directory's own [README](frame-payload-project/README.md) |
| `examples/owned-leaf-command-project` | Project v30 under `language-command-io.owned-data.v1`: a flat `string`/`i64` record Vec is sorted, deep-cloned for inspection, replaced and consumed, alongside an explicit stdin/stdout command route | Covered by `v30_owned_leaf_command_example_executes_entry_tests_prepared_and_native_command`; grouped check pending | [Owned leaf collections v1](../docs/OWNED-LEAF-COLLECTIONS-V1.md), and the directory's own [README](owned-leaf-command-project/README.md) |
| `examples/owned-json-command-project` | Project v30 bootstraps `stream-owned-request.v1` from stable-ID schema source, then decodes bounded ASCII identifiers into owned String/record vectors, retires normalized input, sorts, updates and encodes through a native stdin/stdout command | Focused source gate added; grouped current-head check pending | [Application JSON Codecs v1](../docs/APPLICATION-JSON-CODECS-V1.md), and the directory's own [README](owned-json-command-project/README.md) |
| `examples/spxgrep-language-command-project` | Project schema v6 under `language-command-io.v1`: `argv-utf8+stdin-bytes.v1` input read through `arg_utf8` | `semaprax test examples/spxgrep-language-command-project/semaprax.toml` → `project tests passed`; `run` → `0` | [Bounded Language Command I/O v1](../docs/BOUNDED-LANGUAGE-COMMAND-IO-V1.md) |
| `examples/spxgrep-lines-project` | Project schema v7 under `line-command-io.v1`: line-at-a-time filtering with `byte_range` over the same argv/stdin input | `semaprax test examples/spxgrep-lines-project/semaprax.toml` → `project tests passed`; `run` → `0` | [Project Manifest v1](../docs/PROJECT-MANIFEST-V1.md), section "Additive Project Manifest v7 line-command profile" |
| `examples/network-http-project` | Project schema v12 under `network-command-io.v1`: an HTTP/1.1 `GET` composed from effect-gated network operations with an authenticated fixture-only execution lane | `semaprax network-run examples/network-http-project --fixture examples/network-http-project/http.fixture.json` → an `HTTP/1.1 200 OK` response ending in `hello` | [Bounded Language Network I/O v1](../docs/BOUNDED-LANGUAGE-NETWORK-IO-V1.md) |
| `examples/https-project` | Project schema v13 under `https-command-io.v1`: a bounded `https_get` with explicit `network.http` authority and authenticated fixture-v3 replay | `semaprax network-run examples/https-project --fixture examples/https-project/https.fixture.json` → an `HTTP/1.1 200 semaprax` response ending in `ok` | [HTTPS Client I/O v1](../docs/HTTPS-CLIENT-IO-V1.md), [Project Manifest v1](../docs/PROJECT-MANIFEST-V1.md) |
| `examples/rpg-battle-project` | Project schema v1: four modules (`stats`, `combat`, `app`, `tests`), scalar combat with contracts, `while` battle simulation and cross-module `use function` | `semaprax test examples/rpg-battle-project/semaprax.toml` → `project tests passed`; `run` → `42` | [Project Manifest v1](../docs/PROJECT-MANIFEST-V1.md) |
| `examples/analytics-pipeline-project` | Project schema v1: rolling sums, filtered sums, weighted scoring and a multi-stage `process` pipeline over four modules | `semaprax test examples/analytics-pipeline-project/semaprax.toml` → `project tests passed`; `run` → `42` | [Project Manifest v1](../docs/PROJECT-MANIFEST-V1.md) |
| `examples/event-scheduler-project` | Project schema v1: priority scoring, cost scheduling, overdue detection and `while` batch evaluation across `core`, `policy`, `app` | `semaprax test examples/event-scheduler-project/semaprax.toml` → `project tests passed`; `run` → `42` | [Project Manifest v1](../docs/PROJECT-MANIFEST-V1.md) |
| `examples/agent-response-project` | Package Manifest v1 under `useful-data.v1` with a bundled `[dependencies]` edge on `std.data.json.doc`: four modules that validate an agent-style JSON response - structure, bounded depth, trailing bytes and duplicate member names - and render a pull-based structured verdict | `semaprax test examples/agent-response-project/semaprax.toml` → `project tests passed`; `run` → `0` | [Bounded JSON Scanner v1](../docs/BOUNDED-JSON-SCANNER-V1.md), [Standard Library v1](../docs/STANDARD-LIBRARY-V1.md), and the directory's own [README](agent-response-project/README.md) |
| `examples/vector-stats-project` | Package Manifest v1 with four modules on [Owned Bounded Vec v1](../docs/OWNED-BOUNDED-VEC-V1.md): a loop-carried `vec_push<i64>` accumulates a **variable** number of readings into one owned vector, and a second bounded `while` filters them back out through `vec_len`/`vec_get` | `semaprax test examples/vector-stats-project/semaprax.toml` → `project tests passed`; `run` → `0` | [Owned Bounded Vec v1](../docs/OWNED-BOUNDED-VEC-V1.md), and the directory's own [README](vector-stats-project/README.md) |
| `examples/catalog-normalizer-project` | Package Manifest v1 under `owned-data-api.v1` with three modules: one JSON string token decode validity, length bound and ASCII trim per CNORM-012, exercised against the frozen `catalog_normalizer` oracle | `semaprax test examples/catalog-normalizer-project/semaprax.toml` → `project tests passed (5 named cases)`; `run` → `0` | [Catalog Normalizer Oracle V1](../docs/CATALOG-NORMALIZER-ORACLE-V1.md), and the directory's own [README](catalog-normalizer-project/README.md) |
| `examples/offline-repair-project` | Private-host offline repair vertical slice: retained project revision, typed `replace_function_body` change and durable journal replay with zero new dispatches | `semaprax test examples/offline-repair-project/semaprax.toml` → `project tests passed`; `run` → `0` | [Private Host Offline Repair v1](../docs/PRIVATE-HOST-OFFLINE-REPAIR-V1.md) |
| `examples/offline-repair-model-wait-project` | Fixed, credential-free offline repair demonstration using scripted model responses, Copy Observation/Proposal waits and typed repair previews; original source stays unchanged, and the key/store are in-memory fixtures | `cargo run --locked -p semaprax-toolchain -- source-live offline-repair-model-wait` | [Source Model Wait v1](../docs/SOURCE-MODEL-WAIT-V1.md), and the directory's own [README](offline-repair-model-wait-project/README.md) |
| `examples/everyday-agent-project` | **Everyday Agent validation product** (ABI-09A.17) — Package Manifest v1 under `filesystem-io.v3` with bundled `std.fs`/`std.io`/`std.path.value` edges: a typed-filesystem and bounded-JSON manifest review in `src/manifest_json.spx`, plus a source-declared Agent (`everyday.agent`) in `src/agent.spx` admitted through the authenticated Project source set. The two slices are deliberately **not** wired into one Agent-calls-filesystem pipeline; the directory's own README records why, with reproductions | `semaprax test examples/everyday-agent-project` → `project tests passed`; `semaprax check examples/everyday-agent-project/src/agent.spx` → `verified` | The directory's own [README](everyday-agent-project/README.md) |
| `examples/everyday-agent-v2-project` | **Everyday Agent V2 repair subject** — authenticated three-module Project containing a source-declared V2 `Step` Agent that declares the private source-live route's candidate OpenCode provider/model identity. Its committed `target` deliberately returns `0` while a separate manifest test requires `42`; the bounded repair candidate may change only that target and must pass the complete test closure. This deterministic subject supplies no provider authorization, availability, spend, egress, or genuine-project acceptance evidence. | `cargo test --locked -p semaprax --test agent_runtime_v1 everyday_v2_agent` → linked lifecycle admission, committed failure, and passing immutable candidate test closure | [README](everyday-agent-v2-project/README.md), [Source Live CLI v1](../docs/SOURCE-LIVE-CLI-V1.md) |
| `examples/routed-agent-project` | **Routed agent (MR-09/MR-10)** — a source-declared agent with two host-approved deployment profiles of one semantic definition (`deployments/fast.json`, `deployments/strong.json`) and a host routing configuration (`routing.json`) with an operator pin and an experimental decision provider. Rules mode, the pin and a deterministic fixture decision invoker each run through `start_routed_task` and the durable policy kernel; a two-turn `RoutedSession` re-routes at the durable turn boundary. Offline fixture adapters only: no live provider, availability or billing evidence. | `cargo test --locked -p semaprax --test agent_runtime_v1 routed_agent_example` → three routed tasks settle and two session turns route `fast` then `strong` | [README](routed-agent-project/README.md), [Runtime model routing v1](../docs/RUNTIME-MODEL-ROUTING-V1.md) |
| `examples/support-routing-project` | **Runtime agent selection (MR-11)** — an incoming support request routed to one of two approved specialist agents through `choice-select/v1`: a configured specialist registry (`specialists.json`) over two approved deployment profiles, exhaustive `ChoiceOutcome` dispatch, `authorize_specialist_choice` recheck, then one `RoutedSession` specialist turn. Abstention and an unsupported adapter go to an explicit human queue. Deterministic `FixtureChoiceInvoker` only: no live inference | `cargo test --locked -p semaprax --test agent_runtime_v1 choice_examples::support` → billing and technical tickets dispatch to their profiles, the unclear and injection tickets abstain; `routing_e2e_lane` runs config → negotiation → selection → authorized dispatch → report → resume | [README](support-routing-project/README.md), [Runtime model routing v1](../docs/RUNTIME-MODEL-ROUTING-V1.md) |
| `examples/tool-choice-project` | **Runtime tool selection (MR-11)** — one of two granted read-only tools (`kb.search`, `kb.status`) selected through the same adapter contract, from the bound deployment's own grants (`granted_tool_options`), authorized with argument validation (`authorize_tool_choice`) and executed through the deployment's Runtime v1 agent. Fabricated tool ids, command strings and smuggled arguments never execute | `cargo test --locked -p semaprax --test agent_runtime_v1 choice_examples::tool` → each request executes only its authorized tool; the greeting abstains | [README](tool-choice-project/README.md), [Runtime model routing v1](../docs/RUNTIME-MODEL-ROUTING-V1.md) |
| `examples/harness-phase-routing` | **Development-domain counterpart (MR-08/MR-14)** — a `semaprax.harness.toml` with `[routing]` and `[routing.phase.plan|implement|review]` tables that name logical models only; no endpoint, credential or machine path. Compare with `examples/routed-agent-project` (runtime deployment-profile routing) | `cargo test --locked -p semaprax-harness --test harness_v1 mr14_phase_routing_example` → each phase routes with an explained route | [Harness workflow v1](../docs/HARNESS-WORKFLOW-V1.md), [Harness decision v1](../docs/HARNESS-DECISION-V1.md) |
| `examples/apex-supply-chain` | **Maturity showcase** — Project schema v1 with 9 modules, 30+ scalar functions, `requires` contracts and `while` optimization across demand, inventory, routing, pricing, risk, optimization and finance; 11 `web_exports` and 4 named test cases | `semaprax test examples/apex-supply-chain/semaprax.toml` → `project tests passed (4 named cases)`; `run` → `42` | [Project Manifest v1](../docs/PROJECT-MANIFEST-V1.md) |
| `examples/task-service-project` | **Reference application** — Package Manifest v1 under `useful-data.v1` with bundled `[dependencies]` edges on `std.auth` and `std.jobs`: register/log in/create-update a domain record/enqueue-complete a background job/query status/log out, plus row-level unauthorized rejection and invalid-input rejection, in deterministic fixture mode | `semaprax test examples/task-service-project` → `project tests passed`; `run` → `0` | [Authentication and Sessions v1](../docs/AUTHENTICATION-SESSIONS-V1.md), [Durable Jobs v1](../docs/DURABLE-JOBS-V1.md), and the directory's own [README](task-service-project/README.md) |
| `examples/job-service-project` | **Durable-job reference service** — Package Manifest v1 under `nested-owned-record-api.v1` with a bundled `std.jobs` dependency, an authored `ReportJob` payload, and a checked source handler that the host `JobRuntime` executes through the retained-call seam; the ordinary entry remains an authority-free deterministic anchor | `semaprax test examples/job-service-project` → `project tests passed`; `run` → `0`; `cargo test --locked -p semaprax --test useful_data job_service_project` exercises the separate host-runtime path | [Durable Jobs v1](../docs/DURABLE-JOBS-V1.md), and the directory's own [README](job-service-project/README.md) |

The last two projects both bind a borrowed `str` local from `arg_utf8`, so they
are the two examples that exercise the invocation-owned argument arena from the
command line. `run` executes each project's `main`, not its `command` entry;
the argv/stdin command entry itself is driven by
`cargo test --locked -p semaprax --test project` (modules
`language_command_native`, `line_command_native`, `command_argument_borrow`) and
`cargo test --locked -p semaprax --test useful_data` (module
`line_filter_project_v7`). [Completion matrix](../docs/COMPLETION-MATRIX.md)
owns the status of these profiles.

## Law packs

| Example | Teaches | Command (observed) | Reference |
| --- | --- | --- | --- |
| `examples/law-packs` | Checked money/state source with exact debit, credit, conservation, and insufficient-funds clauses; the separate installed-Z3 test proves selected clauses under its finite profile | `semaprax check examples/law-packs/money-state.spx` | [Law packs](law-packs/README.md), [Finite Structured Law v1](../docs/FINITE-STRUCTURED-LAW-V1.md) |

## RI-13 real-application gates

These are locked, offline generated-consumer examples. Their own READMEs own
the exact commands and limits. The combination harness retains one receipt
across all three paths while preserving the separate source-profile boundary.

| Example | Teaches | Command | Reference |
| --- | --- | --- | --- |
| `examples/ri13-m1-regex-url` | One held Project selecting Regex and Url imports, rendered as separate generated Rust/C owner carriers and linked into one consumer | Run `prepare`, then `consumer`, under their committed locks | [M1 README](ri13-m1-regex-url/README.md) |
| `examples/ri13-m2-record-iterator` | Generated Serde record mirrors plus `Fn`/`FnMut` callback adapters running under Rust `Iterator` | Run `prepare`, then `consumer`, under its committed lock | [M2 README](ri13-m2-record-iterator/README.md) |
| `examples/ri13-m3-local-http` | A generated checked source Future registered against caller-owned Tokio and reqwest | Run `prepare`, then `consumer`, under its committed lock | [M3 README](ri13-m3-local-http/README.md) |
| `examples/ri13-combined-app` | One reproducible receipt across the three actual generated consumers, with build time, M3 route timing, and M3 allocator requests kept separate | `CLANG=/usr/bin/clang python3 examples/ri13-combined-app/measure.py --fresh-target --output /tmp/ri13.json` | [Combination gate](ri13-combined-app/README.md) |

## Rust tools

Run these examples from the repository root. Replace the uppercase arguments
with paths and values for your input.

| Source | What it does | Command |
| --- | --- | --- |
| [Mobile bindings](mobile-bindings/README.md) | Generate typed Swift and Kotlin callers for selected checked scalar functions. | `cargo run --example mobile-bindings -- generate FILE DIRECTORY ID` |
| `examples/brace_preview.rs` | Preview a missing final brace as JSON without editing the source. Add `--verify REPORT` to replay a saved preview. | `cargo run --example brace_preview -- FILE` |
| `examples/diagnostic_sarif.rs` | Emit a SARIF 2.1.0 report for one source file. | `cargo run --example diagnostic_sarif -- FILE` |
| `examples/property_witness.rs` | Reduce a property counterexample or replay it with `--verify REPORT`. The JUnit formatter lives in `examples/property_witness/junit.rs`. | `cargo run --example property_witness -- FILE ID` |
| `examples/strict_delta.rs` | Compare two retained checks of one postcondition over newline-delimited JSON. Use absolute paths for the manifest and Z3 executable. | `cargo run --example strict_delta -- MANIFEST Z3 VERSION LAW SOURCE DECLARATION INDEX` |

## Target and host projections

These directories are not programs to run. Each is a committed host-side
consumer or shell that expects a *generated* package next to it, and the
generated output is deliberately not committed. Build the package first, then
run the consumer with its own toolchain. Each directory carries the exact
commands; this table says which toolchain is needed and links there.

| Example | Teaches | Command (observed) | Reference |
| --- | --- | --- | --- |
| `examples/calculator-web` | A browser shell that calls the generated scalar package by stable ID and renders normalized semantic failures | Standalone CLI is enough: `semaprax build examples/calculator-project/semaprax.toml --target web -o /absolute/out/web` → `built project web package …`. Then follow the directory's [README](calculator-web/README.md) | [Wasm Scalar Exports v1](../docs/WASM-SCALAR-EXPORTS-V1.md) |
| `examples/webapp` | Workboard generates a task tracker’s browser UI and local server from one source file | `semaprax webapp examples/webapp/workboard.spx -o /absolute/out/app` | [Workboard](webapp/README.md) |
| `examples/calculator-rust` | Three separate Cargo consumers of a generated safe-Rust SDK: direct exports, a host-implemented callback, and the six Project exports | Cargo-driven, not a `semaprax` subcommand; the setup package and its environment variables are in the directory's [README](calculator-rust/README.md). `examples/calculator-rust/callback.spx` itself checks (`semaprax check examples/calculator-rust/callback.spx`), but `run` reports `error[SPX-B103]: native Rust imports are unavailable for the ordinary native target` | [Native Rust Interop v1](../docs/NATIVE-RUST-INTEROP-V1.md) |
| `examples/owned-data-rust` | A Rust consumer of three owned-byte exports from one SEMAPRAX file | Use `semaprax-native-rust-sdk preview-owned` and `owned`, then run the [consumer offline](owned-data-rust/README.md) | [Standalone owned-data SDK](../docs/NATIVE-RUST-INTEROP-V1.md#standalone-owned-data-from-stdin) |
| `examples/frame-payload-web` | A Node and browser npm consumer that pins stable-ID access through `runtime.functions[...]` and replays the shared corpus | Use the private `semaprax-full` for the `--target npm` route the directory's [README](frame-payload-web/README.md) documents. The standalone CLI does emit something for this manifest — `semaprax build examples/frame-payload-project/semaprax.toml --target npm -o /absolute/out/npm` → `built Project v2 npm package …` — but that output announces itself as a Project v2 package, not the Project v8 owned-data package this consumer reads | [Public Owned Data API v1](../docs/PUBLIC-OWNED-DATA-API-V1.md) |
| `examples/frame-payload-rust` | A safe-Rust consumer of the generated owned-data SDK, reading the same corpus through Serde | Needs the private `semaprax-full`: the standalone CLI answers `build --target rust is unavailable in the standalone crates.io package; use the unpublished semaprax-full toolchain CLI`. Commands are in the directory's [README](frame-payload-rust/README.md) | [Public Owned Data API v1](../docs/PUBLIC-OWNED-DATA-API-V1.md) |
| `examples/embedding-api` | A standalone Rust consumer of the public `semaprax::embedding_api` facade, covering checked source, canonical formatting, graph rendering, warnings, malformed input and API-major refusal | `cargo run --locked --offline` from the directory; see its [README](embedding-api/README.md) | [Embedding API v1](../docs/EMBEDDING-API-V1.md) |

## Semantic change input

| Example | Teaches | Command (observed) | Reference |
| --- | --- | --- | --- |
| `examples/rename.spatch` | A three-line semantic patch that renames `math.add` in `examples/meaning.spx` and requires no new effects | Read-only preview: `semaprax impact examples/meaning.spx examples/rename.spatch`. As committed it fails closed with `error[SPX-G409]: stale semantic patch: expected graph GRAPH_REVISION, current graph sha256:42aeae…` — its first line tells you to substitute the current revision, which `semaprax check examples/meaning.spx` prints. With the real revision substituted into a copy of the patch, `impact` emits a `semaprax.semantic-impact.v1` document whose `source_consumers` list names the `math.add` declaration and its one reference site in `app.main` | [Semantic Patch v2](../docs/SEMANTIC-PATCH-V2.md) |

Patch application (`semaprax patch`) rewrites the file you pass it. Copy
`examples/meaning.spx` somewhere else before trying it, so the committed
example stays canonical for `tests/examples.rs`.

## Keeping this index honest

`tests/examples.rs` carries a `readme_index` module that fails if a committed
example is missing from this file, or if this file names a path under
`examples` or a relative link that does not resolve:

```sh
cargo test --locked -p semaprax --test examples
```

Add a row here in the same change that adds an example.

## Source successors awaiting qualification

These entries retain authored sources and regression corpora. Their individual
setup guides describe required generation and installation steps; this index
makes no new execution claim.

| Example | Subject | Setup and status |
| --- | --- | --- |
| `examples/catalog-scoped-record-successor` | Typed Catalog records, stable owned sorting, and scoped field reads | [Guide](catalog-scoped-record-successor/README.md); application qualification pending |
| `examples/collection-record-order` | Stable ordering and consuming traversal of owned record rows | [Guide](collection-record-order/README.md) |
| `examples/inventory-field-update` | Scalar `count` and `active` updates in owned record vectors | [Guide](inventory-field-update/README.md); execution qualification pending |
| `examples/nested-order-json-project` | Finite nested owned-data request decoder | [Guide](nested-order-json-project/README.md); current-head execution pending |
| `examples/nested-scheduler-json-project` | Bounded nested scheduler request decoder and owned job rows | [Guide](nested-scheduler-json-project/README.md); source-only preparation, execution pending |
| `examples/shiftsim-typed-record-successor` | Named scheduler records and borrowed vector reads | [Guide](shiftsim-typed-record-successor/README.md); source successor |
| `examples/stream-nested-order-json-project` | Streamed finite nested requests | [Guide](stream-nested-order-json-project/README.md); current-head execution pending |
| `examples/stream-utf8-owned-json-project` | Streamed UTF-8 owned request decoding and encoding | [Guide](stream-utf8-owned-json-project/README.md) |
