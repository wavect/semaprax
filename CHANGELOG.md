## Check whether a recursive contract determines the answer

- Combine [variant induction and result uniqueness](scripts/graph_review/VERIFY-CONTRACTS.md#unique-results-after-induction)
  to check two proposed answers without expanding recursive calls.
  The [countdown example](benchmarks/cross-language-v1/rattle/README.md#recursive-answers)
  exposes a weaker guarantee with the same source token count (#3711–#3713).
- [Signed division proofs](scripts/graph_review/BODY_PROOF.md) use comparisons
  for dividends of 1 and −1 while retaining all operand checks (#3714).

## Match cases in inline Rust contracts

- Write [guarded cases](crates/semaprax-inline/README.md#match-cases-in-a-contract)
  in `requires` and `ensures`. The [proof example](scripts/graph_review/VERIFY-CONTRACTS.md#match-predicates-in-rust)
  catches a one-value error at a range endpoint (#3709, #3710).

## Check a Web submission after losing the reply

- The generated browser and [Rust client](docs/WEBAPP-CLIENT-V1.md#create-once-from-rust)
  can [check a create ticket](docs/WEBAPP-PROJECTION-V3.md#check-a-submission-without-resending-it)
  without repeating the write. A pending request can still commit after
  a negative check (#3706–#3708).

## Check signed bounds across Rust and SEMAPRAX

- [Inline methods](crates/semaprax-inline/README.md#bound-a-signed-value)
  and the native scalar SDK now support signed minimum, maximum and
  checked magnitude. The graph verifier proves saturation and variable
  clamps and replays incorrect cutoffs (#3700–#3702, #3704, #3705).
- [Choose the countdown parameters](scripts/graph_review/VERIFY-CONTRACTS.md#choose-the-countdown-parameters)
  with `--rank-prefix` to prove recursion that carries unrelated signed
  data. The default still checks every signed coordinate (#3703).

## Verify grouped cases in variant matches

- [Contract verification](scripts/graph_review/VERIFY-CONTRACTS.md#group-cases-under-one-guard)
  now handles payload-free alternatives and guarded wildcards for local
  Copy variants and calls. The classifier used 211 source tokens with a
  shared guard and 226 with separate arms. A wrong second arm produced
  a replayable postcondition failure (#3687–#3689).

## Sign out one Web session from Rust

- Generated `--sessions` writers can call `end_current` to end only the
  displayed session. Readers and writers can [check a session deadline](docs/WEBAPP-CLIENT-V1.md#check-the-session-deadline-in-rust)
  and attach the matching pin before dispatch. The caller still manages
  cookies, CSRF, account checks and elapsed time (#3685, #3686).

## Clear private Web views at session expiry

- A signed-in session lookup now includes its remaining lifetime.
  [Open tabs](docs/WEBAPP-PROJECTION-V3.md#expiry-in-an-open-tab)
  discard private rows and drafts at the deadline and offer a session
  check. Regenerate and deploy the server and browser together. A suspended
  tab may clear late (#3682–#3684).

## Match one-sided integer ranges in Rust

- [Inline matches](crates/semaprax-inline/README.md#match-a-range)
  accept `..end`, `..=end` and `start..`. The linked classifier checks
  both signed extremes. A [contract check](scripts/graph_review/VERIFY-CONTRACTS.md#signed-range-matches)
  catches a one-character endpoint edit at zero (#3680, #3681).

## Prove and accelerate countdowns with fixed increments

- Checked native folds can now skip repeated modular updates that add
  a nonnegative literal. The [graph checker](scripts/graph_review/FOLD-PROOF.md)
  independently derives the result. A [comparison with Bend](docs/BEND2-REVIEW.md#fixed-increments-on-both-compilers)
  checks the same two folds, serial and paired (#3677–#3679).

## Clear private Web views when a session changes in another tab

- [Account apps](docs/WEBAPP-PROJECTION-V3.md#clear-private-views-across-tabs)
  now ask other open tabs to check their session after a browser login,
  logout or password change. This discards unsaved drafts. Delivery is
  best effort. The browser never retries a write on receipt (#3674–#3676).

## Reuse a match result inside Rust

- [Bind a match to a local](crates/semaprax-inline/README.md#reuse-a-match-result)
  in `semaprax!` and use the result in later statements. Computed selectors
  run once. A linked Rust example checks callback order and a second
  [example](scripts/graph_review/VERIFY-CONTRACTS.md#match-results-in-local-bindings)
  proves the score for every signed input (#3672, #3673).

## Check whether a contract determines a variant result

- [Verify a unique answer](scripts/graph_review/VERIFY-CONTRACTS.md#check-for-a-second-variant-answer)
  with `--unique-result ID`. The checker found that both None and Some(0)
  meet the example contract at zero. Adding five source tokens made the
  answer unique across the full signed input range (#3670, #3671).

## Compare a wide countdown with Bend

- [Four matched programs](docs/BEND2-REVIEW.md#the-same-wide-countdown-on-both-compilers)
  returned the same answer across 36 executions. On arm64 macOS,
  SEMAPRAX used 126 tokens and 2.510 ms median in the serial case
  versus 174 tokens and 89.163 ms for Bend. The token comparison now
  checks the complete sample inventory before reporting (#3668, #3669).

## Specialize wider checked countdowns

- The native C11 emitter now handles [wide countdown products](docs/BEND2-REVIEW.md#wide-countdown-products)
  when each source step fits in signed 64 bits. The two-fold example
  with a 48-bit modulus took 2.357 ms median versus 80.898 ms on the
  earlier local build. Direct signed iteration and both first-step
  overflow cases passed (#3666, #3667).

## Reduce repeat Web transfers

- Start the generated server with [`--revalidate-assets`](docs/WEBAPP-PROJECTION-V1.md#revalidate-fixed-assets-on-each-visit)
  to reuse unchanged scripts and CSS after a server check. Flags with
  client rendering and Brotli used 1,891 body bytes on reload versus
  33,512 on first load. HTML, schema and API responses keep `no-store`
  (#3664, #3665).

## Match signed intervals inside Rust

- [Bounded ranges](crates/semaprax-inline/README.md#match-a-range) support
  inclusive or exclusive upper limits, alternatives and guards. Five HTTP
  status bands took 82 tokens versus 104 for the equivalent conditional
  chain with identical emitted source and SDK API (#3662, #3663).

## Match computed values in inline Rust

- [Match a callback or calculation](crates/semaprax-inline/README.md#match-a-computed-value)
  directly in `semaprax!`. The selector runs once before any guard.
  [Check a pure classifier](scripts/graph_review/VERIFY-CONTRACTS.md#computed-scalar-matches)
  across the full signed word domain and replay a selector edit
  (#3660, #3661).

## Compare countdown results and guarantees

- [Review a fixed countdown](scripts/graph_review/REFINEMENT.md#review-affine-countdowns)
  with `--affine`. Prove a unique answer across 32-bit seeds or check
  which changes to a helper alter a caller's return. Concrete examples
  still require direct iteration and interpreter replay (#3658, #3659).

## Reduce browser asset transfer

- Generated servers now offer Brotli when requested for the three
  fixed browser assets. [Flags measurements](platform-tests/webapp-browser-v1/README.md#cold-dashboard-transfer)
  include the complete set of response bodies in both dashboard modes
  (#3656, #3657).

## Serve a Web dashboard in the first HTML response

- [Dispatch](examples/webapp/dispatch.spx) shows shipment stages and
  checked parcel weights before browser scripts run. Enable
  [`--render-dashboard`](docs/WEBAPP-VIEWS-V1.md#render-the-initial-dashboard-on-the-server)
  for apps without accounts. The browser checks both deployment digests
  and reuses a matching dashboard without a second request (#3654, #3655).

## Require a ticket for each Web create

- After upgrading clients, add [`--require-create-ticket`](docs/WEBAPP-PROJECTION-V3.md#require-a-create-ticket)
  to the server command. The generated browser and typed Rust ticket
  builder support this policy. Collection POSTs without a ticket still
  work by default (#3653).

## Shorter review results

- Request [a verdict](scripts/graph_review/REFINEMENT.md#request-only-a-verdict)
  for a comparison or ambiguity audit with `--verdict`. The output
  retains unresolved queries and the full receipt digest (#3652).

## Review contracts directly in Rust files

- [Compare embedded modules](scripts/graph_review/REFINEMENT.md#review-embedded-semaprax-in-rust)
  or demonstrate a second permitted result from one Rust file. Replay
  checks the host even when only a Rust comment changed (#3649, #3650).
- The inline proof regression now checks a signed shift, a replayed
  postcondition failure and malformed syntax separately (#3651).

## Compare signed word contracts

- [Compare a helper call inside a shift](scripts/graph_review/REFINEMENT.md#compare-bitwise-results)
  with `--calls --bitwise`. Check one source with `--source FILE --bitwise`.
  Standalone body proofs distinguish invalid counts from failures in
  the operands (#3645–#3647).
- [Prove the longest matching prefix](docs/RATTLE-TWENTY-EIGHTH-REVIEW.md#eight-byte-words)
  for two distinct 64-bit patterns. A private implementation demonstrates
  the shorter answer permitted by dropping one guarantee (#3648).

## Use checked shifts in Rust

- [Pack a byte from safe Rust](examples/calculator-rust/inline-functions/shift.rs)
  with `<<`, `>>`, `~` and `i64_ushr` inside `semaprax!`. The native SDK
  uses semantic code 7 for an invalid shift count. Regenerate both sides
  of the bridge together (#3643, #3644).

## Prove packed word operations

- [Verify a byte replacement](scripts/graph_review/VERIFY-CONTRACTS.md#scalar-word-helpers)
  with checked shifts and complement. Scalar call and induction proofs now
  cover all seven word operations and replay invalid shift counts against
  the interpreter (#3641, #3642).

## Recover an interrupted Web edit

- [Compare a submitted edit](docs/WEBAPP-PROJECTION-V3.md#review-a-write-after-an-interrupted-request)
  with stored values without losing later typing or sending another write.
  Unconfirmed account updates clear the password and discard the editor
  before the browser checks the session again (#3639, #3640).

## Guarded dispatch in inline Rust

- [Group cases and guard them](crates/semaprax-inline/README.md#dispatch-on-a-scalar)
  inside `semaprax!`. A matching group evaluates its guard once. A false
  guard allows the next arm to run. A failed callback stops the call (#3638).

## Prove inline SEMAPRAX

- [Check embedded scalar contracts](scripts/graph_review/VERIFY-CONTRACTS.md#prove-semaprax-inside-a-rust-file)
  directly from a Rust file. Receipts bind the entire file, the admitted
  SEMAPRAX source and the selected tools. Contracted pure shorthand now
  specifies the generated entry’s zero return (#3637).

## Scalar match proofs

- [Verify a guarded match](scripts/graph_review/VERIFY-CONTRACTS.md#guarded-scalar-matches)
  across direct calls and recursion. The standalone proof commands also
  handle signed word operations in these expressions (#3634, #3635).
- If Z3 returns unknown, the scalar call checker can [recheck an admitted
  input](scripts/graph_review/CALL_PROOF.md#recheck-an-admitted-input) and
  confirm a failure through the interpreter (#3636).

## Scalar dispatch in Rust

- [Match a callback result](crates/semaprax-inline/README.md#dispatch-on-a-scalar)
  inside `semaprax!` with integer or boolean cases and a fallback. Only
  the chosen arm runs. Editor locations follow nested cases (#3633).

## Web create retries

- [Return to a draft](docs/WEBAPP-PROJECTION-V3.md#one-create-per-draft)
  after a lost reply without creating the same row twice. The generated
  browser retains a single-use ticket for that draft (#3631).
- [Rust clients](docs/WEBAPP-CLIENT-V1.md#create-once-from-rust) can
  keep the typed ticket with the draft and send it through synchronous
  and asynchronous transports (#3632).

## Contracts on bounded loops

- The [module verifier](scripts/graph_review/VERIFY-CONTRACTS.md#bounded-affine-loops)
  now checks preconditions, loop results and caller guarantees for
  bounded affine countdowns. A refutation requires concrete replay (#3629).
- [Native folds](docs/BEND2-REVIEW.md#keeping-contracts-on-the-optimized-loop)
  retain the guarded optimization with scalar contracts. Precondition
  failures skip the calculation and failed guarantees prevent result
  publication (#3630).

## Exact fold results

- The unmetered native compiler now [specializes bounded affine folds](docs/BEND2-REVIEW.md#specializing-the-same-two-folds)
  when it can rule out signed overflow. Tracing and out-of-range seeds
  keep the checked loop (#3628).
- [Prove the result of a scalar countdown](scripts/graph_review/FOLD-PROOF.md)
  for every seed in its residue interval. The checker rejects possible
  signed overflow and can replay a saved proof (#3627).

## Parallel countdown folds

- Use [`parallel`](docs/SCOPED-PAIR-V1.md#bounded-countdown-folds) to
  compute two independent fixed-length scalar folds. Each child has its
  own counter and accumulator. The native emitter rechecks both loops
  before dispatching and preserves left-first failure order (#3625).

## Contract verdicts for agents

- Use [`--verdict`](scripts/graph_review/VERIFY-CONTRACTS.md#request-a-small-verdict)
  to identify unproved functions and templates without reading every
  obligation. Two recursive proofs took 120 response tokens (#3624).

## Native countdown loops

- The native C11 emitter now generates two checked steps per loop for
  [small scalar countdown folds](docs/BEND2-REVIEW.md#automatic-lowering-of-scalar-countdown-folds).
  Both word examples ran in about half the time on the measured arm64 Mac
  with unchanged source and executable size (#3620, #3621, #3622).

## Induction over bitwise expressions

- [Prove recursive scalar functions](scripts/graph_review/INDUCTION.md)
  with the standalone command and the module checker. Both check calls
  inside bitwise expressions and replay concrete failures (#3623).

- State exact masked results in recursive scalar contracts. The verifier
  checks the summary on every admitted input and rejects references to
  the result inside its own definition (#3619).

- [Verify a recursive scalar body](scripts/graph_review/VERIFY-CONTRACTS.md#scalar-word-helpers)
  with AND, OR or XOR. User calls inside the operands still require
  verified dependencies and strict descent on recursive edges (#3618).

## Bitwise expressions in Rust

- [Use signed AND, OR and XOR](examples/calculator-rust/inline-functions/word.rs)
  in an inline SEMAPRAX function. The native SDK checks both operands,
  preserves the first failure and accounts for nested Rust calls (#3615, #3617).

## Web account sessions

- [End other sessions](docs/WEBAPP-PROJECTION-V3.md#review-and-end-all-sessions)
  from the generated browser or Rust writer client. The current cookie
  keeps its original expiry. Other accounts stay signed in (#3616).

## Contracts across word helpers

- [Verify a scalar module](scripts/graph_review/VERIFY-CONTRACTS.md#scalar-word-helpers)
  that calls helpers using signed AND, OR and XOR. A failed nested
  guarantee now carries the interpreter trace through the caller (#3611).

## Bitwise contract comparisons

- [Compare masked results](scripts/graph_review/REFINEMENT.md#compare-bitwise-results)
  with `refinement.py --bitwise`. Check whether the candidate permits
  extra answers or actually returns a different value. Replay verifies
  concrete witnesses against the checked graphs and interpreter (#3609).

## Logarithmic skip-ahead

- [Jump to the final value](docs/STANDARD-LIBRARY-V1.md#skipping-steps)
  of a low-word affine recurrence with `advance_affine_u32`. The existing
  `std.random.advance` also skips ahead in logarithmic time while keeping
  its seed and step bounds (#3607, #3608).

## Bitwise body proofs

- The [standalone body checker](scripts/graph_review/BODY_PROOF.md#checked-bitwise-arithmetic)
  can now prove checked calculations with signed 64-bit AND, OR and XOR.
  A live regression proves the standard multiply-add against a separate
  32-bit specification (#3606).

## Low-word multiply-add

- [`std.num.overflow.wrapping_mul_add_u32`](docs/STANDARD-LIBRARY-V1.md#low-word-multiply-add)
  computes the low 32 bits of a product plus an addend for any three
  signed `i64` inputs, including inputs whose full product overflows (#3604).

## Batch contract verification

- [Verify two to sixteen independent modules](scripts/graph_review/VERIFY-CONTRACTS.md#check-independent-files-together)
  with one graph request. The batch preserves individual witnesses,
  shares tool identities and rechecks every input on replay (#3603).

## Multi-field induction

- The opt-in [contract checker](scripts/graph_review/VERIFY-CONTRACTS.md#induction-over-variant-payloads)
  now proves nested countdowns over flat Copy variants, including
  mutually recursive steps. Constant signed offsets use direct overflow
  bounds. See the [proof comparison and limits](docs/RECURSION-COMPARISON.md)
  for the evidence (#3601, #3602).

## Inline Rust preview memory

- `semaprax-inline preview --source` and `--bindings` now drain unused
  SDK reports without retaining them. Both still require the SDK to
  accept the complete input before publishing output (#3600).

## Web deployment checks

- Generated HTTP and HTTPS servers can [require the deployed projection](docs/WEBAPP-PROJECTION-V3.md#require-the-deployed-projection)
  with `--require-projection`. Upgrade API callers first. The browser
  sends the digest automatically. Rust clients opt in with
  `--pin-projection` (#3599).

## Pairwise checks on Web writes

- A live edit now checks only pairs containing the changed row. On 1,024
  [bookings](platform-tests/webapp-browser-v1/README.md#pairwise-checks-on-live-writes)
  the median successful edit took 15.18 ms locally, down from 56.17 ms.
  Startup, migration and recovery still check all pairs (#3597).

## Web session enforcement

- Account apps can [require the displayed session](docs/WEBAPP-PROJECTION-V3.md#require-a-session-pin)
  for reads, writes and sign-out with `--require-session-pin`. Upgrade
  clients first. The default stays compatible with existing clients (#3595).
- Rust clients generated with `--sessions` can
  [attach a pin](docs/WEBAPP-CLIENT-V1.md#bind-an-outgoing-request-to-a-session)
  using `outgoing.with_session(pin)?`. A conflicting pin fails locally (#3596).

## Inline SEMAPRAX in Rust libraries

- Use `pub mod` or `pub(crate) mod` in `semaprax!` to choose which Rust
  callers can access a module. Existing modules stay private (#3593).
- [Create a library and caller](crates/semaprax-inline/README.md#share-the-module-through-a-rust-library)
  with `semaprax-inline new my-library --helper PATH --library`. The library
  binds a Rust callback. The binary supplies the runtime grant (#3594).

## Required row guards in Web apps

- Start the generated server with
  [`--require-row-guards`](docs/WEBAPP-PROJECTION-V3.md#require-row-guards)
  to reject unguarded edits, deletes and actions. The browser detects the
  policy and locks the action checkbox. The default stays optional (#3592).

## Rust error propagation for owned calls

- Use [`?` with inline sessions and free functions](crates/semaprax-inline/README.md#return-optional-bytes-or-a-domain-error)
  in apps returning boxed Rust errors. Call failures retain their concrete
  type. Domain errors remain part of the return value (#3591).

## Web lists sorted by aggregates

- [Project windows](platform-tests/webapp-browser-v1/README.md#project-windows-sorted-by-expenses)
  retain only the requested prefix of ranked candidates after reducing
  child rows. The first page keeps at most 25 candidates (#3590).

## Review Web migrations before deployment

- Plans show enum edits and count changed values in retained fields (#3588).
  Offline migration failures give a JSON code and recovery hint without
  exposing paths or row values (#3589).
- [Rehearse a schema change](docs/WEBAPP-PROJECTION-V3.md#migrate-to-a-fresh-directory)
  from a session-free backup with `--plan-migration`. Use `--migrate-from`
  to repeat the checks and write the reviewed result to a fresh directory.
  The original data and backup remain unchanged (#3587).

## Standalone UTF-8 Rust SDKs

- In an inline `owned;` block, [return a Rust string](crates/semaprax-inline/README.md#return-checked-utf-8-text)
  from a literal or a direct call. Both free functions and session methods
  preserve embedded NUL and Unicode (#3586).
- [Preview or build a Rust SDK](docs/NATIVE-RUST-INTEROP-V1.md#standalone-utf-8-results-from-stdin)
  with checked `String` results alongside byte vectors and scalars. The
  separate UTF-8 commands preserve the v8 byte interface (#3585).

## Password changes in generated Web apps

- Rust clients generated with `--sessions` can call
  [`change_password`](docs/WEBAPP-CLIENT-V1.md#manage-sessions-from-rust)
  in write mode. A committed change with a mirror failure returns
  `Error::PasswordChanged` so clients can avoid replaying the request (#3584).
- Operators can enable `--self-service-password` so signed-in users can
  change their own password from **Sessions**. Each change verifies the
  current password and ends all sessions for that account (#3582).
- Account passwords accept supplementary Unicode characters. An isolated
  surrogate can no longer match the replacement character during login (#3583).

## Shared Rust state in inline callbacks

- [Borrow one host](crates/semaprax-inline/README.md#share-mutable-host-state-across-callbacks)
  with `state crate::Host;` and `connect(&mut host, grants)`. Rust checks
  exclusive access across the connected methods and closures. Only the local
  bindings report includes the host type (#3581).

## Computed Web table columns

- [Sorting by a computed field](docs/WEBAPP-PROJECTION-V2.md#read-a-browser-list-page)
  on an entity without rollups keeps only the best rows through the requested
  page. Equal keys and failures retain collection order (#3580).

## Web form progress

- [Create and Save](docs/WEBAPP-PROJECTION-V3.md#pending-operations)
  now disable the submitted fields while the browser waits. Failed saves
  that leave the draft open restore editing (#3579).

## Inline Rust diagnostics and builder I/O

- [Editor diagnostics](crates/semaprax-inline/README.md#preview-the-inline-rust-api)
  locate authored tokens inside `Some`, `Ok` and `Err` payloads (#3577).
  Cargo drains both builder outputs during source transfer and bounds the
  diagnostic bytes retained by both build and preview (#3578).

## Optional and fallible bytes in inline Rust

- [Return optional bytes or a domain error](crates/semaprax-inline/README.md#return-optional-bytes-or-a-domain-error)
  from an inline `owned;` function. A Rust caller can use `?` to propagate
  the native call error and handle `None` or `Err(code)` separately (#3576).

## Offline Web recovery

- Generated servers print the SHA-256 of each exported snapshot. Use
  [offline restore](docs/WEBAPP-PROJECTION-V3.md#restore-a-private-copy)
  to check the saved digest and restore into a fresh directory without
  starting a writer in the backup (#3573).

- Recovery checks audit fields, password redaction and missing credentials
  for surviving accounts with password changes (#3574). Startup refuses
  malformed UTF-8 in stored records before serving them (#3575).

## Bounded Rust page decoding

- [Rust Web clients](docs/WEBAPP-CLIENT-V1.md#read-a-page-from-rust)
  reject excess rows before decoding them, using the requested cursor
  limit or 25 rows for a window. No new dependencies are required (#3488).

## Rust callback templates with named inputs

- Use `--rust-named` with `preview` or `preview-project` to
  [generate editable callbacks](examples/calculator-rust/README.md#generate-callbacks-with-named-inputs)
  with typed field reads, even when import names collide (#3484).

## Named arguments for Rust callbacks

- [Read import parameters by name](examples/calculator-rust/README.md#read-callback-arguments-by-name)
  with `callback_args` in non-indexed scalar SDKs. Closures can borrow
  shared state. Renaming a parameter changes its Rust field name (#3483).

## Review conflicting Web edits

- After a stale save on a non-account form, choose
  [Compare changes](docs/WEBAPP-PROJECTION-V1.md#output) to see which
  stored values changed since you opened the row. The comparison keeps
  your draft and never retries the save (#3482).

## Web command option handling

- A missing title or output path before a Web option now exits with
  status 2. Previously, `-o --rust-client` could write an application
  into a directory named `--rust-client` (#3481).

## Compact Rust Web API reference

- [Look up Rust names](docs/WEBAPP-CLIENT-V1.md#look-up-rust-names)
  with `semaprax webapp app.spx --rust-api`. Add `--entity task` to see
  the selected types, filters, computed fields and action inputs (#3480).

## Native Rust calls with named arguments

- [Name the operands of an export](examples/calculator-rust/README.md#pass-arguments-by-name)
  in a source or Project scalar SDK. Named calls check crossing capacity
  before dispatch. Parameter renames change the corresponding Rust fields (#3479).

## Sorted windows for Rust Web clients

- [Read up to 25 rows and the exact readable total](docs/WEBAPP-CLIENT-V1.md#read-a-sorted-window-from-rust)
  using typed filters and sort columns. Rust clients check page clamping,
  row counts and adjacent ordering. Exhaustive matches on `client::Error`
  need the new `InvalidPage` case (#3478).

## Smaller generated Rust clients

- [Share row and list definitions](docs/WEBAPP-CLIENT-V1.md#sharing-row-and-list-definitions)
  across Web entities. The full TeamDesk client saves 1,088 o200k_base
  tokens with identical task-only and member-only output (#3477).

## Async Rust Web clients

- [Borrow an async transport](docs/WEBAPP-CLIENT-V1.md#borrow-an-async-transport)
  for reads, actions and guarded writes. The generated client checks
  source and row preconditions and leaves I/O to the caller (#3476).

## Typed Web table columns

- [Choose and label list columns](docs/WEBAPP-VIEWS-V1.md#choose-table-columns)
  in SEMAPRAX. The [Repairs example](examples/webapp/README.md#repairs)
  sorts by computed hours and links to technicians (#3474).
- Web projection tests now check both source digests before comparing
  schemas from distinct inputs (#3475).

## Shared Rust callback state

- Use [`preview --rust-state`](examples/calculator-rust/README.md#generate-callbacks-that-share-state)
  or `preview-project --rust-state` to generate editable closures
  that borrow one Rust value. The template handles colliding names
  and refuses calls until the developer supplies the bodies (#3473).

## Native Rust imports with matching names

- [Bind each library by its full import ID](examples/calculator-rust/README.md#bind-two-imports-with-the-same-name)
  using `QualifiedFunctions` or `QualifiedCallbacks`. Both support
  closures that borrow one mutable Rust value (#3472).

## Rust Web request memory

- [Limit the JSON buffer](platform-tests/webapp-browser-v1/README.md#rust-request-buffer)
  while building requests. Oversized bodies still report an invalid field
  if one occurs later in the input (#3471).

## Web list pages

- Tables, cards and boards now load [up to 25 rows](docs/WEBAPP-PROJECTION-V2.md#read-a-browser-list-page)
  with the exact count of readable matches. Search and sort apply to all
  matches. CSV still exports every match (#3470).

## Web enum decoding in Rust

- Match borrowed case strings and [share conversion code](docs/WEBAPP-CLIENT-V1.md#sharing-enum-conversions)
  across enums. The full TeamDesk client saves 2,486 o200k_base tokens.
  The single-enum Workboard client grows by 189 (#3469).

## Rust transport for Web clients

- Use [one callback](docs/WEBAPP-CLIENT-V1.md#use-one-rust-transport)
  for reads, actions and guarded writes. `send_with` and `snapshot_with`
  distinguish a changed deployment from a stale row and preserve
  the transport error without retrying (#3468).

## Web detail pages

- [Incoming links](docs/WEBAPP-PROJECTION-V3.md#incoming-links)
  display only matching readable IDs and labels. Opening one milestone
  no longer downloads all task descriptions (#3467).

## Native Rust SDK call budgets

- Use [preflight](examples/calculator-rust/README.md#check-capacity-before-dispatch)
  to check the whole call's crossing budget before the first Rust
  callback can change state. Ordinary methods keep their behavior (#3466).

## Web source preconditions

- The browser requests an explicit reload when the server runs a different
  [SEMAPRAX source revision](docs/WEBAPP-PROJECTION-V3.md#application-source-changes).
  Generated Rust requests expose [the same header](docs/WEBAPP-CLIENT-V1.md#check-the-deployed-source).
  An enforcing server refuses a stale request before executing any action
  or changing a session (#3465).

## Web display labels

- [Group reference labels](docs/WEBAPP-PROJECTION-V3.md#display-labels)
  for selectors, links and audit entries. The generated TeamDesk task
  form fetches just IDs and names for four target collections in one
  request after session discovery (#3463).
- [Read display labels from Rust](docs/WEBAPP-CLIENT-V1.md#read-display-labels-from-rust)
  with `task::labels()` and the same session and read policies (#3464).

## Named Rust callbacks and smaller Web clients

- Generate [typed Rust closures](examples/calculator-rust/README.md#start-with-named-rust-callbacks)
  with `preview --rust-callbacks` or `preview-project --rust-callbacks`.
  Unedited closures return `HostFailure` (#3462).
- [Share request definitions](docs/WEBAPP-CLIENT-V1.md#sharing-request-definitions)
  across generated Rust modules. The full TeamDesk client uses 34.85%
  fewer o200k_base tokens. Its task-only output is unchanged (#3461).

## Web dashboard and collection exports

- A [dashboard](docs/WEBAPP-VIEWS-V1.md#dashboard-response) fetches
  counts and checked summary inputs in one read after session discovery.
  The server applies read policies before computing totals (#3458).
- Fields named `q` and `format` now have [unambiguous filters](docs/WEBAPP-PROJECTION-V2.md#filter-a-collection-or-csv)
  in full JSON lists and CSV downloads. Generated Rust clients reuse
  typed filters for [both formats](docs/WEBAPP-CLIENT-V1.md#filter-and-export-from-rust)
  and paged reads (#3459, #3460).

## Native Rust SDK call planning

- `preview --call-plan` and `preview-project --call-plan` [map Rust argument positions](docs/NATIVE-RUST-INTEROP-V1.md#preview-argument-names-and-crossing-bounds)
  to source names and estimate each export's maximum use of the shared
  crossing budget (#3457).

## Guarded Web edits from Rust

- [Start a draft from a detail response](docs/WEBAPP-CLIENT-V1.md#edit-a-row-from-rust)
  and forward the generated row precondition to detect conflicting edits
  on replacement or deletion (#3456).

## Smaller Web clients

- Repeat `--entity` on [Web API reports and Rust clients](docs/WEBAPP-CLIENT-V1.md#select-entities)
  to include only the records you use. The compiler checks the entire
  application before selecting records (#3454, #3455).

## Web collection reads

- The [page endpoint](docs/WEBAPP-PROJECTION-V2.md#read-a-page-of-records)
  returns up to 100 readable records in ID order. The [Rust client](docs/WEBAPP-CLIENT-V1.md#read-a-page-from-rust)
  supports typed filters and validates each continuation (#3451, #3452).
- Generated forms skip the full entity list when a create needs no local
  key check or self-reference. Edits can fetch a single row (#3453).

## Native Rust SDK reuse

- Scalar Rust callers can inspect `remaining_crossings(&sdk)` before a
  series of callbacks. The [calculator example](examples/calculator-rust/README.md#check-capacity-before-calling-rust)
  covers a partially executed call and compares SDK reuse with repeated
  admission (#3449, #3450).

## Web application clients

- [Webapp client v1](docs/WEBAPP-CLIENT-V1.md) exposes the checked HTTP
  contract through `webapp --api --json` and generates typed Rust requests
  with `webapp --rust-client`. The consuming program supplies credentials
  and transport (#3446, #3447).

## Project context and JSON boundaries

- [Indexed Project context](docs/AGENT-CONTEXT-V2.md#indexed-project-edges)
  offers shorter call edges with `context <project> <stable-id> --indexed`.
  The default projection keeps its wire format. Both bound their rendered
  output while counting the complete size of a refused answer (#3350, #3351).
- JSON unwrap reports the final error location even when a duplicate key
  contains apparent byte offsets. The parser checks the input limit before
  taking ownership (#3333, #3334).
- The editor reads complete header names and keeps extension fields from
  changing the next message’s byte count (#3340).

## Source packets and partial Wasm proofs

- [Exact text packets](docs/SOURCE-PACKET-V1.md#exact-text-with-contracts-and-effects-3202)
  carry contracts, permits, comments and incomplete edits through the
  existing CLI. The comparison includes a failed contract and retry.
  Plain JSON cost less for the smaller program (#3202).
- The Wasm receipt checker rejects a function hidden inside a multiline
  string. It checks the source on both sides of each declaration before
  attempting a partial proof (#3201).
- [Hosted echo measurements](benchmarks/cross-language-v1/landscape/README.md#echo-publication-and-resident-memory-3199)
  distinguish publication limits from peak resident memory (#3199).
  The [recursive Web study](benchmarks/cross-language-v1/ailangcore/SCANS-AND-DEPTH.md#timing-the-direct-web-export-3200)
  separates package creation, startup and calls on a reused instance (#3200).

## Unicode positions, loop evaluation and map reads

- Borrowed text supports `scalar_at`, `byte_offset` and `find_scalar` in
  a single file. Positions count Unicode scalars, including combining
  marks. Only `byte_offset` accepts the final boundary (#3194).
  The guide oracle now checks the installed table and retains the nine
  reviewed example digests after the project help update (#3198).
- After loop warmup the interpreter could read the left operand too late
  when a vector index changed it. The original example counted eight
  matches out of twenty. It now counts all twenty (#3196).
- Native code can reuse the position of a present i64 key for an
  immediate read from the same i64 map. A miss still evaluates the
  original fallback (#3197).
- The independent Wasm statement checker now accounts for user functions
  outside the selected source that change the meaning of print calls
  (#3195).

## Weighted Wasm calls

- A [fragment proof](proofs/kernel-stack/codec/README.md#weighted-scalar-call-frames-3192)
  covers admission and return for all 256 scalar call weights. A separate
  two-unit Web export recovers after exhausting its call budget (#3192).

## Assertions and conditional expressions

- Test assertions accept comparisons such as `assert_eq(0 < A, A > (0));`.
  Calls with multiple type arguments still count as one operand (#3191).
- The [statement proof reader](proofs/kernel-stack/README.md#subtraction-after-two-valued-branches-3193)
  no longer discards the zeroes in both arms of a conditional.
  Doing so could turn a subtraction into a unary negation (#3193).

## Wasm statement proofs

- The [source reader](proofs/kernel-stack/README.md#conditional-boundaries-in-quoted-source-3188)
  rejects an alternative tree that could move a statement into
  an unbraced `else if` and change the result (#3188).

- The [simulation](proofs/kernel-stack/README.md#division-by-a-positive-literal-3187)
  covers signed division and remainder by a positive literal in the
  plain Wasm image, including a fault in the left operand (#3187).

- The source reader checks assignment targets against `let mut`
  declarations, including inside range loops (#3185).
- The whole-module [simulation](proofs/kernel-stack/README.md#self-tail-calls-in-a-complete-module-3186)
  can check a function lowered to a self tail loop. The result
  assumes that source evaluation terminates (#3186).

## Short source exchanges

- The [source sender](scripts/source_lines/README.md) can try a fixed
  syntax table with `--syntax-v1`. It uses the new mode only when the
  full request is cheaper in the selected vocabulary. The [comparison](benchmarks/cross-language-v1/ailang/transfer/README.md#fixed-syntax-substitutions-3183)
  covers 39 histories with unchanged source and edit frames (#3182, #3183).

## Quoted print templates

- A comparison on each side of a captured field could move the field
  to the end of the output. The parser now distinguishes the argument
  separator from a comma inside type arguments (#3184).

- A module named `println` could silently turn a
  captured value into literal text. Print calls and `string_format`
  now distinguish those names from local bindings and declarations
  (#3181).

- The [Lean source checker](proofs/kernel-stack/README.md#standalone-quoted-prints-3180)
  distinguishes a named capture from literal text on the same tokens.
  A quoted format without fields can no longer change the meaning of
  a line of literal braces (#3180).

## Call hierarchy at a cursor

- [`editor-buffer calls-at`](docs/EDITOR-CALL-SITES-V1.md#incoming-and-outgoing-calls-on-an-unsaved-buffer)
  takes a byte offset and returns a page of callers or callees in one
  submission. It accepts the same continuation tokens as `calls` (#3178).

## Receiver diagnostics and value probes

- `SPX-U107` now explains how a typed class receiver differs from bare
  `self` when a method needs to change its caller's object (#3175).
- [Seeded value probes](benchmarks/cross-language-v1/value_probes/README.md)
  compare row updates, class methods, generic calls and cross-module tuples
  with independently computed results (#3174).

## Wasm arithmetic checks

- The [printing simulation](proofs/kernel-stack/README.md#guarded-increments-in-the-plain-image-3179)
  now proves the raw addition in a plain Wasm `for` step using the strict
  loop condition. The certified build keeps its checked import (#3179).

- The binding proof covers writes, recursive dependencies, guarded
  counters and memoized inference. A separate HIR walk now replays
  33 compiler decisions from 16 checked functions in Lean. The proof
  still assumes accurate extraction and guard recognition (#3176, #3177).

- The [interval proofs](proofs/kernel-stack/codec/RANGES.md) cover nested
  i64 and usize arithmetic given sound operand bounds. A skipped check
  preserves the 64-bit result, first failure and operand order in the
  model. The replay exercises the production analyzer and emitted scalar
  modules. It leaves receipt admission unchanged (#3172, #3173).

## String search, read expectations and Project checks

- [Native String search](benchmarks/cross-language-v1/ailangcore/NATIVE-SEARCH.md)
  uses a two-way byte search for long needles. At `a76f3b88d` repeated-prefix
  misses and late hits ran faster, but short JSON searches and immediate
  hits regressed. A follow-up checks needles of up to eight bytes directly
  and tries the first position before preprocessing longer needles (#3164, #3170).
- The [Web Text Toolkit](benchmarks/cross-language-v1/ailangcore/TOOLKIT-SEARCH.md)
  and [Wasm String and packed view helpers](benchmarks/cross-language-v1/ailangcore/WASM-SEARCH.md)
  also use two-way search. The recorded repeated-prefix cases ran faster
  at the cost of a larger Toolkit loader and larger Wasm modules (#3165, #3166, #3168).
- A [Web equality model](proofs/kernel-stack/codec/WebEquality.lean) covers
  eight-byte loads, trailing bytes and the length check for two resolved
  spans. Receipt admission is unchanged (#3167).
- Interpreter [call expectations](docs/PROJECT-TEST-CASES-V1.md#select-reads-by-their-answer)
  can filter successful `stdin_read`, `file_read` and `file_read_text` calls
  by `=empty` or `=nonempty` without retaining answer bytes (#3169).
- Project `check`, including `--sarif`, reports `SPX-J123` when evidence
  pinned by `semaprax.lock` is missing or its bytes have changed. The
  separate contract lock still supplies warnings (#3171).

## Selected laws, Web traversal and portable receipts

- Selected Project laws use the checked source for proof decisions. A partial
  selection refuses `--fail-undecided`. The new [decision view](docs/PROJECT-TEST-SELECTION-V1.md#compact-law-decisions)
  retains counterexamples and the full report byte limit (#3083, #3084, #3087).
- Body checks retain their deterministic scan order while tracking which
  dependencies have completed (#3086).
- The Web byte loop keeps the checked byte in a local. On the [recorded
  scan](benchmarks/agent-programs-v1/README.md#byte-traversal-with-a-local-for-the-checked-byte),
  median wall time went from 539.7 to 368.1 ms (#3089).
- The Native Rust SDK now binds the actual Project and graph schemas to
  the subject. Original v1 pairs keep their wire bytes (#3028).
- The [Wasm checker](docs/WASM-KERNEL-RECEIPT-V1.md) reports individual
  exports, compares canonical source, and supports independent kernel
  replay. The loop proofs cover first-turn exits and increasing i64
  counters in a restricted form (#3012, #3065, #3066, #3067).
- Playground links enforce the same size limits when shared and opened,
  and preserve empty command arguments (#3090, #3091).

## Nested literal bindings and text projections (#3057)

- `let (a, (b, c)) = (1, (2, 3));` binds names after evaluating every leaf.
  The interpreter also reads fields of freshly constructed flat text records,
  including `println((2, "a").1)`.

## Scoped scalar calls (#3078)

- [Scoped pairs](docs/SCOPED-PAIR-V1.md) preserve source order in
  `parallel(f(x), g(y))` while allowing native overlap for pure scalar
  calls on POSIX hosts. The native rendezvous regression passed on macOS
  at `ef3751cca`.

## Private generic vector helpers (#3050)

- Generic collection loops accept `break`, `continue` and `return`.
  [Whole-vector helpers](docs/GENERIC-COMPILER-COLLECTIONS-V1.md) can
  count and relay vectors of text and plain rows, and can call an ordinary
  function that prints under the command's output permission.
- A private record with a `Vec<T>` field can hold vectors of `i64` and
  `bool` in separate instances of one declaration.

## Named scalar refinements (#3076)

- A [named predicate](docs/NAMED-REFINEMENTS-V1.md) such as
  `type Percent = i64 where self >= 0 && self <= 100;` supplies preconditions
  and postconditions for ordinary file functions. Canonical source keeps the
  type name and failures identify the refinement.

## Reading a collection during an update (#3085)

- `fib.push(fib[i - 1] + fib[i - 2]);` and `m.insert(k, m[j] + 1);`
  evaluate reads before the update takes ownership of the collection.
  Canonical formatting shows the temporary bindings in evaluation order.

## Single-file HTTPS GET (#3074)

- `run <file> --allow-https HOST[:PORT]` grants one explicit destination per
  flag. The interpreter and Unix native runner share the policy. Tests can
  supply responses with `--https-fixture FILE`. Redirects are refused.
  See [single-file GET](docs/HTTPS-CLIENT-IO-V1.md#single-file-get).

## Bounded `forall` and `exists` (#3076, 2026-12-25)

- `forall i in a..b: p`, `exists i in a..b: p` and `forall x in items: p` in
  `requires`, `ensures`, `invariant`, `assert` and as a `bool` value. Before:
  `SPX-P106`. They run on every engine and under `properties` as a loop with
  the step limit of a loop, and a false `forall` names the index
  (`arguments: i = 5, k = 2`). `fmt` keeps the clause.
  See [quantifiers](docs/WHILE-LOOPS-V1.md#quantifiers).
- A false one names the clause, the function and the index: `contract:
  ensures forall i in 1..result.len(): result[i - 1] <= result[i] in
  app.sorted`, `arguments: i = 2, …`.
- A postcondition lends a result that is a list of numbers to the check of a
  quantifier, as it lends it to `len`: before, `SPX-O118`.
- `properties` takes a false `forall` in the own `requires` as an input that
  is none of the function, and `check --contract-verdict` reports no clause
  with a quantifier as proved.
- Not yet: a local without a stated type, and a `result` that is neither a
  number nor a list of numbers (both refused with what to write).

## A JSON value in one file (#3075, 2026-12-25)

- `json_parse(text)` gives `Result<Json, string>`; an error names the byte, the line
  and the column. `v["user"]["name"].as_string()`, `v["items"][0]`, `v.get(key)`,
  `v.len()`, `v.keys()` and `for x in v["items"]` read it, `println(v)` writes it.
- `let mut v: Json = {"n": 1, "list": []};`, `v["n"] = 2;` and `v["list"].push("a");`
  build one. The functions are provided as source, so every engine writes the same
  bytes; `fmt` leaves them out. A text has at most 4 MiB and 128 levels.
  See [JSON Value v1](docs/JSON-VALUE-V1.md).

## Loop invariants (#3073, 2026-12-25)

- `while i < n invariant s >= 0 decreases n - i { … }`: an `invariant` is checked in
  front of the loop and after each pass on every engine. A false one names the clause
  and the step, `invariant s >= 0 after a pass in app.sum`. Several are allowed, and
  `loop` takes `invariant` and `decreases` too.
  See [invariants](docs/WHILE-LOOPS-V1.md#invariants).
- `check --contract-verdict` proves an `ensures` from the invariants of its loops, as
  `result == n * (n - 1) / 2` of a summing loop: at entry, over one pass, behind the
  loop and at each `break` and `return`, and that no operation overflows, divides by
  zero or leaves a list. Otherwise the row names the step that is not shown. It says
  that a loop ends only by a `decreases` that is shown too.
- `properties` reports `loop_invariant_violated`, and the verdict lists an index as an
  index site.

## `?` on a number passes its text on into a list (#3082, 2026-12-25)

- `out.push(number(part)?);` in a function that returns `Result<Vec<i64>,
  string>` runs, where `number` returns `Result<i64, string>` (or `f64`,
  `bool`, `usize`); so do `let n = number(text)?;`, `number(a)? +
  number(b)?`, an arm that leaves (`Err(e) => { return Err(e); }`) and a
  `match` at the end of a function whose arms build the result. Before:
  `SPX-T218`, `SPX-T252` or `SPX-T258`. The outcome is read before its
  statement, the flag and the number by `match borrow` and the text by
  `match own`, and an `if` leaves or chooses.
- A `?` behind a call or an operator of its own statement, `noisy(1) +
  number(text)?`, is refused with `SPX-P106` and the `let` to write: taking
  it out would run it before that call.
- `Ok([])` builds the empty list of the result. Before: `SPX-T215`.
- `fmt`: a branch that the printed text ends in `return x;` and that is read
  as the value `x` has that form in the program as well.

## A field changed in a branch of a value (2026-12-25)

- `f(if c { shop.n += 1; 1 } else { 2 }, shop.n)` as the last use of `shop` read
  the `shop.n` of before the change, without an error, on every engine; so did an
  arm of a `match` there. The later value reads the change now.
  Not built and not tested.

## Changed records and classes in native code (#3068, 2026-12-25)

- `fn show(shop: own Shop) { shop.n += 3; shop.items.push(4); … }` builds natively:
  the fields that change stand behind the others.
- `while let Some(x) = stack.pop() { … }`, `if let` and `match` take the value of a
  method that changes its object, and `total *= parser.next().size();` runs.
- `Cache { cap: 2, n: v.len() }` reads a number for a `usize` or `i64` field as `let`
  does. An object may change through a method with an empty list any number of times.
- A method that is called is written at its calls only. `s.len() as i64` of a text
  names the two lengths.

## `out.push(row);` in a loop over records (#3068, 2026-12-25)

- `for sale in sales { if sale.count > 2 { out.push(sale); } }` pushes a copy of the
  row, printed by `fmt`; so does `sales.filter(|sale| sale.count > 2)`.
- `let mut out = [];` takes its type from `out.push(rows[i]);` of a record.

## A part of a list, `v.remove(i)` and quotes in a template (#3068, 2026-12-25)

- `v[a..b]`, `v[a..=b]`, `v[..n]` and `v[n..]` are a new list. A place outside the
  list fails as `v[i]` does.
- `let x = v.remove(i);` takes the element at `i` out of a list of scalars, texts or
  rows and keeps the order of the others.
- `f"{ages["ann"]} {names.join(", ")}"`: a text in a field needs no `\`.
- `let mut bags = [Bag::new()];` shows the class of its rows, so `bags[0].put(1);` runs.

## A changed parameter, and how the caller gets it back (#3068, 2026-12-25)

- `fn f(s: Shop) { s.items.push(x); … }`: a change of a list or a map in a field makes
  the parameter `own`, as a change of a plain field, list or map does already.
- A later use of an argument that the function changed (`SPX-O101`), and `&mut`
  (`SPX-P002`), show the form that gives the value back.

## Divisions, indexes and overflows in the verdict (#3071, 2026-12-25)

- `check --contract-verdict` counts every division, index and integer
  arithmetic site as proved never to stop, refuted by a run, or guarded at
  run time, in one line; `--json` lists them in `sites.rows`. `requires
  count > 0` proves `total / count`. Proofs are the intervals of the existing
  body reading and refutations are runs of its runner; an index, a recursive
  function and anything outside that class stay guarded.
- `fn main() -> i64 { let args = 0; avg(10, args) }` gets an `SPX-S114`
  warning under plain `check` and `--lint`: `this operation stops the
  program: every run of `main` stops here in the call `avg(10, 0)`: `10 / 0`
  divides by zero`. Before: `verified` and 0 warnings. An ordinary program
  gets no warning. A `main` that prints gets it too, `fn main() {
  println(avg(10, 0)); }`: the run evaluates what a print formats and steps
  over the write. Before, the effect of printing put nearly every `main`
  outside the class.
- `properties --strict` exits 1 when a sampled input that meets `requires`
  stops a function at a division by zero or an index outside its list. An
  integer overflow is counted in the report and does not fail `--strict`.
- `test --case <law-id>` gives a law the decision of the whole suite (#3072).
- Not built and not tested.

## A false law fails (#3072, 2026-12-25)

- A law is also evaluated at every integer literal that it and the functions
  it calls compare a value with, and at both neighbours: `discount(total) <=
  total` with a wrong branch for `total >= 5000 && total < 5010` now fails with
  `is false for total = 5000`. Before, the 64 seeded samples missed the range
  and `test` exited 0. The seeded samples and their counts are unchanged; the
  added inputs are counted apart (`boundary_cases`, `boundary_held`,
  `held_at_constants`).
- `test` gives each law a decision, `refuted`, `proved` or `undecided` (member
  `decision` with `--json`). A law is proved where the body reading of
  `--contract-verdict` proves it on every path, which it does for calls of
  integer functions without loops or recursion; the line is then `law <id>
  proved (body_paths): it holds wherever it returns a value; held on …`
  instead of `…, not proved`. Only an input that the interpreter evaluated
  refutes a law. `test --fail-undecided` makes an undecided law fail.
- `--contract-verdict` says of the `requires` of a law how many of the seeded
  samples it let through. Before: `no test or sample evaluated it`.
- Not built and not tested. The pinned law lines of three tests are written
  from the rules, not from a run.

## Certificates for loops, assignments, prints and recursion (#3067, 2026-12-25)

- `certificate.py` certifies exports with `let mut`, assignments, `while`, `loop`,
  `for`, `break`, `continue`, `return`, prints and recursion. Each certified row says
  `ends: proved` or `ends: not claimed`: without recursion, `while` and `loop` the run
  is proved to end, and otherwise the theorem is about each run that ends in the
  source. `depth_limit` says whether the limit for nested calls can be reached. Before:
  `uncertified`. The report is `semaprax.wasm-kernel-verification.v4`.
- The receipt holds the source as `semaprax fmt` prints it, with its comments. Before,
  it had `total = total + i;` for `total += i;`, so `--source` refused such a file.
- A function whose source text the model does not read is `uncertified` with that
  reason, and the other exports keep their proof.
- A function that ends in a call of itself is certified as the loop that the compiler
  makes of it, also with assignments, loops and `return`. `depth_limit` is then
  `not reached` unless other calls can nest too deeply.
- `let x = if c { let y = a; y + 1 } else { b };` is in the profile, also after `=` and
  `return`.
- A function whose large frame counts as several nested calls is `uncertified` with
  that reason. Before, the check refused the whole module.
- A module or source of more than about 8,000 bytes no longer ends the check with a
  message about the recursion depth of Lean.
- `semaprax certificate export-checker DIR` writes the scripts and Lean files of the
  checker to a new directory, with their SHA-256 digests.

## Lists, maps and texts in an `Option` or a `Result` (#3068, 2026-12-25)

- `fmt` prints the short text of a file with `?` or an arm that leaves on such
  a result, and that text is the same program. Before, the statements that
  the rewrite builds were numbered in the order they were built and not in
  the order of the text: the first `fmt` printed every provided call in
  full, and the graphs of a file and of its printed text named hidden
  statements apart. The names, with their reads, are now those of the
  printed text. The statement that leaves, `if !r.ok { …; return Err(e); }`,
  is the value of its block wherever the printed text is read so
  (`if !r.ok { …; Err(e) } else { … }`), since a function body with a
  `return` is read that way and the source had none; and every file with
  such a result gets the names of its printed text, also one where no
  statement was built late (`r.unwrap_or(spare)` beside `let spare: Vec<i64>
  = [];`). The `SPX-T268` help shows `one.name` (it still showed
  `one_2.name`: `one` itself is bound no longer after a field changed). `?`
  on a `Result<i64, string>` in a function that returns a list result keeps
  `SPX-T218`; before it was `SPX-O111` on a hidden name. Not built and not
  tested.
- The help of `one with { scores: … }` on a record that holds a vector names
  the record as the source does. Before it printed `one_2.name` after a field
  of `one` had changed. Not built and not tested.
- `Option<Vec<T>>`, `Result<Vec<i64>, string>` and the same with `Vec<string>`,
  a `Vec` of records or a `Map` are a result, a local and a parameter, with
  `match`, `if let`, `?`, `unwrap_or`, `is_some` and `is_ok`. Before:
  `SPX-T223`. The type is a record of the file with a flag, the value and the
  error, `ResultOfVecI64OrString { ok, value, error }`, which `fmt` prints as an
  ordinary declaration; the side that is absent holds an empty value that no
  program reads (`r.value` on such a value is `SPX-P106`). An arm that leaves
  and `?` are an `if` before their statement, also for `Some(n) => n, None =>
  { return Err(…); }` on `string_to_i64` in a function that returns such a
  type (before: `SPX-T258`). A variant with a list payload was judged and not
  taken: a declared variant holds no list (`SPX-T215`). Not built and not
  tested; the explicit forms ran by hand on the interpreter and native C11.
- `Result<Config, ParseError>` where `ParseError` has cases with a text, or
  `Config` holds a list: `match`, an arm that leaves and `?`. Before:
  `SPX-T223`. The record of the outcome holds the fields of the record, the
  number of the case, the scalars of every case and one text, and a pattern
  builds the record or the variant again. `Result<Config, string>` keeps the
  variant it had, with `SPX-T218` for `?` beside a text. Not built and not
  tested; the explicit forms ran by hand on the interpreter and native C11.

## Objects that own data and change (#3068, 2026-12-25)

- A class may own `string`, `Vec`, `Map` and `Set` members, and its methods may
  change them: `self.items.push(x);`, `self.values[k] = v;`, `self.n += 1;`, with
  `self`, `mut self`, `&self` or `&mut self`. The change is one of the name that the
  method is called on; a call whose change would be lost is refused.
- `impl Name { … }` of a `struct` or `record`.
- `SPX-T234` stays for a class with a parent, or one that is a parent.

## No use reads the value of before a change (#3068, 2026-12-25)

- A record that owns data and changes keeps no name that could still show its old
  fields: `shop` is printed as `shop_1`, then as its fields. A use that the
  rewrite misses is refused. The same holds for a parameter that the body changes.
- `let v = match c { Some(n) => if 5 < n { … } … };` beside an outer `n` reads the
  `n` of the arm in front of a `{` (`if`, `while`, `for`, `match`). Before: a
  silent wrong value, the outer `n`.

## A list that grows on one path (#3069, 2026-12-25)

- `let w = a["q"]; if w > 1 { x.push(1); y.push(1); }`, with a map `a` and two lists,
  works; also two pushes onto one list in a branch beside a list or text declared
  after it. Before: the internal code `SPX-H006`.
- `keys = keys.filter(|k| k != key); keys.push(key);` works for texts, in a local and
  in a field, whatever the order of the fields. Before: `SPX-H006`.
  Not built and not tested.

## The engines leave out the same functions (2026-12-25)

- `run` and `test` leave out functions with `yields`, Rust imports and uses of a
  `StdinReader` that `main` or the test does not reach, as `run --native` and the
  Web build do. Before: `SPX-T273`, and `SPX-F118`, `SPX-B116`, `SPX-W126`,
  `SPX-B103` or `SPX-W110` in `test`.
- `run` refuses a `main` that calls a function with `yields` before the program
  starts: `SPX-F102`. Before, its output came first and then `SPX-F105`.
  Not built and not tested.

## The end of a range that is a changed field (#3068, 2026-12-25)

- `for i in 0..shop.n` after `shop.n += 4;`, where `shop` owns data, runs to the
  changed field. Before: a silent wrong value, the field of before the change.

## Older tests of the run on e0b6e4363 (#3054, 2026-12-25)

- `c[key] = value;` and `c = map_set(c, key, value);` change an
  `own Map<string, i64>` parameter, as every other map. Before: `SPX-U101`.
- The names that no text shows (that of an `if` statement) are numbered without
  gaps, so a file and its canonical text have one graph.

## Methods of a set, and repairs of a test run (2026-12-25)

- `seen.add(k)`, `insert`, `remove`, `contains`, `has`, `len` and `is_empty` on a
  `Set<K>` of a declared type, also the reads in a field. Before, `SPX-T203`.
- A loop body makes and moves a list of records of scalars: `teams.push(Team { members: [] })`.
  Before, `SPX-T252`.
- `match mark(n) { Ok(x) => println("{}", x), … }` prints a `char` or an `f64` of a
  `Result` of two scalars. Before, `SPX-T205`.
- `fmt` keeps `let names = names();` beside a local `names` in that function, and
  the names it gives after `let last = list.pop().unwrap();`.
  Not built and not tested.

## Maps of records and of lists (#3043, #3058, 2026-12-25)

- `Map<string, Team>` and `Map<string, Vec<i64>>`, also of texts and of records in
  the list, with `string`, `i64` and `bool` keys. Before, `SPX-T274`. `m["a"] = row`,
  `m["a"].points += 2`, `g["x"].push(2)`, `m.get(k)`, `for (k, v) in m` and
  `m.remove(k)` run, in locals, parameters, fields and results.
- The parser writes a `Map<K, i64>` of places, a list of keys and a list of rows in
  its place, so no runtime changed. `fmt` prints the three
  ([maps of records and of lists](docs/MAP-SYNTAX-V1.md#maps-of-records-and-of-lists)).
  Not built and not tested.

## Forms of other languages in a first try (#3054, 2026-12-25)

- A local named `result` in a function without `ensures` is read as `outcome`.
  Before: `SPX-T201`.
- `enum` and `struct` declare a `variant` and a `record`. Before: `SPX-P104`.
- `text.parse::<i64>()` reads `string_to_i64(text)`, `c.to_digit(10)` the number
  of a digit, `let names = m.keys();` and `m.values()` a list.
- `hi = mid;` and `Some(mid)` convert an `i64` to the `usize` of the place, as an
  index is converted: a negative value stops the program. Before: `SPX-U102`,
  `SPX-T215`. An argument and a declared `usize` keep their refusal.

## Certificates for single exports of a module (#3065, #3066, 2026-12-25)

- [certificate.py](proofs/kernel-stack/codec/README.md#check-a-module-without-the-compiler)
  certifies each export whose function and callees are in the profile, for every
  argument list, in a module that has other functions as well. The others get a
  reason. Before, one of them or one `--export` left every export `uncertified`.
- `--certify` lists such an export as `claimed`, and a reason names the function that
  causes it. A receipt of a module without `--export` whose functions are all in the
  profile keeps its bytes. Compiler side not built and not tested.
- `--replay` works, and [Wasm Kernel Receipt v1](docs/WASM-KERNEL-RECEIPT-V1.md) states
  the formats, what is proved and the trusted base. The report is now `v3`.
- `semaprax certificate explain app.wasm` shows the claim of the receipt, and
  `semaprax certificate verify app.wasm --checker certificate.py …` starts the
  separate checker. Not built and not tested.

## Texts in a list of a row (2026-12-25)

- `Vec<Team>` where `Team` owns `Vec<string>`, or `Vec<Member>` and `Member` holds
  texts beside Copy scalars. Before, `SPX-T281`. Each engine copies and releases
  those texts with the row.
- `org.teams[i].members.push(m)`, `org.teams[i].members[j] = m`, `.rank -= 1`,
  `org.teams[i].tags[j] += "!"`, and the reads `org.teams[i].members[j].name` and
  `org.teams[i].tags.join(", ")`. Each copies the row once.
- A vector of vectors, of `Bytes` or of records with a vector in such a row is
  still refused, with the form to write. Not built and not tested.

## Writes behind a guard, and payloads that print (2026-12-25)

- Behind `if … { return …; }` a function writes `m["b"] = x`, `grid[0][1] = x`,
  `rows[0].qty = x` and `let last = list.pop();` as it does elsewhere. Before,
  `SPX-P106`, `SPX-T203` or `SPX-T281`.
- `Some(c) => println("{}", c)` prints the `char` or `f64` of an `Option` or a
  `Result` whose type the source shows, also of `letters[i]` in a
  `Vec<Option<char>>`. Before, `SPX-T205`.
- `let cells = cells();` knows the list although `fn cells()` has a local `cells`.
  Before, `SPX-T284` in a loop over it.
- `fixed.push(2)` on a list without `let mut` is refused once, as `SPX-U101`,
  and no longer as `SPX-T281` too. Not built and not tested.

## An empty map where its type stands (2026-12-25)

- `Store { items: [], index: {} }`, `size({})`, `return {};` and `{ {} }` as the
  body of a function that returns a map are `map_new()` with the types of the
  field, the parameter or the result. Before, `SPX-P203`.
- `size({"a": 1})` and `size({})` lend the map to a `borrow` parameter.
- `org.teams[i].members[j].rank -= 1;` and `= x;` run. Before, `SPX-P106`. Not
  built and not tested.

## First attempts, fourth round (#3058, 2026-12-25)

- A variant value takes the field shorthand of a record: `Tree::Node { left:
  insert(left, k), key, right }`. Before: `SPX-P106`. `fmt` prints `key: key`.
  Not built and not tested.
- A list without a name has the methods of a named one: `[3, 1].contains(3)`
  on a list written in place, `row.scores.sum()` on a list in a field, and
  `v.iter().sum()`, `v.iter().count()` behind `iter()`. `v.iter().max()` and
  `.min()` are an `Option`, `None` for an empty list, so
  `[3, 1].iter().max().unwrap_or(0)` reads it; `v.max()` still requires an
  element. Before: `SPX-T203`. Not built and not tested.
- `v.iter().sum() as f64` converts: the result of a method of a list is known
  to `as` behind `iter()` and for a list in place too. Before: `SPX-P106`.
  `println(row.scores)` prints a list that is a field (before: `SPX-T205`),
  and `let w = row.scores;` gives `w` the type of the field. Not built and not
  tested.
- The three forms above read a list in a field of a record that is not `mut`
  too: the type of a field was known only where one word spells it, so
  `t.scores.contains(9)`, `println(two.scores)` and `let taken = two.scores;`
  stopped with `SPX-T203` and `SPX-T205` after `let t = Team { … };`. Not built
  and not tested; the explicit forms ran by hand.
- `while let Chain::Cons { head, tail } = at { …; at = tail; }` over a chain of
  nodes ran before; the program of the issue stopped at the field shorthand
  in the same body, and then at the name `List`, which the prelude owns
  (`SPX-S113`, whose help says to rename). A test pins both.
- The arms of a `match` build a `Result<f64, string>` or an `Option` with an
  `f64` beside a text: the selection of #2990 had no zero for `f64`. An arm
  that is `if c { Ok(a) } else { Err(b) }` is selected as two arms with `c`
  as the guard of the first, so `Expr::Var { name } => if name == "x" { Ok(x)
  } else { Err("unknown " + name) }` on a tree with a text runs. Before:
  `SPX-T258`. `Ok(v) => println(v)` prints an `f64` that the result of a
  function of the file holds (before: `SPX-T205`). Not built and not tested.
- `Map<string, Vec<i64>>` stays refused (`SPX-T274`); its help now shows the
  rows form, `rows[m[key]].push(2);`. A test runs the forms that this help,
  the help of a map of records and the help of `items: Vec<Json>` in the
  variant `Json` show. Not built and not tested.

## `?` with an error of the program, and `_` more than once (#3054, 2026-12-25)

- `let left = withdraw(have)?;` where the error or the value is a record or a
  variant of scalars, also as `v += f(n)?;`, `f(n)?;`, `Ok(f(n)? + 1)` and in
  loops. Before: `SPX-T312`.
- `_` may stand in the scope of another `_`: `for _ in` in `for _ in`, a second
  `let _ = …;`, `Some(_)` in an arm of `Some(_)`. The inner one takes a name of
  its own. Before: `SPX-T209`, `SPX-M104`.
- The rows of a `match` over a tuple may follow a block without a comma, and one
  arm may return. `let r = f(n);` keeps the `Option` or `Result` of the call for
  nested patterns. `Result<i64, string>::Ok { … }` as an arm value no longer
  makes the canonical text of a plain `match` read as a chain of `if`.

## A case gives its owner to its arm (#3054, 2026-12-25)

- `match withdraw(a, 30) { Ok(a) => …, Err(BankError::NoFunds { need }) => …, … }`
  with `Ok` holding a record that owns a text: the rows become one arm for each
  case, so the owner moves once. Before, this was `SPX-P206`.
- Arms of a `match` on a variant with texts may print or yield a `string`, a
  `usize` or an `f64`; `_` may stand for several cases, and a guard may test the
  value: `Msg::Text { s } if s == "stop" => …`. Before: `SPX-T216`, `SPX-O117`,
  `SPX-O111`. A parameter that such a `match` only reads stays with the caller.
- `a with { balance: a.balance - n }` on a record that owns data reads the fields
  before it takes `a`. Before, this was `SPX-O101`.

## Lists of cases at their ends, in tuples and in arms (#3055, 2026-12-25)

- `stack.pop()` where a value stands, `let t = stack.pop();`,
  `stack.pop().unwrap_or(d)`, `if let` and `while let Some(t) = stack.pop()`,
  and `stack.last()` read a list of a variant, of a recursive variant and of
  `Option<S>`. Before: `SPX-T203`. `v.first()` is new for every list and is
  `v[0]`. Not built and not tested.
- A tuple holds a `Vec`, `Map`, `Set` or `Option` of scalars, texts and
  variants: `fn fib(n: i64, memo: Vec<Option<i64>>) -> (i64,
  Vec<Option<i64>>)`, `return (n, m);`, `let (a, m1) = fib(n - 1, m);`. Before:
  `SPX-P105`. The destructuring moves the list out once and gives each name
  its type. `memo[i].unwrap_or(d)` and `memo[i].is_none()` read an element of
  a `Vec<Option<S>>`. Not built and not tested.
- An arm that binds a list, a map, a set or an `Option`, and in `match own`
  a text, knows its type from the declaration of the case: `Made::Built {
  value: steps } => steps[i]` and `steps.len()`. Before, only scalar payloads
  were known. Not built and not tested.
- `[Dir::Up; n]` repeats a case of a variant that a vector stores. It is a
  block with a loop, since no provided function can name the variant, and
  `fmt` prints the literal again. Before: `SPX-T262`. Not built and not
  tested.

## Tuples between the modules of a Project (#3057, 2026-12-25)

- `fn pair(n: i64) -> (i64, string)` in one module and `let (a, t) = pair(3);` in
  another: `semaprax fmt` on the Project lets one module declare the record and
  the others import it. It reads the result of an imported function, so the type
  may be left out. Before: `SPX-T232`, and `SPX-P106` without the type.
  Not built and not tested.

## A test needs no identity (#3057, 2026-12-25)

- `fn test_twice() { assert_eq(twice(3), 6); }` without `@id` is a test of a file
  and of a Project. `--list`, `--case` and the reports show its automatic
  identity, `auto:<module>.test_twice`. Before, `semaprax test` skipped it.
  Not built and not tested.

## Programs that one target refused (#3051, 2026-12-25)

- A Web build takes a `for own` loop whose body has a `continue` and no path to
  its end: `if a { continue; } ..; break;`. Before: `SPX-W110`.
- A file with a `yields` function, a Rust import or a `StdinReader` function that
  neither `main` nor an exported function reaches builds for native and Web, and
  a Project with such a `yields` function too. Before: `SPX-B116`, `SPX-W126`,
  `SPX-B103`, `SPX-W114`. The whole file is still verified.
  Not built and not tested.

## Lists beside maps, and lists of records in rows (2026-12-25)

- `record Store { items: Vec<Item>, index: Map<string, i64>, name: string }`: a
  record owns vectors, maps, sets and texts together, and each changes where it
  stands. Before, this was `SPX-T281`.
- `Vec<Team>` where `Team` owns `Vec<Member>` and `Member` holds Copy scalars:
  `org.teams[i].members.push(m)`, `org.teams[i].members[0].rank -= 1`. A vector of
  texts, or of records with texts, in such a row is still refused, with the form to
  write. Not built and not tested.

## An arm of a record match gives an `Option` or `Result` (#2990, 2026-12-25)

- `match own row { Row { id, note } => note, }` with `note: Option<string>`
  builds natively, as does an arm that makes `Some(name)`, `None` or `Err(id)`.
  `check`, the interpreter and Web accepted it; native ended in `SPX-B103`.
- A branch that takes an owning `Option` or `Result` on one path only is still
  refused; the message now shows `else { let rest = note; None }`.

## A `requires` on a record that owns a value (#2990, #3036, 2026-12-25)

- In a single file, `record Row { s: string, n: i64, } requires n >= 0` passed
  the source checks and ended in the internal `SPX-H006`. It is now built,
  passed and checked as described.
- On a record with an owning `Option` or `Result` (or `Bytes`, a `Map`) the
  answer is one `SPX-C104` at the clause. It names what to write; the
  `SPX-T309` at each use of the record is gone.

## What a refused `build` says (#3051, 2026-12-25)

- A `build` that refuses a program which `check` accepts names the function,
  parameter, type or expression, shows `file:line:column` for a single file, and
  its help says what to write or which target takes the program. Codes are
  unchanged: `SPX-W110`, `W111`, `W114` to `W116`, `W119`, `W126`, `B103`, `B104`,
  `B116` and `SPX-G172`. Before: "standalone String internal signature is outside
  the closed profile", "function target must be monomorphic with admitted value
  parameters". No program builds that did not build before. Not built and not
  tested.

## Collections as other languages begin them (#3056, 2026-12-25)

- `let mut m: Map<string, i64> = {};`, `{"a": 1, "b": 2}`, `Map::new()`,
  `HashMap::new()`, `Vec::new()` and `String::new()`.
- `m.get(key).unwrap_or(fallback)` is `map_get_or(m, key, fallback)`.
- `is_some()`, `is_none()`, `is_ok()` and `is_err()` on a call, a name or a map
  entry whose `Option` or `Result` the source shows; a named owner stays usable.
- A `Vec<Vec<T>>` of scalars prints as its literal.

## A list of cases (#3055, 2026-12-25)

- A `Vec` stores a variant whose cases carry only Copy scalars, at most 7
  values over all cases: `[Shape::Circle { r: 1.0 }, Shape::Rect { w: 2.0, h:
  3.5 }]`, `v.push(x)`, `v[i]`, `v[i] = x`, `match v[i] { … }`, `for x in v`,
  and as a parameter and a result. Before, `SPX-T281` asked for a record with
  a number for the case. Such a vector is not sorted, made unique or updated
  in one field, and the help of `SPX-T281` says so. A variant that owns a
  text or holds a record, a `Map` value, `Option<i64>` elements and a
  recursive variant are still refused. Not built and not tested.
- `Result<Vec<T>, E>` is still refused, for a list of cases as for every
  list; its help now shows the outcome that holds a list, a variant with an
  identity that is read with `match own`. Before, it called `Vec` a record and
  showed a variant that is refused. Tests of the round trip through `fmt` and
  the graph, of forged elements, of a record field and of such an outcome
  were added. Not built and not tested.
- A `Vec` stores `Option` of a Copy scalar, in a row of two words: `let mut
  memo: Vec<Option<i64>> = [None; 50];`, `memo[i] = Some(v);`, `match memo[i]`,
  `push`, and as a parameter. `[None; n]` and `[Some(x); n]` fill a declared
  `Vec<Option<S>>` for `i64`, `f64`, `bool`, `char` and `usize`. A case of a
  declared variant is still not repeated: `[Dir::Up; n]` is refused with
  `SPX-T262`, and its help now shows the loop to write. Not built and not
  tested.
- A `Map` still holds one scalar or one text for a key: a variant or an
  `Option` as its value and a variant as its key are refused with `SPX-T274`.
  The help now shows the form for each: a `Vec` of the cases with a
  `Map<K, i64>` of places, `Map<K, S>` read with `m.get(key)`, and a function
  that numbers the cases of a key. Not built and not tested.
- A `Vec` stores a recursive variant whose payloads are Copy scalars and
  nodes of the variant itself: `let mut trees: Vec<Tree> = [];`,
  `trees.push(t)`, `trees[i]`, `trees[i] = Tree::Node { left: a, right: b }`.
  A row holds the address of each node. A recursive variant with a text or
  with a node of another variant is still refused with `SPX-T281`. Not built
  and not tested.

## A record that owns a list changes where it stands (2026-12-25)

- `shop.items.push(item);`, `shop.items[0].qty -= 1;`, `shop.items[i] = item;`,
  `shop.items.sort_by("name");`, `shop.names.pop();`, `shop.counts["a"] = 1;`,
  `shop.name += "!";` and `shop = grown(shop);` run on a `let mut` or an `own`
  parameter, also through a field of a field and `org.teams[i].scores.push(x)`.
  The fields move to names and back; no list is copied. Before, these were
  `SPX-P106`, `SPX-T203`, `SPX-U105` or `SPX-U109`.
- A loop that changes a field and uses the record whole is refused with the form
  to write.
- `for item in shop.items` runs over a field of records, and `bag.counts["a"]`,
  `.len()`, `.contains(k)` and `for (k, v) in bag.counts` over a map in a field.
- `let mut g = [[1]]; g.push([2]);` makes room up to 8,192 rows, and so does a
  vector of records that hold a vector. Before, `SPX-T281`.
- A web package reads `shop.points.len()` and `shop.points[0].x` of a vector of
  Copy records in a field. Before, `SPX-W110`.
- A file without identities gives them also to a record that holds a record with
  a vector.

## First attempts that ran into a refusal (#3054, 2026-12-25)

- A list of scalars or texts prints as its literal: `println([1, 2])`,
  `"{names}"` gives `["a", "b"]`. Before: `SPX-T205`.
- `[Shape::Circle { r: 1.0 }]` shows its element type; before: `SPX-T262`.
- `println(largest([1.5, 0.5]))` prints the `f64` of a generic function.
- `c.to_uppercase()` and `c.to_lowercase()` on a `char`, for ASCII letters.
- `match (a, b) { (Some(x), 1) => …, (None, _) => …, _ => … }` over two or more
  options, results, variants, scalars and texts. A missing combination is named.
  Before: `SPX-P206`.
- A pattern inside a pattern: `Err(Bank::NoFunds { need }) => …`, `Some((a, b))`,
  `Some(0)`, also in `if let` and `while let`. Before: `SPX-P106`.
- `Result<i64, Bank>` and `Option<Shape>` hold a variant of the file whose cases
  have scalar fields. Before: `SPX-T223`.
- `xs.map(|x| x * x)`, `filter`, `fold`, `any` and `all` on a list, a range or the
  characters of a text, in one loop for a chain; `.sum()`, `.len()` and `.count()`
  behind it. Before: `SPX-P201`.
- `Counter::new()` and `Counter::from(3)` call functions of a class without `self`,
  and `Self` is the class in its functions. Before: `SPX-P202` and `SPX-T001`.
- `let n = string_to_i64(t).ok_or("no number")?;` and `let r = o.ok_or(e);` build
  the `Result` of an `Option` that holds a scalar or a text. Before: `SPX-T203`.
  Other methods of an `Option` or a `Result` have a help line with the arms.

## One line for names without an identity (2026-12-25)

- The readable output of `check` and `run` counts the warnings for automatic
  identities in one line for each file. One error in a ten-line file came with
  44 such lines. `--json` keeps every warning.

## Order of texts and `?` in a template (#3053, 2026-12-25)

- `<`, `<=`, `>` and `>=` compare a `string` and a `str` in any mix, in place and by
  bytes: a name of a pattern, an item of a loop, a parameter, a literal. Two `str`
  were refused with `SPX-T208`.
- `==`, `!=` and the four take the `string` field of a record beside a `str`:
  `person.name < name`. Before, `SPX-T207`.
- `f"{half(n)?}"` and `println("{parse(t)? + 1}")` leave the function like `?` behind
  the template. Before, the braces were text.
- `left: Self` and `record Node { kids: Vec<Node> }` say which variant to write, and
  a vector of a variant is no longer told to reserve room.

## `Option<string>` in a record (#2990, 2026-12-25)

- `record Row { id: i64, note: Option<string> }` runs on every engine. A field
  may be an `Option` or `Result` that owns a `string` or `Bytes`, beside texts,
  bytes, lists, maps and other records. Before, it was refused with `SPX-T223`
  or `SPX-T268`.
- `match own row { Row { id, note } => … }` takes the value out and
  `row with { note: … }` replaces it. `row.note` in place and a borrow of the field
  are refused with the form to write.
- A `Vec`, an `Option` or a case of a variant does not store such a record; the
  help names the fields `note: string, has_note: bool`.

## `f"…"` (#3002, 2026-12-25)

- `f"p{n}"` is another spelling of `string_format("p{n}")` wherever a text is
  made: a binding, a list, an argument, `names.push(f"…")`. Before, it was
  refused as a missing `;`. A text without the `f` stays what it is.

## A parameter mode that is not written (#3052, 2026-12-25)

- A parameter of an owning type, such as `Vec<i64>`, `Map<string, i64>`, a
  record with a text or `Result<string, i64>`, may omit `own` and `borrow`: it
  is `own` where the body gives the value or a part of it away, otherwise
  `borrow`. `str` and `Slice<u8>` without a mode are `borrow`. Before,
  `SPX-O001`, `SPX-T263` or `SPX-O115`.
- `fmt`, `doc` and `graph` show the chosen mode. A written mode keeps its
  meaning. `SPX-O101` after a call says where the callee takes the value.

## `?` on a scalar in a function that returns a text (#3030, 2026-12-25)

- `let v = f(n)?; Ok(string_from_i64(v))` with `f` returning
  `Result<i64, i64>` or `Option<i64>` runs in a function whose own result holds a
  text, bytes, a list or a map. Before, it was refused with `SPX-H006` or
  `SPX-T218`. The `?` may stand in an operand or in a branch that ends the
  function; `let`, `=`, `+=` and `f(n)?;` also work in loops.
- `let v = match f(n) { Ok(v) => v, Err(e) => { return Err(e); }, };` and
  `let Ok(v) = f(n) else { return Err(3); };` work there too. Before, `SPX-T258`.
- `fmt` writes the two paths out.

## A row of a list is an ordinary value (#3043, 2026-12-25)

- `let row = grid[i];`, `total(grid[i])`, `for x in grid[i]` and
  `let p = people[i];` copy the row where it owns data; `fmt` prints the copy.
  Before, each was refused with `SPX-T281`.
- `grid[i].len()` and `grid[i].is_empty()` read the length without a copy.
- `for row in grid`, `grid.enumerate()` and `grid.rev()` visit the rows, each a
  copy that the iteration owns.
- `teams[i].scores`, `teams[i].scores[j]`, `teams[i].scores.len()` and
  `people[i] with { … }` stand in any value, and `rows[i] = row;` replaces a row
  that owns data.
- `rows.sort_by("n")` sorts upwards; `"n:asc"` keeps its meaning.
- `grid[i].push(x);`, `.pop();`, `.clear();` and `.sort();` change a row.

## Four first-hour faults (#2934, 2026-12-25)

- `1e21`, `2E-3` and `1e5f64` are floating-point literals. Before, a float
  needed a point and the message advised an integer suffix.
- `[]` is a list as a row (`[[], [2, 3]]`), as an argument (`total([])`) and in
  `rows.push([])`, where the declared type shows its element.
- A read of a missing map key says so on the interpreter and natively. Before,
  only the status code was printed.
- `semaprax run` has 160,000,000 steps without `--max-steps`, the largest
  budget. A case of `semaprax test` keeps 10,000,000.

## Refused Web exports and policies say what to write (#3046, 2026-12-25)

- `SPX-W115` for a parameter, result or local value that cannot cross the
  export boundary has a help line for its type. A `usize` was told to build a
  record; it now names `n as usize` and `n as i64`. Texts, vectors and records
  each have their own.
- `run --caps --policy` whose `entry` names no `fn() -> bool` gives one
  message on the interpreter, `--native` and `--wasm`, with status 2, and
  names the way to run an ordinary `main`.

## `Some(x)` on `v.pop()` takes no generated name (2026-12-25)

- After `while let`, `if let` and `match` on `v.pop()`, the canonical text gave later
  generated names other numbers, so its graph differed from that of the source.

## A Project whose `main` is a program (#3049, 2026-12-25)

- A Project without a `profile` may print, read arguments, files and the environment,
  and share every type and generic function between its modules. `check`, `run`,
  `run --native`, `test`, `build --target native` and `build --target web` join the modules
  into the program that one file would be; those were `SPX-G172` and `SPX-G174`. The entry module's `permit` names
  the authority of all modules ([Project Program v1](docs/PROJECT-PROGRAM-V1.md)).
- `run <project>` takes `--native`, `--allow-*` and arguments after `--`.
- `test` of such a Project runs the cases and laws of every module on the inputs that they
  declare, with the report of a single file and the selection options of a Project.
- Its modules may import `std.*` and the other locked dependencies. Only the functions that
  the Project reaches are joined, and the entry module permits each effect of those.
- Its web package is the page of the program where `web` names only `main`, and else the
  bindings of the functions under `web` with what they reach.
- `npm`, `oci` and `rust` packages keep the scalar contract, and their refusals name the
  commands that work.
- `semaprax fmt` of a Project lends a text to an imported function that takes a
  `borrow str`: `replace_all("a-b", "-", "+")` prints `str"a-b"` and so on, also for
  `std.*`. This was `SPX-T205`, whose help now shows the literal form.
- A contract failure of the native program and the refusals of `build --target native` name
  the functions and the Project as the sources do.

## Texts in trees and expressions (#3040, 2026-12-25)

- A case field of a recursive variant may be a `string`:
  `variant Table { End, Entry { key: string, value: i64, rest: Table } }`. The node owns
  the text, an arm reads it as a `str`, and a new node that takes the name of an arm
  shares it without a copy. Runs on the interpreter, native C11 and Web packages. One
  call holds at most 67,108,864 bytes of such texts, and each copied one counts as one of
  the 1,048,576 nodes ([texts](docs/RECURSIVE-VARIANTS-V1.md#texts)).

## A refused text method names its function (#3047, 2026-12-25)

- `line.to_upper()`, `line.lower()` and `line.trim()` on a `str` name
  `string_to_upper(s)`, `string_to_lower(s)` and `string_trim(s)`, as on a
  `string`, and say that they read ASCII only. The methods stay refused, since
  other languages change `é` too.

## A loop reads the vector of a row (#3043, 2026-12-25)

- `for student in students { total += average(student.scores); }` was the internal
  `SPX-H006: vec_field requires an available named Vec carrier`. The body now reads one
  copy of the row in each iteration, which `fmt` prints as `vec_clone_at`; so do
  `student.scores[j]`, `student.scores.len()` and `for s in student.scores`. A body that
  names no vector of the row copies nothing
  ([a vector in a row](docs/LIST-SYNTAX-V1.md#a-vector-in-a-row)).
- `teams[i].scores.push(x);`, `.pop();`, `.clear();`, `.sort();` and
  `teams[i].scores[j] = x;`, also with `+=`, change a vector of scalars in its row. Each
  copies the row once and replaces it; they were `SPX-T281` and `SPX-T203`.
- `Box::new(Tree::Leaf)`, `left: None`, `tree: borrow Tree`, `root.key = 2`, a nested
  pattern and `record Node { next: Option<Node> }` name the form that runs (#3040).
- A row lent to a function that reads more than its scalars is `SPX-T284` with the copy
  as its help.

## A loop over an `if` of texts, and names that formatting keeps (2026-12-25)

- `for w in if first { a.split(" ") } else { a.split(",") } { … }`, and the same over
  a block, was refused with `SPX-T284`: the loop did not see the type of the list.
- The canonical text of `for x in items.rev()` gave the generated names of later
  functions other numbers, so its graph differed from that of the source.

## Lists and trees built in a loop (#3040, 2026-12-25)

- A loop body may construct a recursive variant, `l = Items::Item { value: i,
  next: l };`, also beside `break` and `continue`. It was `SPX-T252`.
- A loop body may read a whole Copy record or variant from a field,
  `insert(index.root, key)`.
- A loop may walk such data, `match at { Items::End => { open = false; },
  Items::Item { value, next } => { at = next; }, }`. The match was `SPX-T252`.

## A Web instance survives missing memory (#3037, 2026-12-25)

- When the JavaScript engine has no memory for a text, `Bytes`, a map or the program's
  output, a call of a Web package ends with `semaprax.allocation.v1` code 1, as a native
  program does. It now releases every value of the call first, so the same instance can
  be called again. Before, it kept them, and the instance had to be discarded.
- The loader and the module of a package belong together. A module that an older
  compiler made does not check for this, so the new loader refuses it and names the
  missing section `semaprax.host-memory.v1`. Build the package again.

## Generic functions call each other in loops (#3000, 2026-12-25)

- In a generic function a loop may call another generic function with the type
  parameter, `best = larger<T>(best, item);`. It was `SPX-T252`. The call may omit
  the type arguments, also for the row of `for item in items`.
- `larger(items[0], items[1])`, `same(items.len())` and `same(string_len(text))`
  need no type argument any more: the operation decides its type. It was `SPX-T225`.

## A generic function reads a list that has no name (#3000, 2026-12-25)

- `count<i64>([1, 2])`, `count([1, 2])` and `count(rest<i64>(items))` with a parameter
  `borrow Vec<T>` were `SPX-O118` and needed a `let` before the call. The list now
  lives until the call has read it, as for a parameter `borrow Vec<i64>`.

## Refusals in generic functions name the type parameter (#3000, 2026-12-25)

- `a > 0` for `a: T` was refused once per scalar type, and most rows said to write
  `0i32` or `0u8`. One row now says that `>` expects `T` operands, with the form that
  takes the other value as a parameter. An element `items[0]` of a `Vec<T>` counts too.
- `item: borrow Box<T>` said that `Box` is not a type parameter in scope. It is now
  `SPX-T224` with the two forms to write. A file that names `Box` and calls no box
  operation is told when that type is known.
- `let mut sum = a + b; sum = sum + c;` with a refused `a + b` no longer adds that
  `sum` is unknown.

## `println(n)` prints a number (#3044, 2026-12-25)

- `println`, `print`, `eprintln` and `eprint` take one value of any type that a
  template prints: `println(n)`, `println(x * 2.0)`, `println(c.is_digit())` and
  `println(v.len())` were `SPX-T203`. `println(n)` is `println("{}", n)`, and
  `fmt` writes it so. See [`println`](docs/PRINTLN-V1.md).

## Loops over scalars and vectors run faster on the interpreter (2026-12-25)

- `run` and `test` lower a loop to register instructions when it computes only
  with integers, `f64`, `bool` and `char`, also in a function that uses texts,
  records or maps elsewhere. Such a loop may read `xs[i]`, `grid[i][j]`,
  `rows[i].price` and run `for x in xs` or `for row in rows`. Results, statuses,
  positions and step counts do not change. See
  [scalar loops](docs/INTERPRETER-V1.md#scalar-loops).

## A match on a scalar yields a Box, a list, a map or another owner (2026-12-25)

- `match n { 0 => box_new<i64>(3), _ => box_new<i64>(n), }` over an `i64`, `bool`,
  `char` or another scalar was refused with the internal text `droppable
  refutable-match result reached the copy-only cleanup skeleton` (`SPX-H006`). An arm
  may yield `Bytes`, a map, a set, a `Vec`, a `Box` or an `Iter`, as it already may over
  an `Option`.

## Branches in a loop beside owned results of two scopes (2026-12-25)

- A function that held one owned `Option`, `Result` or other variant with a text, and
  another in an outer loop, was refused with `SPX-H006` when an inner loop had an `if`
  with two sides, a `match`, a guard or an `&&` condition: `while loop body changes owned
  liveness` and similar texts. The check compared the order of the two values, not who
  owns them. Such programs now run on every engine.

## Four tests of invariants and contracts use canonical sources (#3034, 2026-12-25)

- Three Project fixtures were refused with `SPX-G170`: a record stood after a
  function, or a function on one line. They now hold the text that `fmt` prints.
- The field rename in an invariant expected a changed `@id`; a rename keeps it.

## A text that was given away can be assigned again (2026-12-25)

- `let shown = string_len(string_format("{}", previous)); previous = line;`
  was `SPX-O101` "String replacement starts with an unavailable owner" for a
  text of a built-in call. The earlier use now passes a copy, as it does for
  a text the source spells as `string`, so the assignment has a text to
  release.
- A function of the file that has the name of a local of a provided function
  keeps its result: `first("ab").unwrap_or(-1)` beside a call of
  `string_to_f64` was `SPX-T203`.
- `fmt` writes `println("{row.item}")` back as written; it had printed
  `println("{}", { let _if7 = string_as_str(row.item); _if7 });`.
- The text an arm takes out of an `Option<string>` is lent as a view:
  `match name(true) { Some(text) => width(text), None => 0, }` and a `let`
  from such a `match` were `SPX-T205` for a `width(text: borrow str)`.
- `None => [],` in a `match` that is the result of a function returning a
  `Vec<T>` is the empty vector; it was `SPX-T211`.
- `fmt` writes the copy of a text that is given away and read again,
  `take(string_from_str(name))`; it had printed `take(name)`.

## A printed `f64` reads back, and both cost few steps (#3032, 2026-12-25)

- `string_to_f64(text)`, `f64(text)` and `float(text)` read an exponent: `1e+16`,
  `1E-5`, `2.5e3`. Every text that `string_from_f64` writes for a finite value gives the
  same bits back. A number may have any number of digits. The value is the nearest `f64`,
  the even one of two, over the whole range; `1e400` is `inf` and `1e-400` is `0.0`, as
  Python's `float` has it. `None` stays for `inf`, `nan`, `0x10`, `1_000`, `+1`, `.5`,
  `5.` and a text with a space.
- In the interpreter `string_from_f64(x)` of a long number took about 3,400 steps. It
  takes 100, and reading a number takes 100 and one for each byte, whatever the value is
  ([Interpreter](docs/INTERPRETER-V1.md#provided-text-functions)). **Changed steps:** a
  run that reads or prints an `f64` reports fewer `steps_used`.
- `scripts/check_f64_text.py` compares reading and printing with Python, for the sources
  that every engine runs and, with `--interpreter`, for the operations in their place.

## A failed command says how to find the place natively (2026-12-25)

- A file with a permit that fails under `run --native` ends its report with a help line:
  `semaprax run <file>` with the same arguments and input reports the place, and performs
  the effects again. Nothing is run twice unasked. Executables of `build` do not have it.

## A helper that takes and returns a text no longer copies it (#2997, 2026-12-25)

- `out = emit(out, i)` with `fn emit(out: string, n: i64) -> string { out + ... }`
  copied the whole text twice in every round, on the interpreter and natively, so
  100,000 rounds took about six seconds. A read of a `string` name that no path
  reads again now hands over the text itself. Values, steps and failures are
  unchanged. [Owned String Loops](docs/OWNED-STRING-LOOPS-V1.md#the-last-read-of-a-text)
  states the rule.

## The end of the step budget names what can help (#2997, 2026-12-25)

- When 20,000,000 steps were not enough either, the message only named the
  largest `--max-steps`. It now says that a larger budget helps a program that
  ends, and names `semaprax run --native` beside it.
- The `run_source` tool no longer names the largest `max_steps` to a run that
  already had it.

## A generic function visits a vector with `for` (#3000, 2026-12-25)

- `for item in items` over a `Vec<T>` in the body of a function with the type
  parameter `T` was `SPX-T284`, and `items.enumerate()` and `items.rev()` were
  refused too. Each `item` is now a `T`, for a borrowed and an owned vector, as in
  the function written for `Vec<i64>`.

## A loop calls a generic function without written type arguments (#3000, 2026-12-25)

- `for i in 0..3 { n += count(a); }` was `SPX-T252` while `count<i64>(a)` ran. A loop
  body or condition now infers the type arguments as any other code does. The rule
  for what a loop may call is the same for both forms.
- An argument that is a field of a named value gives its type: `count(team.scores)` was
  `SPX-T225` and needed `count<i64>(team.scores)`.

## Flags that grant a single file a directory or a variable (2026-12-25)

- `semaprax run <file>` takes `--allow-write <dir>`, `--allow-read <dir>` and
  `--allow-env NAME`, on the interpreter and with `--native` (#3036). A single
  file that permits `fs.write` writes whole files with `file_write_new` and
  `file_write_atomic` below the named directory only; one that permits
  `process.environment.read` sees the named variables only; `file_read_text`
  and `file_status` also take a path that begins with a directory of
  `--allow-read`. The module still declares the permit and a flag never adds
  one. Without its flag such a file does not start, with one line that names
  the flag and status 2; before, `run` refused it with `SPX-F102` or
  `SPX-B103`. A program with these permits may print more than once.
  `docs/TEXT-TOOLKIT-V1.md`, "Flags that grant", states what is confined and
  what is not. Not built and not tested.
- After an independent review: no flag grants `/`, `/dev` or `/proc` or a
  directory in them; a built program refuses arguments that follow its flags
  without `--`; `file_write_atomic` keeps the permission bits of the file it
  replaces (no set-id bit; a new file has 0600); the flags do not combine with
  `--caps`, `--policy` or `--profile`; with `--json` a refusal is a record
  (`SPX-F102`); the interpreter opens each directory once and refuses in the
  order of the built program. The C was compiled with `-Wall -Wextra -Werror`
  at -O0, -O2 and with ASan and UBSan. Rust not built and not tested.

## Output appears while the program runs (#3039, 2026-12-25)

- `semaprax run`, `run --native` and the executable built from a single file
  publish each completed write at once. Before, all output appeared at the end
  of the run, and a failed run showed none.
- What a program printed before a failure, Ctrl-C or `SIGTERM` stays. The report
  of a failed run ends with `published before the failure: 2 lines (13 bytes) of
  output` in place of `not published: ...`.
- Stdout and stderr keep the order of the program. Before, stderr came first.
- A pipe gets each line, a terminal each write, and a regular file blocks of
  65,536 bytes.
- `run --json`, `semaprax test`, the Web packages and every Project command
  profile keep the old rule. [Println](docs/PRINTLN-V1.md#when-output-appears)
  lists them.

## A streaming Project command without memory ends with a status (#2993, 2026-12-25)

- A native command whose manifest reads standard input as a stream of text or
  data ended the process when the host had no memory for a `string` or a
  `Bytes`. It now ends with `semaprax.allocation.v1` code 1, releases what it
  holds, and names that status below `SEMAPRAX language command failed`, as a
  single-file command does. The two older stream profiles with terminated
  strings are unchanged.

## A compiled command names the status that ended it (#2993, 2026-12-25)

- A native command of a language-command, line, network, HTTPS or stdin-stream
  Project wrote `SEMAPRAX language command failed` and nothing else when a
  language status ended it. Below that sentence it now writes the status, for
  example `  language status semaprax.status.v1/semaprax.command-budget.v1/3`.
  The streaming command of a Web package writes the same line. Standard output
  stays empty and the exit status stays 2. A failure with no status, such as
  input above the capacity, keeps the sentence alone.
- `semaprax run <file> --caps .. --policy .. --native` prints that status below
  the sentence where the interpreter names no denied effect.

## A form brings its provided function in every file (#3036, #3043, 2026-12-25)

- `a == b` on two lists and `for name in t.names` over the texts of a field were
  refused with an unknown function in a file without a `{}` template or another
  word that asks for one. The parse alone now decides what a file needs.

## A by-value `match` or `if let` arm yields one owner handle (2026-12-25)

- `match half(n) { Some(h) => map_set(m, "a", h), None => map_new<string, i64>(2usize), }`
  was `SPX-T258`: beyond scalars and Copy values, an arm could yield only a
  `string`. An arm of a by-value `match` or `if let` now also yields `Bytes`,
  a `Map`, a `Set`, a `Vec`, a `Box` or an `Iter` on the interpreter and
  natively. Each reached arm hands its value to the slot of the match, as a
  `string` arm does.
- A record or variant with an owned field, and any arm of `match own` or
  `match borrow` outside the earlier rules, keep `SPX-T258`.
- The Web build admits the same arms: over an `Option` or a Copy variant, and
  over a scalar with literals, or-patterns and guards. An `Iter`, which takes
  two words, moves through the storage of the match.

## `f64_round_to` keeps the sign of a zero (2026-12-25)

- `f64_round_to(-0.0, 2)` is `-0.0` on every engine, as `f64_round_to(-0.004, 2)`
  is and as Python rounds it. It was `0.0`, which only a division or a printed
  sign tells apart.
- The documents say that `string_lines` leaves out a `\r` at the end of the text.
  The function has always done so.

## An `f64` prints its shortest text (#3032, 2026-12-25)

- **Changed output:** `string_from_f64(x)` and an `f64` in a `{}` without decimals print
  the fewest digits that read back as the same value, as Python's `repr` does:
  `0.1 + 0.2` is `0.30000000000000004`, `2.0` is `2.0`, `1.0e20` is `1e+20`. They printed
  six decimals. Write `{:.6}` for `0.300000` as before. `NaN`, `inf` and `-inf` stay.
- `x.to_string()` and `str(x)` of an `f64` are `string_from_f64(x)`. They were `SPX-T203`.
- The function is SEMAPRAX source, so the interpreter, native code and the web print the
  same bytes. `scripts/check_f64_text.py` compares it with `repr` on random bit patterns.
  See [String Plus](docs/STRING-PLUS-V1.md).

## One rule for the value of `main` (2026-12-25)

- A single file with any permit, written or implied by a `println`, is a
  command: the value of `main` is its exit status (`0..=255`) and is not
  printed. A file without a permit is a calculation: the value is printed
  and the status is 0. Before, a file whose one permit was
  `process.stdout.write` printed the value after its output and exited 0.
- `print("done")` shows `done`, no longer `done0`.
- A printing `main` that returns a value outside `0..=255` is refused
  (`SPX-F116` on the interpreter, the same text natively) with a help line:
  end `main` with `0`, and print the result with
  `println(string_from_i64(value));`.
- `run --json` of a file whose one permit is `process.stdout.write` reports
  `semaprax.single-file-command.v1`, as every command does, in place of
  `semaprax.single-file-run.v1`, and exits with the value of `main`.
- Such a file takes arguments after `--` like every command.
- Projects and the web package are unchanged. No other permit is implied.

## Closures that take turns keep their own body (#3030, 2026-12-25)

- On the interpreter, a closure that runs often could give the value of another
  closure of the same loop, such as `apply(|x| x * 3 + s, 1)` for
  `apply(|x| x + 1, s)`. Native code and the Web were right. A closure value no
  longer copies its function either.

## A map made in a loop condition (#3031, 2026-12-25)

- `while map_len(counts(i)) > 0usize { … }` runs: the map ends before each
  outcome, as a text made there does. `check` refused it with `SPX-H006`.

## Comparisons between commas are no type arguments (2026-12-25)

- `f(a < b, b > (0))`, `[a < b, b > (0)]` and `assert_eq(a < b, b > (0));` were
  read as `a<b, b>(0)`, a call with type arguments, in a contract clause as in a
  body. A list that names a parameter, field, `let` or `for` name of the file,
  or `result`, is now two comparisons (#3035).
- The table of `f64_round_to` in the tests follows the rule for exact halves
  that `f64_round_to(0.125, 2) == 0.12` has had since #3036.

## Generic functions borrow a vector (#3000, 2026-12-25)

- A generic function may take `borrow Vec<T>`, as in
  `fn at_or<T>(items: borrow Vec<T>, index: usize, other: T) -> T`, and the
  caller keeps its vector. The rules are those of `borrow Vec<i64>` for each
  type that a call uses. Before, only `own Vec<T>` was admitted (`SPX-T224`).
  A loop may call such a function: `total = total + at_or<i64>(items, at, 0);`.

## A command Project names the function that its profile refuses (#2934, 2026-12-25)

- A Project with one of the owned-data command profiles that has a function
  such as `fn find(n: i64) -> Option<i64>` is refused with `SPX-G174` at that
  function, and the help says what a signature may hold. Before, it was the
  internal `SPX-H006` without a place.

## `Some(x)` and `None` as arguments, fields and new values (#2934, 2026-12-25)

- `find(Some(4))`, `User { age: 3, nick: None }` and `best = Some(n);` take the
  type that the parameter, the field or the variable declares, as `let` and
  results already did. The same holds for `Ok(v)` and `Err(e)`. Before, they
  were an unknown function or value.

## Operators on the type parameter of a generic function (#3000, 2026-12-25)

- A generic function over values or vectors of `T` may use arithmetic,
  ordering and negation on `T`, as in
  `fn largest<T>(a: T, b: T) -> T { if a > b { a } else { b } }`. It is checked
  for each type that a call uses: `largest<bool>` is refused (`SPX-T208`) at the
  operator, and the help names the call. Both operands have the type `T`, so
  `a > 0` stays refused.

## The detailed type mode for Projects, MCP and the editor (#3008, 2026-12-25)

- `check <project> --type-detail` lists the steps that set an expected type,
  through imported functions too.
- The MCP tools `check_source` and `check_project` take `type_detail`, and the
  language server takes the initialization option `semaprax.typeDetail`.
- The mode stays opt-in: a local 0.5B model repaired 3 of 90 programs with the
  ordinary text and 2 with the detailed one (`docs/TYPE-DETAIL-V1.md`).

## Definition of a row field and of a library name in the editor (#3034, 2026-12-25)

- In `semaprax lsp`, `textDocument/definition` finds the field of a loop row and
  a field key such as `"id"` through the checked project. A name from the
  standard library leads to its `use` in the same file. Both answered `null`.

## Calls in record invariants, and functions used as values (#3034, 2026-12-25)

- A rename or a signature change of a function also changes the `requires`
  clauses of a record. Before, it was refused with an unknown function.
- A rename also changes a function used as a value, as in `apply(twice, n)`, and
  leaves a parameter or binding of the same name alone.
- `query --calls`, `context` and `impact` list the record whose clause calls a
  function of the same file, and `references` reads clauses that bind names.

## A repeated rename in the editor checks nothing again (#3034, 2026-12-25)

- `semaprax lsp` kept only the renamed project after a rename, so the next request
  on the unchanged text checked the project from the start. It now keeps the
  project before and after the rename.

## A witness as a test, and names that look like constants (#3011, 2026-12-25)

- `semaprax test before.spx --against after.spx --as-test <case-id>` prints a
  test that states one difference: the result, the output, a file, or the order
  or number of calls. It ran in both versions first, and only the first passes.
- `SPX-LINT023` reports a pattern such as `LIMIT => 1` when `LIMIT` is an
  imported constant: the name matches every value and compares nothing. It also
  reports a local in capitals with the name of a constant.
- A guard may end with a constant, `value if value == LIMIT => 1`. It was
  refused with a help that named this very form.
- The live agent campaigns report the turn of the first pass of the candidate's
  own tests and the tokens before and after it, per attempt and in recounts.
- The reserved Zero comparison lane is stated as historical: its releases since
  v0.10.0 have no source language.

## Trees, linked lists and expressions (#3040, 2026-12-25)

- A case field may name its own variant, or one that leads back to it:
  `variant Tree { Leaf, Node { left: Tree, key: i64, right: Tree } }`. The field
  refers to an immutable node, so the value stays Copy: `root = insert(root, key)`
  works in a loop, and two trees may share a branch
  ([Recursive Variants v1](docs/RECURSIVE-VARIANTS-V1.md)). The other fields are
  Copy scalars or records of them.
- One run makes at most 1,048,576 nodes; more end it with `semaprax.runtime.v1`
  code 4. The interpreter, native C11 and `--target web` run such programs.
- `==`, vector elements, map keys and values, type arguments and records that
  hold themselves stay refused, each with what to write instead.

## More ensures proved, and a warning through dependencies (2026-12-25)

- `--contract-verdict` walks a function whose paths it had given up on once
  more, taking together those that bind the same values, so that a long
  `match` into a `bool` no longer leaves a later `ensures` open.
- The same second walk reads a callee without `ensures` in place of its call,
  so `if valid(state) { state } else { 2usize }` and a bound written as
  `max_depth()` are followed. So is a callee with no loop that calls only
  conversions and vector and byte operations, and then `byte_value(byte) - 48`
  keeps what is known of `byte`, and `get_or(view, at, 0)` is never `-1`.
- `--include-dependencies` judges the dependency functions that the Project
  never calls too. Before, their clauses were listed as not checked.
- `SPX-S114` also reports an `ensures` that only a property sample breaks,
  such as `result > x` of a function that returns `x`, as
  `--contract-verdict` already did.
- `check --emit-certificate` writes replayable certificates for the linear
  `ensures` clauses it can show (`semaprax.contract-certificate.v1`, #3017).
- A Project's `semaprax.proof.json` is replayed and pinned by `semaprax.lock`;
  when the lock names it, `check` refuses a missing, stale or failing one.
- Certificates cover `match` on scalars, conversions, assignment, and calls
  whose callee contracts are listed as premises; `--emit-certificate` names
  every proved clause that gets none (#3017).
- A certificate lists the facts at each loop head. Replaying shows them on entry
  and after one pass, without search, and refuses forged ones (#3017).
- `[interfaces]` in the package manifest binds an implementation to a required
  contract; a weaker or unshown one is refused (`SPX-J146`, #3017).
- `check --replay-only` accepts stored certificates only and names each
  `ensures` without one.
- `check`, `build` and `run` no longer replay the formatter's kernel before
  printing the first literal. It is replayed in the tests of the build, against
  a checked-in table with its digest; the formatted bytes are unchanged (#2998).
- The laws of a Project compare `decreases` measures, as those of a single file
  do (#3013).
- `check --contract-verdict`, `--replay-only` and contract certificates state
  their `scope` and `premises`, in text and JSON.
- Sums, differences and products with a constant are compared term by term,
  so `result == value * 2` of `value + value` under a bounded `requires` is
  proved (#3017).
- A path knows that a remainder is smaller than its divisor and that a
  product with a constant is divisible by it, so `result < upper` of
  `value % upper` is proved.
- A path that has compared two numbers bounds their difference, so
  `if now >= deadline { 0 } else { deadline - now }` is never negative.
- The sample behind that warning takes at most 250,000 steps for a source and
  1,000,000 for a Project, in equal shares for the functions with an `ensures`.
  `--contract-verdict` and `properties` sample as before.
- Project `check`, `--lint`, the SARIF form and the language server find that
  warning in what the load checked, and resolve nothing a second time for it.
  SARIF with `--lint` and the language server read the lint warnings there too.
- A Project without a contract is warned (`SPX-S114`) when its calls break a
  `requires` of a dependency.

## Several joins append in place, and a run at the largest step budget names `--native` (#2997, 2026-12-25)

- `text = text + a + b` copied the whole text for each round of a loop in the
  interpreter, so its time grew with the square of the length. It now extends the text
  where it is, as `text = text + a` does. Values, steps and failures are unchanged.
- A failed append at the text limit reports its position again.
- A run that exhausts 160,000,000 steps was told to raise `--max-steps`, which accepts no
  more. It now names `semaprax run --native`, which has no step budget.

## A playground that runs in the browser (#3010, 2026-12-25)

- `scripts/build-playground.sh <directory>` builds a static page that checks,
  formats and runs one file with the compiler itself, as a WebAssembly module
  without imports. It has examples, arguments, standard input and links that
  hold the program in the address (`docs/PLAYGROUND-V1.md`). No page is hosted.
- The compiler library leaves out its TLS, password, job store and release
  signature modules on `wasm32`, and starts no thread for a run there.

## A text field that is given away and read again is copied (#3022, 2026-12-25)

- The rule for a text that is given away and read again now takes the text
  field of a record that a name owns: `take(p.name) + take(p.name)` and, in a
  loop, `println(c.name + ":" + t);` pass `string_from_str(string_as_str(p.name))`
  at the earlier use. They were `SPX-O109` and `SPX-T252`. A later use of the
  whole record counts as a later read; a sibling field does not.
- `check --lint` no longer reports `SPX-LINT022` for `println("{name}!")`,
  which copies its value itself, and names a copied field as `p.name`.

## A warning for a name in braces outside a template (2026-12-25)

- `Ok("odd {n}")` and `let s = "v={n}";` print the braces: only
  `string_format("…")` and the lines that print are templates. Where the name
  in the braces is a parameter or a local of the function, `check` and `run`
  now warn with `SPX-S115` and name the template. Nothing else changes.
- Silent for templates, for texts such as `{"a": 1}`, for `{{n}}` and for a
  name that the function does not have. No committed `.spx` file is reported.

## `vec_sort` on texts, and a help for a list of variants (#3022, 2026-12-25)

- `vec_sort<string>(names)` and `vec_sort(names)` for a list of texts are the
  sort that `names.sort();` is (`vec_sort_owned<string>`). They were
  `SPX-T281` without a help.
- A list of variants stays `SPX-T281`, now with a help that names the record
  a list stores: a number for the case and the values of the cases.

## A text that is given away and read again is copied (2026-12-25)

- Where a name the source spells as `string` gives its text away (a `string`
  parameter of a function of the file, `+`, `vec_push`, a record field, a
  variant payload such as `Some(name)`, a value of `string_format`, a `let` or
  an assignment) and is read or replaced later, the earlier use passes
  `string_from_str(string_as_str(name))`. In a loop a use of a name of outside
  is followed by itself.
- A name bound to a sum of texts, to `string_from_str(…)` or to
  `string_format(…)` counts as a text for this rule, beside a parameter, a
  literal and a result of a function of the file.
- `fmt` writes the copy as `string_from_str(name)`, and a second `fmt` leaves
  that text unchanged.
- Every such program was refused before (`SPX-O101`, `SPX-T252`); the last use
  still gives the text itself, and accepted programs are unchanged. Nothing is
  copied in a closure, for a name bound more than once, or for another type.
- `check --lint` reports each copy as `SPX-LINT022`, and not the copy that a
  line that prints makes of its own value.
- `s += s;` and `let c = a + b;` followed by a read of `a` now verify.

## Row checks ask the declarations once per vector (#3036, 2026-12-25)

- Sorting, uniqueness, iteration, calls that pass a vector, `set`, copies of a row and
  row loops looked the record up in the declarations for each row they checked in the
  interpreter. They now ask once and check every row against the answer. Values, steps
  and failures are unchanged.

## A pushed row asks the declarations once (#3036, 2026-12-25)

- `rows.push(Row { … })` looked the record up in the declarations for every row in the
  interpreter. It does so once for each place in the program, and then checks only the
  row. Values, steps and failures are unchanged.

## Values take half the room in the interpreter (#3036, 2026-12-25)

- Every value took the 184 bytes of a borrowed byte slice, also each `i64` of a vector
  and each field of a row. A slice is now shared behind one pointer, and a value takes
  96 bytes. Values, order, steps and failures are unchanged.

## A text is read as an `f64` in one operation (#3036, 2026-12-25)

- `string_to_f64(text)` and `f64(text)` ran about 400 steps of provided source for a
  price like `12.25` in the interpreter. It is now one operation, as `split` and `join`
  are. Values, steps and failures are unchanged.

## Rows of records take less memory in the interpreter (#3036, 2026-12-25)

- The fields of a record were held in a tree node with room for eleven of them. They
  now take the room of the fields that the record has: a vector of 100,000 rows with
  three fields took about 300 MB. Values, order, steps and failures are unchanged.


## A vector in a field reads like a vector (#3043, 2026-12-25)

- `Team { scores: [] }` takes the element type from the field, and `t.scores.len()`,
  `t.scores.is_empty()`, `t.names.join(", ")` and `for x in t.scores` read the vector
  in a field. A loop over the texts of a field copies each text.
- The refusals of `t.scores.sort()`, `t.scores = …`, `t with { scores: … }` and a loop
  over a field of records name the form to write. A missing `@id` on a record that
  holds a vector is named with the declaration to write.

## Counting by a row's text in one operation (#3036, 2026-12-25)

- `totals = map_add(totals, row.name, row.amount);`, `totals[row.name] = row.amount;`
  and `totals[row.name] = totals.get_or(row.name, 0) + row.amount;` in a `for borrow`
  loop run as one operation in the interpreter, as they already did for names and
  literals. The text is copied only for a key that enters the map. Values, steps and
  failures are unchanged. See [string collections](docs/STRING-COLLECTIONS-V1.md).

## Records that own a vector are stored in a vector (#3043, 2026-12-25)

- `Vec<Student>` is admitted for `record Student { name: string, scores: Vec<i64> }`
  with an `@id` on the record and on every field. It was refused with `SPX-T281`.
  Creating, pushing, replacing, reserving, clearing, popping and `vec_clone_at` work on
  every engine; `for i in 0usize..vec_len<Student>(items)` with a copy of each row
  reads them. A `Vec` of texts in a field stays refused, and so do sorting, a
  uniqueness query, a field update and iterators over such rows. See
  [owned leaf collections](docs/OWNED-LEAF-COLLECTIONS-V1.md#records-that-own-a-vector).
- A copy that fails half-way releases what it had copied.
- `average(student.scores)` in a loop, with a helper that borrows a vector of scalars,
  is admitted. The checker accepted it and lowering failed with `SPX-H006`.

## Remainders of the first-hour probes (#3018, #3019, #3029, #3032, 2026-12-25)

- The text of a borrowed record is copied where a `string` is taken:
  `string_format("{} is {}", user.name, user.age)`, `"+" + user.name`,
  `all.push(user.name)`, `User { name: user.name, … }`, `{ user.name }` as a result.
  It was `SPX-O108` or `SPX-O104`. `let name: string = user.name;` ran on the
  interpreter only and stopped a native build with `SPX-B104`; it now builds.
- `size(user.name)` lends the field to a `borrow str` parameter, and the methods of a
  text work on it: `user.name.contains("d")`, `.replace(…)`, `.split(…)`.
- `println(e)` prints the text that `Err(e)`, `Ok(t)` or `Some(t)` binds. It was `SPX-T203`.
- `f(Some(2))`, `f(None)`, `f(Ok(n))` and `f(Err("x"))` take the type of the parameter.
- `v[m[key]]` converts the `i64` that a map holds, and `counts[k] < 5` compares its `usize`.
  `sizes[k] = v.len();` stores a `usize` in a `Map<string, usize>`.
- `Option<Point>`, `Result<Counter, i64>` and `Result<Item, string>` of a record or a class
  whose fields are scalars and texts. They were `SPX-T223`; the file gets the variant with
  those fields. `Some(p)`, `Ok(p)`, their patterns and `?` work on it, in loops where no
  field is a text ([Prelude Shorthand](docs/PRELUDE-SHORTHAND-V1.md)).
- `v.iter().map(|x| …)`, `v.filter(|x| …)` and `[x * 2 for x in v]` stay refused; the help
  is now the loop that builds the list, not a closure with types.
- `help language find:<word>:0` also names the compiler-owned functions.
- The `SPX-T274` help for a map of records names a `Vec` and a `Map<string, i64>` of places.

## A character as the key of a map (#3036, 2026-12-25)

- `counts[c] = counts.get_or(c, 0) + 1;` counts the characters of a text in a
  `Map<string, i64>`: a `char` where a map takes a `string` is
  `string_from_char(c)`. It was `SPX-T205`. `let mut counts = map_new();` learns
  that type from it. See [Map Syntax](docs/MAP-SYNTAX-V1.md).
- `Map<char, V>` stays refused. Its help names `Map<string, V>`, and the one for
  `usize`, `i32` and `u8` keys names `Map<i64, V>`.

## A row's text is read where it lies (#3036, 2026-12-25)

- The interpreter copied the text of `row.name` at every read. It no longer does
  where the text is only compared, looked up in a map or inspected:
  `row.name == "x"`, `counts.contains_key(row.name)`, `row.name.starts_with("x")`.
- A read checks its row in one walk over the fields, and `items.len()` and
  `items[i]` on a vector of records ask the declarations once for each place in the
  program. Values, steps and failures are unchanged.

## Faster Web modules (#2996, 2026-12-25)

- An overflow or division check goes away where the result always fits: for loop
  counters, for remainders, and for what a program computes from those and from
  literals. A nested loop over `(i * j + j) % 7` takes about 60% of the time it took.
- A loop that reads the bytes of a text looks the text up once, and `match` on
  `byte_get` or `str_byte_at` stores no `Option<u8>`. Counting words byte by byte takes
  about 60% of the time.
- `a + b` on texts ends both operands in one step. A text at the end of its block grows
  there, and a literal on the right is not copied first. Building a text from pieces
  takes about 57% of the time. A program at the exact limit of live texts may now hold
  one more, since such a literal is no longer one.
- A read of a record in a vector looks the vector up once, and small records are copied
  with loads and stores. Updating rows takes about 40% of the time.

## Faster native text checks (#3036, 2026-12-25)

- Native programs check borrowed text as UTF-8. The check now takes eight ASCII bytes
  at a time from the start of the text, so long ASCII text costs about 0.04 ns for each
  byte, down from 0.28. It accepts and refuses the same texts.

## Faster native vector loops (#3036, 2026-12-25)

- A push, a write or a move of a native vector stored the vector header in parts and
  read it back whole, which made the processor wait each time. The header is now
  copied field by field, and the small vector operations are part of the loop that
  uses them. Every ownership check stays. Filling and summing a `Vec<i64>` of 200,000
  entries takes 0.73 ms, down from 1.7, and updating rows of a `Vec` of records takes
  a tenth of the time.
- Code that only records a failure no longer sits in the middle of each native
  function, so executables are up to 4% smaller.

## Native map keys without a copy (#3036, 2026-12-25)

- `m = map_add(m, string_from_str(word), 1)` copied the word before the map looked it
  up. Native maps and sets now read such a key, a literal, a slice or a number's
  digits where it is. Adding to a `Map<string, i64>` takes about 51 ns, down from 88.
- `Map<string, string>` and `Set<string>` also keep the first eight bytes of a key
  beside its entry.

## Native `string_format` with one allocation (#3036, 2026-12-25)

- A native `string_format` made a text for each piece and joined them one by one. It
  now writes all pieces into one text and reads views, slices and numbers where they
  are. `string_format("{} {}", i, name)` takes about 33 ns, down from 170.

## Faster native maps (#3036, 2026-12-25)

- An insert into a native map searches once and moves entries of a shorter chunk.
  A `Map<i64, i64>` with 1,000 scattered keys takes about 50 ns for each insert, down
  from 70, and a lookup takes 26 ns, down from 38. A `Map<string, i64>` keeps the
  first eight bytes of each key beside its entry, which takes about 15% off a
  `map_add` and 30% off a lookup.

## Native `text += a + b` without a text for `a + b` (#3036, 2026-12-25)

- `out += string_from_i64(n) + ","` built the joined piece, copied it into `out` and
  released it, with up to four allocations. Native programs now write the pieces into
  `out` directly. See
  [appending in place](docs/NATIVE-STRING-CONTENTS-V1.md#appending-in-place).

## Smaller counterexamples, with records (#3036, 2026-12-25)

- Arguments that refute a clause from the body are moved toward zero while the
  refutation holds.
- A failed contract names a record or variant argument whose fields are all
  scalars by its constructor, where it showed `<record>` or `<variant>`.

## `check` warns of a clause known to be false (#3036, 2026-12-25)

- `check` and `check --lint`, their `--sarif` form and the language server
  report `SPX-S114`, with the call that reproduces it,
  for a clause that a run of the body refutes. The exit status is unchanged
  without `--fatal-warnings`.

## A counterexample gives the call to paste (#3036, 2026-12-25)

- The evidence of a `counterexample` in `check --contract-verdict` ends with
  `to reproduce, call \`f(..)\``. A sampled float is written as a number where it
  was the hex digits of its bits, and a `u8`, `i32` or `usize` argument found
  from the body carries its suffix.


## The decoding grammar follows the parser and is measured in an engine (2026-12-25)

- `scripts/grammar` reads `let Some(n) = v else { … };`, `for i, x in enumerate(v)`,
  `for (i, (x, y)) in a.zip(b).enumerate()`, `(a..b).rev()` and `.step_by(n)`, and a text
  over several lines. It admits only the escapes of the lexer, a block that stands for a
  value only with a value or a leaving statement at its end, a value `if` only with `else`,
  and a function with a result only with such a body. 1,504 committed sources and 286 others
  that the parser reads are admitted; of 347 sources broken by one deleted or swapped token,
  340 are refused (#3009).
- `scripts/grammar/decode.py` loads the grammar into llama.cpp and writes each task free and
  under the grammar. With `qwen2.5:0.5b` on 8 tasks, 120 tokens each: free, the parser reads
  0 of 8 outputs; under the grammar 3 of 8, and 1 passes `check`. Three outputs did not
  close a `main` within the limit, and one output cost over 150 seconds.

## A literal path for the file reads; the use before a moved value (2026-12-25)

- `file_read_text("data.txt")` and `file_status("data.txt")` take a literal or a named
  `string` as their path, as `file_read_text_or` did. Both were refused with `SPX-T205`
  (#3036).
- `SPX-O101` shows the use of the name before the refused one as a related location: the
  statement that took the value (#3036).

## `fmt` writes no text that is not read back (2026-12-25)

- `fmt` replaced a file with text that does not parse where a `let Some(b) = v.pop() else
  { return …; };` stood in a branch: exit 0, and `fmt --check` then failed with `SPX-P106`.
  Every format route now reads the text with everything back before it is used, where no
  shorter text was read back already and the source is not that text. A file whose text is
  not read back keeps its bytes and gets the refusal of `check` (here `SPX-T312`), or
  `SPX-P106` at the function. The cost is one parse, only in that case.

## `fmt` keeps the forms of a first try (2026-12-25)

- Also tuples: `(a, b)` for the record value, `(i64, i64)` for the record name and no
  declaration of the record. 1,386 bytes in 6 of 286 files.
- Also `v[i].f`, `v[i].f += x`, `if let Some(x) = v.pop()`, `v.pop().unwrap_or(d)`,
  `v[i] = w`, `v.len() as i64`, `match f(x)`, `|x| e` and a character in a format. After
  a `pop`, no `println` and no size of that file was written back: the parser takes names
  for a `pop`, so those lines read back only together with it.
- Also `else if` for an `if` that is all an `else` holds, and `const NAME: T = v;` with
  `NAME` for the function and its calls, all of them together or none.
- A `match` over texts with an arm that leaves, standing as the arm of another `match`,
  is the statement that its text with everything is read as. It was refused with
  `SPX-T312`, and `fmt` needed two runs to settle.
- Also `v[i] = x`, `v[i] += x`, `c as i64`, `(n) as char`, `"#".repeat(3)`, `let mut v = [];`,
  `for item in items` and `2` for `2usize`. 30 of 32 size literals, 13 of 14 empty lists and
  every other such place in 18 fresh programs read back as the same program.
- The parses of the small forms follow the places found in a declaration instead of the
  size of the file: `std/pattern` kept 8 places long for want of a parse.
- `fmt` writes back `let (a, b) = line.split(",");`, `v.push(x)` on a list that began empty,
  `for (i, (x, y)) in a.zip(b).enumerate()`, `g[1][2] = 7`, `g[1][2] += 1`, `g[1][2]`,
  `[[0; 3]; 2]`, `max`/`min`/`abs`, `i64(text)`, `s += x + y` and a loop body without its
  `0`, each where a parse gives the same text with everything. A 870-byte program had
  6,076 bytes after `fmt`.
- `[[0; 3]; 2]` no longer brings in `vec_filled_i64`, which its rows never call. The text
  with everything had that function and a written `vec_filled_rows_i64(…)` did not, so
  `fmt` kept eight provided functions in that program.

## `fmt` keeps a loop over a value (2026-12-25)

- `for word in text.words() {` and `for n in [4, 49] {` stay as written. `fmt` printed
  `let _if2: Vec<string> = string_words(text);` and `for word in _if2 {`; 5 of 17 fresh
  programs had such a loop.
## Reads of a record's field in a vector (#3036, 2026-12-25)

- The interpreter looked the record up in the declarations at every `row.field` of
  a `for borrow` loop and every `rows[i].field`. It does so once for each place in
  the program, and then checks only the row. Values, steps and failures are
  unchanged.

## Forms that a first try uses (#3036, 2026-12-25)

- `let (a, b) = line.split(",");` and `let [a, b] = values;` name the elements of a
  list. Another number of elements fails at run time with `semaprax.contract.v1` code 1,
  and the message gives both numbers. See [Tuples](docs/TUPLES-V1.md#names-for-a-list).
- `[0; 25]`, `[""; n]` and `[[0; width]; height]` make a list of equal elements, and
  `let mut rows: Vec<Vec<i64>> = [];` takes `rows.push(row)`. See
  [lists](docs/LIST-SYNTAX-V1.md#a-list-of-equal-elements).
- `max(a, b)`, `min(a, b)`, `abs(x)`, `sum(v)`, `len(v)` and `str(n)` are the methods of
  these names; `"#".repeat(3)`, `n.to_string()`, `s.push(c);`, `s += c;`, `v.clear();` and
  `v.sort_by("n:desc");` work, and so do methods on `string_to_lower(text)`. They were
  `SPX-T203`, `SPX-T205` or `SPX-T250`. `len(text)` stays refused. See
  [Method Calls](docs/METHOD-CALLS-V1.md#functions-of-other-languages).
- `text[1]` stays refused, because it is a character in some languages and a byte in
  others, and the help now writes both.
- `0 <= r < 4` stays refused, and the help writes `0 <= r && r < 4`.
- `rows.sort_by(…)` with a comparison function stays refused, and the help writes the key it
  stands for, as in `rows.sort_by("price:asc");`. A key that is no field names the fields.
- `for (i, (a, b)) in pairs.enumerate()`, `for (a, b) in v.zip(w)` and `zip(v, w)` are
  loops. See [Range For](docs/RANGE-FOR-V1.md#positions-and-other-orders-of-a-vector).
- `grid[r][c] = x;` and `grid[r][c] += x;` write a cell of a `Vec<Vec<T>>` by replacing
  its row. See [Nested Vec](docs/NESTED-VEC-V1.md).
- An arm may be a statement `if` or a `match` without a value, without a block around it:
  `'F' => match facing { North => y += 1, … },`.

## Loops make and match results that hold a text (#3036, 2026-12-25)

- `for line in lines { match parse(line) { Ok(n) => { … } Err(message) => { … } } }`,
  `if let Some(name) = find(i)` with an `Option<string>`, `return Err("bad");` and a declared
  variant with a `string` payload work in loop bodies. They were `SPX-T252`. Every iteration
  releases the active case once. A value from before the loop, a `Bytes` payload and `?` stay
  refused. See
  [Owned String Loops](docs/OWNED-STRING-LOOPS-V2.md#variants-that-own-a-string).

## A vector stores records with more than two texts (#3036, 2026-12-25)

- A record element of a `Vec` may own a `string` or `Bytes` in every one of its one to
  eight fields. A third was `SPX-T281`. The room follows the number of owned fields:
  349525 rows of three texts, 1024 rows of eight `Bytes`. See
  [Owned leaf collections](docs/OWNED-LEAF-COLLECTIONS-V1.md#element-and-storage-boundary).

## A field stands in the middle or is filled (#3036, 2026-12-25)

- `{:^20}` centres a text or a number, and `{:-^30}`, `{:.<20}` and `{:0>5}` fill with
  the character in front of the side, also as `{name:*^9}`. They were `SPX-T204`. See
  [String `+`](docs/STRING-PLUS-V1.md).

## Two lists compare with `==` (#3036, 2026-12-25)

- `a == b`, `a != [1, 2]`, `text.split(",") == ["a", "b"]` and `assert_eq(a, b)` compare
  two lists of scalars or `string` by length and elements. Neither list is taken. They
  were `SPX-T207`. Lists of records or of lists stay refused, and the help says so. See
  [List Syntax](docs/LIST-SYNTAX-V1.md#equal-lists).

## A variant case may list its types (#3036, 2026-12-25)

- `variant Token { Number(i64), Symbol(char) }`, `Token::Number(3)`,
  `Token::Number(n) => …` and `Token::Symbol('(') => …` are accepted. They were
  `SPX-P106`. The canonical text names the fields: `Number { value: i64 }`, and
  `first` to `fourth` for more than one. See
  [Pattern Sugar](docs/PATTERN-SUGAR-V1.md#rules).

## A missing value leaves a function that returns owned data (#3036, 2026-12-25)

- `let Some(n) = string_to_i64(text) else { return Err("bad"); };` works in a function that
  returns `Result<i64, string>`, a `Vec` or another owned value, and so does
  `match o { Some(n) => { … Ok(n) } None => { … Err("bad") } }`. It was `SPX-T258`. See
  [Pattern Sugar](docs/PATTERN-SUGAR-V1.md#rules).
- `n as f64` is accepted for the `n` of `Some(n)` and `Ok(n)` where the source shows its
  type, and for a name bound to a `match` or `if`. It was `SPX-P106`.
- `vec![0; n]` and `vec![1, 2]` are the lists `[0; n]` and `[1, 2]`, `v.clone()` copies a
  vector of scalars or texts, and `c as u8` converts a `char` below 256 and fails for any
  other. They were `SPX-P106` and `SPX-T203`.
- `let line = raw.trim();` stays refused, now as `SPX-T203` at `trim` with `string_trim(raw)`
  in the help; a later `parts[0]` was `SPX-P106` before it.

## A `let mut` vector is replaced whole (#3036, 2026-12-25)

- `grid = step(grid);`, `row = [];`, `row = [1, 2];` and `row = next;` are accepted, in
  loops and branches too. They were `SPX-U105`. The old vector is released once, when
  the new one exists, by the plan that already replaces a `string`. See
  [replacement](docs/STRING-REPLACEMENT-V1.md#an-owned-vector).

## Two lists that both grow, and rows copied by index (2026-12-25)

- `let mut a = []; let mut b = []; a.push(1); b.push(2);` works. The push onto the
  list declared last was refused with the internal code `SPX-H006` ("branch join has
  conflicting cleanup initialization histories") after a push onto an earlier one.
- `points[i] = points[j];` and `points[i] = Point(points[j].x, 5);` work for rows of
  plain values, as `numbers[i] = numbers[j];` did. They were refused with `SPX-O101`.

## Loops read record texts and row bytes directly (2026-12-25)

- `let c: string = string_as_str(sale.item);`, `byte_len(rows[i].data)` and
  `byte_get(rows[i].data, at)` work in a loop body. They were refused with the
  internal code `SPX-H006`, although the same read through a name was accepted.
- What a loop body still leaves out, such as a new list of records that hold
  texts, is refused with `SPX-T252` and names a form that compiles.

## `file_status` in a program without texts builds natively (2026-12-25)

- `match file_status(path) { 0 => 1, code => code, }` with a lent literal path ran
  on the interpreter, and the native build stopped with `SPX-B102`: the generated
  C called a text helper that it left out when no function makes a `string`.

## A text `match` that leaves, and one parse for the small forms (2026-12-25)

- A `match` over texts with an arm that leaves, `"stop" => { break; }`, is the statement
  `if` that its text with everything is read as, where an item or the end of a loop body
  follows it. It was `SPX-T312`, and `fmt` needed two runs to settle such a file.
- The same `match` as the last item of an `if` branch, and on a value that is not a name,
  `match next() { "stop" => { break; } _ => { … } }`, is accepted as well. `SPX-T312` keeps
  an exit out of a value that is being built; here every other arm ends as a statement.
- `fmt` tries every small form, template line and line of a block with one parse before it
  searches, and the parser reads a file for its records and for its own `println` once
  instead of at every list, `push` and template.

## Popped values and numbers from texts (#3036, 2026-12-25)

- `f64(text)` and `i64(text)` also work in a file with a cast such as `count as f64`.
  The type after `as` was taken for a name of the file, and the call was `SPX-T203`.
- `v.pop()` stands where any value does: `v.pop() + v.pop()`, `f(v.pop())`,
  `match v.pop() { Some(x) => …, None => … }`, `if let`, `while let Some(x) = v.pop()`
  and `v.pop().unwrap_or(0)`. It was `SPX-T203`. See [Vec Pop](docs/VEC-POP-V1.md).
- `i64(text)` and `f64(text)`, also `int` and `float`, read a number and fail with
  `semaprax.contract.v1` code 1 where the text has none. See
  [numbers](docs/TEXT-TOOLKIT-V1.md).
- `map_new()` has room for 65,536 keys, `q.push((1, 2))` makes room on a list of tuples
  that began as a literal, and the last arm of a `match` may leave out its `,`.
- A list without a type also takes it from `if let Some(n) = string_to_i64(text)`.

## A record with a text can state an invariant (#3036, 2026-12-25)

- In a single file, `record Account { owner: string, balance: i64, }` with
  `requires balance >= 0` can be built and passed. It was `SPX-T309`. A literal
  and a `with` update are checked; a clause reads scalar fields and `string_len`
  of a text. A field of such a record is not written in place, and a Project
  still refuses it. See [record invariants](docs/RECORD-INVARIANTS-V1.md).

## A field store into a record that owns a value is refused plainly (#3036, 2026-12-25)

- `row.n = 2` on a record that owns a `string` or `Bytes` ended in the internal
  `SPX-H006`. It is now `SPX-U109` with the update to write,
  `let next = row with { n: … };`.

## A single file's `main` and tests speak for its clauses (#3036, 2026-12-25)

- `check <file> --contract-verdict` reported a clause that `main` or a `test_`
  function reached, and that held, as not checked: the run is on a thread of its
  own, which did not keep the record of the functions it entered.

## Field identities from the record (#3036, 2026-12-25)

- A record with `@id("geo.city")` and none on its fields may be sorted by a field and
  written in a list: its fields get `geo.city.name`, which `fmt` prints. It was
  `SPX-T311` or `SPX-T320`. A record that gives some of its fields an `@id` keeps that
  message. See [lists](docs/LIST-SYNTAX-V1.md#records-without-id).
## Out of room for records on the Web is a call-depth failure (2026-12-25)

- A Web program whose nested calls had no more room for their records ended with a bare
  `unreachable`. It now ends with `semaprax.runtime.v1` code 1, the call-depth failure.
- A Web package has room for the records of 256 nested calls, up to 8 MiB, or 512 KiB
  with `byte_range`. It had 64 KiB, which 64 calls with eight records of eight numbers
  used up, while the interpreter and native code returned the result.

## Faster maps and sorts in a Web package (#3036, 2026-12-25)

- A map in a Web package finds its keys by a hash index instead of a search in key
  order. 100,000 lookups among 20,000 integer keys take 5 to 6 ms of CPU time in Node.js
  instead of 17, and text keys gain about as much. Keys that were chosen to collide
  are searched as before. A map with room for at most 8 entries has no index.
- `vec_sort` counts the bytes of 128 numbers or more instead of comparing them. The
  sort benchmark takes 0.7 ms instead of 15.

## The generated web page shows a failure (#3036, 2026-12-25)

- The page of a `--target web` package shows `Failed:` with the message and the
  status when the program fails or cannot start. It stayed on `Loading…` before.
- The module, the loader and what the page shows after a success are unchanged.

## A failed run says how much it did not print (#3036, 2026-12-25)

- After a failure report, stderr has one line such as `not published: 2 lines
  (13 bytes) of output; a failed run publishes no output`, when the run had
  printed something. It holds for `semaprax run`, `run --native`, built
  executables and `semaprax test`.
- What is published, the exit statuses and `--json` reports are unchanged.

## Validation without short-lived lists (#3036, 2026-12-25)

- Validation asks a plain type such as `i64` about its parts without a list, and
  walks the children of an expression without one list for each node. The checks,
  their order and their diagnostics are unchanged.

## Counting in a map in the interpreter (#3036, 2026-12-25)

- `m[key] = m.get_or(key, 0) + 1;`, `m = map_add(m, key, n);` and `m = map_set(m, key, n);`
  run as one operation in the interpreter and copy the key only when it is new.
  `map_get_or` and `map_has` read a `str` key without a copy. Step counts, statuses
  and `--max-bytes` are unchanged. See
  [String Collections](docs/STRING-COLLECTIONS-V1.md#backends).
## An `own` vector parameter takes a push (#2988, 2026-12-25)

- `fn add(v: own Vec<i64>, x: i64) -> Vec<i64> { v.push(x); v }` is accepted. A
  function may assign an `own` parameter of a `Vec`, `Map` or `Set` type and a
  `string` parameter, as it could a scalar one: it means `let mut` of a second name
  at the start of the body, which `fmt` prints. These were `SPX-U101`.

## A push that always fails is refused (#3020, 2026-12-25)

- `check` refuses `vec_push` onto a list literal, onto an immutable name that holds
  one, and the call of a function that always pushes onto the vector it is given,
  when that vector is a list literal. A literal has room for its elements only, so
  these compiled and then failed with `semaprax.vec.v1` code 1.

## A recursive function that prints (#3036, 2026-12-25)

- A function that calls itself, directly or through others, may print on all
  engines when `main` prints. It was refused with `SPX-T269`. The output budget of
  the run bounds it, as it does for a loop.
- A recursive method may print too when another class has a method of the same name.

## Many texts in a Web package (#3036, 2026-12-25)

- A Web package keeps up to 786,432 texts of vectors in its own memory, up from
  65,536. Splitting a text into 196,608 fields and joining them takes 17 ms of CPU
  time in Node.js instead of 8.6 s, and counting 294,912 words 30 ms instead of 5.3 s.
- With nearly 65,536 texts alive, each new one searched the whole table for an
  unused entry. A module now fills three quarters of its table and then makes a larger
  one, and uses the loader only past the largest.
- Every module with texts can hold that many, and starts with 6 to 13 pages of memory
  instead of up to 26.

## Native appends without a text for the piece (#3036, 2026-12-25)

- `out += "…"`, and the same with a named text, a view, a slice or a number, made a
  text for the piece, copied it and released it. Native programs now write its bytes
  straight into `out`. `string_replace` takes about a third of the time and
  `string_join` half of it. See
  [appending in place](docs/NATIVE-STRING-CONTENTS-V1.md#appending-in-place).

## Native text grown by several pieces in a statement (#3036, 2026-12-25)

- `text = text + a + b` copied all of `text` for each statement in native programs,
  so a loop of them took time in the square of the length. It now appends to `text`
  in place, as `text = text + a` and `text += a + b` already did: 20,000 steps to
  109 kB went from 75 ms to 1.5 ms. The limit of 16 MiB stays. See
  [appending in place](docs/NATIVE-STRING-CONTENTS-V1.md#appending-in-place).

## Values in the fields of a line (#3036, 2026-12-25)

- `println("{name} is {score:.1}")` prints the values of `name` and `score`, as
  `println("{} is {:.1}", name, score)` does; also `{row.item}`, `{v[i]}`,
  `{v.len()}` and `{a + b}`, and in `print`, `eprintln`, `eprint` and
  `string_format`. `fmt` writes a line of a template this way. See
  [println](docs/PRINTLN-V1.md).
- **Changed:** a line of one literal printed `{name}` and `{{name}}` with their
  braces. `println("{{name}}")` prints `{name}`, and `println("{nmae}")` with a
  name that the file has not is `SPX-T204`. No committed source had such a line.

## Arms that build a record with a text (#3036, 2026-12-25)

- A variant of the file is an element of a tuple, `fn next(l: Light) -> (Light, i64)`,
  and a record of scalars and such variants may be built, read, returned and
  assigned in a loop.
- `match light { Red => ("red", 3), Green => ("green", 2), }` and arms that build a
  record with a `string` or a variant of scalars were `SPX-T258`. See
  [tuples](docs/TUPLES-V1.md#where-the-type-comes-from).

## Types of empty lists and bare case names (#3036, 2026-12-25)

- `let mut out = [];` and `let mut m = map_new(8);` take their type from the first
  later use that shows one: a push or an insert, a function of the file that takes
  the name, or the result. See [an empty list](docs/LIST-SYNTAX-V1.md#an-empty-list).
- `match light { Red => 3, … }` and `let light = Red;` name a case of a variant
  without the variant. See [pattern sugar](docs/PATTERN-SUGAR-V1.md#rules).

## Lists of rows without identities and types (#3036, 2026-12-25)

- A file that writes no `@id` on a type keeps its records in a `Vec` without one:
  the parser gives `module.Record` and `module.Record.field`, and `fmt` prints them.
  Such a file was `SPX-T281`, `SPX-T223`, `SPX-T311` or `SPX-T320`. A file with some
  identities is still told which are missing. See
  [records without `@id`](docs/LIST-SYNTAX-V1.md#records-without-id).
- `City("Graz", 292)` builds a record from one value for each field.
- `[1.5, 2.5]`, `[true]`, `['a']`, and lists of records, tuples and vectors need no
  declared type where every element shows the same one.
- `vec_sort_by(rows, "n:desc")` and the other `vec_*` functions take the type
  argument from their vector.
- `for (name, n) in pairs { … }` reads a `Vec` of tuples of two to four elements.
- `string_to_i64(word).unwrap_or(0)`. See
  [an `Option` with a fallback](docs/PRELUDE-SHORTHAND-V1.md#an-option-with-a-fallback).

## Web build of a sort over rows with text (#3036, 2026-12-25)

- `build --target web` of a program with `vec_sort_by` over a record that owns a
  text or bytes ended in an internal error (`text memory number BOUND`).
## Functions of scalars run from registers in the interpreter (2026-12-25)

- `run` lowers a function whose values are all scalar once to instructions over
  registers. In a prototype, loops of a million iterations took 6 to 12 ms where
  the walk over the resolved source took 600 to 1,000 ms.
- Values, `steps_used` and stage work are those of the source. A call that fails
  or passes a limit runs its source, so statuses and positions are unchanged
  ([Interpreter](docs/INTERPRETER-V1.md#scalar-functions)).

## Provided text functions run as one operation in the interpreter (2026-12-25)

- `run` answers a call of `string_split`, `string_lines`, `string_words`,
  `string_join`, `string_replace`, the trims and pads and nine more provided
  functions at once, where it walked their source expression by expression. The
  steps charged are exactly those of the source.
- A call that fails, or that the step budget does not cover, runs the source, so
  statuses, positions and `steps_used` are the same. Each function is compared
  with its source once in an evaluation and keeps the source when they differ
  ([Interpreter](docs/INTERPRETER-V1.md#provided-text-functions)).

## Scalar variables and literals are read directly in the interpreter (2026-12-25)

- `run` answers a whole scalar variable, or an integer or boolean literal, before
  the general dispatch over the remaining expression forms. Steps, traces and
  results are the same.

## Less work per call and per record row in the interpreter (2026-12-25)

- `run` decides which compiler-owned operation a call names from its identity's
  family, where it asked up to nine tables one after the other. A call of a
  program's own function asks none.
- A record whose every field is a scalar is classified without the general walk,
  and `row with { … }` classifies its base once. Steps, statuses and results are
  the same.

## `v.pop()` and `v.last()` (2026-12-25)

- `vec_pop<T>(v)` returns a vector without its last element, on the interpreter,
  native C11 and Core Wasm, and is admitted in loops. An empty vector fails with
  `semaprax.vec.v1` code 2 ([Vec Pop](docs/VEC-POP-V1.md)).
- `v.pop();`, `let x = v.pop();` and `x = v.pop();` are statements over it, and
  `v.last()` reads the last element. A list could not become shorter by one, so a
  stack was a vector and an index.

## Rows and texts written and read by index (2026-12-25)

- `rows[i].n = x;` and `rows[i].n += x;` change one scalar field of a row, and
  `v[i] += x;` one scalar element. They are `vec_update_field`, `vec_set` with
  `with` for Copy rows, and `vec_set`; they were `SPX-P106`
  ([rule](docs/LIST-SYNTAX-V1.md#changing-a-row-or-an-element)).
- `names[i] = x;` and `names[i] += "!";` on a `Vec<string>` are `vec_replace`;
  they were `SPX-P106`.
- `day.names[i]` reads a text of a `Vec<string>` in a record field as a copy,
  through the provided function `vec_string_at`.
- The help for an index of a `Vec<Bytes>` named `vec_clone_at<Bytes>` and
  `vec_replace<Bytes>`, which are refused. It names a record around the bytes.
- `SPX-T320` says that the record and its fields need an `@id`.

## Resource functions beside the rest of a program in a Web package (#3036, 2026-12-25)

- `semaprax build --target web` builds a file that has functions which take a
  resource and also prints, reads input or uses text, records or collections. The
  loader returns `owned` and `output` together. Such a file was refused with
  `SPX-W116`, `SPX-W114` or `SPX-W111`.
- A file that declares a resource and has no such function builds as well.

## Iterators over `Vec<Bytes>` in a Web package (#3036, 2026-12-25)

- `semaprax build --target web` builds a file that moves a `Vec<Bytes>` into an
  iterator, with `for own` or `iter_next`. It was refused with `SPX-W131`.
- The same holds for a `Vec` of records with two `Bytes` fields and one scalar
  field, and for its iterators, and for a `Box` that owns `Bytes`.

## Path proofs follow lengths (2026-12-25)

- The contract verdict proves clauses over `byte_len` and `vec_len`, and calls
  that pass records, vectors or views use the callee's proved clauses (#3013).

## Path proofs look through `while` (#3036, 2026-12-25)

- `check --contract-verdict` can prove an `ensures` of a function with a `while`.
  It finds bounds on the differences between the assigned numbers and vector
  lengths and the unchanged values that hold at every head of the loop, apart for
  each value of the assigned `bool`s. No invariant is written. Range `for`,
  `break`, `continue` and `return` are followed. A loop with an assigned field,
  a `for` over values, and a clause about a product are still left open. See
  [contracts and tests](docs/CONTRACTS-AND-TESTS-FACTS-V1.md).

## No verdict counterexample through a failing callee (2026-12-25)

- The contract verdict no longer reports a counterexample for a clause on a
  sample that already breaks a callee's `ensures` (#3013).

## The single-file contract verdict observes `main` (2026-12-25)

- `check <file> --contract-verdict` runs a `main` without effects, so the
  clauses it reaches are no longer reported as not checked (#3013).

## Path proofs follow `match` (2026-12-25)

- The contract verdict proves `ensures` clauses through `match` arms, guards
  and variant constructors (#3013).

## The contract verdict proves path by path (2026-12-25)

- `ensures` clauses such as `result == left + right`, the bounds of a `clamp`
  and clauses over record fields are proved as `body_paths` (#3013).


## `--editor-project` accepts methods, invariants and laws (#3034, 2026-12-25)

- `check --editor-project` answers for a Project with class methods, invariants
  or law sources. The index then also has `records`, methods have an `owner`,
  and the subject of a law contract is an identity row. Reports of other
  Projects keep their form. See
  [the wire contract](docs/EDITOR-PROJECT-V1.md#wire-contract).
- The Python adapter reads these rows for navigation, references and call
  hierarchies. It has no rename in such a Project.

## `semaprax lsp` renames parameters and local names (#3034, 2026-12-25)

- References and rename also answer for a parameter or a local value, in a
  project and in a single file. The result is checked, and each expression must
  use the value that it used before; a closure parameter that would take over a
  captured value is refused although the text checks.
- A single file also has rename for functions, fields and cases. See
  [language server](docs/LANGUAGE-SERVER-V1.md#rename).

## `semaprax lsp` answers references and rename (#3034, 2026-12-25)

- The installed language server lists every name of a function, method, type,
  case or field in a project, and renames it in all files. A rename is applied
  to a copy and checked; it is refused when a use would change its declaration.
- The server keeps the last project that passed and answers hierarchies,
  references and quick fixes from it until a text changes. Before, each such
  request linked and validated the project again. See
  [language server](docs/LANGUAGE-SERVER-V1.md#rename).

## A type or field rename plans from the checked Project (#3034, 2026-12-25)

- `rename_declaration` of a type, class, field, method or case built a graph of
  the base Project for its plan, although the candidate already held the
  checked Project. The plan now reads the retained declarations and edges and
  joins the uses to them. This was 12% of the samples of a field rename on
  `catalog-normalizer-project`. Results and diagnostics do not change. See
  [nominal rename](docs/PROJECT-NOMINAL-RENAME-V1.md).

## `patch-receipt` checks its Project once before it asks (#3034, 2026-12-25)

- The command opened a semantic service, which checks the Project a second time
  to fill a cache that only a later refresh reads. It now asks a snapshot, as
  `change`, `query` and `review` do. Receipts and diagnostics do not change. See
  [patch receipts](docs/PROJECT-PATCH-RECEIPT-V1.md).

## `explore` reads the graph once for all its pages (#3034, 2026-12-25)

- Every page read the retained graph again, and every row of a page digested the
  complete inventory and rendered the page so far. The rows and their digest are
  now read once for the summary and all pages, and a row is measured by its own
  length. This was 55% of the samples of `explore` on
  `catalog-normalizer-project`. The snapshot bytes do not change.

## One command checks its Project once before it asks (#3034, 2026-12-25)

- `change`, the Project form of `query` and the Project form of `review` opened
  a semantic service, which checks the Project a second time to fill a cache
  that only a later refresh reads. They now derive a snapshot from the revision
  they already checked. Outputs and diagnostics do not change. See
  [the workflow commands](docs/UNIVERSAL-SEMANTIC-WORKFLOW-CLI-V1.md).

## The C and Wasm facts of a candidate share one validation (#3034, 2026-12-25)

- A Project candidate records the C11 and Wasm bytes of its entry and test
  program. Each target validated the program again, although the first
  validation still borrowed it. The Wasm target now uses that receipt. A
  program that native code refuses has none, and Wasm validates it itself.

## A linked program without Agents is validated once (#3034, 2026-12-25)

- Linking an owned-data program ends with a complete validation. The Project
  build then attached the Agent inventory and validated the program again, also
  when that inventory was empty. It now repeats the validation only where an
  Agent changes the program, as the scalar profile did already.

## A file is searched once for the provided functions it uses (#3034, 2026-12-25)

- Every parse walked its tokens several times for each function that the
  compiler can provide as source. One walk now notes which of their names the
  file holds, and only those are looked at. In a debug build this was 19% of
  the samples of a function rename and 18% of `references` on
  `catalog-normalizer-project`. No accepted file or output changes.

## Lists beside other values in a Web package (#3036, 2026-12-25)

- `semaprax build --target web` builds a file that has a `List<i64>` beside
  texts, records, vectors, closures or output, and gives the results of
  `semaprax run`. It was refused with `SPX-W130`, or with `SPX-W116` as if the
  output were at fault. A file with nothing beside its lists keeps its module.
- A Web package with a `Map` or `Set` beside a `List` reported the limit of a list
  for fewer than 8,192 items. Its list cells had the memory of the other values.
  A raw module or an `--export` package with both is now refused with `SPX-W130`.

## The time of a Web package (#3036, 2026-12-25)

- `semaprax build --target web` builds a single file that also permits
  `clock.read`. `instantiate` and `instantiateBytes` take the option `clockMs`, the
  time that `clock_read` returns. A program that reads the clock does not load
  without it, as no engine starts it without a time. The page of the package
  supplies the time of its load. Every permit of a single-file command-line program
  now has a web form.

## Environment of a Web package (#3036, 2026-12-25)

- `semaprax build --target web` builds a single file that also permits
  `process.environment.read`. `instantiate` and `instantiateBytes` take the option
  `env`, an object of strings by name; an absent one is empty, and the runtime
  never reads the environment of the process. Order, limits and the failure of an
  index past the last variable are those of the other engines. `semaprax run`
  still refuses such a file.

## Files in a Web package (#3036, 2026-12-25)

- `semaprax build --target web` builds a single file that also permits `fs.read`.
  `instantiate` and `instantiateBytes` take the option `files`, an object with the
  contents of each file, a `Uint8Array` or a string, by its path; the program
  reads no other file. `file_read_text` and `file_status` have the limits and
  codes of `semaprax run`. Such a file was refused with `SPX-W116` if it printed,
  read arguments or called `file_status`. The option `fileReadText` stays.

## A loop body may pass a callback (2026-12-25)

- `total += apply(inc, i);` and `apply(|x: i64| x * k, i)` in a `while` or
  `for` body were `SPX-T252` "call `apply` is not admitted in loop bodies",
  and the call had to move into a helper function. A by-value parameter of
  a function type over Copy scalars, such as `fn(i64) -> i64`, is now an
  admitted loop-call parameter: a named function or a closure owns nothing,
  so the iteration has nothing to release. HIR validation's
  loop place rule also takes a name that holds such a function
  (`let step = inc;` before the loop, `twice(step, total)` inside).

## A loop body may hold an `Option<string>` or `Result<T, string>` (2026-12-25)

- Inside a `while` or `for` body, a call that returns `Option<string>` or
  `Result<T, string>` (Copy scalar `T`), `Some(text)` / `Err(text)`, and a
  `match` on such a value were each `SPX-T252`, so parsing a line into a
  result and matching it had to move into a helper function. All three are
  now admitted by the source verifier, HIR resolution and HIR validation.
  The value belongs to the iteration. An own match of a value made before
  the loop stays refused (`ownership of ... changes inside a while loop`);
  `match borrow` of one is admitted. First version, written without a
  build.

## Types of record fields, and more loop sources (#3036, 2026-12-25)

- The parser knows the scalar fields of the records of a file: `sale.count as f64`,
  `counts[sale.day]` with an `i64` field, and `println(row.price)` in a loop. The
  result of `vec_sort_by` and `vec_update_field` keeps its row type without a
  written one. These were `SPX-P106`, `SPX-T203` and `SPX-T205`. See
  [without `as`](docs/CASTS-V1.md#without-as-and-without-usize).
- `string_as_str(x)` of a value that is a `str` already is that `str`; it was
  `SPX-T263`.
- `for (i, w) in text.split(",").enumerate()`, `.rev()` and `.iter()` on a call, and
  a loop over a block or an `if` whose ends are calls. See
  [a call as the source](docs/RANGE-FOR-V1.md#a-call-as-the-source).
- The refusal of `v.pop()` and `v.remove(i)` shows a stack with a length and a
  queue with an index.

## Decimals round an exact half to the even digit (#3036, 2026-12-25)

- **Changed output:** `{:.2}`, `{:>8.2}`, `string_from_f64` and `f64_round_to` give an exact
  half to the even digit, as Python, C, Rust and Go print it:
  `string_format("{:.2}", 34.625)` is `34.62`, it was `34.63`, and
  `f64_round_to(2.5, 0)` is `2.0`, it was `3.0`. No other value changes. An `f64` such as
  `2.675`, which is a little less than its text, was never a tie. See
  [case and float text](docs/STRING-PLUS-V1.md#case-and-float-text).
- **Changed output:** a negative value that rounds to zero keeps its sign, also as
  in those languages: `string_format("{:.2}", -0.004)` is `-0.00`, it was `0.00`.

## Decimals in a print template (#3036, 2026-12-25)

- `println("{:.2}", x)`, and any other `f64` in the template of `println`, `print`,
  `eprintln` or `eprint`, brings in the function that writes it. A file without a
  `string_format` of its own was refused with `SPX-T203`, unknown function
  `f64_fixed_text`.

## A copy of long standard input keeps the bound of owned bytes (#3036, 2026-12-25)

- A native single-file program held the bytes of standard input under the
  131,072-byte bound of an owned `Bytes` value, and the first repair raised
  that bound for every byte operation of the program, so `bytes_copy` of a
  524,288-byte text succeeded natively where the interpreter and the web
  refuse it. Now only holding and viewing a value follow the input limit of
  16,777,216 bytes. A value the program makes keeps 131,072 bytes on every
  engine, and a copy of a longer view of standard input is refused with
  `semaprax.byte-buffer.v1` code 2 natively as on the interpreter.

## Environment of a Web package (#3036, 2026-12-25)

- `semaprax build --target web` builds a single file that also permits
  `process.environment.read`. `instantiate` and `instantiateBytes` take the option
  `env`, an object of strings by name; an absent one is empty, and the runtime
  never reads the environment of the process. Order, limits and the failure of an
  index past the last variable are those of the other engines. `semaprax run`
  still refuses such a file.

## Files in a Web package (#3036, 2026-12-25)

- `semaprax build --target web` builds a single file that also permits `fs.read`.
  `instantiate` and `instantiateBytes` take the option `files`, an object with the
  contents of each file, a `Uint8Array` or a string, by its path; the program
  reads no other file. `file_read_text` and `file_status` have the limits and
  codes of `semaprax run`. Such a file was refused with `SPX-W116` if it printed,
  read arguments or called `file_status`. The option `fileReadText` stays.


## Arguments and standard input in a Web package (#3036, 2026-12-25)

- `semaprax build --target web` builds a single file that reads arguments or
  standard input. `instantiate` and `instantiateBytes` take them as the options
  `args`, an array of strings, and `stdin`, a `Uint8Array` or a string; an absent
  one is empty. The limits and their sentences are those of `semaprax run`. Such a
  file was refused with `SPX-W114` or `SPX-W116`. Files and the clock stay refused.

## Short lines of a Web package without a host call (#3036, 2026-12-25)

- A default Web package gathers what it prints in module memory and hands it to
  the host 4,080 bytes at a time. A million printed numbers take 51 ms instead of
  173 ms. The limit, the order within each channel, the failure over the limit and
  the rule that a failed call publishes nothing are unchanged.

## A Web package writes 16 MiB (#3036, 2026-12-25)

- A run of the default Web package of a single file writes 16,777,216 bytes to
  stdout and stderr together, as `semaprax run` does; it was 65,536. Over the
  limit the error has the same status and the same sentence on every engine.
  The module and its memory are unchanged. `--profile text-toolkit-v1` keeps
  65,536 bytes.

## `day.sales[i].name`, and rows of a record from another file (2026-12-25)

- A vector in a record field is indexed: `day.hours[i]`, `day.sales[i].name`,
  `week.first.sales[i].n`. It was a parse error (`SPX-P106`).
- `semaprax fmt` of a Project reads the records of its other files, so
  `rows[i].name` of an imported record prints `vec_field<Sale>(rows, i, "name")`.
  It printed `vec_get`, which was then refused (`SPX-T281`). The same holds for
  the texts a loop over such rows lends
  ([rule](docs/LIST-SYNTAX-V1.md#fields-of-a-row)).

## `run` and `test` have 10,000,000 steps without `--max-steps` (2026-12-25)

- 70,000 insertions into a `Map<string, i64>` take 1,190,313 interpreter steps,
  more than the default of 1,000,000, so `run` stopped a program without input.
  The default of `run` and `test` is 10,000,000, and still 200 more for each byte
  of input up to 50,000,000. `--max-steps` and its limit are unchanged, and so is
  the default of the library, `interpret`, MCP and a run under `--policy`
  ([rule](docs/TEXT-TOOLKIT-V1.md#steps-and-input)).
- A loop that never ends stops after about two seconds instead of half a second.

## Text views and string maps in type renames (#3034, 2026-12-25)

- `vec_str_at`, the bytes of a `string`, a `Map<string, i64>` type and
  `stdin_stream_chunk` no longer make a Project refuse the references and the
  renames of its types and members.

## Renames in Projects with laws (#3034, 2026-12-25)

- `change preview` and the semantic transactions refused every Project with a
  law source, because they read it as a program. They now leave it as it is, and
  so does a rename of a type or a member.
- The occurrence proof of type references and renames now reads `yield` and the
  types of a `yields` clause.

## Consuming loops and function values in type renames (#3034, 2026-12-25)

- A `for own` loop, a closure, a function named as a value or a call of a
  function value no longer makes a Project refuse the references and the renames
  of its types and members.

## Rename the fields and methods of classes (#3034, 2026-12-25)

- `rename_declaration` now selects a field or a method of a class and updates
  every use, also through subclasses and `super`. `member_kind` in the change
  catalog adds `class_field` and `method`. A method that overrides or is
  overridden is refused, because only its name joins the two.

## Call hierarchy with methods, invariants and laws (#3034, 2026-12-25)

- The call hierarchy of `semaprax lsp` was empty in every Project of several
  files with a class method, a record invariant or a law source. It now shows
  method calls, and a record as the caller of the functions in its invariant
  clauses. The `check --editor-project` report is unchanged.



## The contract verdict proves path by path (2026-12-25)

- `ensures` clauses such as `result == left + right`, the bounds of a `clamp`
  and clauses over record fields are proved as `body_paths` (#3013).

## The contract verdict takes a single file and dependencies (2026-12-25)

- `check <file> --contract-verdict` judges a single file without a manifest.
  `--include-dependencies` judges the clauses of a Project's dependencies.
- A source that cannot be sampled no longer refuses the whole command (#3013).

## The contract verdict judges more integer types and compound clauses (2026-12-25)

- The body decision now covers `i32`, `u8` and `usize` with the checked
  conversions between them and `i64`, and `ensures` clauses that join
  comparisons with `!`, `&&` and `||` (#3013).

## A Web module is planned without a scan of the program per function (2026-12-25)

- Building a Web module, which `check` of a Project also does, read the whole program
  twice for every function to learn whether its vectors live in module memory. Only a
  function with a loop that reads a vector asks now. The modules are the same.

## A linked Project program without agents is validated once (2026-12-25)

- Every linker validates the program that it returns, and attaching the agents of a
  Project validated it again. For a program without agents nothing changed in between,
  so that second validation is gone, as it already was for scalar entries. A program
  with agents is validated again as before.

## Parsing keeps one copy of each token (2026-12-25)

- The tuple pass of the parser copied the text of every name and literal of every
  file. It now moves each token, so a long text literal is held once less while a
  file is parsed.

## A single-file `run` reads its program once (2026-12-25)

- `run FILE` parsed and verified the file for its diagnostics and again to evaluate
  it, and computed the graph revision of an envelope that it does not print. It now
  evaluates the program it checked, and computes the revision only for `--json`. The
  revision took almost all of the time of a short run. Values, statuses, refusals
  and the `--json` envelope are the same.

## A source recheck without a second parse (2026-12-25)

- `run`, `interpret`, the report commands and a patch commit read the file again
  before they finish and refuse with `SPX-I207` when it changed. They compare its
  identity and bytes and no longer parse it again to compare the revision, which
  follows from the bytes. An allocation that failed in that parse ended the process
  after the program had run.

## Fewer interpreter allocations that cannot report their failure (2026-12-25)

- `string_from_i64`, `string_from_usize` and number fields of `string_format` write
  their digits without a scratch text, whose failed allocation aborted the process.
- Adding to, setting in or removing from a map or set updates its one owner in place.
  It had allocated a new carrier, and a typed collection also its signature, for
  each operation.

## Guide for a repository that candidate publication admits (#3034, 2026-12-25)

## A native block no longer releases a borrowed text it names (2026-12-25)

- `let name = r.name;` for a borrowed record, and `let text = if first {
  r.name } else { r.other };`, verified and ran on the interpreter and as
  Wasm, and the native build stopped with `SPX-B102`: at the end of the
  block the emitter released every `string` name the block introduced, also
  one that only names a borrowed text, and wrote `(*field)_live`, which is
  not C. Such names are now left out of the release.

## A list update behind a leaving `match` arm is planned (2026-12-25)

- `let n = match string_to_i64(w) { Some(n) => n, None => { continue; }, };`
  followed by `v.push(n)` or `v[0] = n` in a loop was accepted by `check` and
  then stopped with `SPX-H006` "branch join has conflicting cleanup
  initialization histories" or "lexical loop iteration does not restore
  exact entry ownership" whenever another owner was created after the list.
  The rest of the block moves into the arm that goes on, as a discarded
  `match`, and the plan's collector of vector updates did not look inside
  that statement, so the update was planned as a new owner. It now visits
  the statement like its twins in `src/hir/vec_loop_renewal*`. Programs of
  this shape that were accepted before (no later owner) now record a renewal
  in their plan in place of a transfer.

## A loop body may build a list (2026-12-25)

- The guide of `project-candidate-git-publish` names the source of the approved
  digest and the Git commands that make an admitted bare repository. A plain
  `git clone --bare` is refused for its remote and its shared object files, and
  on macOS a new bare repository is refused for two settings of its config.

## Invariant clauses in references and renames (#3034, 2026-12-25)

- `query <project> references` left out the uses of a record field in the
  invariant clauses of the record when the Project never built the record. They are now listed, and a rename of the field
  changes them. A Project that builds a record with invariants no longer refuses
  the references and renames of its types. A clause that binds a name or selects
  a member of a field refuses.

## Class renames (#3034, 2026-12-25)

- `rename_declaration` takes a class. The rename follows the class into the
  heads of its subclasses, the types of its methods, constructions and
  annotations. Its fields and methods keep their names. A Project with a class
  no longer refuses the renames and the references of its other types, and
  references list a class and its fields.

## Field names in literal keys and row loops (#3034, 2026-12-25)

- One `vec_sort_by`, `vec_unique_by`, `vec_update_field` or `vec_field` in a
  Project refused the references and the renames of every type in it, and so
  did a `for` or `for borrow` loop. The name inside a literal key is now a use
  of its field: a query lists it and a rename changes it. A `for own` loop and a
  class still refuse.

## Project references with classes, invariants and laws (#3034, 2026-12-25)

- `query <project> references` refused every Project with a class method, a
  record invariant or a law source. A method is now a target with its
  declaration and its calls, `super` calls included; each call names the method
  that the receiver type selects. Calls in an invariant clause have the record
  as `caller`, and a law contract is a `law_subject` site of its function.
- An invariant clause that binds names of its own next to a function name still
  refuses the query, and the editor indexes keep to calls between free
  functions.

## Character loops and text reads without copies (2026-12-25)

- Native `out = string_concat(out, string_from_char(c))` writes the bytes of the
  character into `out` and makes no text for it. `string_to_upper` takes about 5 ns
  per byte instead of 20.
- In a Web package `string_starts_with`, `string_contains`, `string_len_chars`,
  `string_compare`, `==`, `<`, `string_byte_at` and `string_trim` read texts of the
  module without a host call. One `string_byte_at` took about 420 ns and takes 3 ns.
- `string_to_i64_radix` makes no copy of its text and divides only for a number
  near the lowest `i64`.

## Character loops in Web packages (2026-12-25)

- `string_from_char(c)` makes its text in module memory, so a loop that builds a
  text character by character, `string_to_upper` and `string_to_lower` make no
  host calls. `string_to_upper` of 64 KB took about 120 ms and takes about 2 ms.

## A large map takes keys in any order (2026-12-25)

- Adding 1,048,576 keys in random order to a `Map<string, i64>` took 95 s in
  native code and 22 s on the web host, because one insertion moved up to half
  of the map. It takes 1 to 2 s and 2 to 3 s. Maps and sets divide their sorted
  entries into chunks and a change moves entries of one chunk, in the
  interpreter, native code and the web hosts
  ([storage](docs/STRING-COLLECTIONS-V2.md#ordered-construction)).
- Order, results and statuses are the same. A map that fits one chunk is stored
  as before. Typed maps and sets keep 65536 entries: more needs a new version of
  the pinned prelude contract.

## Text vectors in Web modules without text operations (2026-12-25)

- `vec_push<string>(names, "a")` in a program that has no other text operation
  left the text behind in WebAssembly at every release of the vector, until
  "owned Bytes live entry limit exceeded". The host keeps such vectors again.

## A lent Box or iterator needs a name (2026-12-25)

- `read(if p { a } else { b })` with a borrowed `Box<T>` or `Iter<T>` parameter, and
  `box_get<i64>(make())`, passed `check` and were refused by `run` and `build`.
  `check` now asks for a name (`SPX-O118`), as for a `Vec`.

## The contract verdict follows calls through contracts (2026-12-24)

- The body decision now reads a call of a non-recursive `i64`/`bool` function
  through the callee's `requires` and `ensures`. A clause that needs a callee
  clause checked only at run time has reasoning
  `body_interval_assuming_callees` and `rests_on`, and is not counted as proved.
- A run of a caller that violates a callee's `requires` makes that row a
  `counterexample` with both argument lists (#3013).

## A comparison in one contract clause no longer opens type arguments (2026-12-24)

- `requires a < b` followed by `ensures c > (0)` was refused with `SPX-P106`,
  because the `<` and the later `>(` were read as a type argument list. Such a
  list now ends at a `requires`, `ensures` or `decreases` that follows a name
  (#3035).

## The contract verdict decides simple `ensures` clauses from the body (2026-12-23)

- For a function of `i64` and `bool` without calls, loops or effects,
  `check --contract-verdict` follows intervals through the body and checked
  arithmetic. It reports a comparison as `proved_statically` with reasoning
  `body_interval` and its `derivation`, or as a `counterexample` with arguments
  on which the function was run (#3013).

## Lines and suffixes beside longer characters (2026-12-25)

- `text.lines()` failed with "text slice bound splits a UTF-8 character" on every
  engine when a line before a line break ended in a character such as `é`.
- `text.ends_with(suffix)` failed the same way when the suffix was as long as a part
  of the last characters: `"é".ends_with("a")`. It is `false` now.
- `text.lines()` takes about 40 percent less time natively.

## Lines and fields past the list limit name the limit (#3036, 2026-12-24)

- A `string_lines` or `string_split` result with more than 1,048,576 texts
  ends with `semaprax.vec.v1` code 3 at the call. The sentence of that status
  names the limits since the list limit was raised (`vector allocation
  failure: no memory, or a capacity over the limit of 16777216 scalars,
  1048576 texts or 8192 byte strings or rows`), on the interpreter and in
  native C11, so nothing was added to the message. One test now runs both
  functions past the limit on both engines and pins the words and the place.

## A single file reads and writes 16 MiB (#3036, 2026-12-24)

- `semaprax run <file>` and a natively built single file have their own
  limits: arguments and standard input 16,777,216 bytes together, stdout and
  stderr 16,777,216 bytes together. They were the 65,536 bytes of the Project
  command profiles, which keep them, as do the Web package and `semaprax
  test`.
- The refusals name the limit: `stdin and arguments must be at most 16777216
  bytes together` (status 2), and `one run may write at most 16777216 bytes
  to stdout and stderr together` (status 1, nothing published).
- Native programs stage both channels and the input in static buffers of that
  size. The standard input of a single file no longer counts against the
  2 MiB of owned bytes on the interpreter.
- `run --json` is unchanged: the envelope with both channels is bounded by
  `--max-bytes` and refused whole with `SPX-F104` when it is over.
  `docs/TEXT-TOOLKIT-V1.md`, "Limits of one run", states what fits.

## `file_status(path)`: a file that cannot be read is a value (#3036, 2026-12-24)

- `file_status(path: borrow str) -> i64` under the existing `fs.read` answers
  what `file_read_text(path)` would meet: 0 for a regular file that opens for
  reading within 1 MiB, otherwise the `semaprax.filesystem.v1` code (1 path, 2
  no such file, 4 too large, 5 host, 6 refused, 7 not a regular file). It
  never ends the run, so a program prints its own message and chooses its
  exit status. It adds no authority.
- `file_read_text_or(path, fallback)` and `file_read_text_result(path)`, a
  `Result<string, i64>`, are provided as source: the check, then the read.
- The check and the read are two operations with nothing held between them.
  A file removed or grown in between, and a file that is not UTF-8, still end
  the run at the read. `docs/TEXT-TOOLKIT-V1.md` states the gap.
- The reference interpreter and native C11 run it (native: the open and
  `fstat` half of the read, no links followed); Core Wasm and the browser
  refuse it. It counts as one of the 64 file operations of a run.
- `file_status` is now a compiler function name: a file that declared its own
  function of that name renames it.
- `file_exists`, `path_exists`, `is_file` and similar names are answered with
  the form to write.

## `fmt` leaves out a derived `uses` (2026-12-25)

- `semaprax fmt` of a single file no longer prints the `uses { … }` line of a
  function where the parser derives it from the `permit` of the file and the
  calls of the function. The `permit { … }` line stays and names every
  authority once; the text with everything and the sources of a Project keep
  every `uses`. A `uses` that is narrower or in another order stays written.

## `fmt` keeps methods, `a..=b` and the early `return` (2026-12-25)

- `semaprax fmt` of a single file prints `text.split(",")`, `c.is_digit()`,
  `x.exp()` and sixteen more methods behind a name where it printed the
  function, `for n in a..=b` where it printed `a..b + 1`, an arm of a
  statement `match` without its `0`, and `if c { …; return 2; }` followed by
  the statements where it printed the `if` with the rest of the function in
  its `else`. Each is kept only where a parse of the result prints the text of
  the program, within the 40 parses of the small forms. See
  [Source Spellings](docs/SOURCE-SPELLINGS-V1.md).
- It also prints `println(line)`, `parts[1]`, `v[1]`, `string_len(word)`,
  `line.contains(p)`, `n as f64`, `v.len()` and `v.sort();` where it printed
  `string_from_str(line)`, `vec_str_at(parts, 1usize)`, `v[1usize]`,
  `str_len_bytes(word)`, `str_contains(line, p)`, `f64_from_i64(n)`,
  `i64_from_usize(v.len())` and `v = vec_sort_owned<T>(v);`, a literal where
  it printed a generated name for it, and `let n = match … { Some(n) => n,
  None => { …; return 2; }, };` followed by the statements where it printed
  the `match` with the rest of the function in its arm.
- The small forms that do not fit together are now tried by halves of the
  kinds before the halves of one kind's places, within the same 40 parses.
- It prints `match parse(text) { Some(n) => Ok(n), None => Err(e), }` where
  it printed two generated names and an `if` on the number of the variant,
  `limit = match … { Some(n) => n, None => { …; return 2; }, };` where it
  printed the `match` that writes `limit` in an arm, `None => bad += 1,` for
  `None => { bad += 1; },`, and no `;` behind a statement `match`. A long
  line without a block is broken at the elements of its list.
- `fmt` of a large file takes fewer parses. Where the small forms of a file
  do not all fit, the declarations are searched side by side, so one parse
  answers for each of them, a kind tells its places apart in at most six
  parses, and a file over 25,000 bytes takes fewer than 40 parses, down to 8,
  so that about 1,000,000 bytes of candidates are parsed for one file at most.

## `fmt` keeps the small forms and lays out blocks (2026-12-24)

- `semaprax fmt` of a single file prints `x += 1`, `a + b`, `Some(x)`, `Ok(x)`,
  `v.len()`, `m.get_or(k, 0)`, `m.insert(k, x)`, `[1, 2]`, `v[i]`, `if let`,
  `string_to_upper(s)` and plain names and literals where it printed the long
  spelling, and breaks a line of more than 100 characters at its blocks. The
  result depends on the program alone. See [Source Spellings](docs/SOURCE-SPELLINGS-V1.md).
- The parses that `fmt` spends on one file are bounded: 54 for the earlier
  forms, 40 for the small forms, one for the lines, and two and one for each
  provided function.

## A `Box` of one scalar builds for the Web (2026-12-25)

- `semaprax build --target web` refused every program with a `Box` (`SPX-W131`,
  "do not supply the required runtime import env.spx_box_new"): the generated
  loader had no `Box` at all. It now supplies `box_new`, `box_get`,
  `box_into_inner` and the drop for a `Box` of one scalar, with the 4,096 live
  limit and `semaprax.box.v1` status of the other engines. A `Box<Bytes>` stays
  refused, and the message says so.
- A `List` beside a record, text, a `Vec` or a `Box` stays refused for the Web
  (`SPX-W130`); the help now names what the module has that the `List` profile
  lacks, and the `Vec<i64>` that builds beside it.

## An `if` that yields a `Box` or an `Iter` runs natively (2026-12-25)

- `if c { box_new<i64>(n) } else { box_new<i64>(7) }`, and the same with
  `vec_into_iter`, aborted the native executable with `owned plan transfer
  liveness`, or failed to build with `SPX-B104` as a call argument; the
  interpreter ran it. The native `if` now hands the selected branch to its
  own slot for these two owners as it does for a `Vec` (#3019).

## A loop body may build a list (2026-12-25)

- `let row: Vec<i64> = [i, i + 1];` in a `while` or `for` body was `SPX-T283`
  "only exact typed scalar Vec update/read operations are admitted in while
  bodies", and a program had to return the list from a helper, which ran on
  every engine. `vec_with_capacity`, and with it list literals and `vec_of`,
  is admitted in loop bodies for the element types that `vec_push` already
  takes there. HIR validation now also scans the capacity argument.

## A native `if` or block may select a borrowed owner (2026-12-25)

- `let mine = if first { a } else { b };` and `let mine = { a };` for
  borrowed vectors, maps, bytes or texts build natively: the result names
  the selected carrier and has no plan slot. The `SPX-O118` refusal of these
  two forms is withdrawn; a borrowed owner that a `match` selects and a
  `let mut` one stay refused.

## A borrowed owner bound by `let` builds natively or is refused at check (2026-12-25)

- `let name = r.name;` and `let items = r.items;` for a borrowed record
  verified, ran on the interpreter and as Wasm, and the native build stopped
  as `SPX-B103` "owned Bytes binding has no canonical cleanup plan". The
  name has no storage of its own; the native emitter reads the field of the
  owner through it.
- `let mine = if first { a } else { b };`, the same with a `match` or a
  block, and `let mut mine = a;` for borrowed owners stopped natively in the
  same way. They are refused at check as `SPX-O118`, with the form to write.

## A built variant lends its text payload natively (2026-12-25)

- `let o: Result<i64, string> = Err("abc"); match borrow o { Ok(k) => k,
  Err(e) => string_len(e), }` verified, gave 3 on the interpreter and as
  Wasm, and the native program stopped with SIGSEGV. The same held for
  `Option<string>`, a declared variant, a variant built by an `if`, and a
  built variant passed to a `borrow` parameter. The native borrowing match
  read a text payload from the inline field of the variant, which only a
  call result fills; it now reads the plan slot of the payload, or the
  alias of a borrowed parameter, as it already did for a bytes payload.

## Map equality and a second name of a borrowed aggregate are refused (2026-12-25)

- `a == b` on two `Map<string, i64>` verified. The interpreter stopped with
  `SPX-F105`, the native program compared the two addresses, so two equal
  maps were unequal, and the Wasm module did not compile. It is `SPX-T207`
  "equality on maps is outside the executable comparison profile", with the
  entry-by-entry form as help.
- `let mine = r;` for a borrowed record or variant that owns a text, bytes
  or a collection verified and ran only on the interpreter. As Wasm the copy
  cleared the caller's owned fields (`string_len(mine.name) +
  string_len(r.name)` gave 0 for both), and the native build stopped as
  `SPX-B103`. It is `SPX-O118` "`mine` would be a second name of a borrowed
  `Rec` that owns data". A second name of a borrowed vector, map, set, bytes
  or box is unchanged.

## A skipped helper capture is named as a limit (#3034, 2026-12-24)

- A module with a text literal and an early `return` needs the captured facts
  of the helpers it imports. Where that capture ran out of work, the module was
  refused with "retained static UTF-8 source-site authority disagrees". The
  refusal stays, and its text is now "static source authority of one module
  exceeds its work limit of 1048576". Facts that are absent for any other
  reason are still a disagreement.

## Many functions in one imported module no longer "disagree" (#3034, 2026-12-24)

- A Project whose imported module has many functions or long identities was
  refused with `SPX-G410` "static literal retained source/HIR authority
  disagrees", although nothing disagreed: sorting and finding the identities
  used up the bounded work of an optional capture. At 600 added functions the
  catalog example failed, at 605 it built, because there the work ran out one
  step later, in the body digests, which decline the capture. Every step
  declines it now.
- Where the capture is not optional, work that runs out says so: "static source
  authority of one module exceeds its work limit of 1048576".

## The explorer shows the relations of a context (#3034, 2026-12-24)

- `explore` in context mode listed the declarations of a target but never a
  relation: it looked for `path_edges`, and the context report names them
  `edges`. It reads the inventories by the name each report gives them, and a
  report without one is refused instead of shown as empty.

## Shorter first programs (#3036, 2026-12-24)

- A single file states an effect once, in `permit { process.args.read }`. A
  function without a `uses` line gains the permitted effects that its calls need,
  and `fmt` prints the lines. A `uses` written by hand is not widened, and
  nothing is permitted that the file does not name
  ([rule](docs/PRINTLN-V1.md#a-permit-once)).
- `string_words(text)`, also `text.words()` and `text.split_whitespace()`, gives
  the parts between runs of whitespace, and `string_count(text, part)`, also
  `text.count(part)`, how often a part stands in a text
  ([rule](docs/TEXT-TOOLKIT-V1.md#words-and-occurrences)).
- `string_lines` read a line that ends in a character of several bytes, such as
  `"café\nb"`, as a failure "text slice bound splits a UTF-8 character". It gives
  the line now, on every engine.
- `println(sale.item)` and `string_as_str(sale.item)` read the text field of a
  record without an `@id` on the record or the field. A record that holds a
  `Vec` still needs them
  ([rule](docs/PROJECTED-STRING-VIEWS-V1.md)).
- `let sale = Sale { … };` declares its record type for the parser, so
  `println(sale.item)` needs no `let sale: Sale`.
- A `char` is a value of `string_format` and of a `println` template.
- `limit = match … { Some(n) => n, None => { return 2; }, };` is read as the `let`
  of the same form is, also with `+=` and for a field
  ([rule](docs/ACYCLIC-GUARD-RETURNS-V1.md)).
- `arg_utf8(0)`, `byte_range(view, 0, 4)` and every other call of a compiler
  function read a literal as a `usize` where the function takes one
  ([rule](docs/CASTS-V1.md#without-as-and-without-usize)).
- `for line in string_lines(text) { … }` and `for word in line.split(" ") { … }`
  run over the result of a call whose type the file declares, and over a list
  literal; `fmt` prints the name in front of the loop
  ([rule](docs/RANGE-FOR-V1.md)).
- `println("{} of {}", n, name)` prints `string_format` of the same arguments,
  and so do `print`, `eprintln` and `eprint`. A `string` name stays usable. One
  argument alone is printed as it is, as before
  ([rule](docs/PRINTLN-V1.md#arguments)).
- `let Some(n) = value else { return 2; };`, also with `Ok`, `break` and
  `continue`, goes on with the payload. It is the `let` with a `match` whose
  other arm leaves; a block that does not leave is refused with the form to write
  ([rule](docs/PATTERN-SUGAR-V1.md)).
- The value that a `match` arm binds, and a `let` whose value is a `match` or an
  `if`, have the type that the file declares for them. After `let field = match
  arg_i64(0usize) { Some(n) => n, None => { return 2; }, };` the test
  `field <= parts.len()` and the read `parts[field - 1]` were `SPX-T208`
  ([rule](docs/CASTS-V1.md#without-as-and-without-usize)).
- The language skill says what a single file may leave out: the `module` line,
  the `@id` of a function and the type of a `let`, and what `fmt` writes.

## `{:.N}` prints up to 17 decimals (2026-12-24)

- A field of `string_format` takes 0 to 17 decimals; it was 0 to 9. The digits
  are those of the exact value, so `{:.17}` of `0.1` is `0.10000000000000001`.
  `{:.18}` keeps the refusal (`SPX-T204`), whose help names the range.

## `rows[i].field` on rows that own a text (2026-12-24)

- `rows[i].n` on a `Vec` of a record with a `string` or `Bytes` field was
  refused (`SPX-T281`). It is now the existing `vec_field<Sale>(rows, i, "n")`,
  which `fmt` prints, with the loan of that read. A text field is a `str` that
  compares, prints and joins, and is copied where a `string` is declared.
- The same types are known for an authored `vec_field` call, so
  `println(vec_field<Sale>(rows, 0usize, "name"))` and an `i64` index work too.
- `rows[i].n = x` was a parse error about a block. It now names
  `vec_update_field` or `vec_replace`. The help for a whole row that cannot be
  copied out lists the fields of the record.

## A `Map<string, i64>` holds 1,048,576 entries (2026-12-24)

- `map_new` of a `Map<string, i64>` accepts a capacity up to 1,048,576 on the
  interpreter, native C11, the web and `internal-strings-v1` modules. It was
  65,536. Sets and the other maps keep 65,536: the pinned prelude contract v13
  names that number for them.
- The two failure reasons of code 3 name the kind of map and its limit, and
  `every_engine_states_the_same_limits` compares every engine's text with it.
- On the web, texts in maps and sets share 64 MiB instead of 8 MiB.
- `docs/STRING-COLLECTIONS-V2.md` owns the limits and says what a large map
  costs: building one from keys in random order is quadratic.

## A single file that streams standard input is told of `stdin_read` (2026-12-24)

- `SPX-T273` for `stdin_stream_open` or `stdin_stream_next` in a single file
  names `stdin_read` and the Project profiles instead of `file_read_text`.
- `examples/catalog-scoped-record-successor/README.md` writes only the
  Project's own sources from the codec bundle; its step stopped at the first
  dependency source.

## Steps for programs that read input (2026-12-24)

- `string_to_upper(text)` on 40 KB of standard input exhausted the interpreter's
  1,000,000 steps, while `--native` printed it (#3036). Without `--max-steps`, a
  single file that reads arguments, standard input or files now has 200 steps more
  for each byte it is given, and at most 50,000,000. `--max-steps N` is still exactly `N`.
- `semaprax test` gives a test the same budget for its declared inputs, also with
  `--boundary-answers` and `--against`. A run under `--policy` keeps its fixed one.
- A program that prints or reads input is told how many steps it needs when they
  run out, as one without effects was.
- `string_trim_chars`, `string_trim_start` and `string_trim_end` look only at the
  characters they remove, on every engine.

## Replace and character classes again (2026-12-24)

- A file that calls `string_replace`, `text.replace(a, b)` or a character class such
  as `c.is_digit()` was refused with `SPX-S101` "duplicate function" since the change
  "Provided functions never call a function of the file" of the same day.

## `stdin_text()` and `arg_i64(i)` for command-line programs (#3036, 2026-12-24)

- `stdin_text()` is all of standard input as a `string`, and `arg_i64(i)` an
  argument as an `Option<i64>`, `None` for a missing argument or one that is
  no number. Both are provided as source, like `string_lines`: nothing is
  implied, the file writes `permit` and the caller `uses`.
- A function that lacks two effects got two `SPX-E102` rows, each naming a
  `uses` set without the other. Every row now names the whole set to write,
  and every `permit` help of the file the whole permit line.
- `read_line`, `input`, `io::stdin`, `stdin_read_text` and similar names are
  answered with `stdin_text()`; `sys`, `os`, `process` and `console` as
  objects get a help line that names the functions.
- No file read reports failure as a value: `file_read_text` is the one file
  operation of a single file and a missing file ends the run.
  `docs/TEXT-TOOLKIT-V1.md` says what is missing.

## Help for first command-line programs (#3036, 2026-12-24)

- A single file that permits `fs.write` or `process.environment.read`
  verifies and no engine runs it. `run` said to use `--native`, `--native`
  named a Project, and with arguments both said to add `process.args.read`,
  which was there. Both routes now name the permit and what works today:
  redirect stdout, or pass the value as an argument.
- `SPX-T208` between an `i64` and a `usize` (a length, an index, `1usize`)
  has a help line: `usize_from_i64(n)`, `i64_from_usize(k)`, and `n as usize`
  where the type of `n` is written.
- `SPX-T312` and `SPX-P106` for `return` inside an assigned value name the
  form that is admitted: `let parsed = match … { …, None => { return 2; }, };`
  then the assignment.
- `SPX-O101` for a replaced text names the line and column where the text was
  last passed by value.
- The rows for `write_file` and `getenv` habits say what a single file can do
  today.
- `semaprax help language cli` is rewritten: effects and what each gives, an
  example that reads a file or standard input, exit statuses, the limits of
  one run, tests, lints and the Project starters.
- The skill names `process.stdin.read`.

## `str`, `string` and `i64` indexes in more places (2026-12-24)

- A `str` is also copied inside a list literal (`[w, "x"]`, `[Sale { item: w }]`),
  in the branches of an `if` or `match` that is a `string_format` value, and as
  an argument of a method or a generic function of the file. A method lends a
  literal or a named `string` to its `borrow str` parameter, as a function does.
- `row.name` in a loop over records is a `str` for `println`, `+`, `==` and the
  text methods. `println(sale.item)` prints a text field and leaves it there.
- `string_from_str(s)` of a `string` is a copy of it, also for a map key.
- `v[i]`, `v[i - 1]` and `v[i] = x;` take an `i64`. The parser writes
  `usize_from_i64(i)`: a value below zero fails with `semaprax.convert.v1`.
- `match w { "a" => …, _ => … }` reads a `str` without a copy.
- `println`, `print` and their error forms take an `if` or `match` of texts.
- `let c = if b { w } else { "x" };` is a `string`, and `let v = ["a", w];` a
  `Vec<string>`, without a declared type.
- [What a loop yields](docs/RANGE-FOR-V1.md#what-a-loop-yields) lists the item of
  every `for` form. The refusals of a `string` for a `str`, a `str` for a
  `string` and an `i64` for a `usize` name the form to write (#3032).

## A refusal releases in the order of the plan builder (2026-12-24)

- Without memory, or over an output budget, native C and Wasm release the owners
  in the order that the plan builder has at that operation. With pushes to two or
  more vectors and a text between them it could be another order. Each owner was
  still released once, and no result differed. See
  [String Operations](docs/STRING-OPS-V1.md#a-host-without-memory).
- The interpreter ends with `semaprax.allocation.v1` code 1 when it has no memory
  for a `string` or a map entry. The process ended before.

## Rename of a type in a large Project (2026-12-24)

- The rename counted the bytes of the changed graph twice and built it without
  the tighter layouts a large Project needs, so it was refused where the Project
  itself checks (#3034).

## `change preview` on a file with comments (2026-12-24)

- A rename, a new contract, a new declaration or a new body was refused with
  `SPX-G525` when the file had a comment. It keeps the comments now; only one
  inside the replaced body goes. A change that would lose another comment is
  refused and names its line (#3034).

## Project `context` and `impact` follow calls inside one file (2026-12-24)

- Both followed only uses that cross a file. The callers of a function in its
  own file were missing, and so was each caller in another file that reaches it
  through them. The impact in a candidate and in a rename follows them too
  (#3034).

## Steps for programs that read input (2026-12-24)

- `string_to_upper(text)` on 40 KB of standard input exhausted the interpreter's
  1,000,000 steps, while `--native` printed it (#3036). Without `--max-steps`, a
  single file that reads arguments, standard input or files now has 200 steps more
  for each byte it is given, and at most 50,000,000. `--max-steps N` is still exactly `N`.
- A program that prints or reads input is told how many steps it needs when they
  run out, as one without effects was.
- `string_trim_chars`, `string_trim_start` and `string_trim_end` look only at the
  characters they remove, on every engine.

## Replace and character classes again (2026-12-24)

- A file that calls `string_replace`, `text.replace(a, b)` or a character class such
  as `c.is_digit()` was refused with `SPX-S101` "duplicate function" since the change
  "Provided functions never call a function of the file" of the same day.

## Queries and renames in a Project of several files (2026-12-24)

- `query --calls` and `--called-by` on a Project left out every call inside one
  source.
- `query references` works on a Project with a dependency, an agent, a closure or
  a function value, and for records, variants, cases and fields. The language
  server shows the call hierarchy of a Project with a dependency.
- A candidate dropped every comment of a source it rewrote. It keeps them now. A
  comment in any other source refused a new field, a new case, a new type, a move
  and an extraction with `SPX-G225`, and one inside a type or function refused the
  rename of a type with `SPX-G200`.
- The rename of a type or member has the file and graph limits of a Project (32
  files, 128 MiB) instead of 16 files and 16 MiB, and admits lists, iterators,
  boxes, `format` text and command operations.
- A candidate that changes a source of a dependency is refused with `SPX-G222`,
  and `available-operations` offers nothing for one. `rename-display-name` on a
  type names the command that renames it.
- `test --against --only` read a renamed function as a change of every module that
  imports it.

## Replace and character classes again (2026-12-24)

- A file that calls `string_replace`, `text.replace(a, b)` or a character class such
  as `c.is_digit()` was refused with `SPX-S101` "duplicate function" since the change
  "Provided functions never call a function of the file" of the same day.

## Constants, roots, rounding and divisors (2026-12-24)

- `f64_pi()`, `f64_e()`, `f64_degrees`, `f64_radians`, `f64_hypot`, `f64_cbrt`,
  `f64_round_to(x, decimals)`, `i64_gcd` and `i64_lcm` are provided functions with the
  same result on every engine. See
  [Numeric Functions](docs/NUMERIC-FUNCTIONS-V1.md#constants-roots-and-rounding) (#3025).
- The help for `PI`, `Math.PI`, `math.pi`, `E`, `I64_MAX`, `INFINITY`, `NaN`, `round`,
  `gcd`, `lcm`, `divmod`, `sign`, `isnan`, `is_even` and their kin prints the form.

## Provided functions never call a function of the file (2026-12-24)

- A file with its own `f64_exp_sum` got another result from `f64_exp(2.0)`, and
  one with its own `vec_mean_f64` could get another `vec_variance_f64`, without an
  error. A provided function now calls provided ones only. A file that declares
  such a helper with another text and calls the function that needs it is refused
  with `SPX-S113`. An offered name, such as `vec_mean_f64`, stays free to declare
  for the file's own calls.
- A local name such as `f64_exp_sum` no longer hides the helper from `f64_exp`.

## Trigonometric functions and logarithms for `f64` (2026-12-24)

- `f64_sin`, `f64_cos`, `f64_tan`, `f64_asin`, `f64_acos`, `f64_atan`, `f64_atan2`,
  `f64_sinh`, `f64_cosh`, `f64_tanh`, `f64_log10` and `f64_log2`, also as methods such
  as `x.sin()`, with the same bits on every engine. Sine, cosine and tangent keep
  their accuracy up to the largest `f64`. See
  [Numeric Functions](docs/NUMERIC-FUNCTIONS-V1.md#angles) (#3025).
- The help for `sin`, `atan2`, `log10`, `radians`, `hypot`, `PI` and their kin prints
  the form to write.

## A match guard may not give a binding away (2026-12-24)

## An imported printing function in a Project, and a sentence ahead of a failed Project run (2026-12-24)

- A Project module that calls an imported function which prints got two
  refusals: `SPX-E102` on the caller, whose help names both lines to write
  (`uses` on the caller and `permit` in its module), and `SPX-E101` naming
  the imported function as the module's own, at the position that function
  has in its own file. The second repeats the `permit` line of the first and
  is no longer shown beside it. Where nothing else names the line, it reads
  ``module `m` imports `f` from `other`, which uses `effect`, but does not
  permit it`` at the `use` line, with the same help.
- `semaprax run` in a Project prints `error: <what failed>` ahead of
  `project execution failed with language status {…}`, as a single file with
  effects does. The status line and the detail lines are unchanged.
- Left as they are, because benchmark scripts compare them byte for byte:
  the line of a failed single file without effects
  (`single-file execution failed with language status semaprax.status.v1/…`)
  and the native `SEMAPRAX contract failure` and
  `SEMAPRAX checked arithmetic failure` lines.

## Skill corrections from the sixth probe (2026-12-24)

- The language skill says that an element of a `Vec<string>` is a `str` and
  where `string_from_str` is needed, that `v.push(x);` grows a list up to
  8,192 elements, that a map is visited in key order, that `fmt` also rewrites
  the body, and names `x.exp()`, `x.ln()`, `x.powf(y)` and `f64_pow(x, y)`.
  A fresh agent given this text wrote 26 of 30 programs that passed as first
  written.

## Trigonometric functions and logarithms for `f64` (2026-12-24)

- `f64_sin`, `f64_cos`, `f64_tan`, `f64_asin`, `f64_acos`, `f64_atan`, `f64_atan2`,
  `f64_sinh`, `f64_cosh`, `f64_tanh`, `f64_log10` and `f64_log2`, also as methods such
  as `x.sin()`, with the same bits on every engine. Sine, cosine and tangent keep
  their accuracy up to the largest `f64`. See
  [Numeric Functions](docs/NUMERIC-FUNCTIONS-V1.md#angles) (#3025).
- The help for `sin`, `atan2`, `log10`, `radians`, `hypot`, `PI` and their kin prints
  the form to write.

## A `str` where a `string` is declared (2026-12-24)

- A `str` is copied where the file declares a `string`: a `let`, an assignment,
  a field of a record or variant, a parameter of a function of the file, a
  result, a push onto a `Vec<string>` and a value of `string_format`. The parser
  writes `string_from_str(w)`, so every engine runs what it ran for the written
  copy, and `fmt` prints it. See
  [String Plus](docs/STRING-PLUS-V1.md#a-view-where-a-string-is-declared) (#3032).
- The refusal of a `string_format` value names its type, lists `f64` and gives
  the fix for that type. A `str` in a `string` field or binding that is not
  copied names `string_from_str(w)` and is reported once, without `SPX-O108`.
  `SPX-O108` for a borrowed text field names the copy.
- `x.pow(y)` of two `f64` values is `x.powf(y)`.

## Hosted macOS CI capacity (2026-12-24)

- Queue the 26 macOS release checks in seven groups per run. Release-tag CI
  can retry unassigned hosted Mac jobs up to twice while preserving successful
  checks and the exact-commit release gate.

## Vectors past 8192 elements (2026-12-24)

- A vector holds 16777216 scalars or 1048576 texts, counted over all fields for a
  record, where it held 8192. `v.push(x)` makes room up to that on the
  interpreter, native C11 and the web. `Vec<Bytes>`, `Vec<Vec<T>>` and list literals
  keep 8192. The limits are in
  [Owned Bounded Vec](docs/OWNED-BOUNDED-VEC-V1.md#how-much-a-vector-holds) (#3032).
- `v.push(x)` on a vector of records failed before the limit of the record was
  reached: at 2048 rows of three scalar fields, where 2730 fit. The room now follows
  the fields.
- Sorting a vector of records or texts takes about `n * log2(n)` steps on the
  interpreter and native C11, where rows were inserted one by one.
- The messages of `semaprax.vec.v1` code 1 and 3 say which forms make room and what
  the limits are, `semaprax.map.v1` code 1 and 3 have one, and a native program
  prints the same reasons.

## Every `f64` has a text (2026-12-24)

- `string_from_f64`, `println` of an `f64` and every `string_format` field with
  decimals print any value. From about 9.2e12 on (for six decimals) they failed
  with `semaprax.convert.v1`. NaN is `NaN`, and the infinities are `inf` and
  `-inf`.
- The text is the decimal number nearest to the exact value, as `f64_round_to`
  rounds: `0.615` with `{:.2}` is `0.61`, where `0.62` was printed because the
  product `0.615 * 100.0` rounds to a tie. A tie such as `0.125` still goes away
  from zero. See
  [String Plus](docs/STRING-PLUS-V1.md) (#3032).
- `fmt` keeps a width with a precision, such as `{:>8.2}`, as written.

## Mean, median, quantile and spread of a vector (2026-12-24)

- `v.mean()`, `v.median()`, `v.quantile(0.9)`, `v.variance()` and `v.stddev()` on a
  named `Vec<f64>`, and `v.min()` and `v.max()` also on a `Vec<i64>`, with the same
  bits on every engine. An empty vector fails the contract and a NaN element gives
  NaN. See [Numeric Functions](docs/NUMERIC-FUNCTIONS-V1.md#statistics-of-a-vector)
  (#3025).
- The help for `mean`, `avg`, `average`, `median`, `percentile`, `std` and their kin
  prints the form to write.

## A plain loop no longer blocks native builds of renewed vectors (2026-12-24)

- A function with a plain `while` and a push on the older of two vectors behind
  it was refused with `SPX-B104` by the native backend only. It builds now; each
  exit releases in the order of the plan.

## Bytes, maps and sets without memory end with a status (2026-12-23)

- A native program ends with `semaprax.allocation.v1` code 1, after it releases
  its owners, when the host has no memory for `bytes_copy`, `bytes_zeroed`, a map
  or a set. It aborted before (#2993). Library providers, stdin-stream commands
  and the older command profiles still abort.
- The default Web package reports the same status, but releases nothing; discard
  the instance. The interpreter does not report it.

## `print`, plainer refusals and a sentence ahead of a failed run (2026-12-24)

- `print(text)` and `eprint(text)` write a text without the newline of
  `println` and `eprintln`: the same block, effect, budget and repeats, and
  `fmt` keeps the call. A file that introduces either name keeps its meaning
  (`docs/PRINTLN-V1.md`, "Without the newline").
- A file that writes `uses { process.stdout.write }` (or the standard error
  effect) and no `permit` gains the permit, as the file with neither line
  does (#3029). It was refused with `SPX-E101`; every other effect keeps
  `SPX-E101`. In a Project such a module is `SPX-G170`, whose help names the
  `permit` line that `semaprax fmt` writes.
- A failed run prints one plain sentence first, `error: <meaning>`, with the
  place on the interpreter (`error: file not found at count.spx:20:16`); the
  status line and the detail follow unchanged. Generated C prints the same
  sentence without a place. A file without effects keeps its short line.
- `SPX-T284` reads "`for` runs over a vector, a text or a map that a name
  holds, or over a range `a..b`", has a help line with the form, and is not
  reported for a value that was itself refused.
- `SPX-T258` reads "a `match` or `if let` arm yields a scalar, a `string`, or
  a Copy record or variant, not a value that owns other data".
- `SPX-T203` for a method that a type does not have reads "`f64` has no
  method `cbrt`"; the help no longer says that scalars have no methods. An
  `SPX-T208` that only follows from such a call inside a text spelling is not
  reported.
- `SPX-E102` and `SPX-E101` beside an output effect that the parser wrote
  name the set to write instead of a line to replace.
- `semaprax help diagnostic <code>` for a code without curated advice shows
  `…` in place of template placeholders and ends with the command to run,
  not with a promise of a `help:` line.

## A Project names the lines for a module that prints undeclared (2026-12-24)

- A Project module that writes output and leaves `process.stdout.write` or
  `process.stderr.write` out is still refused with `SPX-G170`, because a
  Project admits the written form only (#3029). Its help no longer says only
  "canonicalize": it names `semaprax fmt <project-directory-or-manifest>` and
  what that writes, the `permit` line at module level and the `uses` line of
  each function named. Code, message and every other `SPX-G170` are unchanged
  (`src/project/source_hint.rs`).
- Tests and scripts that pinned `SPX-E102` for a missing output effect in a
  single file now use an effect that is not implied:
  `tests/http_app_routing.rs` (handler without `uses`, now `args_len`) and
  the row for it in `docs/HTTP-APPLICATION-ROUTING-V1.md`;
  `scripts/surface_audit/audit.py` records the case as accepted
  (`stdout_implied_use`). The captured run `scripts/surface_audit/local.json`
  is a record of an earlier compiler and is left as it is.

## A file that prints needs no `permit` and `uses` (2026-12-24)

- A file may leave out `process.stdout.write` and `process.stderr.write`
  (#3029). Where a function calls `println`, `eprintln` or one of the writes
  they mean, the parser adds the effect to its `uses`, to the `uses` of every
  function of the file that calls it by name, up to `main`, and to the module
  `permit`, which it creates if the file has none. `fmt` prints all of it, so
  canonical text keeps the authority explicit. Every such file was refused
  with `SPX-E102` before; a file in the explicit form parses as it did. No
  other effect is implied.
- `SPX-T269` is no longer reported beside an `SPX-E102` of the same function.
## A native `let` may name a borrowed owner (2026-12-24)

- `let mine = v; vec_len<i64>(mine)` for a `borrow` parameter `v` (a vector,
  map, set, bytes or box) verified and ran on the interpreter and Wasm, but
  the native build stopped as `SPX-B103` "owned Bytes binding has no
  canonical cleanup plan". The immutable name has no storage of its own; the
  native emitter now reads the owner through it.

## A host operation holds its view; an annotated borrow stays borrowed (2026-12-24)

- `file_stat(bytes_as_slice(path), take(path))` verified, as a file and as a
  Project of the filesystem profile, although the operation reads the path
  after `take` has freed it. The iterative source verifier now holds a view
  argument of a host or command operation while the later arguments run, as
  it does for a byte operation: `SPX-T265`. The three HIR validator copies
  refuse the move as well.
- `let mine: Vec<i64> = v; take(mine)` for a `borrow` parameter `v` passed
  the source verifier, because the annotation made the binding an owned
  local, and stopped as a bare `SPX-H006` of the cleanup plan. The binding
  stays borrowed, so the transfer is `SPX-O102` as it is without the
  annotation.

## A built-in holds the map, set or view it reads for all its arguments (2026-12-24)

- `map_get_or(m, "zz", take(m) + 9)` and `set_has<i64>(s, take(s))` verified,
  although the call reads the map or set after `take` has freed it: the native
  program faulted, and a typed map gave a wrong value under MallocScribble.
  The iterative source verifier lent only vectors to a built-in call; it now
  lends maps and sets as well, also for the text-keyed operations that
  declare the map by value. A later argument that moves or replaces the owner
  is `SPX-T265`. The three HIR validator copies refuse the move too.
- A view argument of a built-in beside a later argument that takes its owner,
  as in `str_contains(names[0], others[take(names)])` or
  `byte_get(bytes_as_slice(b), take(b))`, was refused only by HIR validation
  with a bare `SPX-H006`. It is `SPX-T265` with help now.
- A program with such a call is refused now; the first kind could fault.

## Equality on byte slices is refused (2026-12-24)

- `a == b` on two `Slice<u8>` values verified, but no engine compares them:
  the interpreter stopped with `SPX-F105` ("ill-typed operands") and the
  native build failed in C (`SPX-B102`). Both source verifiers now refuse it
  with `SPX-T207` "equality on byte slices is outside the executable
  comparison profile" and name `byte_len` and `byte_get`.
- A program that compares two byte slices with `==` or `!=` is refused now; it
  could not run before.

## A compared view holds its owner while the other operand runs (2026-12-24)

- `names[0] == others[take(names)]` verified, although the comparison reads
  the view of `names` after `take` has freed the vector: natively it gave the
  wrong answer under MallocScribble and faulted under Guard Malloc. The same
  held for `string_as_str(row.name) == others[take(row)]`, and a right operand
  that grew the vector (`names.push(…)` inside the index) stopped the
  interpreter with `SPX-F105`. A view that is the left operand of a comparison
  now holds its owner until the comparison is done, in both source verifiers:
  a right operand that moves or replaces the owner is `SPX-T265`, as it
  already was for a view argument of a call. The three HIR validator copies
  refuse the move as well.
- Such a comparison is refused now, also for a view of a text (`s ==
  others[at(s)]`), which ran correctly because a text argument is a copy; bind
  the right operand first.

## An operand that a later operand takes keeps its own copy: pinned (2026-12-24)

- Issue 3033 read `text == show(text)`, `string_compare(text, show(text))`
  and `{ text } == "x"` followed by a use of `text` as ownership holes. They
  are not: an owning text that is an operand is copied when it is read, and
  it is read in place only when no later argument can write, move or end its
  owner (`string_ops::conditions`). Each form gives the value of the plain
  reading on the interpreter and natively. `language::string_operand_reads`
  now pins eight such forms, and that the other order, `string_starts_with(
  show(text), text)`, is `SPX-O101`. No source changes meaning.

## A match guard may not give a binding away (2026-12-24)

- A guard of a `match` on a Copy scalar could pass a text or another owner to
  a consuming call. When the guard failed, the arms after it, and the code
  after the match when the guarded arm returns, started from the state before
  the match and used the binding again: `match n { 0 if eat(s) == 3 => 1, _
  => eat(s), }` verified and ran. Both source verifiers now refuse such a
  guard with `SPX-T254` "match guard changes surrounding ownership" and name
  the bound form, as a Copy variant guard already was.
- A program with a consuming guard is refused now.

## Skill corrections from the sixth probe (2026-12-24)

- The language skill says that an element of a `Vec<string>` is a `str` and
  where `string_from_str` is needed, that `v.push(x);` grows a list up to
  8,192 elements, that a map is visited in key order, that `fmt` also rewrites
  the body, and names `x.exp()`, `x.ln()`, `x.powf(y)` and `f64_pow(x, y)`.
  A fresh agent given this text wrote 26 of 30 programs that passed as first
  written.

## Hosted macOS CI capacity (2026-12-24)

- Queue the 26 macOS release checks in seven groups per run. Release-tag CI
  can retry unassigned hosted Mac jobs up to twice while preserving successful
  checks and the exact-commit release gate.

## Mean, median, quantile and spread of a vector (2026-12-24)

- `v.mean()`, `v.median()`, `v.quantile(0.9)`, `v.variance()` and `v.stddev()` on a
  named `Vec<f64>`, and `v.min()` and `v.max()` also on a `Vec<i64>`, with the same
  bits on every engine. An empty vector fails the contract and a NaN element gives
  NaN. See [Numeric Functions](docs/NUMERIC-FUNCTIONS-V1.md#statistics-of-a-vector)
  (#3025).
- The help for `mean`, `avg`, `average`, `median`, `percentile`, `std` and their kin
  prints the form to write.

## A plain loop no longer blocks native builds of renewed vectors (2026-12-24)

- A function with a plain `while` and a push on the older of two vectors behind
  it was refused with `SPX-B104` by the native backend only. It builds now; each
  exit releases in the order of the plan.

## Bytes, maps and sets without memory end with a status (2026-12-23)

- A native program ends with `semaprax.allocation.v1` code 1, after it releases
  its owners, when the host has no memory for `bytes_copy`, `bytes_zeroed`, a map
  or a set. It aborted before (#2993). Library providers, stdin-stream commands
  and the older command profiles still abort.
- The default Web package reports the same status, but releases nothing; discard
  the instance. The interpreter does not report it.
## An `if` that yields a `Box` or an `Iter` runs natively (2026-12-25)

- `if c { box_new<i64>(n) } else { box_new<i64>(7) }`, and the same with
  `vec_into_iter`, aborted the native executable with `owned plan transfer
  liveness`, or failed to build with `SPX-B104` as a call argument; the
  interpreter ran it. The native `if` now hands the selected branch to its
  own slot for these two owners as it does for a `Vec` (#3019).

## Exponential, logarithm and power for `f64` (2026-12-24)

- `f64_exp`, `f64_ln` and `f64_pow`, also `x.exp()`, `x.ln()` and `x.powf(y)`, are
  provided functions with the same bits on every engine and an error below one
  unit in the last place. See
  [Numeric Functions](docs/NUMERIC-FUNCTIONS-V1.md#exponential-and-logarithm) (#3025).
- `string_format("{}", a) + string_format("{}", b)` joins the texts. `+` now knows
  every compiler-owned function that returns a `string`.

## Owned match results and scope exits in generated code (2026-12-23)

- `string_len(match own row { Row { name, n } => name, })` read a released text in
  native programs and returned a wrong number without an error; the result is
  now read from its own place.
- `f(match own option { Option::Some { value } => value, Option::None {} => "", })`
  passed an empty text to `f` in WebAssembly, and an assignment trapped; the
  result now reaches a call argument, a binding, an assignment and a payload.
- A branch or a match as the value of an `own` record arm ended a native program
  with a runtime invariant failure; so did a match on a plain `Option` inside a
  loop whose arm makes a temporary text or map, natively and in WebAssembly.
- Temporary texts and maps of match arms and guards are released at the end of
  the arm or guard; in WebAssembly they stayed until the budget was used up.
- `row with { field: value }` builds as a call argument, and in WebAssembly for a
  record whose only owner is a map.
- An arm of a scalar match that returns early beside a `string` value builds
  natively; it was refused with `SPX-B104`.
- The interpreter runs a function with an early exit beside a temporary map; it
  stopped with `SPX-F105`.

## A Project names the lines for a module that prints undeclared (2026-12-24)

- A Project module that writes output and leaves `process.stdout.write` or
  `process.stderr.write` out is still refused with `SPX-G170`, because a
  Project admits the written form only (#3029). Its help no longer says only
  "canonicalize": it names `semaprax fmt <project-directory-or-manifest>` and
  what that writes, the `permit` line at module level and the `uses` line of
  each function named. Code, message and every other `SPX-G170` are unchanged
  (`src/project/source_hint.rs`).
- Tests and scripts that pinned `SPX-E102` for a missing output effect in a
  single file now use an effect that is not implied:
  `tests/http_app_routing.rs` (handler without `uses`, now `args_len`) and
  the row for it in `docs/HTTP-APPLICATION-ROUTING-V1.md`;
  `scripts/surface_audit/audit.py` records the case as accepted
  (`stdout_implied_use`). The captured run `scripts/surface_audit/local.json`
  is a record of an earlier compiler and is left as it is.

## A file that prints needs no `permit` and `uses` (2026-12-24)

- A file may leave out `process.stdout.write` and `process.stderr.write`
  (#3029). Where a function calls `println`, `eprintln` or one of the writes
  they mean, the parser adds the effect to its `uses`, to the `uses` of every
  function of the file that calls it by name, up to `main`, and to the module
  `permit`, which it creates if the file has none. `fmt` prints all of it, so
  canonical text keeps the authority explicit. Every such file was refused
  with `SPX-E102` before; a file in the explicit form parses as it did. No
  other effect is implied.
- `SPX-T269` is no longer reported beside an `SPX-E102` of the same function.

## fmt keeps `v.push(x);` and loop bodies without a value (2026-12-24)

- `semaprax fmt` of a single file prints `scores.push(next);` again where the
  list grows, in place of a 280-byte line of `vec_reserve_exact` and
  `vec_push`, and no longer ends the body of a `while` or `for` with a `0`
  line. As for `println`, the short text is kept only when a parse of it
  prints the explicit text.
- The language skill's complete file prints without `permit` and `uses`
  lines, says which effects still need both, and states the rule for the
  value of `main`: printed as a last line with exit 0 only in a file whose
  one effect is `println`, the exit status otherwise (#3029).
## A `string` from a `match` on an owned `Result` reaches its consumer on the web (2026-12-24)

- A `match` on an `Option<string>` or `Result<i64, string>` that yields a
  `string` and is a call argument gave the called function an empty text in
  the web package, and as a `let` initialiser it kept its text alive after the
  call; the interpreter and native ran both. The Wasm lowering now replays the
  handoff of the result to the binding or the argument (#3019).

## Help for the map and vector names newcomers guess (2026-12-23)

- `SPX-T203` for `map_get`, `map_keys`, `map_values`, `vec_new`, `vec_reserve`,
  `vec_append`, `len`, `int`, `float`, `dict` and their kin prints the form to
  write. `str(x)` names the forms for every scalar (#3029).

## Loop headers and map methods of other languages (2026-12-23)

- `for (i, x) in v.enumerate()`, `for i, x in enumerate(v)`, `for x in v.iter()`,
  `for x in v.rev()` and `reversed(v)` visit a named vector; `(a..b).rev()`,
  `(a..b).step_by(2)` and `range(a, b, step)` are ranges with a literal step.
- `while let pattern = value { … }` is a `loop` with an `if let`.
- `m.get(key)` is an `Option`; `m.get_or`, `m.contains_key`, `m.is_empty`,
  `m.insert(key, value);`, `m.remove(key);`, `m.keys()`, `m.values()` and
  `m.items()` work on a named map. A map is visited in key order.
- The refusal of `counts[word] += 1` prints `counts = map_add(counts, word, 1);`
  with the names of the statement. Loop labels, C-style `for` headers and
  `for x of v` stay refused, with help.
- `for (i, x) in v.enumerate()` and `v.rev()` refuse a body that assigns `v`
  with the `SPX-T284` of `for x in v`. A loop over a vector of texts now does so
  too: `names.push(x);` in `for s in names` could fail when it ran, and
  `names.sort();` changed the vector under the loop.
- `fmt` keeps these loop headers, the loops over a map, `m[key]` and
  `m.get(key)` instead of the statements they mean.
- `vec_sort_by`, and `vec_sort` of a flat record, use a binary insertion on the
  interpreter and in native code. The result is the same.

## A file that prints needs no `permit` and `uses` (2026-12-24)

- A file may leave out `process.stdout.write` and `process.stderr.write`
  (#3029). Where a function calls `println`, `eprintln` or one of the writes
  they mean, the parser adds the effect to its `uses`, to the `uses` of every
  function of the file that calls it by name, up to `main`, and to the module
  `permit`, which it creates if the file has none. `fmt` prints all of it, so
  canonical text keeps the authority explicit. Every such file was refused
  with `SPX-E102` before; a file in the explicit form parses as it did. No
  other effect is implied.
- `SPX-T269` is no longer reported beside an `SPX-E102` of the same function.

## The language skill opens with a program that prints (2026-12-24)

- The skill's complete file is now a printing program with
  `permit { process.stdout.write }`, `uses { process.stdout.write }`, a growing
  `Vec`, `while`, `for`, `match` and `string_format`, followed by what `run`
  does with the value of `main`. A fresh agent given only the skill had
  written 30 programs of which none checked, each for the missing effect lines
  (#3029).
- Its first-hour list adds `v.push(x)` on an empty `let mut` list, `usize`
  indexes, `m.insert`, `m.get_or`, `for (k, n) in m`, `string_from_str` for a
  `str` where a `string` is needed, `args_len()`, the `if let … { return Ok(n); }`
  form for a `Result`, and that there is no shadowing. It no longer tells
  agents to run `semaprax fmt` first.
- The quick reference's loop example no longer ends its `while` body with a
  value, and states what `run` does with the value of `main`.
## A candidate takes the explicit form of a short form in its intention (2026-12-24)

- An intention whose printed body the parser reads as a short form (`+` on
  a text, a lent `str` joined to a `string`) failed with `SPX-G224`
  "candidate source is not an exact canonical round trip", also where the
  body had a type error. The candidate source is now the explicit form the
  parser prints, when that text is canonical itself, and the checks that
  follow report on it.

## HIR validation keeps what an assigned value gives away (2026-12-24)

- Issue 3027, second layer: after `name = value;` the HIR validator went on
  from the ownership state before the value, except for the four replacement
  forms, so a text given to a call inside the value stayed available to it,
  in a loop body as well. Every binding but the target now keeps what the
  value did to it, as after a `let`.
- The source verifier already refuses such programs; no source changes meaning.

## `fmt` of a Project prints the text a Project admits (2026-12-23)

- `semaprax fmt <dir>` left the provided functions out of the sources of a
  Project and kept `println`, and `check` refused that text with `SPX-G170`,
  whose help says to run `fmt`. It writes both out again. A file outside a
  Project keeps the short text. See
  [split and lines](docs/TEXT-TOOLKIT-V1.md#split-and-lines).


## The contract verdict decides simple `ensures` clauses from the body (2026-12-23)

- For a function of `i64` and `bool` without calls, loops or effects,
  `check --contract-verdict` follows intervals through the body and checked
  arithmetic. It reports a comparison as `proved_statically` with reasoning
  `body_interval` and its `derivation`, or as a `counterexample` with arguments
  on which the function was run (#3013).

## SARIF output for check and lint (2026-12-23)

- `check [<input>] [--lint] --sarif` writes SARIF 2.1.0 with one rule for each
  diagnostic code, regions, and the checked fix of a single file. The same input
  gives the same bytes. `examples/diagnostic_sarif.rs` uses the same renderer
  (#3026).

## Ownership nonclaims of graphs with imported generics (2026-12-23)

- Workspace graph v7, Project graph v8, and Context, Impact and Review v2 said that
  no owned or borrowed value passes between files. They now name what stays excluded.
  What selects these schemas is unchanged, and so are the bytes of v1. See
  [the schemas](docs/WORKSPACE-SEMANTIC-GRAPH-V1.md#imports-of-generic-declarations) (#3000).

## The contract verdict counts clauses that hold for every value (2026-12-23)

- `check --contract-verdict` reports a clause as `proved_statically`, with its
  `reasoning`, when constants, its shape or the range of one value decide that it
  holds and it cannot fail. Such a clause says nothing about the function. A
  Project whose clauses are all of this kind gets the verdict `proved` (#3013).
- `SPX-LINT012` no longer calls a clause with `-(-9223372036854775808)` true for
  every value; evaluating it overflows.

## Review tools read every Project graph version (2026-12-23)

- The agent-task comparison runner, the linked data-flow review and the boundary
  review read Project graphs v1 to v8; they knew only v1. They refuse another schema
  and name it (#3000).

## `v.push(x);` makes room (2026-12-23)

- `let mut out: Vec<i64> = []; out.push(x);` verified and then failed when it
  ran with "vec_push beyond capacity" (#3020). The statement `v.push(x);` now
  reserves room when the vector is full: room for `2n + 1` after `n` elements,
  up to the limit of 8192, with the same result on the interpreter, native C11
  and the web package. It grows a vector of Copy scalars, of `string`, and of
  a record of the file whose fields are scalars and texts; `fmt` prints the
  explicit form. The push after the 8192nd element keeps `semaprax.vec.v1`
  code 1, and the function `vec_push` still does not grow.
- `check` refuses with `SPX-T281` a push that is certain to fail: `vec_push`
  onto a name that is bound once, to a list literal, and never given room. The
  help names `v.push(x);` or the `vec_with_capacity` declaration.
  For a record element the help is the declaration alone, since a record of
  another file of a project does not grow by `v.push(x);`.
- The help for `push` on a receiver that is no spelled name, such as a vector
  field of a record, names the `let mut` vector to build first.
- A `v.push(x);` that finds room costs twelve interpreter steps more than
  before, for the test of the capacity.
## A cycle of calls must lower its measure (2026-12-23)

- `SPX-LINT018` reports functions of one module that call each other, all with
  a `decreases` measure, where the fixed changes around a cycle add up to zero
  or more. The finding names the cycle and the call that does not lower the
  measure (#3023).

## `fmt` keeps format fields (2026-12-24)

- `fmt` keeps `string_format("{:.2}|{:>6}|{:05}", x, n, k)` and
  `string_from_f64(x)` instead of the block that computes each field: one
  probe file went from 2,112 bytes back to 352. As with `println`, the short
  text is kept only where it is read as the same program. See
  [source spellings](docs/SOURCE-SPELLINGS-V1.md) (#3019).

## Every format route prints what the file's Project admits (2026-12-23)

- `semaprax fmt <file>`, `fmt --compact <file>` and the language server's
  format print the text with every write and provided function for a file that
  the nearest `semaprax.toml` above it lists as a source, as `fmt <dir>` does.
  They printed the short text, which the Project then refused with `SPX-G170`.
  A file that no Project lists keeps the short text (#3019).

## The text web profile reads an unnamed copy of a view (2026-12-23)

- In a `text-toolkit-v1` web package, `string_len`, `string_len_chars`,
  `string_starts_with`, `string_contains` and `string_compare` over
  `string_from_str(view)` built and then failed every call with "internal
  String runtime is poisoned": the copy was made and never released. They now
  read the view in place, as `string_find` and `string_slice` did (#3019).

## A change that leaves its scope fails (2026-12-23)

- `semaprax test <before> --against <after> --only <stable-id>[,<stable-id>...]`
  compares the declarations of two source files or two Projects and exits 1
  when one outside the listed stable IDs changed, was added or was removed,
  naming each with its ID and `file:line`. Comments and layout do not count,
  nor does a rename that keeps the `@id`. `--only-file` reads the IDs from a
  file; `--json` prints `semaprax.edit-scope.v1`. See
  [Keep a change inside its scope](docs/PROJECT-TEST-CASES-V1.md#keep-a-change-inside-its-scope)
  (#3024).

## Ownership refusals name the form to write (2026-12-23)

- `SPX-H006` for `name = f(name);` with a function that borrows its argument,
  as an imported one does in a Project, prints the two statements to write.
  In a single file the parser writes them itself.
- `SPX-T265` for a view into a changed vector or text, and `SPX-T252` for a
  text given away in a loop, gained help lines with the copy to write.
  `SPX-O118` no longer follows an `SPX-O001` for the same vector parameter.

## The skill names the text functions that now exist (2026-12-23)

- The first-hour list of the language skill names `text.replace(a, b)`,
  `string_to_upper`, `c.is_digit()`, `parts.join(sep)`, the `{:.2}`, `{:>6}`
  and `{:05}` fields of `string_format`, `string_to_f64` and `env_get_or`
  in place of its list of functions a single file lacked. The quick reference
  lists the format fields, `string_to_f64` and `env_get_or`; its `SPX-T203` and
  `SPX-T204` rows name forms that are still refused (#3019).

## Replace and character classes for single files (2026-12-23)

- `string_replace(text, from, to)` and `char_is_digit`, `char_is_alpha`,
  `char_is_alnum`, `char_is_whitespace`, `char_is_upper`, `char_is_lower` are
  provided as source to a file that calls them, by the rule of `string_split`
  (#3019). The classes are ASCII.
- `text.replace(a, b)` on a spelled text and `c.is_digit()` on a spelled
  `char` are the same calls, with the spellings of other languages
  (`replaceAll`, `is_ascii_digit`, `isdigit`, `isalpha`, `isspace`).
- `text = string_replace(text, a, b);` and `text = text.replace(a, b);` work:
  a call of a function of the file that takes the assigned `string` as
  `borrow str` is bound before the name is replaced. The item of
  `for c in text` takes the class methods. Replace is linear in its result.

## One row per mistake in help lines (2026-12-23)

- `println` with a refused argument, as in `println("n=" + 5)`, reports the
  refusal of the argument only, not also `SPX-T203 unknown function println`.
- `SPX-T204` shows the signature the argument count was measured against.
- The `struct` help prints a record form with its own `@id`, which verifies
  without `SPX-S108`; the map loop help reads `for (k, v) in m { … }`, names
  that do not collide with the `key` and `value` of the neighbouring lines.

## References in Projects with language operations (2026-12-23)

- `query <project> references`, `check <manifest> --editor-project` and the call
  hierarchy of a Project work when a function calls an operation of the language,
  such as `len`; they gave no result. See
  [references](docs/PROJECT-REFERENCES-V1.md) (#3000).

## Graph nonclaims for imported generics (2026-12-23)

- A graph with an import of a generic function or type said
  `no_generic_cross_file_composition`. It now selects Workspace graph v7 or Project
  graph v8, lists the imports and names what stays excluded; Context, Impact and
  Review over it are v2. A graph without such an import keeps its bytes. See
  [the schemas](docs/WORKSPACE-SEMANTIC-GRAPH-V1.md#imports-of-generic-declarations) (#3000).

## References in Projects with generic functions (2026-12-23)

- `query <project> references`, `check <manifest> --editor-project` and the call
  hierarchy of a Project work when a module declares generic functions; they gave
  no result. A generic function is one target for all of its instances. See
  [references](docs/PROJECT-REFERENCES-V1.md) (#3000).

## Generic functions called from another module (2026-12-23)

- `use function` may import a generic function over scalars and its type
  parameters whose body calls only operations of the language; it was `SPX-G172`.
  See [the rules](docs/WORKSPACE-SEMANTIC-GRAPH-V1.md#generic-functions-of-another-module) (#3000).
- A web export of a scalar Project or file may reach generic functions whose
  instances are scalar; it was `SPX-W115`. See
  [scalar exports](docs/WASM-SCALAR-EXPORTS-V1.md) (#3000).

## `fmt` leaves out every unchanged provided function (2026-12-23)

- A file that an earlier `fmt` left with one provided function written, such
  as `string_repeat` beside `text.split(",")`, is formatted without it: the
  place of an unchanged provided function no longer keeps it in the file. See
  [split and lines](docs/TEXT-TOOLKIT-V1.md#split-and-lines) (#3019).

## Block arms without a comma; `fmt` keeps `println` (2026-12-23)

- A block arm may leave out its `,`: `Some(n) => { total += n; }` and the next
  arm on the next line. `fmt` prints the `,`. An arm that is no block keeps
  `SPX-P106`.
- `fmt` keeps `println(text)` and `eprintln(text)` instead of the block of
  writes they mean (a program of 770 bytes was 2,213 bytes formatted and is now
  922). The formatted text is kept only where it is read as the same program.
  See [println](docs/PRINTLN-V1.md).

## `fmt` leaves the provided functions out (2026-12-23)

- `fmt` keeps a call such as `string_split(text, ",")` and no longer writes the
  provided function into the file, so a formatted file stays short (a program
  of 461 bytes was 3,166 bytes with four of them). A function that the author
  changed, moved or commented stays. `fmt --compact` and the editor use the same
  text. See [split and lines](docs/TEXT-TOOLKIT-V1.md#split-and-lines) (#3019).
- `string_pad_left` and `string_pad_right` name their copies, so the
  `text-toolkit-v1` web profile runs them; it failed at run time before. That
  profile has no vectors and refuses `string_split`, `string_lines` and
  `string_join` with `SPX-W111`, and it takes text arguments by name only. The
  default web package runs all of them.

## Decimals, one environment variable, foreign names (2026-12-23)

- `string_format` takes `{:.2}` (0 to 9 decimals of an `f64`, rounded half up in
  `f64` arithmetic), `{:>8}`, `{:<8}` and `{:08}`, with the same bytes on every
  engine. Another field is `SPX-T204` with the list of fields. See
  [case and float text](docs/STRING-PLUS-V1.md#case-and-float-text) (#3019).
- `env_get_or(name, fallback)` reads one environment variable by its name in a
  test with `@given_env`. See
  [the operations](docs/BOUNDED-ENVIRONMENT-IO-V1.md#operations) (#3019).
- `string_to_f64(text)` reads a decimal number as an `Option<f64>`, the nearest
  `f64` on every engine. It is a provided function like `string_split`. See
  [more provided functions](docs/TEXT-TOOLKIT-V1.md#more-provided-functions)
  (#3019).
- Everyday operations work without an import (#3019): `v.sort();` on scalars and
  texts, `v.reverse()`, `v.contains(x)`, `v.index_of(x)`, `v.sum()`,
  `text.chars()`, `text.trim_chars(set)`, `string_to_i64_radix(text, 16)`,
  `f64_min`, `f64_max`, `i64_clamp`, `f64_clamp`, `i64_pow`, `f64_powi`, and the
  methods of numbers such as `x.abs()` and `n.min(k)`. See
  [methods](docs/METHOD-CALLS-V1.md) and
  [provided numeric functions](docs/NUMERIC-FUNCTIONS-V1.md#provided-functions).
- `vec_sort_owned` takes at most `n * ceil(log2(n))` comparisons on the
  interpreter and native C11, where it took up to `n * n / 2`.
- An unknown function with a name from another language, such as `fs_read_utf8`,
  `getenv`, `to_fixed`, `parse_int` or `char_is_letter`, and a path such as
  `std::env::var(…)` name the form to write (#3019).

## Join, ends-with, repeat and pads as provided functions (2026-12-23)

- `string_join(parts, separator)`, `string_ends_with(text, suffix)`,
  `string_repeat(text, count)`, `string_pad_left(text, width, fill)` and
  `string_pad_right(text, width, fill)` run in a single file on the
  interpreter, native C11 and Core Wasm (#3019). Like `string_split` they are
  source that a file gets when it calls them, 300 to 525 bytes each in the
  text of the program. `parts.join(separator)` on a named `Vec<string>` and
  `text.ends_with(suffix)` are the same calls. See
  [more provided functions](docs/TEXT-TOOLKIT-V1.md#more-provided-functions).
- The help for `text.parse()`, `parse_int(text)`, `text.repeat(n)`,
  `text.pad_start(…)` and their kin names the function to write.

## `string_split` and `string_lines` in a single file (2026-12-23)

- `string_split(text, separator)` and `string_lines(text)`, also written
  `text.split(separator)` and `text.lines()`, return a `Vec<string>` on the
  interpreter, native C11 and Core Wasm without a Project dependency (#3019).
  The compiler provides them as source over `string_find` and `string_slice`.
  See
  [split and lines](docs/TEXT-TOOLKIT-V1.md#split-and-lines) for the limit of
  8,192 fields and the failure statuses.
- A false `ensures` of a `Result` or `Option` function shows its value in a
  `properties` counterexample, `Ok(1)` instead of `<data>`, and a file that
  defines `semaprax_property_case` is told so (`property_helper_defined`).

## Missing memory for text is a status (2026-12-23)

- A native program for which the host has no memory for a `string` releases what
  it holds and ends with `semaprax.allocation.v1` code 1. It had aborted. Maps,
  lists and `Bytes` still abort. See
  [A host without memory](docs/STRING-OPS-V1.md#a-host-without-memory) (#2993).
- A native `bytes_copy` or single write that is refused also releases a call
  argument or record field that waits for it; that owner had leaked (#2993).
- Refusals without an exit in the cleanup plan release their owners in the order
  the plan implies, in native code and in Wasm alike. Both had used slot numbers.
  See [the order](docs/STRING-OPS-V1.md#a-host-without-memory) (#2993).

## A first-hour list in the language skill (2026-12-23)

- The generated skill opens with a "First hour" list written from the 18 probe
  programs that were refused as first written: typed `let` for text and lists,
  `run file.spx -- args`, `file_read_text`, the text helpers a single file lacks,
  `vec_cell` for nested lists, generic bodies, `Map` values, record loops,
  `own Result`, tests with `@given_env`, `decreases`, `eprintln`, `match own`
  and `let` with an early exit. It replaces the Source, Project and Discovery
  sections of `semaprax help language` in the skill, of which one line of
  commands remains (#3019).
- `semaprax help diagnostic` gains rows for `SPX-T203` (text helpers a single
  file lacks), `SPX-T204` (`{:.2}`), `SPX-T208` and `SPX-T224` (generic bodies),
  `SPX-T274` (a `Map` of records) and `SPX-T281` (`grid[r][c]`).

## A measure for recursion and loops (2026-12-23)

- `decreases n`, a clause of a function or behind a `while` condition, names an
  `i64` that gets smaller with every repetition. `semaprax properties` compares it
  on every sampled call and reports the call and both values in `measure_failure`.
  See [`decreases` clauses](docs/PROPERTY-TESTS-V1.md#decreases-clauses) (#3013).
- `SPX-LINT018` uses the declared measure instead of the text of the arguments, so
  it finds `f(i + 0 * i + 1 - 1)` under `decreases i`.

## A `for` body may not give a value of outside away (2026-12-23)

- Issue #3027: `for x in xs` over a vector of Copy scalars, and the borrowed
  row traversal, compared no ownership state after the body, so
  `for x in xs { n += take(text); }` and `kept = vec_push<string>(kept, text)`
  verified and ran with the same text in every pass. Both source verifiers now
  compare the bindings of outside after every `for` body, as for `while` and
  `for own`, and refuse the change with `SPX-T252`: "ownership of `text`
  changes inside a for loop, which is not yet admitted", with the help of the
  `while` form.
- A program that relied on this is refused now. No committed `.spx` source has
  the shape.

## Newcomer forms from the fourth probe (2026-12-23)

- A `match` item in which every arm has a value may stand before the next
  block item without its `;`, as in `match r { Ok(v) => println(…), Err(e) =>
  println(…), }` followed by `0`. It is the discarded `match` that `fmt` prints
  with the `;`; before, it was `SPX-P106`. A name, keyword or literal must
  follow; an operator still continues the expression.
- `SPX-O001` for a `Vec`, `Map`, record or variant parameter without a mode
  names both forms, `xs: borrow Vec<i64>` to read and `xs: own Vec<i64>` to
  take. A declared `resource` keeps its help.
- `string_from_f64(pick(2.5, 1.5, true))` verifies for `fn pick<T>(…) -> T`:
  without type arguments the parser reads the result of the call from the
  first argument whose parameter is declared `T`.

## Help for operators and vectors of `T` in a generic function (2026-12-23)

- `SPX-T208` for `<`, `<=`, `>`, `>=`, `+`, `-`, `*`, `/` or `%` on a value of
  a type parameter gains a help line: the scalar types that lack the operator,
  that `==` and `!=` work on `T`, and the function to write once per type.
- `SPX-T224` for a parameter `Vec<T>` or `borrow Vec<T>` gains the admitted
  form `own Vec<T>` and the form for one element type, `borrow Vec<i64>`. The
  `SPX-O001` and `SPX-O118` rows that the same parameter caused in the checks
  of the body for each scalar type are no longer listed.
- No admission changes: a generic body is still checked for every scalar type.
- `string_from_f64(pick<f64>(…))` and `let b = pick<f64>(…); string_from_f64(b)`
  verify for `fn pick<T>(…) -> T`: the parser reads the result of a generic
  call from the type argument the call spells. A call without type arguments
  still needs `let b: f64 = …;`.
- The resolver types arithmetic and negation on a value of a type parameter
  as that parameter instead of `i64`. No accepted program has such an
  expression today, because the body check for `bool` refuses it.

## Refusals that depend on an inferred type (2026-12-23)

- `println(account.describe())` verifies when every `fn describe` of the file
  declares the result `string` or `str`; a function that returns `str` is read
  the same way. Where the file does not spell a text, the `SPX-T203` row now
  reads "`println` takes one `string` or `str` whose type this file spells"
  instead of calling `println` unknown.
- After a `let` whose value was refused, the rows that only follow from the
  untyped binding are dropped: a row at a read of it, a `println` or text
  spelling that reads it, a `for` over it and the unknown loop item. The
  refused value keeps its row.
- The refusal of a whole `for` row (`SPX-T284`) carries a help line: the copy
  to write for a record of Copy scalars, `Order { qty: order.qty, … }`, or the
  fields to pass (#3019).

## One row per mistake in help lines (2026-12-23)

- `println` with a refused argument, as in `println("n=" + 5)`, reports the
  refusal of the argument only, not also `SPX-T203 unknown function println`.
- `SPX-T204` shows the signature the argument count was measured against.
- The `struct` help prints a record form with its own `@id`, which verifies
  without `SPX-S108`; the map loop help reads `for (k, v) in m { … }`, names
  that do not collide with the `key` and `value` of the neighbouring lines.

## Help lines checked as printed (2026-12-23)

- Every replacement form of the foreign-method table was written into a file
  exactly as the help prints it and run on the interpreter and natively; all
  verify and run alike, and the three files are a test of the verifier.
- `return;` where a value is due was refused as an unknown value named
  `return` with no help line; it now names `return 42;` and the tail
  expression.

## Laws as selectable test cases (2026-12-23)

- `semaprax test --list`, `--case` and `--affected-by` know the laws of a
  Project. A row of a law has `"kind":"law"`, and its outcome is `law_held` or
  `law_failed`. A Project without laws keeps its bytes. See
  [File laws](docs/FILE-LAWS-V1.md) (#3013).
- `semaprax test <project> --target native|wasm` says on stderr that it does not
  sample laws, as for a file.

## Generic functions in command Projects (2026-12-23)

- A Project with the profile `useful-data-command.v1` or `.v2` may declare and
  call generic functions; it was `SPX-G172`. Contracts on them and other types
  stay refused. See [the rules](docs/PROJECT-MANIFEST-V4.md) (#3000).
- A Project with generic calls in two modules was refused with `SPX-H006` when
  the paths of the modules and the identities of their functions sort differently.

## Record updates that take or replace an owner (2026-12-23)

- `row with { tags: tags }` with a `Bytes` or `Map` from a binding, a parameter
  or a branch stopped the native program with an invariant failure. It now
  moves the owner into the field, as the interpreter and Core Wasm did (#2990).
- Updating a record whose only owners are `Bytes` leaked the replaced field on
  native C11 and Core Wasm. Both now release it.

## A nested `match` that yields a `string` runs natively (2026-12-23)

- A `match` on an `Option`, `Result` or declared variant whose arm value is
  itself a `match` yielding a `string` aborted the native executable with
  `owned plan transfer liveness`; the interpreter and the web package ran it.
  The native emitter now replays the handoff of the inner result to the
  enclosing `match` that the cleanup plan already held (#3019).

## Laws over several calls in a source file (2026-12-23)

- `@id("add.commutes") law commutes(a: i64, b: i64) { add(a, b) == add(b, a) }`
  states a fact with named inputs and an optional `requires` guard.
  `semaprax properties` samples it, and `semaprax test` fails when a sample is
  false or none decides it. No solver sees it yet. See
  [File laws](docs/FILE-LAWS-V1.md) (#3013).

## A budget on a generic instance on every engine (2026-12-23)

- The interpreter and Core Wasm ignored a command budget that names a generic
  instance; native C11 applied it. All three now fail a positive minimum (#3000).

## Help lines that name the function (2026-12-23)

- `m.len()` on a `Map` whose type the source spells is `map_len` (#3019).
- A method spelling of another language on text, a vector or a map (`split`,
  `lines`, `sort_by`, `contains`, `get`, `insert`, `keys`) names the form to
  write instead of "call a compiler-owned function". `string_lines(text)` no
  longer suggests `string_len`.
- `SPX-T207` for a `string` against a `str` names `string_from_str` and
  `string_as_str`, and `SPX-T262` shows a declaration with the element type
  the list was written with.
- `counts[word] += 1` stays `SPX-P106`: its help line already gives the
  one-line form, and [the map syntax](docs/MAP-SYNTAX-V1.md) records why the
  missing key is not guessed.

## A nested `match` that yields a `string` runs natively (2026-12-23)

- A `match` on an `Option`, `Result` or declared variant whose arm value is
  itself a `match` yielding a `string` aborted the native executable with
  `owned plan transfer liveness`; the interpreter and the web package ran it.
  The native emitter now replays the handoff of the inner result to the
  enclosing `match` that the cleanup plan already held (#3019).

## Skill install; a line on each channel (2026-12-23)

- `semaprax skills install [<dir>]` writes the language skill to
  `.claude/skills/semaprax/SKILL.md` and a section to `AGENTS.md`, only between
  its markers, and prints `created`, `updated` or `unchanged` for each file. An
  unmanaged skill file is refused. See
  [installed guidance](docs/INSTALLED-AGENT-GUIDANCE-V1.md) (#3018).
- A `main` that calls both `eprintln` and `println` on one path is admitted;
  it was `SPX-T269` while each alone worked (#3018).

## Boundary answers for tests with declared inputs (2026-12-23)

- `semaprax test <file.spx|project> --boundary-answers` runs each test with an empty, a
  largest, a missing and a non-UTF-8 answer in place of each declared input, and
  reports each run as `returned`, `refused` or `failed`. See
  [boundary answers](docs/PROJECT-TEST-CASES-V1.md#boundary-answers) (#3014).
- `semaprax test` no longer prints `tests failed: 0 of 64` for a test that is only
  incomplete.

## One list of host calls for tests (2026-12-23)

- `semaprax test --against` and `@expect_called` with its relatives read the same
  list of host calls. In `--against`, `file_read_text` is now named so instead of
  `file_read`, and a refused file operation counts as a call. A test that expects
  calls and makes more than the list keeps fails instead of being judged on a part
  (#3016).

## Unneeded effects in call chains and permits (2026-12-23)

- `SPX-LINT019` also reports `clock.read`, `main`, an effect that a whole call chain
  only hands on, and entries of `permit` that no function needs. `--fix-plan` and the
  editor remove them ([rule](docs/LINT-V1.md#an-effect-that-nothing-needs), #3014).

## Policy runs name what they deny (2026-12-23)

- `run --policy` accepts a module that permits only some of the four command
  effects, also with `--native` and `--wasm`. Another permit is refused by name
  (#3016).
- A run that its policy denies prints the effect and its limit below
  `SEMAPRAX language command failed`, not only in the `--json` receipt. See
  [Hosted Command Budgets v1](docs/HOSTED-COMMAND-BUDGETS-V1.md).
- `semaprax test <project> --against <project>` compares two versions of a
  Project. `--json` adds `counts` and the `operation` of each differing call; its
  fields are [documented](docs/PROJECT-TEST-CASES-V1.md#compare-two-versions).
- `semaprax test --against` sees standard streams and arguments again; since the
  addition of call expectations it recorded files and the environment only. It
  compares each of several declared answers as its own case.

## A receipt for Wasm builds that a separate tool checks (2026-12-23)

- `semaprax build <file> --target wasm --certify` writes
  `app.wasm.receipt.json` beside the module and lists each export as `claimed`,
  or as `uncertified` with a reason. `proofs/kernel-stack/codec/certificate.py`
  then proves with Lean, from the module and the receipt alone, that the bytes
  are the file of the source in the receipt. See
  [Check a module without the compiler](proofs/kernel-stack/codec/README.md#check-a-module-without-the-compiler).

## Compare the effect calls of two versions (2026-12-23)

- `semaprax test before.spx --against after.spx` runs each test of the first file
  in both, on its declared inputs, and reports the first effect call or result
  that differs. `--allow <case-id>:<position>:<operation>:<change>` accepts one
  intended difference; an unused one is an error. See
  [compare two versions](docs/PROJECT-TEST-CASES-V1.md#compare-two-versions)
  (#3016).
- `semaprax assurance-diff` has an `effects` member: per function, the effects
  and effect calls added or removed, and whether equal calls changed order. It
  does not change `ci_status`. See
  [Assurance Policy v1](docs/ASSURANCE-POLICY-V1.md) (#3016).

## Remainders of the exit status rule (2026-12-23)

- A single file that reads standard input may `println` repeatedly, also in
  loops; it was `SPX-T269` (#3018).
- `main` returning a value outside `0..=255` in a command-line program is
  reported with the position of `main` on both engines.
- `run --profile fused-construction-v1 --native` ends a run-time failure with
  status 1, like the other `run` routes.

## `properties` admits `match` and `Result`, states domains, has `--strict` (2026-12-23)

- `semaprax properties` evaluates a function with a `match`, a `?` or a
  variant construction, and one that returns `Result` or `Option`, in the
  reference interpreter. They were deferred with `match_expression` and
  `unsupported_result_type` (#3013).
- `requires -1000 <= x && x <= 1000` is the sample domain of `x`: every
  candidate lies inside instead of being filtered.
- `properties <file> --strict` exits with status 1 when a function is deferred
  or a case ends with `call_depth_exceeded`. See
  [Property Tests v1](docs/PROPERTY-TESTS-V1.md#sample-domain).
- `properties --guided` admits the same functions and takes `i32`, `u8` and
  `usize` parameters beside `i64` and `bool`; stated domains cover those
  types in the bulk report too. `--mutate-results` keeps its `i64` and `bool`
  limit.

## Tests with several answers and expected calls (2026-12-23)

- [`@given_stdin("a", "b")`](docs/PROJECT-TEST-CASES-V1.md#several-answers) and
  the other `@given_…` inputs take several answers. The test runs once for each
  combination and a failure names its answers. A test with more than 64
  combinations is reported as incomplete and fails the command (#3016).
- [`@expect_called`, `@expect_not_called`, `@expect_followed_by` and
  `@expect_call_count`](docs/PROJECT-TEST-CASES-V1.md#expected-calls) check
  which host calls a test made, and in which order, on the interpreter (#3016).
- [`semaprax test <file.spx> --from-recording <file>`](docs/PROJECT-TEST-CASES-V1.md#a-test-from-a-recording)
  prints a recorded run as a test on declared inputs, or says why no test can
  state it (#3016).

## Generic calls in command profiles (2026-12-23)

- The bounded stdout transcript and Useful Data Command v2 accept calls of
  generic functions on the interpreter, native C11 and Core Wasm where the
  profile exists (#3000). They were `SPX-T269` and `SPX-W121`. See
  [static admission](docs/BOUNDED-STDOUT-TRANSCRIPT-V1.md#static-admission-and-bounds).
- A command budget may name one generic instance by its canonical ID. See
  [limit one generic instance](docs/HOSTED-COMMAND-BUDGETS-V1.md#limit-one-generic-instance).

## A decoding grammar for `.spx` (2026-12-23)

- `scripts/grammar/semaprax.gbnf` constrains a model to the surface syntax,
  shorthands included. It admits more than the parser does; names, types and
  ownership stay the checker's work (#3009).

## Leaving from an arm of a `let` (2026-12-23)

- `let v = match find(c) { Some(n) => n, None => { return 5; }, };` works, as do
  `if` and `if let` with an `else`, and `break` and `continue`, when exactly one arm
  gives the value; before, `SPX-P106` or `SPX-T312`. The rest of the block moves
  into that arm, and `semaprax fmt` writes it so
  ([guard returns](docs/ACYCLIC-GUARD-RETURNS-V1.md#a-let-whose-other-arms-leave),
  #2990).
- A function that returns a `string` may end in a `match` on an `Option`, `Result`
  or variant with a `return` in some arms; before, `check` failed with `SPX-H006`.

## Variants beside owned fields (2026-12-23)

- A record that owns a `string`, `Bytes` or `Vec` also holds a declared variant
  whose payloads are Copy scalars, and `Option` and `Result` of Copy scalars now
  stand beside a `Vec` too; before, `SPX-T268` or `SPX-T223`. A field whose
  variant owns, such as `Option<string>`, stays refused
  ([RFC-0002](docs/RFC-0002-ALGEBRAIC-DATA.md), #2990).
- `SPX-T268` names every kind of field that such a record admits.

## `usize` inside web exports (2026-12-23)

- The body of a scalar web export, and any function it calls, uses `usize`
  values, also in `Option`, `Result` and records. Before, `SPX-W115` unless the
  program contained a numeric conversion. A `usize` in the signature of a
  selected export stays refused
  ([scalar exports](docs/WASM-SCALAR-EXPORTS-V1.md), #2990).

## One exit status for a failed run; single files read stdin (2026-12-23)

- `semaprax run <file> --native` ends a run-time failure with status 1, as
  `run` on the interpreter does. It was 70, 71 or 73 for a file without
  `permit` and 1 for a printing file (#3001). An executable made by
  `build --target native` from a file without `permit` keeps 70, 71 and 73.
- A single file may permit `process.stdin.read`: `run` and `run --native` hand
  `stdin_read()` the whole of standard input, up to 65,536 bytes together with
  the arguments. Before, the file passed `check` and ran nowhere (`SPX-F102`,
  then `SPX-B103`). See
  [read standard input](docs/TEXT-TOOLKIT-V1.md#read-standard-input).
- `SPX-B103` for a host operation outside the single-file profile now has a
  help line that names the permits a single file may hold.
- [One table](docs/TEXT-TOOLKIT-V1.md#exit-status-and-the-value-of-main) states
  when the value of `main` is printed and when it is the exit status. A
  command-line program returning a value outside `0..=255` exits with 1 on
  both engines.

## A manifest row for every effect of the language (2026-12-23)

- `semaprax capability-manifest` accepts `clock.read`, `fs.read` and `fs.write`
  and states for each language effect whether the interpreter, native C11 and
  Core Wasm provide it, leave it to the host or refuse it. Before, `clock.read`
  and the file effects failed with `SPX-K202`. The manifest of a module without
  a language effect is unchanged. See
  [language effects and targets](docs/CAPABILITY-MANIFEST-V1.md#language-effects-and-targets).
- `semaprax check --lint` on a Project counts the flows of outside text that it
  does not follow, as it does for a single file.
- `SPX-LINT020` is silent about a call that a literal condition skips, as in
  `true || divide(4, 0) == 1`.

## Everyday text and character operations (2026-12-23)

- `i64_from_char(c)`, also written `c as i64`, gives the Unicode scalar value
  of a `char` on the interpreter, native C11 and Core Wasm. See
  [Numeric Functions v1](docs/NUMERIC-FUNCTIONS-V1.md).
- `string_to_upper(text)` and `string_to_lower(text)` change ASCII letters, and
  `string_from_f64(x)` prints an `f64` with six decimals, the same bytes on
  every engine. `string_format` takes an `f64` value the same way. See
  [case and float text](docs/STRING-PLUS-V1.md#case-and-float-text).
- `eprintln(text)` prints a line to standard error
  ([Println v1](docs/PRINTLN-V1.md#standard-error)).
- `grid[r][c]` reads a cell of a declared `Vec<Vec<T>>` as `vec_cell` does
  ([List Syntax v1](docs/LIST-SYNTAX-V1.md)); the `SPX-P106` help names it
  (#3002).

## Corrections from the first-hour probe (2026-12-23)

- The quick reference states that a function owning a `string` refuses `?`
  (`SPX-T218`) and that Project sources must be canonical (`SPX-G170`).
- `help diagnostic` has advice for `SPX-T258`, `SPX-B103`, `SPX-W115`,
  `SPX-W111` and `SPX-T284`, and for `?` beside text under `SPX-T218`.
- The diagnostics for a value `match` with an arm that yields nothing, `?`
  beside text, a whole-value assignment, a value that `string_format` does not
  take and a record in `Result` name the rewrite that works in their `help:`
  line.
- `help language find:<word>:0` without a match says that it searches library
  declarations only (#3004).

## Contracts-only view and the rule against weakening contracts (2026-12-23)

- `semaprax doc <file|project> --contracts [--module <source-path>] [--json]`
  prints, for each declaration with a declared `@id`, its signature, contracts
  and description, without bodies, and marks functions without a contract. See
  [the contracts view](docs/DOC-PROJECTION-V1.md#contracts-view) (#3006).
- The agent skill states: never weaken or delete a contract, test or expected
  value to make a check pass. It adds the step of breaking the body once to see
  that a test or contract catches it.

## `Option` and `Result` beside `string` and `Bytes` (2026-12-23)

- `record Row { name: string, found: Option<i64>, }` works in executable code on
  every engine, also with `Bytes` and with `Result` of Copy scalars; before,
  `SPX-T309` or `SPX-T268` ([algebraic data](docs/RFC-0002-ALGEBRAIC-DATA.md),
  #2990).

## `Option` and `Result` in generic records (2026-12-23)

- `record Cell<T> { … found: Option<T>, }` is accepted, also with `Result` and
  with Copy scalar arguments; before, `SPX-T223`
  ([algebraic data](docs/RFC-0002-ALGEBRAIC-DATA.md), #2990).

## Assignment to an `Option` or `Result` field (2026-12-23)

- `row.found = Option<i64>::Some { value: 4 };` replaces an `Option` or `Result`
  field of a `let mut` record or class; before, `SPX-U109`
  ([field mutation](docs/FIELD-MUTATION-V1.md), #2990).

## Early returns beside text literals (2026-12-23)

- A `return` in a `match` arm of a Project module with `str"…"` literals works when
  the module or an imported helper uses `Option`, generic functions,
  variants, `string` or its own early `return`; before, `check` failed with the
  internal `SPX-G410`
  ([graph contract](docs/WORKSPACE-SEMANTIC-GRAPH-V1.md#return-beside-calls-records-and-imports),
  #2990).

## Input text that names a destination (2026-12-23)

- `check --lint` warns when unchecked argument, environment, stdin, file or
  network text becomes a path, host, URL or command, also through functions of
  the file or Project ([`SPX-LINT013`](docs/LINT-V1.md#input-text-that-names-a-destination),
  #2968). Comparisons with literals, set membership, a number parse and checking
  predicates clear it, also for views and copies of the checked text.
- `--lint` counts the flows that ended in a vector, map, set, box or closure.

## Fewer source tokens (2026-12-23)

- A computed argument may stand where a parameter borrows, a `usize` suffix or
  `as i64` may be left out where the types around it are declared, and a scalar
  parameter may be assigned (#2988). `fmt` prints the
  [explicit form](docs/SOURCE-SPELLINGS-V1.md).
- `values[at] = values[at - 1]` is admitted for scalar elements: the index and
  the element are named first, in that order. `.len()` follows a computed vector,
  and a named `string` may be passed where `borrow str` is declared (#2999).
- The SPX-B107 refusal of a selected Rust import now says that the Rust API
  index is missing.

## Collections in Wasm tests (2026-12-23)

- `semaprax test --target wasm` runs programs with `List`, `Vec` and `Box`,
  including vectors of `string`, `Bytes`, records and other vectors, their
  iterators and `vec_sort_by`, `vec_unique_by` and `vec_update_field` (#2994).
- The interpreter fails a list of more than 8,192 items with
  `semaprax.runtime.v1` status 2, as native programs do. It had reported an
  internal error (#2994).
- A Web package reports that list limit with the same status; it had given
  `semaprax.contract.v1` 19. Packages without a list keep their bytes (#2994).
- `semaprax test --target wasm` refuses a program in which any function reads the
  clock with `SPX-F118`. It had blamed a missing `clock.read` permit with
  `SPX-H006` (#2994).

## Signatures in name suggestions and a detailed type mode (2026-12-23)

- Every name suggestion carries the signature of the suggested name on a
  second help line: `function`, `built-in`, `library`, `method` or `field`.
  For an unknown function a prefix match now ranks above a name found by edit
  distance, so `total` suggests `total_of` and not `totem`. In a Project,
  `check` also suggests a near name that only another module declares, with
  its import. An unknown value is answered with the nearest binding and its
  type, and a suggested variant case lists its fields. The first help line is
  unchanged.
- `semaprax check <file> --type-detail [--json]` writes under each type
  mismatch (`SPX-T103`, `SPX-T205`, `SPX-T210`, `SPX-T211`, `SPX-T232`) every
  step that set the expected type, then the bindings and functions of that
  type. The mode is opt-in and its effect on repair is not measured yet. See
  [Type Detail v1](docs/TYPE-DETAIL-V1.md) (#3008).

## Typed holes (2026-12-23)

- `?name` or a bare `?` may stand where an expression is expected. `check`
  reports each hole as `SPX-T235` with the type its position expects, the
  bindings in scope of that type with their ownership mode, and the functions
  that return it; `check --json` adds the same as a `hole` member. `run`,
  `test`, `build`, `graph` and the Project routes refuse a program with a hole,
  and `fmt` keeps it. See [Typed Holes v1](docs/TYPED-HOLES-V1.md) (#3007).

## Records that hold variants with payloads (2026-12-23)

## Owned values built in `match` arms (2026-12-23)

- `if let Some(n) = string_to_i64(text) { Ok(n) } else { Err("bad") }` builds a
  declared `Result<i64, string>`, and so does a by-value `match` whose arms
  each end in `Ok`, `Err`, `Some` or `None`; it was `SPX-T258`. `fmt` prints
  the selecting `match` and the plain `if`. See
  [Pattern Sugar](docs/PATTERN-SUGAR-V1.md) (#3018).
- A statement `match` may put a value arm before a block arm that ends in a
  statement `if`, a loop or another statement `match`, and may match string
  literals; both were `SPX-P203`.
- A loop body may build, read, pass and replace a class whose fields are all
  Copy scalars, as in `while i < 3 { c = c.bumped(2); i += 1; }`; it was
  `SPX-T252`.

## Statement `match` and Copy classes (2026-12-23)

- A `match` that begins a statement may have arms without a value:
  `Some(n) => { total += n; },`, `Some(n) => total += n,` and `None => (),`.
  They were `SPX-P203` and `SPX-P201`. `fmt` prints the value `match` whose
  arms yield `0`. See [Pattern Sugar](docs/PATTERN-SUGAR-V1.md) (#3003).
- A class whose fields are all Copy scalars is replaced whole like a Copy
  record: `counter = counter.bumped(1);` was `SPX-U105`. See
  [Explicit Mutation](docs/EXPLICIT-MUTATION-V1.md).
- `SPX-T258` for `Result<i64, string>` built in `match` or `if let` arms names
  the scalars to take out and the plain `if` that builds the value; its help
  recommended `if` to programs that used `if let`. `SPX-T223` for a record or
  class in `Option` or `Result` names the declared variant.

## Longer texts and files (2026-12-23)

- The default Web package joins texts up to 16 MiB; it stopped with an internal
  error at 65,536 bytes. A longer join now ends with `semaprax.runtime.v1` code 3
  on the interpreter, native C11 and the default Web package. The first two had
  no bound before. Appending in a loop is linear there too. See
  [the longest text](docs/TEXT-TOOLKIT-V1.md#longest-text) (#2999).
- `file_read_text` reads files up to 1 MiB instead of 64 KiB, 64 times in one
  run, on every engine that reads files (#2999).
- `build --target web` builds a program that uses only text and numbers. It was
  refused with `SPX-W116` (#2999).
- `text-toolkit-v1` Wasm modules hold 16 MiB of text by default, also when they
  print nothing ([limits](docs/WASM-TEXT-TOOLKIT-V1.md#limits), #2999).

## Loop exits in Projects (2026-12-23)

- A module of a Project may use `break`, `continue`, a `return` inside a loop and
  a returning final arm, also beside types, imports and calls. `check` refused
  most of them with `SPX-G410`. See
  [exits in a Project module](docs/LEXICAL-STRUCTURED-EXITS-V1.md#exits-in-a-project-module).
- `total(counts, counts["a"])` works: a map or set that a call borrows
  [may be read in another argument](docs/MAP-SYNTAX-V1.md#where-it-applies).
- `run` and `test` on the interpreter keep a `Map<string, i64>` that a function
  borrows. Using the map after the call failed with `SPX-F105`; native was right.
- Importing a class without the class it extends now names the missing import.
- A statement `if` may return from some arms while the others go on, as in
  `if a { return 1; } else if b { t += 1; } else { return 3; }`. It was
  `SPX-P210` unless the function also left a loop. See
  [mixed arms](docs/ACYCLIC-GUARD-RETURNS-V1.md#mixed-arms-before-further-code).

## Printing programs with record invariants (2026-12-23)

- A record or class may hold a [declared variant](docs/RFC-0002-ALGEBRAIC-DATA.md)
  whose payloads are Copy scalars or Copy records, also a generic one; before,
  `check` passed and `run` failed with `SPX-F102` or `SPX-H007` (#2990).
- `?` works on the `Option<u8>` of `byte_get` and `str_byte_at` in the
  interpreter as in native code and Wasm; before, it failed with `SPX-F105` (#2985).

## Printing from the default web package (2026-12-23)

- `build --target web` builds a file that permits only output. The page shows
  what it printed, and [`output()`](docs/PRINTLN-V1.md#engines) returns the bytes
  of the last call. Vectors, maps and static text work, and no profile is
  needed.

## A text joined with a reading of itself (2026-12-23)

- `s += s.to_string();` and `s = s + string_slice(s, 0, 1);` work: the operands
  that read `s` [are bound first](docs/STRING-PLUS-V1.md#ownership). `s += s`
  stays `SPX-O101`. A variable named `loop` can be indexed where a statement or
  the value of a block starts (#2975).

## Payloads of every Copy scalar and early returns in Projects (2026-12-23)

- `Option` and `Result` take every Copy scalar, for example `Option<u8>` or
  `Result<f64, char>`; before, only `i64` and `bool`, else `SPX-T223` (#2985).
- A record may hold such a value on every engine, also when
  [another module imports it](docs/WORKSPACE-SEMANTIC-GRAPH-V1.md#records-and-variants-of-another-module)
  (#2985).
- A `return` in an arm of the final `match` works in a Project
  [beside calls, records and imports](docs/WORKSPACE-SEMANTIC-GRAPH-V1.md#return-beside-calls-records-and-imports);
  before, `check` failed with `SPX-G410` (#2985).

## One call-depth rule bounds native stack and live vectors (2026-12-23)

- A function with many hundred values counts as [several of the 256
  frames](docs/SELF-TAIL-CALLS-V1.md#functions-with-a-large-frame) on every
  engine, so deep recursion ends with `semaprax.runtime.v1` code 1 and no longer
  overflows the native host stack (#2993).
- Native code no longer stops at [64 live vectors](docs/NESTED-VEC-V1.md) with
  `semaprax.vec.v1` code 3; no engine limits their number.
- The interpreter names [stack space and the depth
  reached](docs/INTERPRETER-V1.md) when that ends a call, not the 256-frame
  limit, and takes a 64 MiB stack on a host that refuses 512 MiB.

## Long texts in the default Web package (2026-12-23)

- A printing program built with [`--target web`](docs/PRINTLN-V1.md#engines)
  ends a write over its budget with `semaprax.command-output.v1` code 1 and
  releases its values; the loader threw a plain error. Its texts may grow past
  64 KiB, to 16 MiB each.

## Plain `match` on an owned `Option` or `Result` (2026-12-23)

- `match load(n) { Ok(v) => v, Err(e) => 0, }` and `if let Ok(v) = load(n)` are
  `match own` when the file declares the value as owned. They gave three errors
  without help. Where the file cannot decide, one `SPX-O111` writes the accepted
  `match` ([rules](docs/PATTERN-SUGAR-V1.md#rules), #3015).

## Minimum age for dependencies (2026-12-23)

- `[dependency-policy] minimum-age-days = 7` makes `semaprax resolve` refuse a
  selected version that was published less than seven days before `--as-of`.
  Dates come from a new publication index (`semaprax registry index`); a missing
  date is refused, `allow-young` accepts one version with a reason, and the pin
  records the policy and the day. `check`, `run`, `test` and `build` refuse
  `[dependency-sources]` without a matching pin
  ([details](docs/DEPENDENCY-COOLDOWN-V1.md), #2987).

## Owned values after `?` (2026-12-23)

- `let first = parse(n)?; let text = "a";` is admitted on all engines. It ended in
  the internal `SPX-H006`. An owned value that is live at the `?` keeps
  `SPX-T218` (#2992).
- `semaprax lsp` answers call and type hierarchy requests, and hover and
  definition resolve a method by the declared class of its receiver
  ([language server](docs/LANGUAGE-SERVER-V1.md#hierarchies), #2992).

## Postconditions on a returned parameter (2026-12-23)

- `ensures result.len() == v.len()` on a function that returns its owned `v` is
  refused by `check` with `SPX-O101` and a rewrite. It passed `check` and then
  ended in `SPX-F105` or stopped the native program. A returned `string` stays
  readable. A parameter that only one path returns is refused with `SPX-O107`,
  and the help names that path as the reason (#2989).

## Unneeded effects, refused arguments and lost code (2026-12-23)

## Lint warnings in the editor (2026-12-23)

- [`semaprax lsp`](docs/LANGUAGE-SERVER-V1.md) shows the warnings of `check --lint`
  for files and Projects, and offers the checked edits as quick fixes.
- `check --lint` reports [effects that nothing needs](docs/LINT-V1.md#an-effect-that-nothing-needs)
  (`SPX-LINT019`), literal arguments that a contract refuses (`SPX-LINT020`), and
  replaced values, equal branches and repeated conditions (`SPX-LINT021`) (#2991).

## Mistakes in arms, conditions, contracts and loops (2026-12-23)

- `check --lint` reports a [`match` arm that never matches](docs/LINT-V1.md#a-match-arm-that-never-matches)
  (`SPX-LINT015`), a condition with one possible value (`SPX-LINT016`), a contract
  that says nothing (`SPX-LINT017`) and a loop or recursion without progress
  (`SPX-LINT018`) (#2991).

## Values that nothing reads (2026-12-23)

- `check --lint` reports [`SPX-LINT014`](docs/LINT-V1.md#a-value-that-nothing-reads)
  when a computed local is never read, when an unread `Result` hides an error, or
  when a call without effects is dropped.

## Vectors in generic functions that pass an owner on (2026-12-23)

- A [generic function](docs/EXPLICIT-MUTATION-V1.md#generic-functions) that
  passes an owned record, variant or `Result<T, Bytes>` on may use vectors, boxes
  and iterators of `T`. `Result<Bytes, T>` stays without them: `T` can be `Bytes`.

## `let v:Vec<i64>=[1];` without spaces (2026-12-23)

- `>=` directly after the type of a `let` closes the type and assigns. It was
  read as a comparison and refused with `SPX-P106`.

## Every scalar, text and plain record for `T` (2026-12-23)

- A plain [generic function](docs/EXPLICIT-MUTATION-V1.md#generic-functions) such
  as `same<T>(x: T) -> T` takes all eight scalar types, `string`, and records and
  variants of plain data. It took only `i64` and `bool` (`SPX-T225`).
- A text literal as an argument determines `T`: `same("a")`.

## List literals in generic functions (2026-12-23)

- `[x, y]` and [`vec_of<T>`](docs/TYPED-VEC-CONSTRUCTORS-V1.md) take the type
  parameter of a generic function; they were refused with `SPX-T318`.
- A vector, box or iterator in a function that passes an owned record, variant or
  `Result` on is refused with a located `SPX-T226` instead of the internal
  `SPX-H001: unresolved type`.

## Generic functions beside texts in the interpreter (2026-12-23)

- `run` takes generic functions that call a function returning a `string`, and
  generic calls in programs that print, as native code and Core Wasm do. So do
  hosted commands with arguments, files, network, environment or processes. They
  were refused with [`SPX-F102`](docs/INTERPRETER-INTERNAL-STRINGS-V1.md).

## The reason when a generic function is refused (2026-12-23)

- `SPX-T226` for a statement of a
  [generic function](docs/EXPLICIT-MUTATION-V1.md#generic-functions) names the
  type that is not available, such as `Vec<i64>`, and also points at the final
  value of a body. Only known limits of the language get this code; a defect of
  the compiler stays `SPX-H006` (#2986).

## Generic functions in text programs for the web (2026-12-23)

- The `text-toolkit-v1` web profile takes programs that call
  [generic functions](docs/WASM-TEXT-TOOLKIT-V1.md#generic-functions). They were
  refused with `SPX-W111` (#2986).

## Less memory for long functions with many texts (2026-12-23)

- A program with too many text values and branches at once is refused before
  its cleanup plans are built: three functions with 4,000 text comparisons each
  took 1.6 GB and now take 185 MB. Accepted programs need up to a third less
  (#2986).

## Updates and loops in generic functions (2026-12-23)

- A generic function may update locals and
  [use loops](docs/EXPLICIT-MUTATION-V1.md#generic-functions) without using a
  collection; before, that ended in the internal `SPX-H006`. Other statements
  outside the generic profile are refused with `SPX-T226` at their own position
  and with a rewrite (#2986).
- Checking a generic function no longer walks its body again for each statement:
  a 22 KB body with eight instances takes 10 instead of 25 seconds in a debug
  build (#2986).

## Clock capability (2026-12-23)

- `clock_read()` returns [the time of the run](docs/TEXT-TOOLKIT-V1.md#read-the-clock)
  in a command-line program that permits `clock.read`. The host samples it once
  or a policy [fixes it](docs/HOSTED-COMMAND-BUDGETS-V1.md#grant-a-clock), and
  recordings replay it (#2946).

## Thousands of text comparisons in one program (2026-12-23)

- A program with 10,000 or more text `if`s is checked instead of failing with the
  internal `SPX-H006`. A program past the cleanup limit gets `SPX-P207` with the
  name of its costliest function (#2981).

## Many loops with `break` in one function (2026-12-23)

- Loops in a row add to the cleanup check instead of doubling it: 160 loops that
  `break` check in about a second, where about 18 were refused. The
  [work limit](docs/RFC-0001.md) now counts for each function. The limit of a
  whole program grows with the bytes of its function bodies, so many generic
  instances of a small file stay bounded (#2978).

## Faster checks of functions with many branches (2026-12-23)

- `check` no longer copies a hidden name for every earlier `if`, revisits
  unchanged names at each join, or searches all open states of the cleanup
  comparison. Plans and generated code are unchanged (#2961).

## Oversized functions get an ordinary refusal (2026-12-23)

- A function with too many branches and owned values for the cleanup check is
  refused with [`SPX-P207`](docs/RFC-0001.md) at its body and the advice to
  split it, instead of the internal `SPX-H006`.

## Vector updates beside text that was read (2026-12-23)

- `if word == "ab" { values[0] = 7; }` works [outside loops](docs/VEC-LOOP-RENEWAL-V1.md#updates-on-one-path-outside-loops),
  also after other text reads. It ended in `SPX-H006` (#2954).

## Vector writes and exits beside owned text (2026-12-23)

- A loop may change a vector with a value that reads text, always leave on its
  first pass, or leave after computing a text; `match` guards with `&&` no
  longer exhaust the check budget. These programs ended in `SPX-H006` (#2954).

## Faster checks of functions with many text comparisons (2026-12-23)

- Cleanup planning and its independent replay no longer visit every live flag at
  each branch and scope exit. Checking 800 comparisons in one function takes
  about a quarter of the time; plans and generated code are unchanged (#2940).

## Declared test inputs on Wasm and in the graph (2026-12-23)

- `semaprax test --target wasm` runs tests with
  [declared inputs](docs/PROJECT-TEST-CASES-V1.md#declared-inputs) as Core Wasm.
  The module holds the texts itself and imports nothing that reaches files, the
  environment, stdin or arguments. Tests that declare nothing run there too
  (#2980).
- The semantic graph lists the attributes under `test_inputs`, and
  `semaprax doc` shows them (#2980).

## Tests with declared inputs (2026-12-23)

- A test can declare the files, environment, stdin and arguments it reads and
  the output it expects: `@given_file("a.txt", "text")`, `@expect_stdout("…")`
  and [five more](docs/PROJECT-TEST-CASES-V1.md#declared-inputs). It runs on
  exactly those, on the interpreter and as a native program; an undeclared read
  fails it by name, and no real file is opened. `semaprax test <file.spx>` runs
  the tests of one file (#2980).

## Build time grows with the program, not with its square (2026-12-23)

- Large programs check and build faster: each phase looks up functions and types
  through [an index](docs/ARCHITECTURE.md#lookups-in-large-programs) and asks
  each question about the whole program once. Output bytes are unchanged
  (#2966).

## Runtime limits end with a status (2026-12-23)

- A String over 1 MiB in a [resource-output
  command](docs/PROJECT-MANIFEST-V28.md#resource-output) ends with
  `semaprax.command-output.v1` code 1 and releases every owner.
- `bytes_copy` of a text view over 128 KiB ends with
  [`semaprax.byte-buffer.v1` code 2](docs/OWNED-BOUNDED-BYTE-BUFFER-V1.md).
- These programs aborted or refused with `SPX-F105` before and now end normally:
  a long text view in a `borrow Slice<u8>` parameter of a resource command, a
  view over 64 KiB in a native network, HTTPS or process call, a failed contract
  with over 1,023 bytes of arguments, a `List<i64>` over 8,192 nodes in the
  interpreter, and 256 interpreted calls in deep expressions.

## Over-long writes in command profiles (2026-12-23)

- One `stdout_write` or `stderr_write` over 65,536 bytes ends a stdin-stream,
  selected-file, language or line command and a stdout transcript with
  [`semaprax.command-output.v1` code 1](docs/BOUNDED-LANGUAGE-COMMAND-IO-V1.md#output)
  and releases every live owner; native commands aborted with exit status 134
  (#2984). Resource-output commands write up to 128 KiB of owned `Bytes`.
- `run --policy ... --native` builds a program with an uncalled function that
  uses a single write. It failed with `SPX-B102` or `SPX-B103`. A language
  command that uses only one of the two channels builds natively too.

## Lower text limits for printing Wasm modules (2026-12-23)

- `InternalStringOptions` byte limits are now `Option<u32>`. A module that prints
  defaults to 16 MiB live and 64 MiB cumulative text, and every
  [limit an embedder sets](docs/WASM-TEXT-TOOLKIT-V1.md#program-output) is in
  force; 1 MiB live was treated as the default before.

## Records and variants of another module (2026-12-23)

- A scalar Project may import a record or a variant with `use type` when all its
  members are [Copy](docs/WORKSPACE-SEMANTIC-GRAPH-V1.md#records-and-variants-of-another-module);
  before, only a class could be imported. Other types are still refused with
  `SPX-G172`, now with a rewrite.

## Records inside scalar web exports (2026-12-23)

- A public scalar web export may [use records and classes of Copy scalars in its
  body](docs/WASM-SCALAR-EXPORTS-V1.md#records-and-classes-inside-a-body), with or
  without `requires` clauses. Its parameters and its result stay scalar. A refusal
  with `SPX-W115` now names the variant, record or function that causes it, and a
  rewrite (#2970).

## Classes that extend a class in a Project (2026-12-23)

- A Project may declare a class that [extends another
  class](docs/CLASS-INHERITANCE-V1.md#in-a-project), also across two modules with
  `use type`; `check` no longer fails with `SPX-G173`. The interpreter runs
  upcasts, inherited methods and `super` calls (#2974), so `run --native` also
  shows the position of a failed contract clause in such programs (#2976).

## Owned text in `interpret --arg` (2026-12-23)

- `semaprax interpret` [accepts a `string` parameter and
  result](docs/INTERPRETER-V1.md), so a property counterexample with owned text
  can be pasted as `--arg`.

## Argument budgets after an early loop exit (2026-12-23)

- `run --caps ... --policy ... --native` builds a command that calls
  `args_len()` in a function whose loop uses `continue`, `break` or `return`. It
  failed with `SPX-B103`. A refused call releases every live owner.

## Very large printed texts (2026-12-23)

- A native program that prints a text over 128 KiB
  [ends](docs/PRINTLN-V1.md#engines) with `semaprax.command-output.v1` code 1
  instead of aborting with exit status 134, and `byte_len` and reads of such a
  text work. A `text-toolkit-v1` web package that prints may hold 16 MiB of text
  and build 64 MiB, before 1 MiB and 16 MiB (#2977).

## Methods in loops (2026-12-23)

- A loop body may call a [class method](docs/WHILE-LOOPS-V1.md#class-methods),
  also an inherited one or `super.method()`, when the class has only Copy scalar
  fields and the method has a signature that a function called in a loop may
  have. Other methods keep `SPX-T252`. `doc`, `properties`, reports and the
  language server refuse such a call too, not only `check`.
- The `text-toolkit-v1` web package runs classes with only Copy scalar fields,
  their methods and inheritance.
- Native C11 prints the clause of a failed method `requires` or `ensures`, no
  longer an internal identity, and `run --native` adds its position (#2971).
- `SPX-T205` for a view passed as a `string` names both repairs: `borrow str`
  for the parameter, or `string_from_str(x)` at the call.

## Argument counts after an early loop exit (2026-12-23)

- `args_len()` in a function whose loop uses `continue`, `break` or `return`
  builds natively again. It failed with `SPX-B103` although `check` accepted the
  program (#2973).

## Long texts printed in web packages (2026-12-23)

- One text over 65,536 bytes that a `text-toolkit-v1` web package prints
  [fails](docs/PRINTLN-V1.md#engines) with `semaprax.command-output.v1` code 1,
  as on the other engines, instead of the capacity outcome `value_bytes`. The
  capacity cause `output_bytes` is gone.

## Property test sampling (2026-12-23)

- `semaprax properties` and the witness, targeted, guided and mutation searches
  repeated each scalar sample after 8 draws. They now use splitmix64, so more
  cases mean more inputs, and `f64` samples cover -1 to 1. **Reports whose cases
  go beyond the fixed values change for the same seed**; the schemas do not
  (#2972).
- `string` and `usize` parameters are
  [generated](docs/PROPERTY-TESTS-V1.md#text-and-lists) instead of deferred, and
  so are functions that use a `usize` inside.

## Text and lists in property tests (2026-12-23)

- `semaprax properties` [generates `borrow str` and `Vec<i64>`
  inputs](docs/PROPERTY-TESTS-V1.md#text-and-lists), including empty, multi-byte
  and overflowing ones, and reports a short counterexample. A scalar function
  that uses text inside, such as a `main` returning `f(str"x")`, is no longer
  deferred (#2945).

## Host views as arguments (2026-12-23)

- `string_from_str(env_value_utf8(0usize))` and other calls that receive
  `arg_utf8`, `env_name_utf8` or `env_value_utf8` directly
  [compile](docs/STRING-PLUS-V1.md#views-from-the-host); the formatter prints
  the `let` (#2963).

## `Option` and `Result` in scalar Projects (2026-12-23)

- A scalar Project may use `Option` and `Result` of `i64` and `bool`, also as
  [parameters and results across modules](docs/WORKSPACE-SEMANTIC-GRAPH-V1.md#option-and-result-between-functions);
  before, `check` failed with `SPX-H006`. A web export may use them, and match on
  a scalar, [in its body](docs/WASM-SCALAR-EXPORTS-V1.md#match-option-and-result-inside-a-body)
  without a record in the program (#2982).

## Environment text and appended text (2026-12-22)

- `check --lint` warns when text from the environment reaches an output, also
  through functions of the file
  ([`SPX-LINT010`](docs/LINT-V1.md#environment-text-that-reaches-an-output),
  #2923, #2962).
- `@audit("reason")` before a call
  [accepts an intended output](docs/LINT-V1.md#accept-an-intended-output) (#2962).
- `check --lint` also reads
  [Projects and files with imports](docs/LINT-V1.md#projects-and-files-with-imports)
  and follows environment text across modules and through record fields (#2979).
- `check --lint` no longer reports `SPX-LINT002` for the names that `println`,
  tuples and other constructs generate (#2979).
- `lint_delta.py --no-new-accepted` refuses a change that
  [accepts another output](scripts/verification_audit/LINT_DELTA.md) (#2979).
- Generated C [appends in place](docs/NATIVE-STRING-CONTENTS-V1.md#appending-in-place)
  for `text += more` instead of copying the whole text each time (#2931).

## `match` beside a record in a scalar web export (2026-12-23)

- A public scalar web export that uses a record may now [match on a scalar or on
  the record](docs/WASM-SCALAR-EXPORTS-V1.md#records-and-classes-inside-a-body).

## Printing programs with record invariants (2026-12-23)

- `run` on the interpreter admits a program that prints and declares a record with
  `requires` clauses; it no longer fails with `SPX-F102`.

## Printing from the default web package (2026-12-23)

- `build --target web` builds a file that permits only output. The page shows
  what it printed, and [`output()`](docs/PRINTLN-V1.md#engines) returns the bytes
  of the last call. Vectors, maps and static text work, and no profile is
  needed.

## A text joined with a reading of itself (2026-12-23)

- `s += s.to_string();` and `s = s + string_slice(s, 0, 1);` work: the operands
  that read `s` [are bound first](docs/STRING-PLUS-V1.md#ownership). `s += s`
  stays `SPX-O101`. A variable named `loop` can be indexed where a statement or
  the value of a block starts (#2975).

- A native program that prints a text over 128 KiB
  [ends](docs/PRINTLN-V1.md#engines) with `semaprax.command-output.v1` code 1
  instead of aborting with exit status 134, and `byte_len` and reads of such a
  text work. A `text-toolkit-v1` web package that prints may hold 16 MiB of text
  and build 64 MiB, before 1 MiB and 16 MiB (#2977).

## Argument counts after an early loop exit (2026-12-23)

- `args_len()` in a function whose loop uses `continue`, `break` or `return`
  builds natively again. It failed with `SPX-B103` although `check` accepted the
  program (#2973).

## Long texts printed in web packages (2026-12-23)

- One text over 65,536 bytes that a `text-toolkit-v1` web package prints
  [fails](docs/PRINTLN-V1.md#engines) with `semaprax.command-output.v1` code 1,
  as on the other engines, instead of the capacity outcome `value_bytes`. The
  capacity cause `output_bytes` is gone.

## Property test sampling (2026-12-23)

- `semaprax properties` and the witness, targeted, guided and mutation searches
  repeated each scalar sample after 8 draws. They now use splitmix64, so more
  cases mean more inputs, and `f64` samples cover -1 to 1. **Reports whose cases
  go beyond the fixed values change for the same seed**; the schemas do not
  (#2972).
- `string` and `usize` parameters are
  [generated](docs/PROPERTY-TESTS-V1.md#text-and-lists) instead of deferred, and
  so are functions that use a `usize` inside.

## Text and lists in property tests (2026-12-23)

- `semaprax properties` [generates `borrow str` and `Vec<i64>`
  inputs](docs/PROPERTY-TESTS-V1.md#text-and-lists), including empty, multi-byte
  and overflowing ones, and reports a short counterexample. A scalar function
  that uses text inside, such as a `main` returning `f(str"x")`, is no longer
  deferred (#2945).

## Host views as arguments (2026-12-23)

- `string_from_str(env_value_utf8(0usize))` and other calls that receive
  `arg_utf8`, `env_name_utf8` or `env_value_utf8` directly
  [compile](docs/STRING-PLUS-V1.md#views-from-the-host); the formatter prints
  the `let` (#2963).

## Map updates as statements (2026-12-23)

- `map_set(m, k, v);`, `map_insert(m, k, v);` and `map_remove(m, k);` assign a
  `let mut` map, as `v.push(x);` does for a vector (#2938).

## Class methods call imported functions (2026-12-23)

- In a Project, a class method may call a function of another module, also in
  `requires` and `ensures`; `check` no longer fails with `SPX-G173`
  ([Workspace Semantic Graph v1](docs/WORKSPACE-SEMANTIC-GRAPH-V1.md#calls-in-class-methods),
  #2969).

## Record invariants in Projects (2026-12-23)

- A Project may declare a record with `requires` clauses; `check` no longer fails
  with `SPX-G173`, and every engine enforces the clauses
  ([Record Invariants v1](docs/RECORD-INVARIANTS-V1.md#in-a-project), #2959).

## Which spellings stay accepted (2026-12-23)

- [Source spellings](docs/SOURCE-SPELLINGS-V1.md) lists each shorthand, the form
  `fmt` prints and the promise for both, checked against the compiler (#2967).

## The verdict report says what is not proved (2026-12-23)

- The `--contract-verdict` text report writes `sampled, not proved` on every
  clause that rests on run-time evidence.

## One contract verdict for a Project (2026-12-23)

- `check <project> --contract-verdict` combines the check, contract clauses,
  property samples, tests and `lock --verify`, and never calls a clause proved
  (#2947).

## Warn about contract clauses that constrain nothing (2026-12-23)

- `check --lint` reports `SPX-LINT012` for a `requires` or `ensures` clause that
  holds for every value, such as `result > 0 || true` (#2944).

## Returned operands inside loops (2026-12-23)

- `return -1;`, `return -x;` and `return (a, b);` work again inside loops. They
  were read as a subtraction or a call and failed with `SPX-T202` or `SPX-T203`.
- The final `if … else` or `match` of a function may [return from one
  arm](docs/ACYCLIC-GUARD-RETURNS-V1.md#mixed-arms-in-the-final-value) and give
  its value in another: `match n { 1 => { return 1; }, _ => 2, }`.

## Web packages with scalar vectors (2026-12-23)

- `build --target web` builds programs with `Vec<i64>` and other scalar,
  Copy-record and nested vectors, sort keys, field uniqueness and field updates;
  it no longer refuses text beside a vector. `SPX-W131` [names the shape and a
  rewrite](docs/WASM-SCALAR-EXPORTS-V1.md#wasm-and-binding-abi) (#2965).

## Printing in web packages (2026-12-23)

- Programs that print run in the [`text-toolkit-v1` web
  package](docs/PRINTLN-V1.md#engines). A successful call returns `stdout` and
  `stderr` as bytes, with the order and budget of the other engines. Other web
  packages refuse the program and name this profile (#2958).

## Updates and reads on one path (2026-12-23)

- `if hot { v.push(x); }` needs no `else` [outside a
  loop](docs/VEC-LOOP-RENEWAL-V1.md#updates-on-one-path-outside-loops), whatever
  owner was named after the vector. Text functions, `==` and `!=` may read a
  `string` while [a view of it](docs/SHARED-LOAN-PLAN-V1.md) is in use. A move
  or change on either path stays refused (#2951).

## Text contracts on Core Wasm (2026-12-22)

- `requires` and `ensures` that read a `string` release their copies on
  [Core Wasm](docs/WASM-INTERNAL-STRINGS-V1.md) when they hold. The call no
  longer fails with a poisoned String runtime (#2950).

## Text operators over views (2026-12-22)

- `+`, `+=`, `==` and `string_*` functions such as `string_slice`, `string_len`
  and `string_trim` now [take a
  `str`](docs/STRING-PLUS-V1.md#views-in-the-text-functions). The formatter
  prints the copy, if one is needed (#2956).
- `check --lint` warns when a loop copies one whole text in every pass
  ([`SPX-LINT011`](docs/LINT-V1.md#a-text-copied-in-every-pass), #2964).
- A text result used without a name, such as `string_len(string_trim(t))`, may
  now stand before `continue`, `break` or `return` in a loop. It failed with
  `SPX-H006` (#2964).

## Bit operators (2026-12-22)

- Admitted [`&`, `|`, `^`, `<<`, `>>`, `~`](docs/NUMERIC-FUNCTIONS-V1.md#bit-operators)
  and their compound assignments on declared `i64` operands, in Rust's
  precedence order. They mean the checked functions, which `fmt` prints (#2936).
- `!`, `-` and `~` before a negated literal minimum are no longer dropped:
  `- -9223372036854775808` now fails with the negation overflow status.

## Run only affected tests (2026-12-23)

- `semaprax test --affected-by <stable-id>` runs the named cases that can reach
  a declaration and says how many it left out (#2948).

## Web packages hold as many maps and sets as the program needs (2026-12-23)

- Web packages no longer stop at 16 live maps and sets. The build
  [derives the limit](docs/WASM-SCALAR-EXPORTS-V1.md#live-owned-values);
  1,048,576 entries together stay the bound. Packages with a `Vec<string>` now
  hold at most 64 MiB of text (#2960).

## Web packages hold as many strings as the program needs (2026-12-23)

- Web packages no longer stop at 16 live strings. The build
  [derives the limit](docs/WASM-SCALAR-EXPORTS-V1.md#live-owned-values) from
  the program, up to 65,536 values and 64 MiB (#2952).

## Contract lock for Projects (2026-12-22)

- `semaprax lock --contracts --write` records every contract in
  `semaprax.contracts.lock`; `--verify` fails when one differs, and `check` warns
  ([Contract Lock v1](docs/CONTRACT-LOCK-V1.md), #2935).

## Short MCP tool list (2026-12-22)

- `semaprax mcp` lists [nine tools](docs/PERSISTENT-SEMANTIC-SERVICE-MCP-V1.md)
  in about 3 KB instead of 28 in 11 KB; `--all-tools` lists all (#2942).

## MCP server starts without a valid project (2026-12-22)

- `semaprax mcp` starts when the project is missing or does not check. Workspace
  tools [return the diagnostics](docs/PERSISTENT-SEMANTIC-SERVICE-MCP-V1.md)
  until it does (#2941).

## Four gaps between the language rules and the compiler (2026-12-22)

- `let x: Option<u8> = byte_get(…);` and `str_byte_at` compile; `x as T` accepts
  compiler function results, traversal indices and scalar loop items.
- Guarded or-patterns over payload-free cases are documented and checked on
  every engine; the conversion spec matches Core Wasm (#2949).

## Located run-time faults (2026-12-22)

- `run` and Project `test` name [the expression, function, operands and
  position](docs/INTERPRETER-V1.md#locate-a-run-time-fault) of an overflow, a
  division by zero, an index, slice or conversion fault. `run --native` finds
  them by replaying programs without effects in the interpreter (#2943).

## One-command install first (2026-12-22)

- The README leads with the installers; the install pages pin v0.12.0, and a
  test compares every pin with the newest release in `packaging/channels.json`
  (#2927).

## Every diagnostic code has an answer (2026-12-22)

- `explain` and [`help diagnostic`](docs/INSTALLED-DIAGNOSTICS-V1.md) print a
  curated fix or the code's message templates and compiler area; `SPX-E101`,
  `SPX-E102` and `SPX-J121` are curated (#2924).

## Agent entry files (2026-12-22)

- Added generated `llms.txt` and a language `SKILL.md`, also printed by
  [`skills get language --text`](docs/INSTALLED-AGENT-GUIDANCE-V1.md) (#2922).

## Method calls on text and vectors (2026-12-22)

- Admitted [`text.contains(x)`, `is_empty`, `starts_with`, `as_str` and
  `to_string`, `v.len()`, `v.is_empty()` and `v.push(x);`](docs/METHOD-CALLS-V1.md)
  where the source spells the type. `len`, `find` and `trim` of a text and `get`
  stay refused, because languages differ; the help names each choice (#2937).

## Direct map syntax (2026-12-22)

- Maps now accept [`m[key]`, `m[key] = value;` and `for (key, value) in
  m`](docs/MAP-SYNTAX-V1.md) where the source spells the map's type, and
  `map_*` calls take their type arguments from it. A missing key fails like an
  index outside the map. `map_insert` and `map_contains` name `map_set` and
  `map_has` (#2938).

## Record and replay of a command (2026-12-22)

- `run --caps --policy` can now [record a run and replay
  it](docs/HOSTED-COMMAND-BUDGETS-V1.md#record-and-replay-a-run) without the
  host. A replay stops at the first call that differs. Recordings contain the
  data the program read (#2900).

## File reads under a command policy (2026-12-22)

- `run --caps fs.read --policy` can now [read files below named
  directories](docs/HOSTED-COMMAND-BUDGETS-V1.md#limit-file-reads-to-named-directories),
  within a read and a byte budget. Paths outside them, `..` and symbolic links
  are refused alike. Interpreter only (#2905).

## Language help topics within their limit (2026-12-22)

- `help language control-flow`, `records` and `strings` are within 5,000 bytes
  again; loop body rules moved to `help language detail:loops` (#2933).
- The quick reference now matches the compiler on library search, the exit-guard
  `(` diagnostic, conversions on Core Wasm, `SPX-T225`, resource declarations,
  `run --native` with stdout only, and Web app text functions.

## Nested loops over vectors (2026-12-22)

- [`for` over a vector](docs/OWNED-BOUNDED-VEC-FOR-TRAVERSAL-V1.md#nested-loops)
  now works inside other vector loops, `while` and range loops, for Copy scalars
  and for records (#2911).

## Vectors of owned records (2026-12-22)

- `for item in items` now visits a [`Vec` of records with `string` or `Bytes`
  fields](docs/SCOPED-RECORD-VEC-TRAVERSAL-V2.md#source-and-ownership), also a
  `let mut` one. Fields no longer need an `@id`; the record does, and the
  refusal says so (#2901).

## The MCP server teaches, checks, runs and tests (2026-12-22)

- `semaprax mcp [root]` starts the MCP server of a project, and the server has
  six new [language tools](docs/PERSISTENT-SEMANTIC-SERVICE-MCP-V1.md#language-tools):
  `language_help`, `library_help`, `check_source`, `run_source`,
  `check_project` and `test_project` (#2921).

## Constants call no function (2026-12-22)

- `const A: i64 = five();` is refused with `SPX-P106` and help, as
  [Declaration Sugar](docs/DECLARATION-SUGAR-V1.md#constants) states. A constant and a
  function that used each other passed `check` and never ended (#2932).

## Related locations in type errors (2026-12-22)

- `SPX-U102`, `SPX-T205` and `SPX-T232` name the declaration that set the expected
  type, in the text output, as the optional member `related` of `check --json` and in
  the [language server](docs/DIAGNOSTIC-WRITER-V1.md#related-locations) (#2925).

## Programs that print (2026-12-22)

- A file that permits only `process.stdout.write` runs with `run --native` and
  `build --target native`, and may use records and helpers with text parameters
  ([Println](docs/PRINTLN-V1.md#engines), #2929).
- `println`, `stdout_write` and `stderr_write` may
  [repeat](docs/PRINTLN-V1.md#repeated-writes) on one path and in loop bodies,
  with 65,536 bytes per run (#2930).
- A loop body may call functions that print. One text over 65,536 bytes fails
  with `semaprax.command-output.v1` on both engines (#2957).

## Contract changes in assurance-diff (2026-12-22)

- `semaprax assurance-diff` lists every added, removed and changed `requires` and
  `ensures` clause with its text, and every profile except `report-only` fails
  on a lost or changed guarantee. The report is now
  [`semaprax.assurance-policy-delta.v2`](docs/ASSURANCE-POLICY-V1.md#source-bound-contract-delta-evaluate_source_delta)
  (#2919).
- Added `assurance-diff --strict`, which exits 1 when `ci_status` is `fail`; the
  default exit code stays 0 (#2928).
- The [assurance manifest](docs/ASSURANCE-MANIFEST-V1.md#obligation-derivation)
  and `assurance-policy` now cover the `requires` and `ensures` clauses of class
  methods (#2928).

## Guidance matches the short spellings (2026-12-22)

- `semaprax add` refuses a dependency `check` could not resolve (unknown name or
  unsatisfiable `std.*` range) and leaves the manifest untouched; `--external`
  declares an ordinary package (#2920).
- `semaprax doctor` without `--profile` reports readiness per capability and
  exits 0 on a working core; missing tools are notes (#2926).
- New projects get [scaffold capsule v9](docs/PROJECT-SCAFFOLD-V9.md), whose
  guide no longer denies range `for` or casts; v8 stays replayable. Corrected
  the language tour and handbook, and shortened the agent quick reference
  (#2870).
- The generated calculator test calls the project's `add`, and new projects
  carry a `.gitignore` for build output (#2918).

## Text vectors in loops (2026-12-22)

- `str_len_bytes(vec_str_at(items, i))` and `string_from_str(vec_str_at(items, i))`
  work directly in loop bodies (#2906).
- A `Vec<string>` made in an iteration may move into an
  [`own Vec<string>` parameter](docs/OWNED-STRING-LOOPS-V2.md#user-calls-in-loop-bodies)
  (#2907).
- Admitted [`for name in names`](docs/RANGE-FOR-V1.md#for-over-a-string-vector)
  over a `Vec<string>`; each element is a `str` view (#2902).

## Fields of temporaries without an identity (2026-12-22)

- The interpreter reads `f(p).x` when the record or class has no `@id`, as the
  native build does (#2909).

## Missing Project imports (2026-12-22)

- `check` reports an import that its provider no longer declares at the `use`
  line, with a close declared identity if there is one, instead of an unlocated
  private layout refusal (#2908).

## Help for refused spellings (2026-12-22)

- Refusals for a range bound of another type, a range inside `|`, a local or
  assigned constant, a constant that names a variant case, malformed digits, a
  text `match` over `borrow str` and a short closure outside a top-level call
  now name a form that compiles. `for i in -3i32..n` counts in `i32` (#2915).

## Native loop cost (2026-12-22)

- Generated C no longer rechecks the UTF-8 of a [`borrow str`
  parameter](docs/OWNED-STRING-BORROWED-VIEW-V1.md#native-owned-extent-and-foreign-ingress-repair)
  on every read and writes decimal digits without `snprintf`. [Seven programs
  measured against hand-written
  C](benchmarks/native-loops-v1/README.md) record the effect (#2916).

## Printing a string from native command programs (2026-12-22)

- `run --native` and native builds now compile
  `stdout_write(str_as_bytes(string_as_str(text)))` in command-line programs.
  The generated C lacked the owned text view helper (#2910).

## Reserved type names (2026-12-22)

- Declaring a type named like a built-in one, such as `variant List`, still
  reports `SPX-S113`; the help now proposes a free name such as `MyList`
  (#2904).

## Printing text (2026-12-22)

- Added [`println(text)`](docs/PRINTLN-V1.md) for a `string` or `str`. It
  normalizes to `stdout_write`, so the effect and permit stay required, and
  the help shows the exact `permit` and `uses` lines, also when a set already
  exists (#2903).

## Complete `if let` and constant range limits (2026-12-22)

- [`if let`](docs/PATTERN-SUGAR-V1.md) now admits `break`, `continue` and
  `return`, mixes with `else if`, gives its value as the last item of a branch,
  and discards a branch value of any type. A [constant](docs/DECLARATION-SUGAR-V1.md#constants)
  may limit a range: `for i in 0..LIMIT` (#2914).

## Shorthand never changes a value (2026-12-22)

- [Functions without a result type](docs/DECLARATION-SUGAR-V1.md#functions-without-a-result)
  now refuse a final `if`, `match` or `if let` that has a value, and
  `return value;`. An operator after a final value `if let` applies to it. A
  final `return;` and a contract with a record literal are accepted (#2912).

## Located internal refusals (2026-12-22)

- `SPX-H006` refusals that checked source can reach now [name the file and
  position](docs/HUMAN-DIAGNOSTICS-V1.md#internal-refusals-of-checked-source),
  and the common ones show a form that compiles (#2917).

## Postfix `?` in an early return (2026-12-22)

- `return Ok(half(n)? + 1);` now compiles in [every block that may
  return](docs/LEXICAL-STRUCTURED-EXITS-V1.md#propagation-in-a-returned-value),
  also after a loop with its own exits (#2888).

## Long flat source (2026-12-22)

- A flat [text `match`](docs/CALL-SUGAR-V1.md#text-matches) now takes up to
  256 texts. Long `+`, `else if`, `else if let` and postfix chains end in
  `SPX-P207` instead of a stack overflow. Short closures and `+` no longer
  parse in quadratic time (#2913).

## Project overview (2026-12-22)

- Added [`semaprax doc <project> --max-bytes N`](docs/DOC-PROJECTION-V1.md#budgeted-overview),
  one overview of modules, signatures, effects and contracts. A small budget
  drops detail in a fixed order and names what is missing (#2898).

## Installed language server (2026-12-22)

- Added [`semaprax lsp`](docs/LANGUAGE-SERVER-V1.md): diagnostics, formatting,
  hover, definition and document symbols from the installed binary (#2897).

## Test coverage (2026-12-22)

- Added [`semaprax test --coverage`](docs/PROJECT-TEST-CASES-V1.md#coverage),
  which lists functions and branches the tests did not run, by file and line,
  within `--max-bytes` (#2896).

## Step counts per function (2026-12-22)

- Added [`semaprax run <file|project> --step-profile N`](docs/INTERPRETER-V1.md#step-profile),
  the `N` functions with the most interpreter steps, on stderr (#2899).

## Failure detail (2026-12-22)

- `semaprax run <file>` now [names the failed contract clause, its function,
  arguments and position](docs/INTERPRETER-V1.md#locate-a-failed-contract) on
  standard error (#2892).
- Failed Project tests show the deciding condition and both compared values.
  Test functions accept [`assert(condition);` and
  `assert_eq(a, b);`](docs/PROJECT-TEST-CASES-V1.md#assertions) (#2893).

## Exact edits on diagnostics (2026-12-22)

- `check <file> --json` attaches a [checked `fix`](docs/DIAGNOSTIC-EDITS-V1.md)
  to diagnostics with one certain edit, and `fix <file> --apply` applies them.
  Edits that extend `permit` or assign an identity need `--accept` (#2894).

## Text in Option and Result (2026-12-22)

- Admitted [`Option<string>` and `Result` types carrying
  `string`](docs/OWNED-PRELUDE-STRINGS-V1.md), so functions can return error
  messages. Matching can move the text out, and `?` propagates it, on the
  interpreter, native C11 and Core Wasm (#2863).

## Copy records and generic calls in loops (2026-12-22)

- Loop bodies now admit [generic calls over Copy scalars, `with` updates, and
  construction of generic, wide and unidentified Copy
  records](docs/WHILE-LOOPS-V1.md#copy-records-and-generic-calls) (#2880,
  #2877).

## Loops over a mutable vector (2026-12-22)

- `for item in values` now accepts a [`let mut`
  vector](docs/OWNED-BOUNDED-VEC-FOR-TRAVERSAL-V1.md#mutable-sources) that the
  loop body neither assigns nor moves (#2879).

## Functions without an identity in the interpreter (2026-12-22)

- `semaprax run` and `interpret` now [call functions written without
  `@id`](docs/INTERPRETER-V1.md#functions-without-id), as `--native` does.
  Selecting, recording or exporting a function still needs its explicit
  identity (#2878).

## Text helpers in loops (2026-12-22)

## Text helpers in loops and mixed text arguments (2026-12-22)

- Loop bodies may call helpers that return
  [`Vec<string>`](docs/OWNED-STRING-LOOPS-V2.md#user-calls-in-loop-bodies);
  each iteration releases its vector (#2873).
- One borrowed call may take
  [an owned string view and a text literal](docs/STATIC-BORROWED-UTF8-LITERALS-V1.md)
  together (#2871).

## Nested vectors (2026-12-22)

- Admitted [`Vec<Vec<T>>`](docs/NESTED-VEC-V1.md) for Copy scalars on every
  engine, with `vec_cell` and `vec_row_len` reads. `for item in items` over a
  record vector now names `for borrow item in items` (#2886).

## Text functions on Core Wasm (2026-12-22)

- `std.text.ops` now targets Core Wasm, and `build <file> --target web` admits
  programs with `Vec<string>` or flat owned-leaf rows. Scalar-only `Vec`
  packages keep [`SPX-W131`](docs/WASM-SCALAR-EXPORTS-V1.md) (#2875).
- Fixed a Core Wasm trap in recursive functions: an inner call to the same
  `byte_range` site no longer invalidates the outer call's range.

## Diagnostics that point the right way (2026-12-22)

- `SPX-T267` names the byte operations the program really uses and explains
  that [dropping a buffer does not refund the budget](docs/OWNED-BOUNDED-BYTE-BUFFER-V1.md).
  The limits are unchanged (#2872).
- A `run` that exhausts its interpreter steps names the
  [`--max-steps` value it needs](docs/INTERPRETER-V1.md) (#2876).
- `vec_get<string>` and `for` over a string vector now name `vec_str_at`,
  `map_insert` names `map_set` without a second loop error, and the interpreter
  names a called function that lacks `@id`. Codes and admission are unchanged
  (#2874, #2856, #2869).

## Loops over the characters of a text (2026-12-22)

- Admitted [`for ch in text`](docs/TEXT-FOR-V1.md) over the Unicode scalars of a
  `string` or `borrow str`, and added the checked `str_char_at(view, offset)`
  on the interpreter, C11 and Core Wasm (#2884).

## Range loops and compound assignment (2026-12-22)

- Admitted [`for i in a..b`, `a..=b`, `x += e` and loop bodies without a final
  value](docs/RANGE-FOR-V1.md). They normalize to existing statements, so the
  graph, verifiers and backends are unchanged. Corrected handbook statements
  about `else if` and expression statements.

## Deep self tail calls (2026-12-22)

- [Direct self tail calls](docs/SELF-TAIL-CALLS-V1.md) in scalar functions
  without effects or `ensures` no longer stop at 256 frames on the interpreter,
  native C11 or Core Wasm. The limit failure now names tail position and `while`
  (#2895).

## Casts (2026-12-22)

- Admitted [`value as T`](docs/CASTS-V1.md) as the checked conversion functions.

## Text matches, short closures and bare self (2026-12-22)

- Admitted [`match` over text, `|x| value` arguments, bare `self` and
  `pub`](docs/CALL-SUGAR-V1.md) as existing forms.

## Constants and functions without a result (2026-12-22)

- Admitted [`const NAME: T = value;` and functions without a result
  type](docs/DECLARATION-SUGAR-V1.md) as ordinary functions.

## List syntax (2026-12-22)

- Admitted [`v[i]`, `v[i] = x` and `[a, b]`](docs/LIST-SYNTAX-V1.md) as
  `vec_get`, `vec_set` and `vec_of` where the source declares the element type.
  Bounds failures are those of the functions. Byte arrays keep their meaning.

## Tuples (2026-12-22)

- Admitted [`(a, b)` types, values, `t.0` and `let (a, b) = …`](docs/TUPLES-V1.md)
  for two to four scalars or strings. Canonical text shows an ordinary record
  named after the element types. `return (…);` is now a return (#2887).

## String plus (2026-12-22)

- Admitted [`a + b` and `text += more`](docs/STRING-PLUS-V1.md) for strings as
  `string_concat`. Contracts and mixed operands keep `SPX-T250`.

## Familiar loops, patterns and integers (2026-12-22)

- Admitted [`loop`, `if let`, integer range patterns and hexadecimal, octal,
  binary or grouped integers](docs/PATTERN-SUGAR-V1.md). Canonical text keeps
  the explicit form.

## Option and Result shorthand (2026-12-22)

- Admitted [`Some(x)`, `None`, `Ok(v)`, `Err(e)`](docs/PRELUDE-SHORTHAND-V1.md)
  and constructors without type arguments where the source declares the type.
  Canonical text keeps the explicit form.

## Everyday text functions (2026-12-22)

- Added the Partial `std.crypto` package: SHA-256, HMAC-SHA-256, hex encoding
  and digest comparison, written in SEMAPRAX. It is not audited and no constant
  timing is claimed (#2890).
- Added the Partial `std.text.ops` package: suffix test, counting,
  replacement, ASCII case mapping, repetition, padding, trimming, field
  access, `split` and `join`, written in SEMAPRAX.

## Numeric functions (2026-12-22)

- Added `i64_min`, `i64_max` and `i64_abs` on the same backends. `i64_abs` of
  the minimum value fails with the checked negation overflow. The nullary
  `std.num` constants `i64_min()` and `i64_max()` keep their names.
- Added bitwise `i64` functions, checked shifts and exact `f64` square root,
  rounding and magnitude on the interpreter, native C11 and Core Wasm. See
  [Numeric Functions v1](docs/NUMERIC-FUNCTIONS-V1.md).

## Copy record and variant reassignment (2026-12-22)

- `let mut` locals holding a flat Copy record, or a variant with only Copy
  scalar payloads, can now be [replaced whole](docs/EXPLICIT-MUTATION-V1.md#copy-aggregate-reassignment)
  in straight-line code and loop bodies. `SPX-U105` names the admitted
  shapes (#2853).

## Flat records from scalar matches (2026-12-22)

- A `match` on an `i64`, `i32`, `u8`, `usize`, `char` or `bool` value may now
  return a flat Copy record, as a Copy variant match already could. The
  interpreter, native C11 and Core Wasm agree on the result. Nested and owning
  results still report `SPX-T258` (#2855). See [the rule](docs/REFUTABLE-MATCH-V1.md#semantics).

## Copy propagation in the interpreter (2026-12-22)

- `semaprax run`, `interpret` and `test` now execute postfix `?` on Copy
  `Result` and `Option` values with `i64` or `bool` payloads. Evaluation
  order, early return and postcondition checks match native C11 and Core
  Wasm (#2854). See [the admitted profile](docs/INTERPRETER-V1.md#copy-result-and-option-propagation).

## Paired file generation (2026-12-21)

- Added [direct packet and file measurements](benchmarks/cross-language-v1/ailang/model-bank/suite/paired/transport/compact/direct/README.md)
  across two models and four validation tasks, including a contemporaneous
  AILANG file control and offline replay (#2829, #2850).

## Recursive file verification (2026-12-21)

- Added [finite recursive execution proofs](proofs/kernel-stack/total/Recursive.lean)
  and opt-in `--finite` file verification. Covered mutual recursion, lazy
  skipping, first failure and depth refusal (#2847–#2849).

## Scalar Wasm resource bounds (2026-12-21)

- Proved that [source admission and numeric bounds](proofs/kernel-stack/total/README.md)
  suffice to produce a complete file. Replayed the bounds and byte
  comparisons on all 18 modules, with ranked execution on 17 (#2839–#2846).

## Complete scalar Wasm serialization (2026-12-21)

- Proved round trips for scalar Wasm immediates, nested instructions,
  function bodies, headers and complete modules. Successful compilation
  and a checked call rank now imply eventual matching behavior without
  a separate decoder premise (#2830–#2836).
- Added [complete file comparison and fresh-input verification](proofs/kernel-stack/codec/README.md)
  for ranked scalar inputs (#2837–#2838).

## Checked scalar lowering and file transfers (2026-12-21)

- Added [executable lowering](proofs/kernel-stack/core/Total.lean)
  and a proof of finite evaluation and matching export behavior for
  admitted scalar tables with a checked depth budget. Version 4 also
  compares the generated image with each decoded module (#2822–#2826).
- Added [self-contained file packets](benchmarks/cross-language-v1/ailang/model-bank/suite/paired/transport/compact/README.md)
  with exact recovery and an offline comparison against both saved
  model submissions (#2827–#2828).

## Kernel-0 simulation on decoded Wasm (2026-12-21)

- Proved [structural simulation](proofs/kernel-stack/core/SIMULATION.md)
  across the twelve Kernel-0 expression forms for related scalar tables
  and finite evaluations. Version 3 certificates check all functions
  and both arms of conditionals, including unexecuted code (#2814–#2818).
- Added a [call graph proof](proofs/kernel-stack/core/Ranked.lean) that
  excludes a depth exception from programs with a checked entry rank
  below 256 (#2819–#2821).

## Decoded scalar Wasm execution (2026-12-21)

- Added independent Lean decoding and execution of complete scalar
  modules. The [joint validator](proofs/kernel-stack/core/README.md)
  checks the exact outcome, ordered imports and depth against the
  generated web runtime. Proved reset independence and frame guard
  behavior across all 32-bit incoming depths (#2809–#2813).

## Kernel-0 stack lowering (2026-12-21)

- Proved [symbolic stack lowering](docs/COMPARISON-SEVENTEENTH-FOLLOW-UP.md)
  and result uniqueness for finite Kernel-0 evaluations. This includes
  local bindings, ordered call arguments, lazy boolean operators and
  checked failure propagation (#2803, #2804, #2806, #2807).
- Added a whole-module validation profile that checks canonical source,
  complete Core Wasm bytes, symbolic execution and observed Node
  results against the same function table (#2805, #2808).

## Core Wasm string literal layout (2026-12-21)

- Sized initial memory for the complete interned literal table on the raw
  String path. A literal of 64,513 bytes used to exceed the initial page
  and prevent instantiation (#2800).
- Fixed scalar String pointers at signed LEB128 boundaries. A second
  literal at byte 8,192 could reach the host as −8,192 (#2801).
- Added [page and slice proofs](proofs/wasm-literals/README.md) and
  real-engine checks of the data segment and host arguments (#2802).

## Checked arithmetic translation (2026-12-21)

- Corrected signed division and remainder in the Kernel-0 Lean model
  for negative dividends. Both operations preserve the minimum integer
  overflow and zero-divisor faults. The compiler already used truncation.
- Added a [Core Wasm arithmetic proof and runtime replay](docs/COMPARISON-SIXTEENTH-FOLLOW-UP.md)
  covering Kernel-0 reductions, first failure and subsequent export calls
  for a restricted two-input grammar (#2796–#2799).

## Sparse edits and review correctness (2026-12-21)

- Added [anchored edit packets](docs/COMPARISON-FIFTEENTH-FOLLOW-UP.md) and enabled multi-edit replay in persistent and batched proof sessions.
- Cleared stale push diagnostics after a buffer loses synchronization. Recursive repair checks now distinguish nested invocations with different arguments.
- Derived the Wasm selector guard checks from translation admission and proved both trap removals yield no modeled trace.

## Checking repairs, agent submissions and Wasm failures (2026-12-21)

- [Revisited four comparison gaps](docs/COMPARISON-FOURTEENTH-FOLLOW-UP.md). Contract comparisons challenge verified repairs and the editor accepts quoted UTF-8 charsets.
- Added checked four-task submissions and recorded paired Claude trials with exact decoded files and repeated expression rounds.
- Proved terminal host outcomes for the Wasm selector profile and checked both trap removals on five fresh modules.

## Checking recursive variants by induction (2026-12-21)

- Added [payload descent and mutual recursion](docs/AILANG-THIRTY-SIXTH-REVIEW.md) to the graph contract checker.
- Separated abstract return examples from concrete faults replayed in the interpreter.

## Binding selector source and guard failures to emitted Wasm (2026-12-21)

- Added [Lean translation validation](docs/COMPARISON-THIRTEENTH-FOLLOW-UP.md) for whole selector modules and a canonical source subset.
- Checked private caller and helper failure status, callback depth and wraparound across the i32 domain in the model.
- Connected the linked Darwin arm64 and Core Wasm return proofs to the same graph and source in five [joint theorems](proofs/darwin-select/JOINT.md).

## Inspecting runtime policies and replaying paired answers (2026-12-21)

- Added read-only command policy preview for three backends.
- Separated match input and result ownership in compiler graphs.
- Checked bounded recursive Copy variants and exhaustive Boolean inputs to a selected owned String variant function.
- Recorded [paired results](docs/AILANG-THIRTY-FIFTH-REVIEW.md) with raw files, expression answers, one retry and interpreter checks.

## Enforcing per-call budgets in emitted artifacts (2026-12-21)

- Added [standalone native and Wasm call frames](docs/HOSTED-COMMAND-BUDGETS-V1.md#compiled-per-call-frames), with separate CLI comparison against the hosted interpreter.
- Extended [graph contract verification](scripts/graph_review/VERIFY-CONTRACTS.md#variant-parameters-and-results) across Copy variant parameters and returns.
- Published [four more SPX validation tasks](benchmarks/cross-language-v1/ailang/model-bank/suite/README.md) with raw, final-newline and formatter scores.

## Running commands under policy and checking model answers (2026-12-21)

- Added [CLI grants and budgets](docs/HOSTED-COMMAND-BUDGETS-V1.md#run-a-command-under-policy) for the interpreter, native code and Core Wasm.
- Extended [graph contract checks](scripts/graph_review/VERIFY-CONTRACTS.md) to local variants and guarded matches with one command for calls and recursion.
- Published [two model answers](benchmarks/cross-language-v1/ailang/model-bank/README.md) with separate raw and formatting-only scores on one SPX validation task.

## Reviewing contract repairs across backends (2026-12-21)

- Added [paired backend checks](scripts/verification_audit/BACKEND-DELTA.md) for masked failures, changed contract permissions and observed repairs.
- Extended the [Wasm module proof](proofs/wasm-select/MODULE.md#private-entry) to the private entry and its first call.
- Added [partial callee completion](docs/EDITOR-PROJECT-LSP.md#completing-a-partial-callee) and [UTF-16 editor offsets](examples/unicode-cursor-project/README.md#convert-editor-offsets).

## Three-backend interactions and complete Wasm files (2026-12-21)

- Added [higher-order contract sampling](scripts/verification_audit/MATRIX.md#exercise-higher-order-interactions) across the interpreter, native executable and Core Wasm.
- Checked [whole selector modules in Lean](proofs/wasm-select/MODULE.md), including the binding from the export to its reachable bodies.
- Added [missing argument completion](docs/EDITOR-PROJECT-LSP.md#missing-scalar-arguments) and [UTF-8 scalar encoding](examples/unicode-cursor-project/README.md).

## Contract interactions and checked callee completion (2026-12-21)

- Added [three- and four-way contract audits](scripts/verification_audit/PAIRS.md#detect-a-three-way-failure) and kept higher-order witnesses in before-and-after review.
- Proved [round-trip execution](proofs/wasm-select/ROUNDTRIP.md) for all admitted selector trees under the modeled Wasm wrapper.
- Added [checked callee completion](docs/EDITOR-PROJECT-LSP.md#checked-callee-completion) and [byte field splitting](examples/byte-search-project/README.md).

## Wasm selector proofs, project hints and session replay (2026-12-21)

- Added [Lean execution of decoded Wasm selector expressions](proofs/wasm-select/STACK.md) and checks against changed programs.
- Added [project signature help and inlay hints](docs/EDITOR-PROJECT-LSP.md#signature-help-and-argument-hints) for checked scalar calls.
- Added union and symmetric difference to the [multiset example](examples/sorted-multiset/README.md).
- Added [whole-session replay](scripts/json_schema/SLOT-REPLAY.md#replay-a-complete-session) and compared [compiled schema verdicts](docs/COMPARISON-NINTH-FOLLOW-UP.md) with AILANG v1.3.0.

## Filesystem access, editor coordinates and compact replay (2026-12-21)

- Added [read-only provider borrows](docs/FILESYSTEM-IO-V1.md#read-only-provider-borrows) with optional logical path restrictions.
- Added UTF-32 position negotiation to the editor and [offline replay of prepared schema slots](scripts/json_schema/SLOT-REPLAY.md).
- Added the [Base64url Project](examples/base64url-project/README.md) and [paired results with AILANG v1.3.0](docs/AILANG-THIRTY-SECOND-REVIEW.md).

## Wasm execution, hierarchy progress and collection examples (2026-12-21)

- Added [Lean decoding and execution of five Wasm wrappers](proofs/wasm-select/REACHABLE.md) with checks for depth restoration and altered instructions.
- Added [partial project call hierarchies](docs/EDITOR-PROJECT-LSP.md) with complete caller and callee groups.
- Added [binary subsequence search](examples/byte-search-project/README.md) and [sorted multiset intersection and difference](examples/sorted-multiset/README.md). See the [focused comparison](docs/COMPARISON-EIGHTH-FOLLOW-UP.md).

## Core Wasm selections, signed output and editor references (2026-12-21)

- Added [translation validation for five Core Wasm exports](proofs/wasm-select/README.md) using the same checked graph identities as the linked arm64 selection examples.
- Added signed radix formatting and parser round trips to the [numeric Project](examples/signed-decimal-project/README.md).
- Added [standalone value navigation](docs/EDITOR-LOCAL-RENAME.md#read-only-local-navigation) and [project reference streaming](docs/EDITOR-PROJECT-LSP.md). See the [focused results](docs/COMPARISON-SEVENTH-FOLLOW-UP.md).

## Direct record results and checked graph proofs (2026-12-21)

- Added direct flat Copy record results for by-value Copy variant matches, with standalone interpreter, native and Wasm checks.
- Added a Lean evaluator for checked comparison graphs and replayed the return proofs on five linked Darwin arm64 wrappers.
- Added signed integer parsing in bases 2 through 36 to the decimal example and opt-in diagnostic help on editor hover. The [sixth comparison follow-up](docs/COMPARISON-SIXTH-FOLLOW-UP.md) records the focused results and limits.

## Selection proofs, match results and local tools (2026-12-21)

- Added scalar-indexed UTF-8 substring search to the [cursor Project](examples/unicode-cursor-project/README.md), with strict validation and an explicit needle budget.
- Added opt-in editor advice on rejected buffers, checked direct Copy variant results and a read-only conversion for simple record matches.
- The [fifth comparison follow-up](docs/COMPARISON-FIFTH-FOLLOW-UP.md) records the focused backend tests and the scope of the Lean replay for Darwin arm64 selections.

## Signed ratio rounding, linked selections and agent protocols (2026-12-21)

- Added signed ratio floor, ceiling, truncation and nearest-even operations to `std.num`. An [importing consumer](examples/std-num-ratio-consumer/README.md) checks exact arithmetic and precondition failures.
- Added ordered slots to prepared schema sessions and bounded progress responses to workspace symbol searches.
- The [fourth comparison follow-up](docs/COMPARISON-FOURTH-FOLLOW-UP.md) records token counts and validation of freshly compiled Darwin arm64 selection functions.

## Resident grids and cross-project regressions (2026-12-21)

- Run finite boundary grids through one comparison compiler and replay the same full receipt with independent invocations.
- Select minimum input sets for observed helper mutations, compare wide linked policies across revisions and optionally start the editor project worker during initialization.
- The [comparison follow-up](docs/COMPARISON-THIRD-FOLLOW-UP.md) records the local timings, the linked guarded-division check and the limits of each result.

## Collection ownership and cross-language regressions (2026-12-21)

- Fixed interpreter borrows of typed Map and Set fields and native transfers when an `if` returns a collection. The [owned range example](benchmarks/cross-language-v1/ailangcore/OWNED_RANGE.md) checks edits and ranks across 100,000 keys.
- Added opt-in [finite grids](scripts/graph_review/PAIR_CAMPAIGN.md), [argument-aware mutation traces](scripts/graph_review/MUTATION_ARGS.md) and [wide label policies](scripts/graph_review/LINKED-WIDE.md).
- Reused the validated UTF-16 position index for resident diagnostics. The [comparison follow-up](docs/COMPARISON-SECOND-FOLLOW-UP.md) records response costs, the eight-byte contract checks and the remaining limits.

## Optional Go syntax for JSON Schema patterns (2026-12-21)

- [Choose the v7 pattern profile](scripts/json_schema/RE2.md) to check schemas using Go flags, word boundaries, Unicode classes and larger counted repetitions. Existing requests keep their original dialect.
- [AILANG XXXI](docs/AILANG-THIRTY-FIRST-REVIEW.md) compares fresh and repeated workloads, replays the pinned Go search cases and records installation and packet costs.

## Runtime schema coverage and offline replay (2026-12-21)

- [Rebuild the pinned engine](scripts/json_schema/RUNTIME.md) to use bounded Unicode patterns, overlapping property rules, evaluated locations, bundled references and direct child recursion without a compiler per request.
- [Replay a packet offline](scripts/json_schema/RUNTIME.md#replay-a-packet-without-the-engine) from an existing request and trusted engine pin. Clients can omit separate diagnostic tables.
- [AILANG XXX](docs/AILANG-THIRTIETH-REVIEW.md) records 354 matched decisions, four paired workloads and the cost of the new engine.

## Runtime JSON schemas (2026-12-21)

- [Install a native validator once](scripts/json_schema/RUNTIME.md) and send new schemas through the batch command without invoking a compiler per schema. The existing specialization route covers a wider vocabulary.
- [AILANG XXIX](docs/AILANG-TWENTY-NINTH-REVIEW.md) measures installation, three shared workloads and compact response costs. The replay lists executed and refused decisions separately.

## Reusable JSON validators (2026-12-21)

- [Validate mixed batches](scripts/json_schema/BATCH.md) with one native build per distinct schema. A prepared session can accept new document bytes without regenerating source or repeating schema transfer.
- [AILANG XXVIII](docs/AILANG-TWENTY-EIGHTH-REVIEW.md) compares ordered failures, setup costs and repeated execution against the proposed AILANG schema module.

## JSON validation diagnostics (2026-12-21)

- Run the [live diagnostic command](scripts/json_schema/DIAGNOSTICS.md) to locate multiple failures in one document. The opt-in v5 profile preserves the first code and adds indexed results, exact byte positions and compact ordered responses.
- [AILANG XXVII](docs/AILANG-TWENTY-SEVENTH-REVIEW.md) checks 205 first codes and 38 separate cross-backend documents. It measures the cost of sending diagnostics across different schemas.

## Nested JSON Schema validation (2026-12-21)

- Use the opt-in [annotation profile](scripts/json_schema/ANNOTATIONS.md) to validate uncovered properties and items across alternatives, conditions, dependencies and bundled references. Support bounded root descent through a child property or array item.
- [AILANG XXVI](docs/AILANG-TWENTY-SIXTH-REVIEW.md) records 205 upstream interpreter decisions, 39 separate three-engine checks and diagnostic transfer costs.

## Label policies across module revisions (2026-12-21)

- Bind explicit source classifications and separate data and control permissions to [checked interfaces](scripts/graph_review/LINKED-LABELS.md). Compare changes to code and policy and replay the ordered decisions.
- [AILANG XXV](docs/AILANG-TWENTY-FIFTH-REVIEW.md) compares nine imported calls and checks all 1,024 pairs of a wide signature in a shared traversal.

## Nested information-flow review (2026-12-21)

- Follow explicitly identified fields, variant tags and payloads through nested Copy data and scalar matches. Derive a [complete matrix](scripts/graph_review/LINKED-MATRIX.md) for a supported signature and replay the compact counts.
- [AILANG XXIV](docs/AILANG-TWENTY-FOURTH-REVIEW.md) compares twelve paired checks and records 34 local interpreter observations.

## Contract interactions and schema coverage (2026-12-21)

- [Check higher-order boundary combinations](scripts/graph_review/PAIR_TRIALS.md), locate failed clauses in mutation tests and generate executable alternative results for compact and CRLF source.
- Collect evaluated object keys from successful local schema references. The [comparison follow-up](docs/COMPARISON-FOLLOW-UP.md) reports the new checks and remaining limits.

## Checked rename and compact formatting (2026-12-21)

- Preview [closed project edits](docs/EDITOR-PROJECT-RENAME.md) and [standalone binding, field and case renames](docs/EDITOR-LOCAL-RENAME.md).
- Use [`fmt --compact`](docs/CANONICAL-COMMENTS-V1.md#compact-formatter-profile) on standalone source. [Thera XI](docs/THERA-PARITY-REVIEW.md) compares token counts and direct server latency and checks two linked Darwin arm64 probes.

## Field and variant flow review (2026-12-21)

- [Select a record field, case tag or payload](scripts/graph_review/STRUCTURED-REVIEW.md) and follow it through updates, calls and guarded matches. Require a sink visit when an unreachable target should refuse review.
- [Compare sixteen AILANG cases](docs/AILANG-TWENTY-THIRD-REVIEW.md) and check static predictions against fifteen pairs of SEMAPRAX interpreter runs.

## Linked scalar flow review (2026-12-21)

- [Review a returned value or call argument](scripts/graph_review/LINKED-REVIEW.md) through renamed imports, transitive helpers and private callbacks. Replay up to 64 ordered policies against one checked subject.
- [Compare twelve AILANG and SEMAPRAX cases](docs/AILANG-TWENTY-SECOND-REVIEW.md), including ignored inputs, conditional publication and the response cost of individual and batched decisions.

## Filesystem egress review (2026-12-21)

- Follow reads and writes through scalar helpers, keeping repeated calls distinct. [Check explicit flow exceptions](scripts/graph_review/FS-EGRESS.md) and flag policy widening even when the source stays unchanged.
- [Reproduce the AILANG comparison](docs/AILANG-TWENTY-FIRST-REVIEW.md) with eight release checks, nine SEMAPRAX graphs and three paired reviews.

## Executable contract counterexamples (2026-12-21)

- [Audit one scalar contract](scripts/graph_review/REFINEMENT.md#find-two-answers-in-one-source) for alternative answers or check a specific example. Generate a private second body, prove it against the same contract and replay both returns.
- Follow acyclic calls and concrete generic helpers across two revisions with `refinement.py --calls`. [Reproduce the low-byte example](docs/RATTLE-TWENTY-EIGHTH-REVIEW.md) and compare three review paths.

## Arithmetic contract refinement (2026-12-21)

- [Compare two scalar contracts](scripts/graph_review/REFINEMENT.md) for lost inputs, added permissions, ambiguity and actual return changes. Replay concrete witnesses on both checked revisions and request a byte-limited summary.
- [Reproduce an interior regression](docs/RATTLE-TWENTY-SEVENTH-REVIEW.md) missed by five boundary inputs and 32 alternative answers.

## Contract weakening and qualification replay (2026-12-21)

- Check apparent repairs against the original postconditions. Use [result challenges](scripts/verification_audit/BOUNDARY-DELTA.md#check-the-old-promise-and-compare-alternate-answers) to expose newly admitted answers even when the implementation stays unchanged.
- [Replay paired benchmark qualification](docs/RATTLE-TWENTY-SIXTH-REVIEW.md) from raw evidence, freeze task definitions and reject ambiguous receipts, caches and trial identities.

## Paired boundary review (2026-12-21)

- [Replay contract edits](scripts/verification_audit/BOUNDARY-DELTA.md) on the same inputs and distinguish excluded failures from repairs. Request a byte-limited summary backed by a replayable receipt.
- Validate guided search accounting and concrete failure sites. Preserve deterministic probe order and exact minimum assertion covers with [faster planning](docs/RATTLE-TWENTY-FIFTH-REVIEW.md).

## Graph review and impact reports (2026-12-21)

- [Review the Rattle graph proposals](docs/RATTLE-TWENTY-FOURTH-REVIEW.md) and compare the same checked impact reports across revisions.
- Reject ambiguous graph fields and filesystem identities, reuse checked function rows and share capability traversal work across roots.
- Request [packed impact selections](scripts/graph_review/IMPACT.md#packed-impact-brief) with exact byte budgets and full receipt replay.

## Editor updates and project identity (2026-12-21)

- [Compare the Rattle editor proposals](docs/RATTLE-TWENTY-THIRD-REVIEW.md) with SEMAPRAX. Negotiate literal Markdown hover, avoid unnecessary call lookups, compact and reuse position indexes, and offer smaller semantic token updates.
- Reject malformed compiler replies, discard failed initialization choices and withhold project edits while a conflicting local file URI is open.

## Dependency planning, receipt checks and Wasm data emission (2026-12-21)

- [Follow up on the three Rattle patches](docs/RATTLE-TWENTY-SECOND-REVIEW.md) with indexed law and package ordering, batched Git receipt checks and direct Wasm provider data emission.

## Structural JSON equality and decimal validation (2026-12-21)

- [Compile structural constraints](scripts/json_schema/STRUCTURAL.md) for nested choices, duplicate array items, decimal multiples and numeric bounds beyond machine integer storage.
- [Group sparse responses](scripts/json_schema/GROUPED.md) under a shared binding and recover the original batches byte for byte.
- [Compare the AILANG release](docs/AILANG-TWENTIETH-REVIEW.md) across 40 input pairs and replay 301 additional JSON Schema instances.

## Generated schema validators and Unicode patterns (2026-12-21)

- Use the [extended profile](scripts/json_schema/EXTENDED.md) to check property names, overlapping patterns, type unions and numeric thresholds while sharing repeated rules.
- Send only [observed failures](scripts/json_schema/RESPONSES.md) when transferring the complete error table would cost more.
- [Compare AILANG 1.2.0](docs/AILANG-NINETEENTH-REVIEW.md) on regex matching and replay 149 independent JSON Schema instances.

## Exact JSON integers, JSON Pointer and generated validators (2026-12-21)

- Read signed JSON integers without rounding and locate nested values by decoded member names in two reusable SEMAPRAX projects.
- [Compile bounded schemas](scripts/json_schema/README.md) into a checked, capability-free SEMAPRAX validator with a reusable error table.
- [Compare the AILANG 1.2.0 release](docs/AILANG-EIGHTEENTH-REVIEW.md) on identical numeric inputs and distinguish decode errors from value disagreements.

## Checked comment batches and integer readers (2026-12-21)

- Preview whole-line marker repairs across a bounded editor buffer. Request versioned document repairs through the opt-in language server action.
- Read signed 32-bit words in both byte orders and access strided u16 or i32 fields. Decode packed and interleaved records with [integer columns](examples/integer-columns/README.md).
- [Recheck AILANG v1.2.0](docs/AILANG-SEVENTEENTH-REVIEW.md) with executable import probes, independent integer results and repair replay.

## Double-ended map storage and 100,000-key indexes (2026-12-21)

- Avoid shifting existing entries on front insertion or removal. Keep sorted ranks and collection limits unchanged across the interpreter, C and JavaScript hosts.
- [Check 100,000 keys](docs/AILANGCORE-SCALE-REVIEW.md) in two ranges and compare AiLang and SEMAPRAX on the same descending string workload.
- [Validate signed multiplication](proofs/darwin-multiply/README.md) in one linked Darwin arm64 function.

## Ordered map updates and bounded queues (2026-12-21)

- Use the previous insertion position to speed up ordered Map and Set construction across the interpreter, native code and Wasm host. The [comparison](docs/AILANGCORE-COLLECTIONS-REVIEW.md) includes mixed input and the checked capacity limit.
- [Reuse one bounded deque](examples/bounded-deque/README.md) as a FIFO or stack.
- [Check signed remainder](proofs/darwin-remainder/README.md) through return in a linked Darwin arm64 function.

## Exact signed ratios, decimal input and shorter text entries (2026-12-21)

- [Round signed ratios](examples/ratio-rounding-project/README.md) and [parse signed decimal bytes](examples/signed-decimal-project/README.md) with two importable example Projects.
- [Use borrowed literals](examples/unicode-cursor-project/README.md#use-a-literal-in-a-project-entry) and [compare full application sources](docs/AILANGCORE-NUMERIC-REVIEW.md) with AiLangCore beta.58.
- [Trace checked division through linked Darwin arm64 code](proofs/darwin-division/README.md) under explicit runtime assumptions.

## Unicode queries, interpreter debugging and signed arithmetic (2026-12-21)

- [Map UTF-8 positions and query several operations](examples/unicode-cursor-project/README.md) on one compiled Project.
- [Find the first changed interpreter visit](scripts/project_debug/README.md) even when the final value is unchanged.
- [Batch all public scalar types](scripts/target_review/SCALAR_BATCH.md) and [validate signed absolute difference](proofs/darwin-distance/README.md) in a linked Darwin arm64 function.
- [Compare text primitives and debug artifacts](docs/AILANGCORE-TEXT-REVIEW.md) with the AiLangCore beta.58 SDK.

## Numeric conformance and batched Wasm execution (2026-12-21)

- [Call one public scalar export repeatedly](scripts/target_review/SCALAR_BATCH.md) and [inspect Core Wasm interfaces](scripts/target_review/WASM_SURFACE.md).
- Compare [integer outcomes across four execution paths](scripts/numeric_review/README.md) and [check recursive addition in linked Darwin arm64 executables](proofs/darwin-sum/README.md).
- [Measure the same recursive computation](docs/AILANGCORE-EXECUTION-REVIEW.md) with the AiLangCore SDK and SEMAPRAX.

## Batch triage and local toolchain review (2026-12-21)

- [Find every failing source](docs/DIAGNOSTIC-WRITER-V1.md#batch-triage) with `check --triage-json` and retrieve details by input index.
- [Verify a CLI](scripts/surface_audit/CLI_COMPAT.md) and [compare target checks](scripts/target_review/README.md).
- Review [import contracts](scripts/capability_inventory/ADAPTERS.md) and [replay local dependencies](scripts/project_dependency_review/HANDOFF.md) after relocation.
- [Compare the published AiLangCore SDK](docs/AILANGCORE-REVIEW.md) with its command manifest and measure diagnostic traffic.

## Resident lint and incremental editor feedback (2026-12-21)

- [Check unsaved edits](scripts/editor_lsp/INTERACTIVE.md) in one compiler session with an optional delay for rapid changes.
- [Compare six consecutive edits](docs/INTENT-BURSTS-REVIEW.md) with Intent, counting requests, replies and time to feedback.

## Checked feedback for unsaved documents (2026-12-21)

- [Enable editor lint](scripts/editor_lsp/LINT_REVIEW.md) for precise warnings, checked quick fixes and adjacent revision comparisons.
- [Page findings](scripts/editor_lsp/LINT_PAGES.md) by rule and function or use a short listing with byte ranges.
- [Compare live language servers](docs/INTENT-EDITOR-REVIEW.md), including initialization and the cost of retrieving full evidence.

## Checked lint review and local rename previews (2026-12-21)

- [Review usage and contracts](docs/LINT-V1.md#checked-review) with exact locations or compact counts.
- [Preview a coordinated rename](docs/LINT-RENAME-V1.md) and [compare two checked files](scripts/verification_audit/LINT_DELTA.md) for new findings.
- [Compare the live results with Intent](docs/INTENT-LINT-REVIEW.md).

## Generated test comparisons and portable suites (2026-12-21)

- Get [whole or selected test counts](docs/PROJECT-TEST-SELECTION-V1.md#summary-counts) with `test --summary`.
- [Run named scalar tests on three backends](scripts/verification_audit/PORTABLE.md) with individual verdicts and byte replay.
- [Exercise pairs of boundary inputs](scripts/verification_audit/PAIRS.md) including optional medians and mixed Boolean and integer parameters.
- [Compare the live results with Intent](docs/INTENT-INTERACTIONS-REVIEW.md).

## Exact test reruns and contract evidence (2026-12-21)

- [Discover named tests and select exact cases](docs/PROJECT-TEST-SELECTION-V1.md) at a known project revision. Use `--lines` for one ID or outcome per line.
- [Locate a failing callee](docs/INTERPRETER-V1.md#locate-a-failed-contract) with concrete arguments and UTF-16 ranges.
- [Trace coverage back to individual passing tests](scripts/verification_audit/SUITE.md) and find the smallest set preserving observed clause coverage.
- [Reproduce the third Intent study](docs/INTENT-TESTS-REVIEW.md).

## Result sensitivity, backend comparisons and dependency review (2026-12-21)

- [Find alternate results admitted by a postcondition](docs/PROPERTY-MUTATIONS-V1.md) and replay the first witness.
- [Compare the interpreter, native executable and Core Wasm](scripts/verification_audit/MATRIX.md) on matched inputs and rejected controls.
- [Review a package resolution](docs/PROJECT-DEPENDENCY-RESOLUTION-V1.md#review-a-candidate-resolution) against a replayed baseline and trace affected roots without installing dependencies.
- [Compare six execution paths with Intent](docs/INTENT-TARGETS-REVIEW.md) at the JavaScript integer precision boundary.

## Contract coverage, project goals and editor navigation (2026-12-21)

- [Generate guided inputs and replay failures](docs/PROPERTY-GUIDED-V1.md) through the installed compiler.
- [Link goals to current contract obligations](docs/REQUIREMENT-TRACEABILITY-V1.md#project-goals) and report gaps in both directions.
- [Inspect a provider's checked contract at its callers](docs/EDITOR-PROJECT-CONTRACTS.md).
- [Reproduce the Intent comparison](docs/INTENT-REVIEW.md).

## Resident project navigation and checked rename (2026-12-21)

- [Reuse authenticated editor snapshots](docs/EDITOR-PROJECT-SESSION-V1.md) and opt into [larger projects](docs/EDITOR-PROJECT-LSP.md).
- [Preview versioned project function and alias edits](docs/EDITOR-PROJECT-RENAME.md) after checking the whole candidate.
- [Compare rename results and measure repeated lookups](docs/THERA-SCALE-REVIEW.md).

## Project-aware editor navigation and smaller edits (2026-12-21)

- Discover declared files through a [trusted manifest](docs/EDITOR-PROJECT-V1.md) and [navigate calls and diagnostics](docs/EDITOR-PROJECT-LSP.md) in unopened project members.
- [Edit exact ranges and retrieve full evidence](docs/PROJECT-OVERLAY-V1.md) on a resident project connection.
- [Compare both editors and replay range edits](docs/THERA-DISCOVERY-REVIEW.md).

## Persistent project checks and editor requests (2026-12-20)

- [Keep project edits in memory](docs/PROJECT-OVERLAY-V1.md) and [find direct references across files](docs/PROJECT-REFERENCES-V1.md) by ID or byte position.
- [Pull diagnostics](scripts/editor_lsp/README.md#pull-diagnostics) and [complete arguments](docs/EDITOR-COMPLETION-LSP.md) in standalone editor buffers.
- Preserve literal query filter values that coincide with operation names.
- [Compare diagnostic traffic and frontend work](docs/THERA-WORKSPACE-REVIEW.md).

## Unsaved projects, method calls and incremental edits (2026-12-20)

- [Check several project buffers together](docs/PROJECT-OVERLAY-V1.md) and compare their results with a cold build.
- [Complete method arguments](docs/EDITOR-COMPLETE-V1.md), [navigate calls and preview method renames](docs/EDITOR-CALL-SITES-V1.md) by resolved identity.
- [Edit multiple drafts atomically](docs/EDITOR-SKETCH-V1.md#atomic-patches-and-incremental-checking) and inspect exact member reuse.
- [Replay the Thera language server comparison](docs/THERA-INCREMENTAL-REVIEW.md).

## Interactive repairs and checked editor suggestions (2026-12-20)

- [Keep sketches open](docs/EDITOR-SKETCH-V1.md#keep-a-batch-open) and [complete missing call arguments](docs/EDITOR-COMPLETE-V1.md).
- [Gate warnings and preview verified lint fixes](docs/LINT-V1.md#preview-a-checked-repair) without changing source files.
- [Find declarations and check links](docs/DOC-PROJECTION-V1.md#exact-lookup-and-checked-references) across authenticated modules.
- [Compare live repair exchanges](docs/THERA-SESSION-REVIEW.md) with Thera, including a control that charges nothing for transmitting edits.

## Verified draft repairs and documentation examples (2026-12-20)

- [Request compact diagnostics or checked spelling proposals](docs/EDITOR-SKETCH-V1.md#compact-json-and-proposed-repairs) for a batch of drafts.
- [Inspect inferred local types, arguments and variant identities](docs/EDITOR-HINTS-V1.md) and [diagnose misspelled members](docs/MEMBER-HINTS.md).
- [Verify Markdown examples and expected values](docs/DOC-EXAMPLES-V1.md) with the installed compiler.
- [Compare the new routes with Thera](docs/THERA-REPAIRS-REVIEW.md).

## Draft review, local hierarchy and optional lint (2026-12-20)

- [Review failed sketches](docs/EDITOR-SKETCH-V1.md#review-a-batch) at the original stdin offsets and [navigate checked static implementations and class relationships](docs/EDITOR-HIERARCHY-V1.md).
- [Lint standalone programs](docs/LINT-V1.md) for discarded expressions and unused or misleadingly named locals. [Import errors](docs/PROJECT-IMPORT-HINTS.md) explain conflicting and missing providers.
- [Compare the cost of checking and correcting missing calls](docs/THERA-FEEDBACK-REVIEW.md) against the pinned Thera frontend.

## Checked batches, call navigation and runtime diagnostics (2026-12-20)

- [Create or validate up to 16 standalone programs](docs/EDITOR-SKETCH-V1.md) and [page incoming and outgoing calls](docs/EDITOR-CALL-SITES-V1.md#incoming-and-outgoing-calls-on-an-unsaved-buffer) on an unsaved module.
- [Explain misplaced field modifiers and unknown types](docs/FIELD-AND-TYPE-HINTS.md). Human project reports now explain arithmetic failures.
- [Dev invocation failures](docs/HOT-RELOAD-WATCHER-V1.md) now expose a structured status object in place of a debug string. Both renderers count LF in the 8 KiB limit.
- [Reproduce the Thera comparison](docs/THERA-WORKFLOW-REVIEW.md) with full command and response costs and three failure and recovery pairs.

## Installed authoring tools and interpreter coverage (2026-12-20)

- [Create checked standalone modules from stdin](docs/EDITOR-CREATE-V1.md) and [find library operations by intent](docs/CLI-HELP-V7.md) in the compiler CLI.
- [Identify competing providers and conservative spelling fixes](scripts/surface_audit/COMPILER_HINTS.md) in unknown-call diagnostics.
- [Interpret bounded Copy record updates and scalar reads from class results](docs/INTERPRETER-V1.md). The [second Thera study](docs/THERA-INTEGRATED-REVIEW.md) checks the embedded example and counts complete creation requests.

## Thera comparison and agent workflows (2026-12-20)

- [Reproduce the Thera comparison](docs/THERA-REVIEW.md) with six paired programs, six literal edits and eight additional evaluation-order cases.
- [Create checked modules](scripts/graph_review/NEW_MODULE.md), [search library operations](scripts/surface_audit/LIBRARY_SEARCH.md) and [track repairs](scripts/graph_review/REPAIR_CHAIN.md) from bounded inputs.
- [Plan filesystem tests](scripts/graph_review/FS-TEST-PLAN.md) under explicit effect allowances and [check embedded example values](scripts/guide_examples/ORACLE.md) against nonempty selections.

## Parallel preview startup and linked native outcomes (2026-12-20)

- [Compare the private worker with Vera](docs/VERA-PARALLEL-REVIEW.md) over fresh seven-edit sessions and isolate formatter startup in ten alternating pairs.
- [Validate linked main and status publication](proofs/darwin-countdown/README.md#linked-main-and-status-publication) for the Darwin arm64 countdown, including both return paths and their output calls.

## Preview startup and linked countdown execution (2026-12-20)

- [Measure all seven edits including startup and shutdown](docs/VERA-STARTUP-REVIEW.md) and compare the opt-in compiler worker with Vera and fresh CLI calls.
- [Check linked entry, recursive calls and depth failure in Lean](proofs/darwin-countdown/README.md#recursive-execution) for the Darwin arm64 countdown helper.

## Resident previews and linked A64 proofs (2026-12-20)

- [Start a single worker](scripts/graph_review/BATCH.md#run-one-compiler-from-baseline-through-replay-of-a-witness) for baseline checks, graph generation and live witness replay.
- [Compare seven edits with Vera](docs/VERA-RESIDENT-REVIEW.md) with setup and warm timings measured separately.
- [Check actual linked words in Lean](proofs/darwin-countdown/README.md#kernel-checked-recursive-transfer-and-return-paths) for the recursive call and three return paths.

## Bounded trial generation and review reuse (2026-12-20)

- [Compare live Vera and SEMAPRAX input generation](docs/VERA-GENERATION-REVIEW.md) across three value sets.
- [Reuse checked graphs](scripts/graph_review/BEHAVIOR_BATCH.md), [select distinguishing inputs](scripts/graph_review/MUTANT_SUITE.md) and [encode coverage gaps](scripts/graph_review/TRIAL_MAP.md).
- [Pack boundary pairs](scripts/graph_review/PAIR_TRIALS.md) and [test caller-selected integers](scripts/graph_review/PALETTE_TRIALS.md).

## Grouped graph generation and behavior checks (2026-12-20)

- [Compile independent checked graphs](docs/GRAPH-BATCH-V1.md) in one bounded request.
- [Check all changed scalar bodies](scripts/graph_review/BEHAVIOR_BATCH.md) under a fixed specification and [measure boundary pair coverage](scripts/graph_review/PAIR_TRIALS.md).
- [Compare the workflows with Vera](docs/VERA-COVERAGE-REVIEW.md) on local inputs.

## Compare alternative edits (2026-12-20)

- [Review a batch of alternatives](scripts/graph_review/BATCH.md) against one saved baseline with independent replay.
- [Find competing conflicts](scripts/graph_review/CONFLICT_SETS.md) and check what each minimal relaxation would admit.
- [Compare Vera and SEMAPRAX](docs/VERA-ALTERNATIVES-REVIEW.md) on edit throughput, premise correction and arithmetic boundaries.

## Premise explanations and repair checks (2026-12-20)

- [Explain contradictory scalar preconditions](scripts/graph_review/CONTRADICTION.md) with one witness per necessary clause.
- [Check proposed repairs](scripts/graph_review/REPAIR_CHECK.md) and compare [module structure](scripts/graph_review/MODULE_SHAPE.md) under a byte budget.
- Reduce tool reads and copying in local proof sessions. See the [Vera study](docs/VERA-DIAGNOSTIC-REVIEW.md) for measurements and limits.

## Scalar behavior comparison and local replay (2026-12-20)

- [Find different results](scripts/graph_review/BEHAVIOR_PREVIEW.md) even when both implementations satisfy their contracts. Replay the same input through both interpreters.
- Reuse compatible contract rows in incremental body sessions and bind compiler identity at graph execution.
- [Send separated edits and reference local full receipts](scripts/graph_review/AGENT_TRANSPORT.md). The [Vera comparison](docs/VERA-BEHAVIOR-REVIEW.md) includes setup and replay costs.

## Incremental proof review (2026-12-20)

- Reuse proved, independent function results across edits in an opt-in [local session](scripts/graph_review/INCREMENTAL.md).
- Enable `semaprax.proofReuse` in VS Code to retain a private worker for an active standalone file.
- [Check result uniqueness](scripts/graph_review/STRENGTH_PREVIEW.md) even when the previous and proposed contracts agree. See the [Vera comparison](docs/VERA-INCREMENTAL-REVIEW.md).

## Editor proof preview and caller analysis (2026-12-20)

- Preview unsaved proof losses separately from contract changes in VS Code.
- Reuse one verified baseline in a bounded local [session](scripts/graph_review/SESSION.md).
- Trace missing effect declarations to callers and check the proposed changes in the [Vera study](docs/VERA-SESSION-REVIEW.md).

## Proof changes during repairs (2026-12-20)

- [Preview proof changes](scripts/graph_review/PREVIEW.md) with separate contract compatibility and obligation results.
- [Exercise generated inputs](scripts/graph_review/TRIALS.md) and [compare reachable filesystem call edges](scripts/graph_review/TOPOLOGY.md) without modifying source.

## Parametric and linked countdown verification (2026-12-20)

- [Check generic equality contracts](scripts/graph_review/TEMPLATES.md) before instantiation and report abstract counterexamples.
- [Validate linked Darwin arm64 countdown programs](proofs/darwin-countdown/README.md) against the admission limit, with a separate Lean proof of the recurrence.

## Scalar recursion analysis (2026-12-20)

- [Check decreasing recursive calls](scripts/graph_review/INDUCTION.md), including mutual calls and two-counter resets, with an optional local solver.
- Distinguish a rejected termination measure from a concrete contract fault and replay the latter with ordered call identities.
- [Compare the released Vera verifier](docs/VERA-INDUCTION-REVIEW.md) with SEMAPRAX on recursive programs and exercise the interpreter depth boundary.

## Direct call verification (2026-12-20)

- [Check local scalar calls and concrete instances](scripts/graph_review/CALL_PROOF.md) and replay failing arguments through the interpreter.
- Identify contradictory requirements by clause and retain inactive templates in the module verdict.
- [Compare caller and callee results against Vera](docs/VERA-CALL-REVIEW.md) with paired token counts and separate native and Wasm controls.

## Static scalar body verification (2026-12-20)

- [Check bodies and preserve a reference contract](scripts/graph_review/BODY_PROOF.md) in one opt-in command with a trusted local Z3 installation.
- Replay a refutation through ordinary interpretation and bind the selected clause to an independent trace.
- [Compare six matched body checks with Vera](docs/VERA-BODY-REVIEW.md), including branch errors and compact output costs.

## Contract changes and imported callbacks (2026-12-20)

- [Compare checked module contracts](scripts/graph_review/AGAINST.md), inspect counterexamples and replay compact findings against a full receipt.
- [Try wrong bodies](scripts/graph_review/BREAK_BODY.md) against explicit inputs. The [Vera study](docs/VERA-REVIEW.md) shows which checks caught a changed specification and a faulty implementation.
- Fix `SPX-G173` for immutable outer-body bindings to imported functions. The optional [editor review](docs/EDITOR-CALL-SITES-V1.md#module-review-and-checked-rename) now has live callback and mapped diagnostic coverage.

## Call assistance for open modules (2026-12-20)

- Show parameter names and the active argument of checked scalar calls in [explicit module groups](scripts/editor_lsp/README.md#call-assistance).
- Preview compatible replacements after a fresh compiler check of each edit.
- Share one compiler submission across [batched argument queries](docs/EDITOR-CALL-SITES-V1.md#batched-argument-context). [Review XVI](docs/AILANG-SIXTEENTH-REVIEW.md) measures the wire costs.

## Checked cross-file rename (2026-12-20)

- Preview versioned changes to a function and its matching imports, or rename a custom alias in one buffer.
- Request semantic tokens, deltas, folding and selection for explicit direct-call groups.
- [Compare live refactoring and packed rename costs](docs/AILANG-FIFTEENTH-REVIEW.md). The original comparison used the direct-call compiler.

## Navigation across unsaved modules (2026-12-20)

- Group open buffers explicitly and follow checked function imports through aliases, references and call hierarchy.
- Request [compact module context](docs/EDITOR-CALL-SITES-V1.md#explicit-module-group-inventory) by stable ID with a byte limit.
- [Compare live cross-file navigation](docs/AILANG-FOURTEENTH-REVIEW.md) after coordinated edits and fresh starts.

## Call navigation and semantic highlighting (2026-12-20)

- Follow direct calls in both directions, highlight uses and search open buffers in the [standalone editor](scripts/editor_lsp/README.md).
- Reuse verified call inventories, request compact caller and callee information, and update semantic tokens by delta.
- [Compare live navigation with a fresh process](docs/AILANG-THIRTEENTH-REVIEW.md) after changing a function name.

## Standalone declaration outlines (2026-12-20)

- Inspect verified declarations with `editor-buffer outline` and select compact subtrees by stable ID.
- Navigate mixed modules, expand selections and fold multiline declarations in the [stdio editor](scripts/editor_lsp/README.md).
- [Compare declaration coverage, latency and token costs](docs/AILANG-TWELFTH-REVIEW.md) with AILANG and repeat the previous startup study.

## Standalone editor feedback (2026-12-20)

- Check unsaved changes over [LSP stdio](scripts/editor_lsp/README.md) with UTF-16 or UTF-8 positions and versioned diagnostics.
- Navigate direct calls, request checked rename and repair edits, and preview canonical formatting.
- [Compare resident AILANG and SEMAPRAX servers](docs/AILANG-ELEVENTH-REVIEW.md) on the same histories as the earlier CLI comparison.

## Initial source transfer and filesystem policies (2026-12-20)

- Check a standalone module with `check --fs-readonly-json` and trace read dependencies into local write helpers.
- [Send a complete initial source and edit plan](scripts/source_lines/README.md) with a raw fallback.
- [Replay AILANG comparisons](docs/AILANG-TENTH-REVIEW.md) on the previous rename histories, six permission cases and 32 interactive responses.

## Simultaneous edits and helper-aware filesystem review (2026-12-20)

- Check multiple disjoint replacements together with `check --edits-json --multi` and request full revision replies with `--full`.
- [Check a sequence against a local base](scripts/check_edits/README.md) without rewriting it.
- Track filesystem dependencies across direct pure scalar helper calls.
- Explain common foreign function and conditional spellings at their original parser errors.
- [Compare live renames, edit histories and parser diagnostics with AILANG](docs/AILANG-NINTH-REVIEW.md).

## Long lazy conditions and exact-base check streams (2026-12-20)

- Parse flat runs of up to 1,024 lazy operands within the existing expression depth limit.
- Check consecutive UTF-8 byte edits with `check --edits-json` and [choose a transport](benchmarks/cross-language-v1/ailang/edits/README.md) for known snapshots.
- Trace lazy right-hand write conditions and ordered comparisons in filesystem review.
- Reuse independently replayed core translations when assembling the owned handoff.
- [Compare startup, edit traffic and twelve executable pairs with AILANG](docs/AILANG-EIGHTH-REVIEW.md).

## Interactive checks, declaration context and filesystem flow review (2026-12-20)

- Check independent source frames with `check --session-json` and choose digest-bound verdicts or one-shot brief replies.
- Locate parameter and field declarations while explaining rejected editor buffers.
- [Inspect filesystem dependencies](scripts/graph_review/FS-FLOW.md) and refuse incomplete policies.
- Read signed and strided integer fields from borrowed byte views in both byte orders.
- [Compare runnable source costs, latency and diagnostics with AILANG](docs/AILANG-SEVENTH-REVIEW.md).

## Bounded checks and compact source views (2026-12-20)

- Accept wide lists of sibling comparisons and count recursive function result types.
- [Compose ordered long conditions](scripts/conditions/README.md) with checked short-circuit grouping.
- Check independent source buffers in one process with `check --batch-json`.
- Offer checked compact source, exact reconstruction metadata and digest-bound replay.
- Explain reachable filesystem operations and compare per-root policies.
- Bound total fuel and released transcripts across isolated hosted interpreter inputs.
- [Review the AILANG comparisons and their limits](docs/AILANG-SIXTH-REVIEW.md).

## Comment-preserving identity repair and observed contract outcomes (2026-12-20)

- Preserve ordered comments through v3 identity preview, replay and application.
- Check numeric field repairs and explain selected foreign syntax in editor buffers.
- Retrieve live error guidance and compact checked guide sections.
- Inspect interpreter clause outcomes and compare concrete native and Wasm results.
- [Review the AILANG formatter and teaching measurements](docs/AILANG-FIFTH-REVIEW.md).

## Checked editor batches and transcript release (2026-12-20)

- Offer up to 128 eligible comment edits in one checked batch and expose it through VS Code Quick Fix.
- Report named requirement changes and all paths to affected local dependencies.
- Check channel and byte limits before releasing hosted, native or Core Wasm command output.
- [Replay the fourth AILANG comparison](docs/AILANG-FOURTH-REVIEW.md) with caller-selected binaries.

## Contract replay, editor inspection and compiled command budgets (2026-12-20)

- Enforce opt-in invocation limits on emitted native and Core Wasm line commands.
- Inspect host-selected Project declarations in the editor through a restricted read-only route.
- Replay multi-variable contract regressions with a caller-selected local solver and export targeted property results as brief JSON or JUnit.
- [Review the cross-language evidence and its limits](docs/OPT-FOLLOW-THROUGH.md).

## Checked repair previews and command budgets (2026-12-20)

- Suggest complete edits to an unsaved module and regenerate a checked preview from two digests.
- Enforce per-call and invocation budgets in the hosted command interpreter and review checked dependency changes offline.
- [Compare live repairs, budget outcomes and short-circuit controls with AILANG](docs/AILANG-THIRD-REVIEW.md).

## Caller compatibility and diagnostic triage (2026-12-20)

- Group editor diagnostics by code and severity with `editor-buffer triage` and fetch details by original ordinal.
- Compare declared scalar contracts across revisions, propose checked tests from surviving mutations, and review static operation bounds including independent minimums.
- [Compare AILANG and SEMAPRAX](docs/AILANG-SECOND-REVIEW.md) on existing callers, branch assertions, permission boundaries, budget behavior and diagnostic costs.

## Bounded diagnostics and contract coverage (2026-12-20)

- Add `editor-buffer explain` for complete diagnostics under a byte limit. The installed guide includes a bounded recursion example.
- Audit concrete assertion outcomes, compare checked function interfaces and check a restricted periodic predicate over its entire signed input partition.
- [Compare AILANG and SEMAPRAX](docs/AILANG-REVIEW.md) on Gregorian contracts, a faulty century rule, diagnostic cost and live example discovery.

## Call sites and checked mutation trials (2026-12-20)

- Resolve standalone call sites and preview a rename against the exact editor buffer. VS Code supports definition, references and rename on the [admitted subset](docs/EDITOR-CALL-SITES-V1.md).
- [Review assertion strength](scripts/graph_review/MUTATION.md) with caller-supplied body changes and replayable interpreter outcomes.
- [Compare Kōdo and SEMAPRAX](docs/KODO-EIGHTH-REVIEW.md) on matched branch assertions and repeated native calculations. Check response token costs and a square-root example that carries the quotient across the loop.

## Affected assertions and opt-in editor checks (2026-12-20)

- [Compare both native toolchains](docs/KODO-SEVENTH-REVIEW.md) on 80 matched inputs and check 62 SEMAPRAX boundary cases across three backends.
- Trace changed helpers to explicit assertion roots across two checked revisions. Replay the selection and run bounded assertions through the interpreter.
- Add source-bound in-memory diagnostics. VS Code supports opt-in live checks, code lenses and stable-ID navigation on unsaved standalone sources.

## Standalone editor buffers and reproducible repairs (2026-12-20)

- [Rebuild 40 native pairs](docs/KODO-SIXTH-REVIEW.md) with shorter sort and merge fixtures and full sequence controls.
- Show checked outlines and declaration hover and preview formatting on unsaved standalone sources in VS Code.
- Audit disconnected functions and recursive components. Compare body and contract changes by persistent identity.
- Replay a reduced failure and recheck a proposed repair under the original contract and predicate implementations.

## Contract coverage, property domains and editor outlines (2026-12-20)

- [Compare live audit and property outcomes with Kōdo](docs/KODO-FIFTH-REVIEW.md) and measure the cost of sending repeated programs.
- Add reachable contract coverage, revision comparison, bounded summaries and typed Vec traversal to graph review.
- Exercise named integer domains, bounded products and coupled reduction in the property witness example.
- Show a checked document outline and declaration signatures in VS Code.

## Shared collection inputs and property reporting (2026-12-20)

- [Compare both native toolchains](docs/KODO-FOURTH-REVIEW.md) on the same 40 collection inputs and measure complete programs with one requested output.
- Check nested postconditions during property witness search and reduction. Export strict sampled outcomes as JUnit XML.
- Offer checked formatting for saved standalone files in VS Code and withhold Rust import suggestions when the selected index or source changes.

## Reproducible property failures and vector contracts (2026-12-20)

- Add [bounded property reduction](docs/PROPERTY-WITNESS-V1.md), exact receipt replay, strict exit codes and a brief outcome view.
- Admit direct length checks on provisional Copy-scalar vector results. Reject forged operations and check cleanup across the interpreter, native and Core Wasm targets.
- Recheck saved source before revealing VS Code locations and provide a read-only closing-brace preview example.
- [Compare the two property runners](docs/KODO-THIRD-REVIEW.md) and replay the updated sort and merge ports.

## Native task comparison and editor consistency (2026-12-20)

- [Compare all twenty Kōdo tasks](docs/KODO-SECOND-REVIEW.md) on native executables and cross-check interpreter results against the original examples.
- Measure reversible source batches including decoder costs and preserve raw bytes on fallback.
- Retain standalone VS Code diagnostics when saved bytes or document identity change during a compiler run.

## Compiler review and scalar benchmarks (2026-12-20)

- Add replayable call-path reviews with byte budgets and a packed agent format.
- Export single-file SARIF from a checked snapshot and exercise scalar copies across the interpreter, native O0/O2 and Core Wasm.
- [Compare ten Kōdo tasks](docs/KODO-FIRST-REVIEW.md) with exact source and review token counts, contract refusals and square-root boundary checks.

## Brief workspace feedback (2026-12-20)

- Add opt-in short status and edit replies. Recover the latest successful refresh receipt by revision and digest.
- Negotiate edit-only MCP sessions with matching discovery and dispatch.
- [Measure both protocols](docs/RATTLE-TWENTY-FIRST-REVIEW.md) including discovery, refusals and receipt recovery with two pinned tokenizers.

## Retained source edits (2026-12-20)

- Add `workspace/refresh-edits` and `workspace__refresh_edits` for revision-bound UTF-8 changes to existing Project sources. Preserve complete refresh receipts.
- Reuse scalar entry validation when the checked program and selected agent inventory both have no agents.
- [Measure request tokens, complete exchanges and full-refresh latency](docs/RATTLE-TWENTIETH-REVIEW.md) on one and 100 callers.

## Project refresh (2026-12-20)

- Reuse the freshly linked entry for Web root selection and move selected bodies out of the inventory.
- Reject unrelated builtin identities before scanning six catalogues. Move owned service source buffers into the frontend.
- [Compare retained edits on one and 100 callers](docs/RATTLE-NINETEENTH-REVIEW.md) with exact service reply checks.

## Workspace feedback and editor reliability (2026-12-20)

- Validate hot reload acknowledgements and bound stalled requests in VS Code.
- [Measure framing and workspace refresh](docs/RATTLE-EIGHTEENTH-REVIEW.md) separately, enforce warm sample thresholds and include input backpressure in process timeouts.
- Replay eight compact diagnostic reports offline in the manual OPT workflow.

## Diagnostics and editor efficiency (2026-12-20)

- Add `check --diagnostics runs` and [measure complete responses on eight fixtures](docs/RATTLE-SEVENTEENTH-REVIEW.md).
- Preserve prior VS Code diagnostics when check records are ambiguous.
- Skip redundant UTF-16 checkpoints on ASCII lines and long ASCII prefixes.

## Expression machine code (2026-12-20)

- Add a [verified standalone scalar module compiler and release overflow proofs](docs/RATTLE-SIXTEENTH-REVIEW.md).
- Check [release instruction semantics and direct Rattle launch costs](docs/RATTLE-FIFTEENTH-REVIEW.md) for nine native binaries.
- Pack expression output into contiguous stack words and [prove the Linux short-write loop](docs/RATTLE-FOURTEENTH-REVIEW.md).
- Prove [postfix source-to-Linux compilation](docs/RATTLE-THIRTEENTH-REVIEW.md) and benchmark both output modes against Rattle on 363 inputs.
- Add [two independent ELF encoders and production artifact checks](docs/RATTLE-TWELFTH-REVIEW.md) for the postfix expression example.
- Prove [decimal expression executables](docs/RATTLE-ELEVENTH-REVIEW.md) against the upstream x86 Linux process model and compare nine complete files with Rattle `exprc`.
- Add [bounded byte-level stack simulation and checked result writes](docs/RATTLE-TENTH-REVIEW.md) to the expression example and compare both compilers on the executable x86 model.

## Rattle comparison experiments (2026-12-19)

- Check the [x86-64 expression compiler](docs/RATTLE-NINTH-REVIEW.md) against Lean byte and signed-output models and compare its executable results and input costs with upstream Rattle exprc.
- Add a [postfix compiler written in SEMAPRAX](docs/RATTLE-EIGHTH-REVIEW.md), Lean models, finite grammar checks, three-engine replay and measured compact trace reconstruction.
- Add [read-only Project target decisions, checkout audits and ELF and Mach-O metadata readers](docs/RATTLE-SEVENTH-REVIEW.md), correct the OCI family in the manifest guide and measure matrix response costs.
- Add [bounded check pages and per-code diagnostic retrieval](docs/RATTLE-SIXTH-REVIEW.md), preserve check and build terminal fields and require each named test in the focused OPT workflow.
- Add [portable Project formatting previews and Unicode review](docs/RATTLE-FIFTH-REVIEW.md), targeted lexer help and independent cross-root reconstruction checks.
- Keep unusual identities intact in query rows and Markdown, authenticate commented Project queries and add [bounded multi-edit previews and variant replay](docs/RATTLE-FOURTH-REVIEW.md).
- Add [formatter edit previews, staging checks and diagnostic escaping](docs/RATTLE-THIRD-REVIEW.md), a scalar contract compatibility reviewer and exact per-density token comparisons.
- Add [compact law delivery and restart](docs/RATTLE-SECOND-REVIEW.md), opt-in model pages, a UTF-16 position index and focused checks for result constraints, grammar and build reproducibility.
- Compare strictly replayed law snapshots, check guarded scalar calls and reuse opaque caller obligations after rechecking edited callees.
- Add a source evaluator and read-only review tools for contract changes, foreign assumptions, target effects, diagnostic examples and complete model request costs.
- Record local countdown, list, scalar Wasm, proof search and workspace feedback experiments. The [evidence table](docs/RATTLE-OPT-V1.md) lists open checks and limits. Defaults remain unchanged.

## Standalone semantic patches and Web output (2026-11-16)

- Index while loops, ordinary method calls, match guards and refutable patterns during semantic patch preflight. Rewrite verified field assignment targets and ordinary calls inside class methods, and locate resource return types after the outer parameter list.
- Require a real immediate parent for legacy Web output. Roll back files owned by a failed build so the same output path can be retried, preserving the original diagnostic.

## Finite Bytes iterator support in the import-free Wasm provider (2026-11-14)

- Replay reachable Vec construction demand before selecting a fixed Bytes iterator table. Exercise both continue sites, break, return and failure reentry through the existing provider ABI. Verify settlement at 32 allocations and 2,097,152 payload bytes.

## Exact bounded-divisor decimal arithmetic (2026-11-08)

- Use digit-wise i64 remainder arithmetic in `std.int.decimal.divide` for canonical divisors at most 922337203685477580, without narrowing the dividend. Retain the original arbitrary-divisor implementation, public identities, contracts and target inventory. Add threshold, fallback and quotient-zero controls plus native O0/O2 checks for 33,000- and 65,536-digit dividends. This does not adopt the library in the frozen LogLens application or establish a token/cost advantage.

## Payer-independent replay work (2026-10-30)

- Retire the ActiveBuilder-only paired weighted comparison from production. It debited its own traversal work instead of the canonical comparator's, so the same program's observable work depended on the payer; every payer now runs the canonical comparator. The proof stays compiled for its tests.
- Paid flat successor targets no longer debit promotion, search or insertion work that the legacy tree route never debited. A flat list holds at most eight targets before moving to the ordered tree, so unpaid insertion shifting stays constant per target.

## Workspace graph builder ceiling and replay scratch ledger (2026-10-29)

- Debit whole-program cleanup replay scratch from a detached per-program ledger instead of settling it cumulatively into the Workspace Semantic Graph builder ledger. The ordinary payer, every per-allocation charge and the `SPX-H006` refusal are unchanged; the ledger is 4 GiB because the charges are cumulative requests (3.6 GB for the unfactored ShiftSim schedule) and replay stays bounded by `MAX_REPLAY_WORK_UNITS`.
- Give the construction-phase ordinary renewal directory its own 4,000,000-unit work allowance instead of the 1,000,000-unit helper lookup remainder, which the 72-member `std/pattern` linked test program exceeded.
- Raise `MAX_BUILDER_BYTES` (`SPX-G171`) from 67,108,864 to 134,217,728 bytes: `std/pattern`, `catalog-normalizer` and the Catalog scoped-record successor exceed 64 MiB without replay scratch, and the ShiftSim typed starter needs 133,282,152 bytes.

## Schema-less function rename capture refusal (2026-10-28)

- Refuse schema-less function renames, single-file and Project, that would retarget a call to or from a same-named local value as `SPX-G111`, leaving source unchanged on refusal. A single-file rename must also start from a resolvable base; a Project rename compares the resolved HIR of every Project module. Renames without capture and v2/v3 patches are unaffected.

## Legacy Web import admission (2026-10-28)

- Refuse legacy `build --target web` modules whose host imports the generated browser loader does not supply, such as the unversioned `env.spx_vec_*` Vec imports, with `SPX-W131` before creating output, and stop leaving an empty output directory when emission fails.

## SPX-I301 output parent diagnostics (2026-10-28)

- Name the rejected output parent in SPX-I301 for native, Web package and explicit Project outputs, identify symbolic links with their resolved output path, and hint to create a missing parent, keeping the real non-reparse parent policy. Control characters in the named paths are escaped so a hostile file name cannot forge diagnostic lines.

## Replay and loan scratch allocation (2026-10-27)

- Reduce transient replay history, continuation, path-join, and loan-directory allocation while preserving complete checked HIR, canonical plans, diagnostics, work limits, and independent comparisons. Keep the original allocation and failure controls and add full prior-producer comparisons for the changed storage paths.

## Canonical source-history serialization (2026-10-26)

- Serialize complete canonical source-history metadata with borrowed field ordering and direct printable-ASCII output. Retain the full sorted large-object and serde escaping paths, every field and source check, with complete original-encoder and hostile-input regressions.

## Paired-proof state transfer (2026-10-26)

- Move each complete weighted state into the visited directory after its last borrow, avoiding both component clones. Preserve labels, multiplicities, sorted lookup, logical work, payer authentication and the original backing reservation frontier.
- Retain the complete prior implementation and its original hostile and byte/work-cut tests alongside an exact actual-type charge and allocation comparison. Builder, replay and loan limits and all public IR fields remain unchanged.

## Lexical replay, scope joins and path reuse (#944, #945, #937, #943)

- Fund one fixed selector in the ordinary lexical receiver and omit only unused
  committed-key and expected-key insertions. Keep both directory constructors,
  fees, complete fact iteration and all later certificate/path checks. Withdraw
  the earlier unreachable retained-receiver candidate and preserve its source.
- Reuse the existing scope candidate index while filtering reached roots,
  removing a second collected tree. Complete predecessors, source inverses and
  owning refusal/allocation controls remain; grouped qualification is pending.
- Fund the proof-only trailing-path reuse probe through its first reservation
  after its original work debit. Cold paths avoid the heavy eligibility frame;
  original fees and refusal priority remain. Runtime qualification is pending.

## Recursive flag query allocation (2026-10-26)

- Compute recursive ownership flags without constructing discarded record and variant layout strings. Childless builtin queries project the existing complete facts directly; the full TypeFacts API, public IR fields and independent owned classifiers remain unchanged.
- Fund the paid receiver's actual temporary controls through its existing caller ledger. Preserve cache precedence, malformed-type verdicts and all builder/work/loan limits, with complete old-oracle, exact/short/zero-payer and allocation/drop regression controls.

## Receiving and merged-source repair batch (#941)

- Author invocation-held status receiver outputs with one terminal error
  destination, replacing absent outer Diagnostic return transports while
  retaining complete original controllers and fresh validation. Whole-invoice,
  resource, Drop and genuine application controls await the grouped check.
- Restore exact match diagnostics and repair source bindings and test fixtures
  while preserving their workloads, full predecessors and existing limits.
- Add an explicit source-custody metadata successor for a newly compiled owner
  (#942), retaining the complete old row and readers. Python/Rust controls await
  the grouped check; source publication is not application performance evidence.

## Direct terminal source moves (#939)

- Run exact Place roots without constructing temporary source-move directories,
  preserving every original check, payment and failed-scope publication rule.
- Retain the complete immediate producer and source inverses; full-caller net,
  refusal, cold/tiny and Drop controls are authored and await qualification.

## Private ordered moved-place scope joins (#936)

- Replace temporary owned key sets with separately funded ordered borrowed
  cursors, preserving final maps, availability joins and all other builders.
- Retain full immediate producer/payer and source inverses; authored whole
  caller gains, cold loss and resource-frontier controls remain unqualified.

## Complete constructor source bindings (2026-10-25)

- Authenticate current constructor sources before selecting complete historical cost, capacity and value-owner inputs; retain the original inverse recipes and whole-source comparisons.
- Restore exact formatter-only spelling in scalar and call-carrier source checks without changing their implementations or type assertions.
- Reuse authenticated metadata during registered-file reads while retaining fresh physical, compiled, archive and fragment checks and the complete old reader. Refresh the two stale documentation and inventory current-source records.

## Bounded repeated source-view labels (2026-10-25)

- Source-only OPT#934: add closed V18 typed fragment-reference transport with unchanged page/program caps and complete older codec routes; focused controls await combined qualification.

- Encode repeated packed view labels through a bounded V11 dictionary while retaining every old source row, view, unknown field and fragment edge. Keep the 262144-byte wire cap and bound aggregate materialized label bytes before copying.
- Preserve the complete V10 decoder and all older codec controls; authenticate the whole restored page before ordinary source admission.

## Projection identity and explicit-visibility controls (2026-10-25)

- Measure the authored identity-copy slope separately from the full base-prelude contribution, using the real prelude AST producer and retaining the original whole-cost failure as a negative control.
- Exercise empty private-layout scratch with complete, explicitly imported provider types; retain the original incomplete-visibility fixture and its paid-backing failure.
- Preserve all five original prelude source images and every existing inverse step while binding complete intervening current source images.

## Complete replay-prefix source coverage (2026-10-25)

- Join the compact replay-prefix helper and its tests into all three source inventories that already bind the prefix root. Keep the complete existing inventories and their assertions; do not change the frozen coverage allowances.

## Default builder refusal text and diagnostic controls (2026-10-25)

- Keep the complete default-limit G171 message available without allocating when its formatter is exhausted; retain the original formatter debit and sticky refusal.
- Calibrate selected-call diagnostic costs from the actual refused ledger state, retaining the complete original fresh-ledger test as an exact negative control.
- Extend the diagnostic source inverse with the complete intervening source image while preserving its original recipe and frozen source.

## Development notes

- Reuse cleared invocation-local status and cleanup projection backing, move owned loan materializer payloads with exact retained capacity, join validated lexical witnesses directly, and select prepaid binding-free name roots; retain complete predecessor paths, diagnostics, resource limits, and source-bound regression controls.
- Share repeated source-inverse payloads and closed source-path prefixes, and elide redundant row wrappers, while retaining complete legacy readers, unknown metadata, and existing bounds.
- Prepay branch-sort frames and certified scalar comparison capture, retain complete fallback and historical executables, and encode known source-row fields losslessly within the existing custody limits.
- Fund immutable Oracle pointer comparisons and Oracle-local reached backing independently, preserving ordinary and Legacy routes, depth limits, sticky refusal, and complete old constructors.
- Repair retained-forecast boundary fixtures, historical equation domains, test-module paths, and exact source-view acquisition.

- Add constructor-covered forecast retention and later-validation scratch reuse, preserving the complete fallback when coverage does not apply.

## Fitting scalar cleanup comparison (2026-10-24)

- Prepay both ordinary builder selectors before their new call/header/result/error-probe receivers form, including tiny nonselection. Preserve the upstream 128-path builder crossover and apply the 32-status fitting selector only after nonselection; other payers retain the original route.

- Add a separately prepaid comparison selector for already admitted ordinary builder functions with at least 32 checked statuses and no owning entry state, retaining structural validation, both complete observation languages, paired proof and canonical fallback.
- Preserve original size/work admission, held skeleton reservations, tiny-function enumeration and independent test controls. Add fitting scalar, malformed/schema/CFG, exact/short, sticky-refusal, foreign-payer and full Drop regressions; this source checkpoint has not executed the new tests or established application-budget improvement.

## Held replay states and checked native byte reads (2026-10-24)

- Restore the original parent-view source gate by binding the complete current initial-report builder and retaining its exact frozen parent image.
- Reuse boxed ownership states across singleton cleanup edges while preserving the complete by-value edge helper, multi-state replay and per-transfer owning transport charges.
- Reuse the UTF-8 validation of a direct immutable String-as-Str local during native byte reads. Producers and foreign or aliased views retain full validation; Unicode, NUL, unsigned bounds and cleanup behavior are unchanged.

## Ordinary builder factored crossover (2026-10-24)

- Select complete factored comparison above 128 paths for ordinary owned and Copy functions, preserving the original selected/reference routes, structural admission, 4096-path native oracle window, and public byte/work limits.
- Recover six original collection and nested-response regressions locally, including the 256-row independent wire oracle, without changing generated source or fixture bounds. Larger application failures remain under investigation.

## Paired weighted verifier comparison (2026-10-24)

- Compare ordinary HIR and cleanup observation languages synchronously, retaining full label values, checked multiplicities, original admission and canonical fallback. Acquire scratch and bound primitive receiving frames before use; keep owning returns separately paid.
- Add complete legacy-comparison, byte/work-cut, Unicode/NUL, overflow, allocation/drop and foreign-ledger controls. The original service and larger application budget failures remain separate work.

## Offline registry SDK setup repair (2026-10-23)

## Historical expression-fact source entries

- Preserve complete receiving and case-proof source comparisons across profiling and authenticated source-reader changes; reject drifted and already-old inverse inputs.

- Fetch the frozen RI-06 Url SDK dependency closure during CI setup, before its locked offline build. Preserve the generated package manifest, historical lockfile and physical owner/view checks.

## Compiler cursor and source-entry accounting repairs (2026-10-23)

- Grow each function's type cursor only as needed, preserving the 514-slot depth limit, existing work account, exact allocation checks and sticky refusal. Charge new selector and growth receivers independently.
- Preserve complete predecessor cursor code and historical source guards; authenticate the whole current source before applying its exact inverse.
- Include the directory's frozen-lookup receiving slots and setup work in exact return-operand regressions, with an independent owning-type layout check.
- Keep the original 885 source proof while passing current bytes to current-root prefix entry APIs; select the existing Previous16c input domain for the A3 arena fixture.

## Verifier refusal corpus and historical operator control (2026-10-23)

- Preserve the recursive oracle's original results for nine exact malformed scalar fixtures while requiring current refusal and independently pinned complete diagnostics.
- Authenticate the complete saved operator receiver before reversing its later verifier lifetime and formatting adaptations; retain the exact historical image and reject truncated or drifted source.
- Preserve the frozen operator image byte for byte under Windows Git checkout; reproduce and reject the original CRLF conversion with real Git filters.

## Tokio I/O safety dependency repair (2026-10-23)

- Pin both public and full-host `new` help shapes in the standalone CLI integration regression, matching the existing qualified help contract.

- Pin Tokio 1.53.3 in active manifests, generated consumers and lockfiles to address RUSTSEC-2026-0386. Preserve historical evidence locks and all unrelated locked packages.

- Reuse held stream-command identities, borrowed invariant keys, and closed list/iterator/Option/Result/cleanup identities without changing wire text or admission order.
- Preserve complete joined source-custody histories within the fixed metadata page limit through canonical V10 archive-prefix references.
- Reuse closed compiler declaration identities and fund dynamic sort-key identity backing through its existing payer, preserving wire identities and diagnostic precedence.
- Add optional fixed-storage captures of exclusive resolved-core debits alongside the existing inclusive phase observations, retaining compiler budgets and complete historical source checks.

## Ownership traversal setup and incoming state reuse (#913, #914, 2026-10-22)

- Skip source-move traversal setup for the existing inert root shapes after
  funded dispatch, retaining the complete predecessor and propagating paths.
- Retain singleton incoming ownership states and transfer their existing boxes
  across continuations; preserve sorted multi-state joins and explicit growth
  funding. Focused execution and unchanged application qualification are pending.

## Factored HIR scratch release (#903, 2026-10-22)

- Release the completed DAG memo and HIR paths before plan construction, retaining
  owned automaton observations and all prior debits. Fund both new explicit
  release transports; independent source, result, refusal-frontier and complete
  Drop controls await the combined focused run. No peak-saving claim is made.

## HIR continuation backing reuse (#912, 2026-10-22)

- Reuse drained typed continuation directories across ordinary functions and
  contracts in one immutable validation invocation. Retain fresh generic and
  nested-guard backing, exact publication, the original growth payer and full
  independent predecessor controls. Focused execution qualification is pending.

## CI reservation transport and append-only label maps (2026-10-23)

- Skip continuation-allocation queries when their complete receiving cost exceeds the greatest possible backing saving; retain exact path/work behavior and independently prepaid short-copy controls.
- Avoid temporary cleanup traversal vectors for ordinary `i64` and `bool` probes; preserve their classifier results and complete owned-type fallback.
- Normalize ordinary Windows starter-input parent paths to their lexical verbatim spelling before the strict held open; retain symlink refusal, byte bounds and the original-path identity recheck.
- Carry the native owned-data provider's complete upfront HIR validation through independent descriptor replay, call-index rebuilding and emission using one sealed immutable receipt; retain raw-builder validation, sticky refusal and foreign-program/profile refusals. Render required provider text above the existing wrapper floor in a settling child account, discarding any refused partial output.
- Arm the test-only byte-traversal refusal recorder only inside its actual heap observation; ordinary bounded calls keep their original refusal, while exact/one-short heap and unwind controls remain enforced.
- Refresh both browser graph pins from complete hosted Linux 1.88 captures at `909f0a4763`; verify the complete previous graphs differ only in accounting bytes and their digests. Keep a separate exact native Rust 1.97 receipt, with one-byte billing, semantic, role and boundary drift refusals; the hosted browser profile remains the default.
- Retain one paid frame for the nonrecursive HIR flat-path probe, with sticky authentication before every original work event. Preserve the complete prior producer and exact reservation, floor, work-cut and lent-work controls.
- Keep the fixed replay error identity implicit while preserving all diagnostic fields and message ownership. Compress repeated source pins through exact references to the immutable predecessor; all source fields and existing bounds remain unchanged.
- Reduce active canonical and PLAN payment transport to compact byte failures while preserving complete diagnostics, canonical output, work limits and allocation ownership.
- Fund fresh append-only label maps with a pinned B-tree occupancy bound and a leaf upper for the first allocation, checked against actual allocations at every prefix and split boundaries. The compiler accounting limits are unchanged.
- Preserve every prior source role, complete source view and ordered raw inventory; join the new children into all existing source-coverage readers.

## CI source-view boundary repair (2026-10-20)

- Complete document metadata and navigation; bind named historical snapshots to their original link locations with exact-byte registration.

- Restore the qualified full-host new grammar in standalone help and exact Project profile guidance; command authority is unchanged.

- CI source frames: retain the original closed proof domains and size bounds, acquire exact registered views from fresh current channels, and complete the original eleven-step receiver recipe before its unchanged inverse checks.

- CI source custody: authenticate complete current source channels before composing historical inverses; restore the active legacy nominal constructor independently of the funded cell path. Retain all original inverse rows, digests and resource bounds.

- Select each historical receiver’s exact authenticated input namespace before its unchanged whole-source inverse; retain current-byte and foreign-stage refusals.

## CI repair: portable evidence and current report contracts

- Preserve all 180 extensionless content-addressed evidence images byte for
  byte under Windows Git checkout instead of applying CRLF conversion.
- Place the complete source-format inverse before its test module so the
  existing warnings-as-errors Clippy gate accepts it without a lint exception.
- Refresh both browser graph known answers from authenticated full Linux 1.88
  graphs at 23b2f293789; retain the original rename and artifact assertions.
- Report the actual pinned wasmparser 0.261.0 validator in both target-evidence
  and Project candidate metadata. Retain the exact historical 0.256.0 report,
  capsule and receipt reconstruction and hashes.

## CI repair: retain the complete relocated source prefix

- Move the already audited JSON codec probe next to its original route-debits
  parent in both physical raw inventories. Preserve every fragment and count,
  all original prefix assertions, and the source-role/hostile controls.

## CI repair: preserve requested source views before older projections

- Restore the complete flat cleanup-plan verifier as the ordinary default.
  Keep the unqualified immutable-history optimization behind explicit scoped
  unit-test selection; preserve its full producer, comparison and refusal
  controls. This removes excessive history-comparison debit on ordinary I/O
  and library projects without changing graph limits or semantic validation.

- Keep historical compiled-source acquisition on its exact authenticated view before applying a Clippy predecessor, preserving the nondelegating membership boundary and all physical/compiled/archive equality checks.
- Register the already existing frontier-test source as an additive compiled overlay subject with its complete original 54-row-table view; retain all prior 543 subjects, order, views, classifications, caps and hostile controls.
- Refresh the same nine FINAL6 owner identities for the observation-storage repair without rerunning a completed source publisher.

## CI repair: keep dormant diagnostic buffers out of Linux thread storage

- Move the unchanged 4096-event frontier trace and 128-row pair census to lazily prepared backing. Linux includes static TLS in a thread's allocation; these dormant test arrays consumed more than the 128 KiB low-stack regression requested. Prepare observation backing before allocation measurement, retain every capacity and counter, and keep the original constructor and exact 512-depth validation on the small thread.

- Rebind the Native Rust JSON allocation audit to the already locked serde_json 1.0.154 after verifying the unchanged string scratch and owned-value allocation paths.
- Retain the explicitly selected macOS SDK in cleared native fixture environments so the real Apple Clang can resolve its standard headers.
- Authenticate the exact inventory and clone-source formatting successors before replaying their unchanged whole-source audit inverses.
- Compare complete immutable cleanup-history segments in one receiver loop while retaining every original validation, work request and resource ceiling.
- Reuse closed compiler declaration identities and fund dynamic sort-key identity backing through its existing payer, preserving wire identities and diagnostic precedence.
- Add optional fixed-storage captures of exclusive resolved-core debits alongside the existing inclusive phase observations, retaining compiler budgets and complete historical source checks.
- Fix test source restoration so a rejected input cannot poison the shared cache or cascade into unrelated source-audit failures.
- Avoid the recursive type-copy census cursor for one- and two-leaf nominal metadata. Pay the exact argument-vector backing before cloning; retain sticky refusal and the complete recursive, callable, wide-type and depth-bound fallback.
- Source-only OPT #897 adds four explicit decode-only owned request codec profiles; unchanged full generators feed a closed source projection before whole ordinary candidate validation. Full profiles, decoder semantics, caps and existing application cohorts remain unchanged; executable qualification and net-cost measurements are pending.
- Factor decimal loop decisions into scalar helpers and stop comparison at the first unequal digit so the complete ordinary project fits its unchanged graph budget. Preserve all eight supported APIs, every original contract and conformance case; add lazy-admission, early-difference and exhausted-cursor regressions.
- Refresh both browser graph known answers from the actual 4872530969 Linux compiler capture after fused fallback pricing. Preserve every input, revision, assertion and non-budget graph byte; retain the original graph and source limits.
- Fuse fallback PLAN comparison readers with plain immutable loans, retaining every work request and full HIR validation. Independently invoice every removed transport and remaining payload; preserve all prior physical, diagnostic and source-drift controls and graph limits.
- Refresh the two browser graph known answers from the exact hosted 31eaf2f541 capture, preserving every non-budget wire byte and assertion. Add a manually dispatched macOS compiler build artifact for bounded local diagnosis without large local Rust builds; retain all existing CI gates and resource limits.
- Correct the paired-tail negative-case regression to require complete evidence only for the valid comparison, and explicitly require incomplete evidence for each rejected input while retaining exact diagnostics and every work cut.
- Exclude historical private interop crate and implementation snapshots from the public Cargo package; retain the existing package-inventory assertions and repository evidence.
- Fuse paired PLAN tail comparisons after both validated history chains end, retaining exact work refusals and the independent HIR check. Fund every remaining borrowed payload and primitive site; keep all prior hostile, physical-frontier and source controls and the unchanged graph budget.
- Add an explicitly dispatched, observation-only JSON codec authentication-prefix ledger capture using the original native fixture inputs and unchanged budgets. Preserve its selected failure and all existing CI, native, derivation, allocation and backend gates; this diagnostic is not application qualification.
- Keep the concrete Take<Repeat<()>> driver test Clippy-clean by naming the zero-sized Repeat value before take. Preserve its exact type, zero-allocation and Drop assertions, runtime implementation, tariffs and every previous source control.
- Reuse validated PLAN link slices within sorting pairs and replay immutable runs through a closed unit-only driver. Pay all new view/constructor/transport roles; preserve exact original work failures, owned cleanup, independent final HIR comparison, every predecessor control and all limits. Full hosted qualification remains required.
- Replay identical immutable PLAN runs with the exact original work/error sequence while paying numeric loop carriers and publishing private borrowed cursor metadata only after success. Preserve owned Drop, reference counts, independent HIR comparison, all old controls and unchanged limits. Full hosted qualification remains required.
- Advance identical next immutable PLAN segments directly across loaded empty boundaries, including one-item segments, while retaining every original left/right work request and fallback. Pay all lookahead and transition payloads plus eleven primitive sites; preserve existing limits, full HIR comparison and older controls. Hosted qualification remains required.
- Advance proven identical immutable PLAN segment observations without rebuilding paired observation payloads; pay every new selector and retained identity, preserve original work/refusal order and independent HIR comparison. Extend comparison census coverage without new cells or larger limits. Full hosted qualification remains required.
- Attribute the reachable PLAN primitive bank to the existing owner census and capture settled STD-08 preparation data after an owning CI failure. Preserve all thirteen categories, every original counter/refusal case, the full application gate and its failure; the diagnostic is not qualification.
- Fund only reachable ordinary PLAN cursor primitive-site groups for zero/one-path comparisons, after paying the full owner and selector; preserve all twenty headers on larger sets, every dynamic payload debit and complete old controls. Bounded body comparisons pass; full compiler, physical and application qualification remain pending.
- Select the fully paid inline clone for short two-edge plan histories whose maximum possible backing saving cannot cover the direct query and call receivers. Preserve complete prior enumerators, work/refusal/Drop controls and all compiler limits; focused runtime and application qualification remain pending.

- OPT #888: author paired PLAN bare-reference consumption with complete immediate886 controls and explicit cold/reference costs; qualification pending.
- OPT #895: source-only private starter codec regeneration compares full unverified drafts before one ordinary checked codec candidate; public replay and the final activated build remain complete. Qualification and net-cost measurement are pending.
- Correct the native Rust SDK disposal-frame layout pin to the measured 48-byte closed-tag layout; keep exact assertions and size-based ledger accounting. Full hosted qualification remains pending.
- Source-only #890 reuses complete ordinary HIR validation over the same immutable native emission borrow when building resource ABI descriptors. Raw builders and selected receiving validation remain intact; whole previous emission, hostile diagnostic, invocation-count and carrier-layout controls are authored. Compilation, runtime, measured cost and application-fit qualification remain pending.

- Preserve the historical native resolved-disposal frame layout while checking the current ID-dependent frame through complete typed witnesses; runtime qualification is pending.
- Source-only #785 replaces workspace root-identity temporary String/Arc construction with a lifetime-bound text view while retaining its original debit, sticky/floor and empty/G173 behavior. Complete old helper/callers, source inverses and physical/Drop controls are authored; compilation and runtime qualification remain pending.
- Align hosted contract action pins with the pinned workflow revision and trace the failing Component test on its original hosted feature profile while retaining the owning gate failure.
- Fix Rust 1.88 module namespace compatibility and refresh standalone project dependency locks after root dependency updates. Keep historical evidence and named lock fixtures outside runnable-project lock discovery, with workflow coverage retained.
- Source-only #884 places ordinary canonical successor traversal in its actual frame-loop activation with separate atomic cold/warm primitive banks; complete immediate controls and focused six-field/Drop/census owners remain compiled. No build, measured gain, or application-fit qualification is claimed.
- Source-only #837 gives standalone starter options an explicit full-host recovery command and routes incomplete full-host starter requests to their exact grammar before file acquisition; owning regressions are authored, execution remains pending.
- Source-only #881 replaces borrowed path/call and owned-row binary-search callback/compound-result transports with a real local scalar owner, retaining complete old producers and dynamic payload payments. Fixed diagnostic census and matched frontier/Drop controls are authored; compilation and measured outcomes remain pending.
- Source-only #879 funds the direct generic branch-copy ABI at its caller and bounds lexical continuation edges before choosing backing; complete prior producers and unchanged arithmetic/frontier assertions remain compiled. Runtime and cost qualification are pending.
- Source-only #875 separates the unchanged unadmitted owned-Option residual fixture into an exact T218 control so the admitted owned/Result/scalar history corpus can reach both original comparison algorithms. Qualification is pending.
- Source-only #859 restores independent body diagnostics after authenticated concrete-record shape refusals; other rejected-storage routes retain their prior early return. Focused qualification is pending.
<!-- OPT874 source candidate: bind direct selected singleton setup identity and preflight test adapters before payment; preserve complete old producers and failure controls, qualification pending. -->
- Authored the OPT877 ordinary enumerated HIR immutable-prefix source candidate,
  with dedicated free-work sequence construction, full-content comparison on
  both PLAN routes and independent old/source/physical owners. Compilation,
  runtime qualification and application gains remain pending.
- Add a private ordinary PLAN history candidate with immutable numeric-link
  segments and prepaid forward comparison against the unchanged HIR multiset.
  Complete flat predecessors and refusal/teardown controls remain compiled;
  focused runtime and application qualification are pending (OPT875).
- Revise selected successor routing to the existing paid tree walk while
  retaining arena interning, ordinary singleton production and the Oracle
  directory. Preserve the original exact-work gate and complete prior methods;
  focused qualification is pending (OPT876).
- Source-only ordinary singleton successor production bypasses the temporary label directory for zero/one movements, with explicit receiving/work charges and complete old, fallback, refusal and whole-Drop controls; focused compilation and application cost qualification remain pending.
- Source-only #785 removes owned identity reconstruction from closed Vec, Box and stdin inspection producers, retaining exact old receiver algorithms and hostile/whole-Drop controls; focused qualification remains pending.
- Source-only #785 reuses the current declaration-index identity at generic inference and call-signature target sites; original payer, full old construction controls and application measurement obligations remain. Focused qualification is pending.
- Compose paid flat multi-target successors with the retained inline singleton
  path in both canonical receiving families (OPT870). Acquire real promotion,
  search, shift, growth and sharing receivers; retain complete legacy and
  immediate production controls. Source-only; focused qualification and actual
  application cost comparisons remain pending, including unfavorable cases.
- Author a source-only ordinary first-sibling prefix/suffix fusion candidate.
  Replaced split/iterator receiving roles fund one eligibility probe under the
  unchanged charge; eligible paths allocate the final backing once after the
  original extension work. Complete frozen/current owner and refusal controls
  await the parent batch. No application-fit or measured-gain claim is made.
- Split oversized joined custody metadata only at whole ordered rows, keeping
  the original sealed-reader cap and assertions. Fixed source dispatch opens one
  authenticated part; source controls preserve the complete logical table.
- Preserve complete raw Main043 guards when several additive include runs share
  a physical line. Tokenized insertion checks retain all original bytes, limits,
  and old controls; hostile edits and whole-source restoration are source-tested.
- Repair the complete first production Clippy cohort for private #847. Keep
  compatibility receivers test-compiled, narrow source-verifier visibility, and
  fund the diagnostic-prefix/body-owner context before formation. Focused
  compiled and runtime qualification remain pending.
- Private #847 propagates byte-only source stops with their exact diagnostic
  prefix through the actual owner route. A prepaid fixed abort slot retains
  refusal ownership without allocating after refusal; specialization views are
  acquired before formation. Invariant-bearing inputs preselect the complete
  owning producer, with an explicit bypass backstop. Ordinary checked reuse
  retains raw pointer-width scans. Focused execution and renamed producer
  qualification remain pending; no measured-gain claim is made.
- Private #847 lends frozen cells into declaration-index construction and gives
  invariant-pass cell acquisition the real invocation allocation/refusal owner.
  Structural effective-name queries avoid wide temporary views; raw byte-proof
  entry, assignment and transitive lookup exclude borrowed aliases, retaining
  the complete Bytes-alias owning fallback. New controls await focused parent
  execution; remaining receiving/materialization boundaries keep rename
  admission closed, with no measured-gain or completion claim.
- Continue private #847 with borrowed body-template/origin/contract receivers
  and a class-declaration pointer in the frozen capacity tuple, preserving its
  exact class name and method suffix. Add old/current target-layout and class
  identity controls. Runtime/layout results and the remaining physical owners
  are pending; renamed producer admission remains closed.
- Private #847 HIR receivers now lend current and target presentations from
  the verifier inventory on the paid ordinary-source route, with independent
  inventory/AST lifetimes and preserved global/class-method order. Genuine
  invariant materialization copies the effective name once. Compatibility owned
  inventories, invariant physical owners, remaining proof copies and focused
  qualification are still pending; renamed admission stays closed.
- Continue private #847 by borrowing the verifier current cell independently
  from AST recovery, lending frozen call targets/signatures through frames, and
  borrowing generic-inference and Vec/Box classifier receivers. Renamed admission
  and measured-gain claims remain closed pending the remaining HIR and ownership
  boundaries and focused qualification.
- Private #847 source checkpoint migrates effective function names and lends
  immutable capacity cells through unchanged declaration maps on the real byte
  owner. Renamed producer admission remains closed pending current/target/frame
  and HIR borrowing, exact receiving owners and focused qualification. No gain
  or feature-completion claim is made.
- Source-only #831 cold terminal singleton receiving and deferred empty-memo payload promotion; complete old receivers and strict width0..4 gates retained, actual qualification pending.
- Admit only the exact owned-clone setup work in compact residual floor controls,
  retaining the complete zero-funded refusal and all target checks; qualification pending.
<!-- OPT831 source checkpoint: closure-specific duplicate refusal owner and inner id Result removed; unchanged strict qualification pending, no measured gain claimed. -->

- Source-only #781 followup gives paid Session reference coverage closed semantic
  receipts and per-actual-call reference-coverage receiving on its existing
  ledger. Complete old producers remain; runtime qualification and the remaining
  dynamic validator families are pending.
<!-- Source-only #833: invocation-owned identifier census scratch reuse across
     distinct cold callers; full old receiver retained; qualification pending. -->
- Add a source-only JSON codec retained-input receipt candidate: exact held originals, resolved source inventory and two same-process retained-revision derivations; binary binding, host adoption and executable qualification remain pending.
# Changelog

- Reuse a paid status diagnostic receiving cell on wide ordinary builder validation, retaining every original producer, identity, invocation and failure check; restore complete ordered source-audit coverage.

- Keep warm canonical Memo rejection ahead of the poisoned payer, and remove
  query slice coercions and miss indexing through borrowed Vec/Zip receiving.
  Complete old controls and strict paid-reduction gate remain; NEXT qualification
  and actual application effects are pending.

- Preserve Main043 as an independent complete 75-input live source-audit domain and 14-control historical helper, alongside the unchanged nine a82e tables and five-proof helper. Keep incoming CI diagnostics and all original snapshots; joined Rust qualification remains pending.
- Add bounded exact-profile JSON task guidance from the paired ShiftSim specimen, including existing full-host assembly, native pure tests, complete input/dependency inventories and exact signatures. Existing task pages remain; ordinary admission and execution qualification are pending, with no measured agent-cost claim.
- Track completeness for every formatted checked instance-key fragment, including zero-argument nominals and final rematerialization; calibrate floor refusals at the actual write frontier while retaining exact/short/zero, sticky retry, key-producer and Drop controls. Qualification remains pending.
- Fund ordinary skeleton constructor inventories before traversal scratch, clone payloads and tree insertion on the held ReplayBudget; preserve independent original collectors, all prefix-transfer controls and stable first-refusal propagation. Source-only qualification remains pending.

- Correct all 19 observed 67b production Clippy findings without weakening checks: retain test-only macro access, lazy terminal error formation, ordered funded branches and the exact eight-usize receiving layout. Runtime qualification remains pending.
- Port Main44 sequencing capacity to the lexical first active output work frontier with prepaid complete query controls, while retaining its complete independent implementation and original source domains. Report paid no-saving probes without refunds; combined execution qualification remains pending.

- Reconcile Main8a finished-path capacity, arbitrary final-suffix transfer and borrowed nominal context with lexical paid receiving; preserve original work-before-optional-payment priority and complete Main controls. Qualification and net application cost remain pending.

- Reconcile Main24 as an independent historical prefix probe/transfer receiver with all six current and five prior-wrapper controls; retain the shipping lexical single-successor transfer and exact path-array preflight.
- Emit bounded test-only public wire receipts in hosted CI so exact report digest failures carry complete bytes, while retaining all original hashes, fixtures, assertions and verdicts.

- Hold paid status insertion search scratch across ordinary builder rows, preserving full-key comparisons, AVL links, validation work and the original independent search receivers.

- Give the saved tail-move merger its own method name so it and the complete isolated-path reference compile together, preserving every original body and assertion.

- Refresh browser graph pins from complete hosted 3e66c0116 captures, restoring every previous wire byte and retaining all earlier source and rejection controls.

- Record opt-in test-only core retry mode, debit and refusal receipts while preserving the original attempt-count, quota, source and diagnostic controls.

- Reuse ordinary isolated lexical path backing after the original work charge, preserving every path and observation while paying new receiving frames and retaining all original fallback routes.

- Keep the original Copy-record reporting fixture as a successful complete-artifact parity control, and test exact legacy refusals using an explicitly unsupported proposal schema.

- Decline incomplete optional helper digests only on shared capture-work exhaustion, preserving complete receiver authentication, unsupported-body refusals, successful debits and existing limits.

- Distinguish borrowed-view failure checks from owned zero-byte cleanup in the byte traversal host, retaining strict report and ownership assertions.

- Attribute committed test-only builder debits to exclusive replay phases, retaining the ordinary ledger behavior, quota frontiers, and complete source controls.

- Retain the paid status insertion index for authenticated ordinary membership queries, requiring full-key equality and preserving original caps, fallback receivers, and complete source controls.

- Audit the complete private-layout module for projection purity while preserving every broader source input and rejecting missing owned or external module files.

- Reduce ordinary retained status-directory comparison work with a funded private insertion index; retain complete-key AVL results, existing caps and refusal controls.

- Capture a test-only replay work-refusal site in the unchanged production-core retry regression, retaining all limits, diagnostics, fixture selection and assertions.

- Bound continuing-branch clone capacity through the next fork and final terminal suffix, retaining the complete clone census and old fallback; rename a reserved fixture local while preserving its values and assertions.

- Bind primitive String-vector fixture byte arrays to named owners before borrowing, preserving every original value, output limit, backend and rejection assertion.

- Transfer already funded final-branch observation backing when a bounded terminal-chain probe proves it can hold every remaining observation, preserving original clone work, fallback receivers and source controls.

- Admit strictly checked primitive String-slot reads in nonallocating byte-helper proofs, avoid temporary type owners during slot inspection, and retain generic declaration-bound receipts at the rejected-storage frontier.

- Refresh browser graph pins from complete hosted 21abcda9b captures after the 4,707-byte cumulative builder-debit reduction, retaining every prior wire and source control.

- Compare paid non-latch exit region prefixes through fully funded borrowed ancestry state, retaining complete chain validation, original owning paths, limits and whole-source controls.

- Refresh browser graph pins from complete hosted 7d34f1269 captures, preserving every prior wire byte except the observed builder debit and self-digest, with all historical controls retained.

- Stop executable signature and pattern checks after invalid storage declarations, keeping all declaration refusals, admitted text records, and existing native-import diagnostic priority.

- Move complete factored target and label custody assertions into the test source-reader layer, keeping original entries, full assertion bodies, and historical inverses while preserving the HIR authority audit.

- Keep the complete nested traversal custody assertions in the test source-reader layer, preserving their original body and fail-closed inverses while keeping filesystem operations outside core HIR.

- Pass the installed macOS SDK explicitly when compiling native authority test executables with a scrubbed environment, so real system headers remain available.

- Use paid small continuation backing for standalone validation and the authenticated held status prefix for unobserved wide validation, retaining limits, complete original paths, and historical controls.

- Reuse one fully funded comparison state during ordinary expression-fact lookup, retaining complete byte ordering, original work events, legacy/selected/oracle routes and historical controls.

- Grow authenticated invocation-held continuation buffers as reached, funding complete replacements and retaining the original depth bound, fixed legacy constructor, work events and historical controls.

- Hold an authenticated exclusive status-directory prefix during paid construction, retaining original validation loops, work ceilings, physical controls and complete historical source proofs.

- Refresh browser pins from complete hosted 67107c7c5 graphs, preserving every prior byte except the exact builder bill and self-digest, with all historical controls retained.

- Resolve the outer-label comparison test through the production target module and reproduce its nested module layout in focused validation.

- Build paid canonical successor labels from borrowed keys and an exact target table, preserving weighted language comparison, legacy work and complete historical source proofs.

- Make the funded production census diagnostic constants available outside tests and scope its test imports precisely.

- Fund complete ordinary replay setup through its existing byte account, preserving legacy work, all finite physical controls and complete historical source proofs.

- Acquire test observer backing before activation instead of embedding large arrays in TLS, retaining all capacities, callbacks and physical allocation controls; report ELF TLS layouts in the unchanged low-stack diagnostic.

- Build paid factored successor weights directly in sorted vectors and move their backing into shared states, retaining checked multiplicity, the original unobserved work path and all historical source proofs.

- Capture bounded stopped-frame layouts and function prologues for the unchanged 128 KiB diagnostic case after constructor phase isolation still crashed.

- Select the complete factored verifier earlier for scalar path products, retaining original resource-bearing selection, every enumeration cross-check, all limits, and sticky comparison failures.

- Restore the fixed supplemental cursor for unobserved legacy replay so geometric relocation does not change its original work counters; retain every funded growth frontier and full before/current inventory assertion.

- Refresh browser graph pins from complete hosted 524a80bc9 captures after a 36,720-byte builder-bill reduction, preserving all earlier whole-wire, source, and tamper controls.

- Separate loan-plan presence, lexical validation and candidate construction into non-inlined stack phases, retaining the complete original planner and low-stack regression.

- Restore later allocation-test and provider inventory inputs through explicit whole-source custody, retaining original formatting hashes, all fourteen receiver proofs and complete historical source assertions.

- Fall back to complete fresh resolution before selecting an unaffordable checked-cache candidate, retaining original validation, residual charges and failed-attempt receipts.

- Avoid constructing the recursive type census for ordinary scalar clones while retaining the original fee controls, full compound fallback and sticky allocation authentication.

- Compact borrowed child traversal state without changing enumeration, work refusals or depth bounds, retaining the complete original cursor and low-stack constructor regression.

- Select existing inline String storage for private metered Core-Wasm stage builds, retaining unmetered public profile refusals and the original lexical fuel/cleanup parity fixture.

- Provision GDB explicitly for hosted low-stack diagnostics when the runner image does not include it.

- Allow manual capture of the unchanged low-stack case with the unit shard's compiler, feature unification and profile, independently of superseded CI runs.

- Preserve borrowed-root hostile census checks while applying nested freeze-loan assertions to local owned storage; separate nested test-ledger backing from production refusal allocations.

- Acquire the ordinary replay type-clone cursor only for payloads that can construct it, retaining owned backing charges, conservative recursive fallback and sticky payer authentication.

- Bind allocation release-order watches to the initial allocation lifetime, retaining duplicate/missing-free refusals when System reuses an address during DAG destruction.

- Require the checked agent-function boundary to reject forged match ownership while preserving the complete legacy mode-encoding assertions through the existing query serializer.

- Match the documented canonical function-brace layout in the 512-payload formatter golden, retaining its complete byte equality and unchanged scratch budget.

- Capture a bounded debugger trace from the exact current Linux unit executable after its owning shard fails, retaining the original low-stack test and failure result.

- Compose source-audit inverses through later module additions, preserving every original archive and fixed hash; authenticate both complete live source-reader successors before replaying their historical formatting controls.

- Use the contracted fixed construction cap for C++ package source replay while retaining the exact configured output-envelope limit.

- Reserve a proved sequencing minimum from the first active prefix, skipping intermediate path-vector backing while preserving the complete original loop, capacity, work, paid fallback and verification route.

- Preserve selected inner diagnostic help on scaffold validation failures and capture complete cold/warm cache wires after the owning CI shard fails.

- Preserve complete pre-site budget layout controls while explicitly checking the later sticky call-site pointer against the full current budget definition.

- Refresh browser graph pins from complete hosted 75b314f70 records after an observed 4,756-byte builder-bill decrease, preserving every prior whole-wire bridge and source control.

- Compare every private expression-path field explicitly in vector-reuse controls, retaining the production carrier's existing traits and all parity assertions.

- Clone ownership-classifier leaf types without acquiring a recursive census cursor, preserving sticky authentication and the full paid recursive fallback.

- Restore artifact-free release-blocking test jobs by removing failed-unit executable uploads and their unused collector.

- Reuse an already-owned same-capacity path vector for a single successor, funding the complete receiving frame and preserving original fallback, canonical fields, logical work, materializations and future growth under unchanged limits.

- Preserve the first HIR diagnostic before selecting lexical Copy-discard graph profiles, retaining current native-import and finite-composition guards after HIR authentication.

- Retain Mainf82 complete hosted browser records and prior bridges independently; keep current55e runner pins until the reconciled source receives fresh actual captures.

- Give direct compact-stage and branch-clone receiver fixtures their explicit post-preflight skeleton allowance while retaining zero/exact/short allocation accounts; preserve failed macOS CI unit executables with exact Cargo/commit/byte provenance for bounded replay on the external SSD.

- Classify imported nominal graph profiles with borrowed authenticated type context while retaining local declaration payloads, conservative frozen-profile guards, and the original imported-record v67 / Prelude v11 ProgramRoot gate.

- Bind historical arena, nominal and selected-session source controls directly to complete live inputs and extend exact inverses while preserving all original archives and hashes; bind both residual-box capacity additions to the complete original census.

- Keep archived private Rust implementation source outside the public Cargo package, and include the admitted current scaffold layout in the exact CLI help pin.

- Restore complete submodule text in source-locked native layout, HIR, workspace, CLI and routing audits without changing their assertions or coverage baseline.

- Acquire finished cleanup path capacity once and transfer a complete prefix to its final successor, preserving original receiver controls, logical work, order and unchanged builder limits.

- Refresh browser graph pins from complete hosted c11a63509 records after a measured 3,452-byte builder-bill reduction, preserving every previous compiled bridge and whole-wire control.

- Share the compiled cleanup predecessor between receiver controls and check constant allocation thresholds at compile time.

- Keep fallible prefix transfer in its existing cleanup receiver and fund a pure borrowed probe, retaining the complete shipped wrapper and its original tests.

- Source-only #781 adds complete paid status and selected scalar record/body receivers with closed semantic data, actual per-call same-ledger banks and independent prior drivers. Error-only dynamic controls are acquired only on that path. New frontiers and remaining inventory/certificate/schema/path diagnostics are explicit; executable qualification and end-to-end closure remain pending.

- Source-only #781 extends closed selected receipts to slot/region/leaf and flat-leaf/storage-index construction, with per-actual-call clone/vector/node receiving on the same ledger and complete independent old drivers. Earlier receiving frontiers and remaining inventory/status/certificate/path diagnostics are explicit; focused execution and transitive closure remain pending.

- Move 36 additional immutable test-only source-view JSON documents (2,612,409 unique bytes) behind a separate fixed authenticated runtime inventory; preserve live Rust snapshots, the original90 inventory and every predecessor assertion. Static transport reduction is not a measured memory claim.

- Prepare the source-only #848 bulk90 embedded/runtime comparison: fixed common transport modules, one active module selector, unchanged file-loader/hostile controls, exact arm source custody, and per-arm truthful authority metadata. No matched build or memory benefit is claimed.

- Source-only #781 followup routes the duplicated paid lexical/scalar driver
  profile and member guards through their existing prepaid receipt twins.
  Complete old drivers and report/ledger/Drop controls remain; transitive dynamic
  Session diagnostics remain open and qualification is pending.

- Source-only #853 compares retained generic instance identities against the exact canonical stream at five validation predicates, removing the encoded-tail and final temporary-ID buffers while retaining the complete argument-key traversal, duplicate/error order and allocating encoder. A one-use checked writer refuses silently truncated compound keys without changing ordinary sinks. New control frontiers remain required and sticky; qualification and application-fit claims are pending.

- Select the existing paid borrowed-alias producer on the first ordinary uncached core attempt, preserving cache/invariant fallbacks and the complete old/current Project source, graph and Image parity gate. The previous compact-only gate left successful small Projects on the owning fallback; qualification is pending.

- Source-only #851 admits exact capacity-witness control layouts before eligibility/length receivers and reserves optional String backing separately; preserve the complete Main receiver and all three original controls independently, with truthful paid-control spend on later backing refusal. Output, primary fields, sticky/floor behavior and limits remain; focused qualification is pending.

- Add bounded V6 checked task/profile pages with repeated complete prerequisites, exact imported declaration rows and deterministic continuation; preserve V5 cards and scaffold capsules, explicitly refuse unverified stdin JSON composition, and leave executable qualification and agent-cost improvement unclaimed.
- Reuse the already-built exact HIR/plan comparison for fitting ordinary lexical proof after unchanged enumeration admission/reservation; retain complete forced old enumeration and all weighted receiver payments, with no allowance refund or measured application/agent improvement claim.

- Move the validated singleton ownership state and its conditional variants through unchanged normalization, removing absent clones while preserving join validation, work, scheduling and the complete old receiver; focused numerical qualification remains pending.
- Reconcile Main prefix transfer with the existing broader lexical single-successor transfer; retain complete independent Main and clone controls while preserving shipping code and exact work preflight.

- Retain the original mixed String/Bytes programs as source, HIR and canonical graph acceptance regressions; keep unsupported-array declaration and pattern refusals under the existing exact diagnostics.

- Adapt the final Option residual forgery check and move boxed residual types into the native builder’s unchanged iterative-disposal frames.

- Compact HIR expression storage with funded residual-type boxes, preserving full type data, private cache bytes and limits, complete previous expression definitions, and physical allocation/refusal controls.

- Audit the test-only allocation observer in the root unsafe quarantine, requiring its test-only module boundary and single System allocator implementation.

- Run complete owned-data JavaScript test hosts from fixture files, preserving their strict guards and argument positions while avoiding Windows command-line limits.

- Compact private staged-result observations with inline body fields and prepaid residual backing, retaining canonical cleanup sources, complete old producers, ordering, work, and source-custody controls under unchanged limits.

- Preserve both the causal publication witness and the bounded-output repair hint, with exact optional funding and sticky-refusal controls.

- Launch fused-source Wasm package test drivers from their fixture directory using relative names so Node does not receive Windows verbatim paths as its main script.

- Report the first native-provider builder reservation and caller in outward C++ package diagnostic help, preserving primary diagnostics, all limits, and complete verification.

- Fund known-minimum ownership-path controls before staging and select backing at the original first-output work boundary; retain complete Main696 controls and remove real closure-scratch forwarding Results without changing nested reservation fees. Source-only qualification and actual pin regeneration remain pending.

- Execute the paid cleanup branch clone/push producer inline in its existing enumerator, removing actual Vec Result and forwarding receivers while retaining every nested charge and complete old controls; focused execution and application savings remain pending.

- Acquire known minimum ownership-path array capacity once, retaining complete path traversal, work charges, future growth, and independently compiled old receivers under the unchanged builder limit.

- Reuse a sole incoming ownership-state tree as its identity control partition, retaining complete key construction, work charges, all join/replay checks and the original grouped producer while prepaying new receiving layouts.

- Configure ordinary macOS Cargo native builds with the paired CLT developer and SDK roots, and check standard-header discovery independently of the held tools' empty-environment route.

- Pair macOS CI Clang, its companion linker and C++ driver with the Command Line Tools installation used by the builder's explicit SDK, preserving held-tool admission and the unchanged SDK profile.

- Refresh browser graph pins from complete hosted 2600e49eb records after measured builder-bill reductions; retain the entire previous compiled bridge and every historical graph and cursor control.

- Publish the scoped #844/#845/#846 acceptance: original 8bb round 56 PASS/20 FAIL and a separate nine-owner supplement 9 PASS, retaining every failure and both scoped Clippy exits 101 for the unrelated #849 arithmetic spelling. Close only those three owning scopes; no whole-batch, application-fit, token or Clippy-PASS claim.

- Author NEXT empty-closure bitmap storage and a singleton incoming-state path that avoids actual ControlKey/group-map/set/insertion constructors, preserving validators, work and order. Retain complete independent old receivers; the six bitmap and three singleton owners remain pending runtime qualification, with no application-fit claim.

- Add a macOS CI tool-link reference that exposes native compiler stderr under an empty child environment while preserving the held SDK builder's diagnostic and publication contracts.

- Complete hosted full-profile coverage with benchmark-target execution and explicit checks and formatting of the remaining named examples, including the nested calculator callback.

- Acquire branch-history clone backing at the capacity of its immediately following push, preserving complete path enumeration, work debits and later growth while retaining the original clone and push controls.

- Reuse the complete immutable closure for one unit-weight canonical input, preserving every work debit and full successor check while paying receiving metadata and retaining the entire previous producer.

- Author fixed authenticated runtime transport for the test-only source-view helper (#848): preserve all 89 original JSON files (93,590,460 bytes), projection logic, stage order, and source guards, with a separate custody fixture. Join every new loader child into the three audits. Repository fixtures are required at test runtime; executable qualification and measured RAM benefit remain pending.

- Author the sealed initial builder-report policy and actual typed CLI propagation (#845), provider-bound borrowed function aliases on the closed uncached route (#847), and a separate cached-prelude report acquisition observer (#796). Preserve original compatibility receivers, source assertions and unfunded output boundaries. The #845 owning acceptance is published at 8bb; alias and observer qualification remain separate.
- Share the exact explicit-record presence census within one immutable renewal-directory phase, authenticating its declaration index on reuse and preserving full consuming checks under the unchanged work limit.

- Box ownership path-state tree keys with separate prepaid backing, preserving complete value ordering, full join/replay checks, the original receiver, and exact-budget/allocation controls under the unchanged builder limit.

- Propagate sticky builder refusals through the storage-backed test comparison hook while retaining the full original receiver, funded disagreement assertions, and exact physical-budget and allocation controls.

- Keep the reserved string-builtin source refusal and an independent G235 lookalike-producer rebase control; use a portable auxiliary fixture path, and transport the complete frozen builder fixture through pinned formatting without changing its runtime assertions.

- Decline optional scalar-helper capture when the complete source hash cannot fit its unchanged work bound, preserving ordinary scalar imports and the full G410 receiving refusal for a missing proof. Retain the large Explorer snapshot regression and independent capture controls.

- Refresh browser graph pins from complete hosted 17104e20c records after paid-scratch bill reductions, retaining every historical graph byte and adding an exact previous-capture reconstruction gate.

- Reject reached Useful Data v1 dependency signatures at import admission with G172, preserving H006 for body-only authored-type refusals and admission of unreached newer bundled declarations.

- Grow the actual supplemental receiving cursor from two frames under its unchanged 1,028-frame bound, paying complete overlapping replacements and live-frame moves. Retain the full original receiver and shallow reuse gate; expose callers through remaining array and path-join reservation wrappers.

- Cover admitted internal owning-record imports together with exact public-v8 owning-parameter refusal, retaining the original type-import and unsupported-variant cases and no-write checks.

- Refuse an authored owning row-helper parameter with T284 before retained-HIR projection, preserving cold/warm diagnostic parity and G173 for all existing descriptor forgeries.

- Pin mutable command-argument source refusal to its earlier T264 diagnostic and retain the exact H006 immutability guard through an independently validated, tampered Project HIR control.

- Check frozen v11 nested-record String refusal at descriptor derivation and replay, retaining array source refusal and adding an identical Bool-field positive control. Preserve the language's admitted String records.

- Acquire the fixed 129-slot formatter hygiene pattern stack only for actual patterns, retaining the complete original dispatcher and source inverses. Add the unchanged 512-payload resolver source as a canonical-budget regression.

- Preserve every historical CLI-help known answer while checking native-test timing and the four documented JSON-codec/fused-source usage additions; bind the complete new projection before restoring the frozen catalogue.

- Grow structural call lookup scratch at actual depth under its unchanged 514-slot bound, paying complete replacement backing and work. Retain the complete original lookup and receiver controls, and propagate reservation caller coordinates through physical-budget wrappers.

- Bind browser graph pins to the hosted paid-cursor result: both complete graphs retain every prior byte after only the declared 458,408-byte bill reduction and self-digest restoration. Preserve all historical cursor controls.

- Grow the paid expression-fact Arena cursor at actual traversal depth, reserving complete replacement backing and copy work while retaining the original factory, type cursor, depth ceiling, producer controls and preclone payload charges.
- Author shared borrowed diagnostic rendering for the actual CLI and existing typed human report consumer (#846), preserving the full bounded compatibility route, selected status and independent old renderer. Its eleven owning acceptance controls passed at 8bb; output funding and allocating compatibility remain separate residuals.
- Correct #836 while-body admission to count the literal field selector only in source, preserving three runtime operands and all existing shape/ownership limits. Restore the backend oracles through authenticated whole-input views; executable qualification remains pending.

- Remove real held-slot and initial weighted-root Result carriers from the direct factored replay path (#831), retaining the complete original constructor fees and strict old receiver independently. Source review and inverse proofs passed; executable qualification and measured gains remain pending.

- Resolve explicitly selected starter plan and command-source paths once from
  the full host's working directory, retaining all held no-follow reads and
  prepublication rechecks. Add relative/absolute exact-byte and symlink-refusal
  controls; source-only until focused qualification.
- Complete the #841 raw/gzip fixture experiment and restore the exact tested raw-arm default after gzip showed higher observed group RSS (5,930,647,552 versus 5,249,531,904 bytes). Preserve both actual arms, all decoder/source controls and the small artifact-size benefit; order/cache limitations prevent a causal speed claim, and no RAM or token saving is claimed. The integrated raw-default successor remains source-only until focused qualification.

- Bind fresh application plan/activation reads (#837) to the existing no-follow bounded held regular-file owner, closing inspection/open symlink and FIFO replacement races. Add deterministic pre-open swap controls and small independent typed native-test selector owners. Source-only correction; execution remains pending.

- Author fresh application assembly (#837) from existing replayed codec plans and explicit command profiles through the original held-parent scaffold publisher. Bind canonical source/generation receipts and exact native routes; add an explicit pure typed v31 native-test successor while preserving old profile refusals. Full ShiftSim15/selected-file CLI49 and hostile-publication scenarios are authored; all executable qualification and the source-capacity dependency remain pending.

- Author the ordinary lexical return-operand inventory (#832) on fallible paid AVL backing with borrowed identities, exact caller/facts/budget/ledger binding and certificate-boundary authentication. Preserve complete old callers and original verification charges; new directory work is additional. Rust qualification remains pending.

- Author selected call-local refusal custody (#781): nineteen fixed reasons and the exact unknown-callee handle reach the paid engine through selected block replay; retain complete old receivers and prepaid success/failure controls. Source-only checkpoint; Rust qualification and whole-issue closure remain pending.
- Author allocation-free final canonical-comment comparison for cold workspace
  admission (#835), retaining the complete old String formatter and preflight
  receiver. Placement scratch and reservations remain unchanged; focused
  executable qualification and physical measurements are pending.

- Qualify the closed named String-transfer v1 scope with all 15 exact a417 owning controls and the five 27ae regenerated-pin/source controls; retain unrelated application-budget failures and frozen public profiles.
- Refresh both browser graph pins from authenticated hosted compiler records, retaining full current/prior graph wires, exact historical bill reconstruction, and the unchanged original cursor-control helper and hashes. Use the direct error assertion for the unit-valued hidden-law check result to satisfy the pinned Clippy gate.

- Refuse a native-law carrier in ordinary Project file facts unless the manifest selected its law path before workspace preflight; preserve raw Graph retention and add owned, cold, and cached Project regressions.

- Select the application JSON and NDJSON module gates in library-depth CI, keep complete browser graph diagnostics in job logs without artifact coupling, and preserve the scaffold layout error’s frozen-or-tables prefix while listing current guidance.

- Grow canonical expression-statement hygiene scratch with actual traversal depth, prepaying each complete replacement and retaining the original depth limit and full fixed-array receiver controls.

- Initialize reservation caller metadata on the source-acquisition payer. Keep the exact truncated release version in the bounded notice while retaining its changelog link, and extend the frozen CLI-help projection for the admitted current scaffold layout.

- Capture the first refused reservation’s compiler caller without allocating, and append it to outward builder-budget help while preserving numeric receipts, stages, limits and paid-report omission.

- Keep public v8/v9/v11 Wasm owned-String refusal separate from the emitted-body runtime census; select v10 through the replayed descriptor and preserve String-free output and earlier HIR/static-text refusals.

- Separate shared prelude acquisition from checked-module cache bills so a cached first module and later rebuilt provider retain cold-equivalent builder accounting. Preserve full historical root and additive audit-inventory source proofs.

- Prepay a separate atomic-body control-key constructor without a type-walk cursor, preserving the full original control tuple, replay work and every other receiver. Mark generic type spellings as code in five rustdoc comments.

- Update candidate inventory regressions for the admitted bounded-zeroing builtin, recognize binary-hash receipt readers in harness isolation, and fix two remaining test lint findings.
- Give ordinary empty-renewal branch clones a separately prepaid borrowed
  payload without a renewal-map reference, preserving full state and work while
  avoiding an atomic type cursor and tightening the conservative backing bound. Retain exact browser Project graph
  and compiler-provenance records for reviewing changed budget-bound pins.

- Repair the pinned Clippy gate while retaining explicit proof lifetimes and
  independently compiled historical receiver controls. Name complex carrier
  types, preserve measured traversal order, and move whole test modules after
  production items without rewriting their literal contents.

- Keep the full 4096-row traversal witness behind its explicit fused-source
  profile through cache replay and all three execution engines. Retain ordinary
  graph and capacity refusals, and make its transfer hostile change the fixture.

- Keep borrowed byte replay context identity stable across compiler codegen
  units while retaining exact function, expression and foreign-context checks.

- Keep nested immutable byte traversal tied to an actual enclosing authored
  byte traversal, including through while bridges, when resolving unchecked AST.

- Explicitly release harness journal writer locks before closing their file
  descriptors, so concurrent process launches cannot delay same-lineage reopen.
  Cover retained duplicate descriptors for plain and indexed journals. Restore
  workspace Rust formatting and update the isolated Component runner to the
  security-patched Wasmtime 48.0.6 family.
- Factor Base64 conformance verdicts and decoder checks into small helpers,
  preserving all vectors, assertion order and failure bits while avoiding the
  cross-product of independent cleanup paths under the unchanged graph budget.
- Compare candidate-report diagnostic messages as strings after diagnostic
  message storage changed to `Cow<str>`.
- Keep required allocation retries sticky while allowing reserved optional
  error-trailer writes, and outline lifecycle resource handling to reduce the
  recursive frame used by deep nominal chains. Preserve historical source
  assertions through exact, authenticated CI repair inverses. Complete missing
  documentation metadata/catalog entries and authenticate archived Markdown
  sources at their original logical paths.
- Update the root and standalone TLS dependency locks to rustls 0.23.46.

- Qualify the closed named String-transfer v1 scope with all15 exact a417 owning controls and the five27ae regenerated-pin/source controls; retain unrelated application-budget failures and frozen public profiles.

- Add bounded authoring-card keyword/identity discovery from the existing route and card inventory, preserving library-only search. Executable qualification and live efficiency measurement remain pending.
- Author authenticated numeric cleanup-closure memo chunks and reuse immutable
  single-epsilon child backing (#830), retaining every logical work charge and
  the complete original receivers. Add prepaid static local Session refusals
  (#781), retaining original Owned controls and the actual paid-report boundary.
  The combined focused runtime/Clippy campaign is pending; no application-fit
  or live token/cost improvement is claimed.

- Author narrowly scoped immutable byte-to-byte nesting (#780), with exact
  outer-entry views, a function-bound borrowed HIR census and complete ancestor
  freezes. Keep full v1 receivers, mixed source nesting restrictions and actual
  manual-loop/backend/refusal/Drop controls; execution qualification is pending.

- Reuse the already paid status-source directory between ordinary cleanup
  validation passes, retaining membership work and complete original receivers.
  Bind the retained token to its function, replay payer and active ledger;
  focused work/refusal/Drop qualification and full retry recovery remain pending.

- Author immutable paid nominal payloads and one invocation-owned base-prelude
  bundle through workspace fresh, borrowed and selective resolution (#827,
  #828). Preserve complete declaration maps, wire projections and old receivers;
  add explicit work/refusal custody, rollback, Drop and hostile-mutation controls.
  Focused executable qualification is pending; public/final-linker/cache paths
  and application fit remain open, with unchanged caps and forecast correction.

- Carry the exact borrowed generic-template origin into public signature
  recovery (#799), preserving independent profile diagnostics and complete
  six-field refusal authentication. Add an enclosing canonical-loan preparation
  stage label (#829) without changing reservation layouts or quotas. Both source
  changes await the next combined focused qualification.

- Author a paid 16-entry borrowed lifecycle active path with the unchanged
  paid tree spill. Keep complete prior collectors and authored cycle/effect
  order; add differential, physical refusal/Drop and source-custody controls.
  Runtime qualification and application fit remain pending.

- Avoid constructing an unused validator result scope for functions without
  postconditions, while retaining all result/body checks and sticky funding
  authentication. Complete original and receiving controls await qualification.
- Author paid immutable weighted payload sharing at the ordinary and selected
  lexical factored canonical receivers. Preserve complete original algebra,
  work debits and full source-custody controls; add physical backing, refusal
  and destruction controls. Runtime qualification and application fit remain
  pending; no ceiling changes.
- Author the missing unconditional Option/Result retained-declaration term in
  workspace forecasts (#286), using borrowed producer schema metadata
  and existing checked layout factors. Preserve complete historical receipts,
  complete original receivers, unchanged carrier gates and physical Drop
  controls. Executable qualification and current-source fit remain pending.

- Author additive paid streaming constructor preflight and shared exact-program
  function-directory custody (#824), preserving complete independent originals,
  diagnostic ordering and unchanged whole receiver controls. Qualification is
  pending; other constructor owners and application fit remain unproved.

- Keep small Program teardown frontiers inline without changing original AST
  destruction order or source/custody identities. Preserve the complete original
  destructor/deep owner and add receiving/free-order controls; wider ordinary
  spill remains unpriced and current qualification is pending.

- Author current parsed-source custody and deferred checked cache keys (#796).
  Reuse actual restored source owners for Project linking, validate full key/path
  associations before publication, and retain metadata separately from ASTs.
  Original receivers and cold/warm checks remain; qualification is pending.

- Author a streaming paid ordinary cleanup-inventory summary (#814) at the real
  schema caller. Keep complete original producers/schema/receiving controls and
  compatibility admission; prepay backing and cumulative work from the existing
  budget. Sixty exact source-bound controls await consolidated qualification;
  no application fit or aggregate schema funding is claimed.
- Author paid compatibility canonical-loan preparation and shared custody
  (#824), keeping complete original receivers and the unchanged whole observer.
  Carrier backing uses the same captured owner; qualification is pending.

- Remove the standalone validator's unpriced per-function permit-set collection
  through borrowed exact membership. Keep the complete original receiver and
  error-order controls; author allocation and phase-isolation controls. Runtime
  qualification and attribution to the outstanding eight-byte deficit remain
  pending.

- Author bounded transcript-refusal call, loop and genuine-cycle witnesses
  (#821), preserving primary diagnostics and complete independent model controls.
  Optional help uses the existing payer; the separate model harness forwards
  only a reservation operation through a hidden library facade. Focused runtime
  qualification and diagnostic-pin production remain pending.

- Author funded borrowed inline scratch for ordinary HIR iterator, renewal and
  unsafe preflight scans (#817), retaining full independent original receivers
  and their distinct child/error order. Spill backing and authorization nodes
  are prepaid; fixed semantic errors retain identical static diagnostic bytes.
  Exact physical/refusal/Drop controls are authored, with execution pending.

- Author a paid online expression-fact AVL arena for ordinary cleanup replay and
  selected callers (#813). Retain complete original BTree producers/receivers,
  exact payloads and immediate duplicate order; prepay full overlapping backing
  and caller work without changing caps. Full semantic/allocation/Drop controls
  and source joins are authored; focused execution and application gains remain
  unqualified.

- Restore the original common diagnostic help shortlist by ranking the explicit
  fused-profile F130 advice after ordinary diagnostic advice. Exact profile help
  and the complete inventory stay available; both old exact CLI owners remain
  unchanged. Focused controller regression is authored; execution is pending.

- Fix cleanup capacity telemetry feeding a previous construction aggregate into
  the next invocation. Separate standalone/local/persistent component maxima,
  restore local scopes on refusal, and retain complete staged/attached terms.
  Count omitted held ordinary directories, conditional flow and string-move
  ownership. Preserve the full original model/feedback and receiving-Drop
  controls. Source-only; physical attribution, existing pin regeneration and
  focused qualification remain pending.

- Record the recovery constructor funding design and source-authored executable
  boundaries for real unpaid acquisition/work, zero/exact-observed/one-short
  limits, sticky refusal and complete receiving Drop. Preserve ordinary
  six-field diagnostics and independent original receivers. Payment remains
  unimplemented: its failure needs a separate result through the source verifier.
  No runtime qualification or admission-budget change is claimed.

- Author caller-paid late Agent identity producers in both resolver passes,
  preserving the full carrier and separate semantic/refusal channels. Borrow
  held ARC/scoped lookup keys and same-pass function owner identities. Complete
  frozen receivers, literal compatibility, exact/short/sticky/Drop controls and
  receiving source joins remain connected. Source-only; focused qualification
  and complete dynamic producer migration remain pending.

- Author paid borrowed executable text/collection profiles and an exact immutable
  declaration-index observation directory shared across primary validator clones.
  Preserve complete independent original receivers, substitutions, structural
  limits, diagnostic order and sticky refusal; author cold/warm and real Drop
  controls. Source-only; focused qualification, total funding and application fit
  remain pending.

- Source-authored borrowed-root HIR scopes defer complete binding-map copies until
  actual scope mutation, preserving full map fields, sibling isolation and owned
  publication. The complete frozen nonrecursive receiver and helper/frame bodies
  remain an independent control. Actual empty-root carrier overhead and physical
  allocation/Drop controls are explicit; focused qualification and measured
  resolution-deficit improvement remain pending.

- Author prepaid function collection traversal and lifecycle effect backing,
  borrowing complete type/identity/effect keys and avoiding discarded invariant
  identities. Preserve full independent original receivers, structural bounds,
  diagnostics and sticky refusal controls; add actual allocation-through-Drop
  definitions and complete source joins. Source-only; combined focused runtime
  qualification and application fit remain pending.

- Source-authored HIR final-validation scratch batch removes discarded native
  result trees, small generic frame vectors and nominal key copies, projects
  Array/scalar callable flag misses, and constructs paid classifier Storage only
  on actual miss/fallback. Full original receivers and exact sticky budgets stay
  preserved; combined focused qualification and application fit remain pending.

- Author root-first caller-paid cleanup droppability: classify the borrowed root
  once before outer traversal storage, retaining hostile cache precedence, exact
  semantic errors and complete nominal traversal. Preserve the full prior paid
  receiver verbatim and the independent ordinary callback; add focused root and
  nominal exact/short/zero/sticky/physical Drop controls. Source-only; no runtime
  qualification, broader funding repair or G171/application-fit claim.

- Author borrowed logarithmic field/case lookup on unchanged DeclarationIndex
  tuple BTree keys. Preserve exact DeclarationId/name ordering and returned
  references; retain independent full old lookups and hostile/real-owner
  allocation-through-Drop controls. Source-only; runtime qualification pending.

- Source-authored annotation recovery retains actual type/ownership/loan metadata
  and carries a separate expected-type refusal view. Independent expected types,
  fixed-result checks and ownership boundaries remain selected. Focused
  qualification is pending; no Cargo or full gate ran in the implementation lane.

- Author additive bounded-nested-response.v2 for primitive String vectors using
  existing named borrowed slot views, complete preflight and the original writer.
  Preserve the independently callable v1 receiver and refusal controls, ordinary
  caps and request policy. Add complete request/response, exact-wire, replay and
  actual allocation/Drop definitions; executable qualification remains pending.

- Author allocation-free ordinary substitution for structurally nonrecursive
  roots, preserving generic owner/name priority, exact diagnostics and cloned
  compound results. Avoid nonnominal nested-record classifier root carriers
  while keeping original profile refusals. Preserve full frozen substituters
  and current/original classifier controls; add real caller boundary/Drop
  gates. Source-only; no whole-resolver funding or G171 claim.

- Extend the paid outer droppability source corpus with isolated zero-budget
  helper-allocation controls over real parsed declaration IDs, owned-record and
  owned-leaf Vec signatures, concrete generic records and refused variants.
  Independently inspect declaration clone sharing and owned Diagnostic receiving;
  pair each full receiver with exact/short/zero/sticky and actual Drop controls.
  Source audit found only borrowed metadata and inline helper state on these
  routes; executable allocation qualification remains pending.

- Author caller-paid outer cleanup droppability construction on the existing
  replay type-fact payer: borrowed root and complete owned pending/visited
  payloads, substitution, original raw/capped diagnostic keys, semantic text
  and final replay diagnostics. Preserve independent full old receivers and
  exact cache/diagnostic precedence; add success/hostile, logical-floor,
  exact/short/zero/sticky and receiving/unwind/Drop controls. Absent visited keys
  acquire conservative BTree node bounds, separate from actual allocations.
  Source-only; executable qualification and broader funding claims remain pending.

- Author a constructor-local paid ordered HIR identity directory. Stage shared
  or weak AVL suffixes before changing unique prefixes, retaining duplicate
  priority, canonical merge order and complete original BTree receivers. Add
  full rotation, snapshot, ordered cursor, every-byte refusal and physical Drop
  controls. Source-only; qualification and allocation effects remain pending.
- Author scoped refused-binding diagnostic recovery (OPT806/#799): retain lexical declaration frontiers, original ownership and independent closure/match-coverage errors, complete saved receiving bodies and the 60-case old/current corpus. Annotation neutralization is limited to cleanup-inert real values; ordinary recovery directory storage remains unpaid. Execution and qualification are pending under [Scoped diagnostic recovery v1](docs/SCOPED-DIAGNOSTIC-RECOVERY-V1.md).

- Author constructor-local HIR closure funding for capture and nested-body identity
  insertions, canonical identity/result backing, parameter names/types, and the
  recursively admitted body payload. Construct the body root directly, retaining
  the complete original public product and receiver as independent references.
  Preserve shape checks and canonical plan work/order; those constructors and a
  complete legacy fallback remain explicit unpaid residuals. Add full-state,
  diagnostic, exact/short/sticky, actual payload Drop and unwind controls.
  Source-only; no measured allocation improvement or application-fit claim.

- Add exact `help language detail:<slug>` retrieval for six complete profile
  appendix sections, preserving their original paragraph bytes and all 17
  existing topic routes. Topic cards name one actionable detail lookup; unknown,
  stale or oversized details fail without truncation. Author exact source and CLI
  projection controls; executable qualification remains pending.

- Keep all 17 exact language help topics within their existing bounds by moving
  complete detailed profile rules verbatim to the full-reference appendix.
  Preserve every canonical example, diagnostic marker, full-card rule and route;
  concise topic guidance links to the full constraints. Static source review
  only; compiler and CLI qualification remains pending.

- Author caller-paid declaration fact-cache misses on actual cleanup replay
  routes, removing discarded admission trees and child-fact directories while
  funding retained classifier keys, layouts, ordered maps and scratch backing.
  Preserve complete original classifiers, cache precedence, work/error order,
  and logical reserved-floor/partial-output behavior. Add full old/current and
  actual allocation/debit/receiving-Drop/refusal controls. Source-only; outer
  droppability scratch, semantic diagnostic text and synthetic providers remain
  explicit residuals, and execution/whole-replay funding evidence stays open.

- Author persistent HIR contract baselines that inspect every current freshness
  flag, share unchanged roots and bindings, and pay complete true-flag payloads
  plus changed node constructors before returning a staged root. Retain the full
  original copy receiver and complete function/control corpora, with new rich
  sharing, every-byte refusal, clause isolation, Drop and unwind owners.
  Source-only; executable allocation/work/application-fit evidence remains open.

- Author source-verifier constructor removal: lend the existing immutable type
  table across generic passes, borrow requires entry state, and scan declared
  fields in reverse to preserve last duplicate winners without secondary indexes.
  Keep namespace/inheritance storage and cycle function-map construction; retain
  complete old program/function/table receivers, the full original source corpus,
  public/private diagnostic JSON and allocation/Drop owners. Source-only; observed
  allocation, ledger and application-fit evidence remains pending.

- Author direct ordinary cleanup-inventory replay with paid borrowed ordinal
  indexing, deferred full-frontier comparisons, one reused actual 1028-frame
  cursor, and paid direct shape/type reconstruction. Preserve complete original
  owned receivers, duplicate selection, work/depth limits and error ordering;
  add original-corpus and real allocation/debit/Drop/refusal controls. Source-only;
  classifier fact-cache misses and synthetic parameter backing remain unpaid
  residuals, and qualification and whole-replay funding remain open.

- Author constructor-local HIR identity B-tree payment and focused owner
  corrections: retain the complete allocation/debit bound, catch and drop real
  owned unwind payloads without harness hook capture, compare rich hostile
  contract diagnostics with the complete old oracle before an admitted transfer
  case, and preserve both span-drift rejection and equal-width generic reuse.
  Full fixtures, saved pass bodies and 64 MiB budgets remain; execution pending.

- Author transactional paid HIR scope insertion: stage a shared suffix with exact
  owning node carrier/initializer payments, then commit the unique prefix without
  fallible work or allocation. Preserve the complete coarse receiving policy and
  all original corpora; add full-field rotation, replacement, snapshot, weak,
  every-paid-boundary and Drop comparisons. Source-only; physical request counts
  may remain the same, and consolidated qualification/application fit remain open.

- Author direct paid persistent HIR function scopes across parameters, requires,
  body, result and ensures through a sealed owner of the mutable scope borrow.
  Preserve complete saved map function/expression/
  contract drivers, original publication restoration and conservative insertion
  payments. Add full-chain diagnostics, hostile payload, allocation/debit/Drop,
  exact/short/sticky and unwind owners; correct only the contradictory freshness
  expectation in the unchanged rich refusal fixture. Repair inadmitted I64
  literal suffixes in the generic reuse fixture with the same default-I64 values.
  Source-only; consolidated qualification and OPT795 remain open.

- Acquire real caller-paid import declaration directories at construction and transfer their exact backing once at semantic cache publication, retaining standalone key receivers and full raw-graph controls. Preserve type-before-function failure order and generated view lengths; AST-only passes avoid discarded keys. Ordinary/warm spare storage is an explicit tradeoff. Add source-only zero/exact/short/sticky, detached/pointer, complete projection and constructor-through-Drop controls; qualification and whole application funding remain pending.

- Complete private paid loan-plan seed/live propagation, traversal allowed identities and nominal predicate cycle directories. Retain default public BTree drafts and complete old call/predicate/materialization receivers; preserve full canonical plans, first diagnostics and checked-work equations. Prepay two-reference zero-heap ordered cursors and use sticky allocation-free AVL removal, with explicit O(n log n) borrowed traversal tradeoff. Author literal allocation/debit/Drop, exact/short/denied-mutation and full late-error controls through 4096 entries. Source-only, qualification and full application-fit evidence pending.

- Extend the private caller-paid loan planner directories through candidate ownership/alias discovery, native parent bindings, nonconsuming/terminal roots and borrowed cycle sets. Preserve complete pre-change funded BTree receivers and public fallback, full plan/work/error order, and author whole allocation/debit/Drop plus exact/short/sticky controls. Shared draft seed/live propagation and semantic diagnostic funding remain explicit residuals; source-only, consolidated qualification pending.
- Author an additive affine workspace report failure and typed source-only preflight, retaining each selected replay invocation's initial refusal or original paid slot/text, failed ledger and receipt through both schema receiving passes. Preserve complete legacy preflight and filesystem receivers, exact diagnostics and authority order. Full dynamic directory/TLS attribution and filesystem typed error propagation remain explicit OPT781 residuals; source-only, qualification pending.

- Author Rust embedding facade major 3 for the source-incompatible `Diagnostic.message: Cow<'static, str>` migration. Preserve public dynamic constructor ownership and prepaid pointer/capacity, full diagnostic JSON/Display bytes and historical major-2 negotiation controls; current facade negotiation reports major 3. Fixed validation refusal literals need no message allocation at zero allowance. Original oracles and new whole receiving/clone/Drop controls remain; source-only, qualification and remaining report/output funding are pending.

- Author paid persistent ordered generic-template environments, sharing immutable current-HIR types and untouched checkpoint roots. Unique insertion paths prepay their leaf before mutation; shared path/rotation nodes publish only after complete payment and construction. Retain complete original borrowed-map and owned-map receiver policies and exact caller frontiers. Source-only OPT795 followup; allocation/debit tradeoffs, full application funding and executable qualification remain unassessed.

- Compare replay call-commit ordinals through borrowed signature/transfer receivers, removing two discarded scratch vectors while retaining the complete fallible classification pass and diagnostic priority. Preserve the full vector oracle and author hostile ordinal, later-type-error, actual allocation/Drop and unchanged-debit exact/one-short controls. All parameter fallbacks remain; source-only, consolidated qualification pending.

- Consume newly owned replay observation prefixes when freezing a local extension, removing only the second head-tail clone buffer and its reservation. Preserve borrowed suffix copies, original moved-storage funding, work/node/ordinal/destruction order and complete saved extension oracles. Author full result/error and actual allocation/debit/Drop plus exact/one-short controls; original parameter, union/merge and application controls remain. Source-only; consolidated qualification pending.
- Author one inline current-member cleanup-validation row with consumed completion and mutable advancement. Release member helper/family backing after canonical comparison, retaining phase proof/census/memo state and cumulative physical debits. Preserve the full unindexed oracle, ten existing controls and large-member whole-phase observations; add foreign/stale/repeated advancement and actual row-Drop/no-refund controls. Source-only followup; executable qualification remains pending.

- Resolve body-dependent byte-helper callers afresh under function reuse, using the exact shared source proof signature frontier and complete nested call traversal. Current transitive proofs, diagnostics, proof failure and reservations remain; ordinary scalar generic callers still reuse. Author full fresh/error, prior Agent authority, metadata drift and actual allocation/Drop with exact funding controls. Source-only; execution pending.

- Harden complete function reuse signatures with exact yields/follows clause equality and full fresh/nonreuse AST-mutation verdict controls. Make owned-text substitution identity leaves exhaustive so future type variants require review; saved old traversal remains unchanged. Source-only and unqualified.

- Author exact generic-environment selective reuse of unchanged monomorphic function HIR. Complete ordered generic signatures and an exact-current source capability replace the blanket generic exclusion; current templates and the full derived instance closure are still rebuilt independently, with previous generic payloads excluded. Full fresh-owned, stale binding, body/closure/argument drift and actual paid allocation/Drop controls are authored; the genuine Vec/Box reuse assertion remains. Source-only and unqualified, with no generic-instance caching or efficiency claim.

- Author ordered deferred cleanup validation over sealed exact current members, lazily reused census/proof storage and stable ordinary-family cells. Preserve original lexical global-owner priority, canonical compare order, Boolean proof refusal and complete independent final replay. Retain the full saved validator and source-author hostile, exact/short and whole allocation/debit/Drop controls; executable qualification is pending.

- Author exact borrowed reserved-record-invariant lookup in the existing declaration map, preserving arbitrary stored declaration presence and complete UTF-8 byte order. Retain the owned suffix-key oracle and author hostile identities, literal zero-query-allocation and complete Drop controls. Source-only followup; executable qualification remains pending.

- Author inline HIR type-admission frames, lazy generic classifiers, and borrowed owned-text record traversal. Presence/ownership queries retain exact arbitrary-cache-first flags; compound substitutions, cycle/depth/field/leaf bounds and diagnostic order remain. Complete pre-change eager and owned traversals plus hostile, boundary and actual allocation/Drop controls are retained. Source-only tranche; coordinated execution and application-efficiency evidence remain pending.

- Keep resolver capacity observations allocation-free while retaining the complete saved HashSet census outside the production allocation observation. Exact highwater, duplicate scope and nested continuation controls remain. This corrects test harness contamination and does not represent a production allocation or live agent token reduction.

- Borrow exact generic-template binding types while retaining ordered scope snapshots, substitutions, duplicate diagnostics and the full owned-map oracle. Compose current finite record-discard Graph v84 only after independent source/HIR/loan/capacity/cleanup replay; preserve frozen, detached and native-import refusals. Repair the checked native allocator zero-clause join without removing existing authority checks, and use the actual ordinary interpreter engine for its private provider controls. Paid scope checkpoints, fixed initial loan-plan staging and cached flag-only queries retain complete owning controls. Consolidated focused execution and scoped Clippy are pending; these compiler changes do not establish live agent token savings.

- Reuse exact initial loan-plan funding in linked workspace metadata, borrow complete authored/instance HIR for provenance, and avoid declaration-index Drop scratch for leaf roots. Preserve full derivation, diagnostic order, canonical replay and iterative nested disposal; independent old-path allocation and hostile controls await current-source execution.

- Fund initial authored and concrete-instance loan-plan construction through one captured existing CFG owner (OPT792). Preserve the original group publication/error order, full independent later rebuild, exact limits and original whole-pipeline observers. Add complete legacy attachment and actual planner backing through Drop controls; current-source execution remains pending.

- Author a selective explicit CopyDiscard statement and the finite owned-record loop profile for OPT779. Source and HIR independently retain the no-result boundary and exact counter shape; canonical cleanup, all three engines, Graph v84 and checked-HIR cache v10 are joined. The original lifetime fixture and allocation limits remain unchanged. Source-only controls and qualification are pending.

- Author named-only explicit `string_take` ownership forwarding (OPT790), preserving default clones, full source/HIR and independent canonical cleanup checks, and frozen public profiles. Initial native/interpreter/private Wasm and hostile gates are authored; qualification and complete acceptance remain pending.

- Reduce discarded HIR classification and identity-audit scratch (#789): nested owned-byte admission counts leaves without building unused field paths or formatted cycle keys, flat admission avoids a discarded result vector, and exact nominal/type-parameter identity leaves retain their NUL checks without a heap worklist. Saved classifiers, exact original bounds and diagnostic priority, and complete query Drop observations remain owning controls. Fixed test-only core debit traces additionally locate checked-cold/ordinary cache report differences without changing Budget layout, graph fields or caps. Source-reviewed; grouped execution remains required, with no whole-validator funding or application-efficiency claim.

- Author Borrowed Record-Field Uniqueness v1 (#786): `vec_unique_by<Row>(rows, "field")` borrows one named admitted Copy-record or owned-leaf record Vec for the call and returns Bool for one literal `string` or `i64`/`i32`/`u8`/`usize`/`bool`/`char` field. Floating and Bytes keys, the legacy two-Bytes carrier, paths, temporaries, generic roots and while bodies stay closed (`SPX-T319`/`SPX-T283`). A distinct `core.vec.unique-by.v1` descriptor reuses only the explicit sort-key layout/field derivation and is replayed by source admission, both resolvers, HIR validation, every backend, workspace source projection (`SPX-G173`) and Project snapshot replay. Interpreter, native C11 and private Core-Wasm (`env.spx_vec_unique_by_v1`) heapsort one `4 * len` ordinal scratch in place, compare full keys and free scratch before the result; refusal is `semaprax.vec.v1` code 3. Selective prelude v18 binds new programs only. ShiftSim's `unique_patient_ids` adopts it; the former clone/sort helpers are kept byte-for-byte as an independent test oracle. Source-only and unexecuted; no qualification, fit or cost claim.

- Author a closed ordinary scalar lexical receiver for retained Workspace schema selection (OPT766). Both retention routes capture a separate inventory for no-import modules whose every retained function, contract and dead branch is a Value scalar shape with typed exits (exact path, module, ordered identities, origins and typed member digests; no revision, plan or schema). The Semantic Workspace preflight passes its own held sources: the receiver recomputes the source revision, authenticates exact live membership and namespace facts, and replays every member (lexical and scalar) on one paid Acquired→Preparation→Session owner. Only the resulting private consumed receipt selects the module's family, through the base classifier's now-shared v17..v10 mapping. The persisted terminated-guard owner's module therefore no longer reaches the frozen from-parts G410. Every other shape, and Change/Structural Change/Operations views, keep their existing route and refusal; frozen from-parts selectors still refuse. Session engine Diagnostics remain unfunded (#781). Oracle-parity, source/namespace/member/detached/inventory attacks, closed-family exclusions, plan mutation, exact/one-short and Drop controls are authored; source-only, unexecuted, with no fit or efficiency claim.
- Author the valid-only shared `DeclarationId` foundation (#785): a closed allocation-free compiler-static spelling or immutable `Arc<str>` backing, exact text Eq/Ord/Hash/Debug/wire and Borrow<str>, with the actual 24-byte inline layout asserted. Explicit paid borrowed/owned constructors return refusal outside the carrier and reserve backing before allocation; legacy `new` is infallible and explicitly unfunded without ambient budget access. Compiler-constant queries and borrowed graph lookups no longer construct temporary identity text. Decoder preserves wire and charges local plus owning budgets independently. Dynamic legacy construction migration and whole-engine funding remain open; source-only controls are authored and unexecuted.
- Author immutable borrowed `Slice<u8>` source `for` traversal (#780, OPT780). One `byte_len` snapshot, an ascending counter and one `byte_get` receiver whose only arm is `Some` replace manual length/index/Option/latch scaffolding; an inconsistent `None` reaches the existing invariant refusal on every backend, and every other partial `Option<u8>` consumer was audited to admit only the fully authenticated receiver. The view's whole or subrange root is frozen for the whole traversal by the source verifier and, independently of view liveness, by an HIR census over authenticated provenance and a `TraversalFreeze` loan on the resolved owner. Graph v83 owns the additive `borrow_bytes` latch, `"exhaustive":false` receivers and freeze loans; checked-HIR cache compatibility rises to `semaprax.project-checked-module-hir.v9` for `SourceForKind` tag 3. Programs without a receiver keep their prior schema and bytes. The byte form builds its pieces in place and debits the receiver's exact backing before construction; the workspace `for` prebound stays 16. Exact/one-short/sticky/Drop compiler controls and an interpreter peak no-copy/Drop control are authored. Build, execution and live gain measurement remain pending; generic-instance and native-Rust interop builder routes remain unsupported.
- Give the actual retained primitive lexical replay caller a paid outward report (#781/OPT781). An affine acquisition/preparation/Session chain keeps its report and ledger together without a pairing argument at refusal or finish. The carrier pays for one Diagnostic slot and its caller's fixed literal on the module's selected ledger before preparation. Setup, authentication, constructor and Session refusals transfer it with the exact failed ledger owner. A refused carrier returns the rejected ledger and a Copy reason instead of a Diagnostic. Local, imported-helper, graph, type, record and current-module authenticators and the selected declaration constructors now refuse with a Copy `Refused`. They allocate no discarded Vec or String. A budget refusal's prepaid text, or a Session's own Diagnostic, is moved once into the failed preparation as its first receipt and is never cloned, formatted or published. `finish_paid` returns the same boxed ledger with no refund. A missing or mismatched paid form fails closed to a typed `Unpaid` boundary, and only its named `into_unfunded` allocates. Change (G184), Structural Change (G192) and Operations (G200) prepay the literal they remap to, and pass-through routes keep G410. The owned-Diagnostic `Preparation` and `Session` retry/finish APIs are now test-only. Remaining unfunded allocations: outward legacy wrappers, non-replay view refusals, the shared scalar purity classifier's structural refusals, and non-budget replay-engine Diagnostics inside the Session. Public literals, types, ceilings and admission are unchanged. Zero/one-short, original-pointer, prepaid-receipt, no-discard, same-ledger/first-receipt, Drop and no-restoration controls are authored but unexecuted.

- Borrow the exact-current nominal type and interface inventories in scalar, owned-data and internal Wasm type reachability (OPT784). Every module's identities are still checked for duplication before the closure walk, including unreachable ones, with unchanged SPX-G173/G172 text and order; RI-06 and indexed-owner admission scan borrowed interfaces in the same flattening order, field visits use borrowed slices, and selected declarations are cloned once at publication. No reservation ledger or forecast covered the removed copies, so none changes. A saved owned-map oracle, workspace/HIR parity, unreachable-duplicate, resource-admission, nested generic, allocation/Drop controls are authored; source-only, unexecuted, with no fit or performance claim.
- Borrow immutable Kernel-0 parameter and local identities in call-local evaluator environments (partial OPT708), removing larger inline identity slots and Arc clone/drop traffic. Reverse shadowing, fresh calls, lazy/first-fault behavior and source binding remain unchanged. Saved owned-environment and literal allocation controls are authored; execution and whole-formatter performance remain pending.
- Add internal monomorphic whole-subtree `match own` record bindings (OPT779). Source/HIR checks retain exact field identities, full inherited limits and descendant-loan blocking; independent cleanup transfers map the complete child leaf suffixes. Native and Wasm use existing fieldwise carrier moves, and frozen public profiles remain closed. Recursive-control, failure, hidden-limit and plan-forgery gates are authored; qualification, cache/full-allocation accounting and original Catalog acceptance remain pending.

- Remove temporary owned declaration IDs from all five Kernel-0 renderer entry lookups (partial OPT708). Exact current-program lookup order, source binding, evaluation and settlement are unchanged. Independent lookup allocation and authenticated evaluator parity controls are authored; qualification and whole-formatter performance remain pending.

- Replace iterative HIR lowering's owned expression-path strings with a private parent/edge path arena (OPT778). Continuations hold four-byte coordinates; nodes keep only their own closed edge spelling, checked length and frame height and are released at each pop, so at most one stays live per frame slot. Final `ExpressionId`/local `ValueId` bytes stream back to front into one exactly charged buffer with the unchanged owner/domain/length/path encoding; `scoped_identity` remains the independent oracle, and the recursive reference keeps text paths through it. Closure, record-pattern and synthesized `for` lowering materialize once with exact charges. `RESOLVER_FRAME_BYTES` now bounds one frame slot plus its arena node; its compiled value and pinned builder phase peaks need re-derivation. Budgets, forecasts' formulas and public identity bytes are unchanged. Oracle, slot, growth/refusal, allocation/Drop and full-HIR differential controls are authored; source-only, unexecuted, with no recovery or memory claim.

- Author Scoped Record Row Loan v1 (OPT-775): a flat owned-leaf `for borrow` row may be lent call-only, as a direct argument, to an ordinary monomorphic `borrow R` helper whose body and contracts are independently proven to read only Copy scalar fields. HIR carries a versioned `RowLoan` descriptor (Vec place, index, element, traversal region, length bound, callee, exact parameter) validated against its call slot, traversal freeze and helper proof; the receiving call holds a whole-Vec `BorrowedCall` loan. The helper stays one authored function: native lent parameters take a versioned tagged carrier (ordinary callers adapt resident records), Wasm keeps the one-pointer ABI with a bit-31 loan tag and reserves only the 16-byte loan block, never record-sized storage for the nominal argument, and the interpreter checks the Vec generation once while staging and then aliases the frozen row (no per-read generation check; the validated freeze excludes mutation). Graph v82 and checked-module cache v8 project and encode the descriptor; workspace replay binds each authored slot to current local or provider source. Copy-record rows and every storing, returning, capturing, owning, forwarding, viewing, generic or function-value use stay `SPX-T284`. Owning definitions are authored; no gate has been executed and no efficiency claim is made.

- Author actual-binary public CLI codec suitability controls (#773): twelve-profile receipts, whole-row bounded continuation, exact/+1/one-short output, source and manifest drift, capability versus shape, and read-only grammar refusals. Every query checks the complete fixture tree for writes. Source-only checkpoint; current-source execution qualification remains pending.

- Borrow exact authored AST declarations during uncached, import-free,
  invariant-free synthetic projection resolution (partial OPT776). The sealed
  presentation owns only an optional scalar main, retains complete source/HIR
  verification and reduces only the reservation for the absent AST copy.
  Cache/import/invariant paths remain paid owned inputs. Owning parity,
  pointer, allocation-free overlay Drop and budget controls are authored;
  qualification and original Catalog/Shift fit remain pending.

- Chain decoded-identifier fingerprints through 64 bounded Copy buckets (#748/#771) in the generated request-view record decoder and the Catalog Normalizer's first-failure scan, so a probe walks only its bucket instead of every prior entry. Bucket heads and links are ordinary reserved `Vec<usize>` backing (64 and 256); full decoded-token equality still decides every equal fingerprint, including deliberate collisions. Grammar/cardinality/schema/duplicate/total/provider order, offsets, the ASCII 1..16 request policy, the 1..64-byte UTF-8 id policy, fuel and public limits are unchanged; the eight-server scan and the frozen pairwise reference stay direct. A request-view max-shape regression (256 colliding/escaped rows, 257th refusal, last-row duplicate, early-duplicate/late-schema/grammar order) is authored on interpreter/native/Wasm. Source-authored only; qualification and fuel effects are unmeasured.
- Replace native lexical-anchor Block/Match prefix rescans with the existing fixed-depth borrowed child cursor. Authored order, exact anchor ambiguity, assignment identity, iterator tail behavior and the 256-frame/1,000,000-work bounds remain unchanged; both actual Block scans are paid before traversal. Independent indexed-order, wide linear-debit, exact/one-short and hostile depth/duplicate controls are authored; qualification and performance measurement remain pending.

- Label previously unlabelled resolved-core builder reservations with compiler-owned operation stages, retaining the first sticky refusal and restoring nested labels. The 64 MiB budget, reservations, forecast and construction behavior are unchanged. Catalog’s prior 2,048-byte refusal remains unattributed; source-only diagnostic controls are extended, with qualification pending.

- Separate recursively retained interpreter Binary/If/Call/Block bodies from the giant expression match, preserving their original code and charging once at entry. Existing terminal-order tests now label each exact route/backend before dispatch. The retained debug artifact showed a 125,024-byte old evaluate prologue; the new artifact and full 256-frame canonical status/fuel/cleanup parity still require qualification. Worker stack and all admission limits are unchanged.

- Repair private BytePartition source controls against actual compiler contracts: admit only the checked usize-to-i64 scalar publication conversion in the current graph, keep owned aggregate returns on a non-entry helper, and preserve the 256/257 conservative view boundary with independent actual loan-site counts. Ordinary admission stays closed; original 4096 and hostile receiving controls remain unchanged and qualification is pending.

- Author private original-source native partition receiving (#746): a current sealed source projection selects shared carrier/helper bindings before canonical function emission, stages the actual operation failure before commit, and settles one invocation registry before publishing the result. Original 4096/count and four-status O0/O2 owning controls are authored. Ordinary/public admission, consuming iteration, Borrow-parameter receiving and complete native runtime funding remain closed or pending; no execution claim.

- Retain the first source-selection refusal from the existing fused construction derivation, preferring the authored main. SPX-F130 now reports its held function location and bounded shape guidance; legacy constructions point to the ordinary route without reducing requirements. Admission, ambiguity, source diagnostic precedence and no-fallback behavior stay unchanged. Existing hostile and legacy controls are extended; executable qualification and agent savings remain pending.
- Correct bounded agent language help for static borrowed UTF-8 literals, explicit fused source opt-in versus ordinary native builds, and exact-zero lexical guard completion. Add compiler-checked source examples and preserve the existing help budgets and pending qualification boundary; the diagnostic projection is regenerated by its owning producer.
- Author bounded read-only exact-type codec shape explanations (#773) using existing generator predicates and selector metadata. Current source/revision receipts, optional unmet policy, actual import discovery and whole-row continuation remain separate from candidate/backend admission. Owning source controls are authored; execution and #722 discovery trials remain pending.
- Author a reusable decoded-key fingerprint index in `std.data.json.dec` (#771): `decoded_fingerprint` folds one token's canonical decoded bytes once into bounded Copy metadata (decoded length 1..=limit, hash mod 65521), `fingerprint_entry` packs it with the opening offset, and `fingerprint_match` rejects unequal fingerprints while every equal fingerprint, including each collision, runs the exact `decoded_token_eq` comparison. The Catalog Normalizer's first-failure scan uses it for all 1–64-byte decoded UTF-8/NUL/escaped ids in place of its `item-###` filter, preserving input order, second-occurrence offsets, preceding grammar/schema/enrichment errors, checked totals and no-prefix publication. The pre-change pairwise batch/record pair is frozen as an independent whole-application reference. Host decoded-byte oracle cases cover deliberate ASCII/non-ASCII/NUL/64-byte-prefix collisions, escaped/surrogate/raw equivalence, 64/65 bounds, 256 rows and earliest-duplicate ordering. Source-authored; qualification, runtime and token effects are unmeasured.

- Author source-bound defining-record sidecars and borrowed retained type closure for explicit monomorphic type imports (#745). Current module/type pointers, revision, layout and field namespace facts authenticate only the demanded declaration on the same preparation transferred into replay; exact Vec field-read digests and cumulative full-chain controls are authored. Generic instances, unsupported provider bodies and broader typed closure remain closed; execution qualification is pending.
- Repair three fused receiving drifts against the frozen original 33/4096 receipts (#747/#768), sources unchanged. Native: the owner prelude's resource ABI now runs the owner's complete selected revalidation through a new owner-only constructor instead of ordinary validation, which refused the joined loop with `SPX-H006`; raw programs keep ordinary validation. Core-Wasm: a leased payload view now ends only by its exact `SliceView` loan, rederived from authoritative end edges that must be dead on every entering edge. It ends at every end point (the operand after its last read and the short-circuit join skipping it) with guarded ends, not at the transient Vec-operand loan sharing its site that retired it before `view_len`. Interpreter: successful checked arithmetic no longer builds and drops its overflow status (four allocations per row), fuel/depth exhaustion and every other out-of-band flow (guard refusal, cancellation, materialization limit) settle only a certified empty ownership state and never reuse the failure exit of the expression they stopped at, and only an actual language failure matches its exact operation-failure lane exit. Account bounds are unchanged. Positive, hostile and guard-text controls are authored and unexecuted, pending the parent batch.

- Author the explicit source-only `fused-construction-v1` run/build facade (#768): read and parse once, hold the sealed full-validation owner through receiving, require a finite caller managed account, preserve ordinary route refusal and expose only settled results. Native/Wasm fuel is not advertised as interpreter fuel; paired package publication and target-specific account contracts remain mandatory. Original 4096, hostile option, failure and actual allocation/Drop gates are authored; qualification and broader #747 completion are pending.

- Authored private native fused-row receiving now requires the concrete full
  selected owner and freshly revalidates its immutable source/HIR. Exact row
  backing is funded on the same held physical ledger at the original Vec
  boundary; address-bound receipts preserve pointer geometry and one allocation
  attempt through cleanup. Original 4096-row O0/O2 and cumulative account gates
  are authored, with execution qualification pending and default routing closed.
- Repair v0.10 interpreter leased-byte reads after the owner core made refusals sticky: thread mutable registry access through borrowed views and compare two authenticated loans together without payload copies. Add paired-read and foreign-loan regression controls, restore stale test API usage, and apply the required Rust formatting while retaining the workspace graph test size budget through an unchanged test submodule. The all-targets/all-features workspace compile and 26 owning regressions passed; the full profile stopped on five unchanged v0.10 documentation failures, and the separately selected interop unary depth fixture still refuses with SPX-H006.

- Finish the installation implementation batch against released v0.9.0: advertise both per-user scripts and five native archives from recorded hosted evidence; preserve receipt-scoped files during upgrades; retain Windows rollback material through atomic receipt publication; add real previous-release upgrades and shared Windows CLI/daemon acceptance; retain deterministic Homebrew/WinGet proposals and a post-release package-channel gate. Release-note limits now count UTF-8 bytes. The consolidated five-target installer/channel qualification passed at `0c9c2a2fe` in run `38156173827`, and the public Homebrew tap serves v0.9.0 on both native macOS architectures. The attempted full quality profile hit inherited v0.10 compiler error E0596; WinGet public indexing remains subject to external moderator approval.

- Admit an optional `;` after a bare valued lexical-exit guard (`if skip { continue; } else { 0 };`) when another block item follows (#766). The parser reuses the existing StatementIf marker, tree, discard name and canonical text of the unterminated spelling, and admits it only when a parsed exit is present and the next item cannot continue the value `if`, since canonical text drops the `;`. Generic discarded initializers, conditions, postfix/operator continuations and other value boundaries keep `SPX-T312`; `SPX-T313`, `SPX-P209`, `SPX-P106` and scalar-only discard are unchanged. The source contour now also requires the marker's normalized shape and, mirroring HIR, a guard whose every normal completion is the scalar discard zero; owned, aggregate, borrowed, non-`i64` and nonzero normal arms get a source `SPX-T312` in both spellings instead of a later HIR `SPX-H006`. Differential, hostile, nesting-bound, cache/graph and three-backend regressions plus updated compiler-checked help are authored; qualification is pending and no efficiency gain is claimed.

- Restore proved-absent root cleanup storage in the summed constructor-exact cached forecast (#764): literal, unary and binary roots, which every resolver path builds as `Value` primitives, omit only their four storage footprints from each retained parsed/semantic HIR copy. Children, checked/lazy failure blocks, bookkeeping, identities, strings, carriers, unproved fallback kinds, caps and live reservations are unchanged. Independent census, resolved inventory/plan, malformed-census and exact/one-short controls are authored but unexecuted; owning application qualification and any recovery remain pending.

- Author a borrowed current private type authority view (#765). Ordinary, compact and declaration-fact validation callers no longer rebuild an owned top-level function/type map. They reuse the invocation's authored index only after exact caller, member pointer, path, module, kind, explicit-identity, census and charged function/type kind-census proof. Slices with class methods keep the old map. Root/cursor reservations, duplicate/foreign refusal, work limits and quotas are unchanged; the proof's added scans are charged. The saved-map differential, hostile binding and exact/one-short/Drop allocation definitions await grouped qualification. The normalizer refusal causality, admission and any CPU or agent gain remain unclaimed.

- Author a single-walk retained helper closure graph (#763): a sorted borrowed directory of caller functions plus only authenticated selected members, grown with charged moves and comparisons, original-order ordinals, contiguous outgoing-edge ranges and one Kahn visit per edge under the existing preparation. Unchanged target authentication and provider receipts precede every publication; the saved complete-entry oracle, irrelevant-provider/long-ID default-cap controls, walk/visit counters and exact/one-short entry definitions await grouped qualification; no measured saving is claimed.

- Author an invocation-local borrowed helper directory (#762), preserving provider inventory, source authority and authored order while classifying each eligible body once. Independent old-capture, hostile identity, and exact/one-short work/backing controls await grouped qualification; no measured cost gain is claimed.

- Author ordinary checked LF-only NDJSON framing and Copy structured faults (#760), composed through actual receiving byte ranges in Catalog Normalizer. Preserve total legacy wrappers, frozen error ordering and 160M oracle; independent original/backend and hostile receiver definitions await qualification. Numeric frames carry no owner or generation authority.
- Authored exact borrowed Str/Slice helper-root and scalar-u8 conversion replay; added guarded Copy Option-u8 metadata, distinct-case, ordinary reader and factory-budget controls. Option receiving admission remains closed pending cumulative schema/inventory metering and executable qualification.

- Author a defining-source-bound retained static-UTF-8 composition with imported pure monomorphic scalar helpers (#745). Borrow exact provider HIR, authenticate the whole acyclic closure and replay every helper's real status/cleanup proof with one cumulative work/backing owner. Equal-name aliases, checked failures, stale/hostile provider and plan controls, saved local backend comparisons and exact/one-short allocation/work definitions await grouped qualification; broader #745 remains open.

- Activate deferred lexical replay resource selection and exact expression-scoped Copy factoring (#759), retaining independent lexical/certificate/ownership validation, multiset traces and unchanged enumerated/work ceilings. Keep selected physical provider/type exclusions and cumulative backing/work ledgers. Whole-entry, forced-strategy and immutable original ShiftSim qualification remain pending.

- Attribute seven previously unlabelled live workspace reservation seams with compiler-owned operation stages. Keep exact ledger charges, nested-budget resets and sticky first refusals. Exclude only exact borrowed Vec length/capacity observations from invented census operation failures, retaining every child path and independent enumeration control. Pin the frozen two-Bytes record profile to its documented five operations. Grouped qualification remains pending.

- Repair independent terminal-expression cleanup classification, exact borrowed String-slot result replay and matched loop admission. Preserve nested type refusals, cached-HIR hostile controls and existing lifetime boundaries. Replace audited projection wildcards, compact CLI prose within its unchanged budget and use saturating growth arithmetic. Grouped executable qualification remains pending.

- Advance ASCII once in ordinary UTF-8 scans and reuse checked quoted lengths in generated UTF-8 sizing. Preserve fallback, earliest faults, invalid short circuits and all limits; frozen original/backend differential definitions await grouped qualification.

- Keep generated UTF-8 validator identities while sharing bounded scalar byte
  kernels through the existing JSON scan/UTF-8 source modules (#753); owning
  executable qualification pending.
- Derive lexical terminal paths from exact nearest-loop breaks, actual generated continue advances and function-return postconditions; retain full authored structural scans and unchanged path/work limits. Independent enumeration and reservation regression definitions await qualification.
- Authored typed `vec_of<T>(...)` construction with bounded hygienic expansion, independent source/HIR provenance, selective Graph v81, ordinary per-push call commits, and private backend regression definitions. Eight-server/two-item examples adopt the syntax; all executable qualification and efficiency measurements remain pending.

- Read each ordinary JSON string-framing byte once in the source scanners and Query plain-byte path, preserving eager offset arithmetic, escape policies and failure encoding. Retain independent original kernels and all-byte/backend differential definitions; grouped execution and measured benefits remain pending.
- Added a summed exact cached construction fallback distinguishing parsed-only
  from semantic HIR retention, preserving old fitting receipts, quotas and the
  uncached-only peak/filter boundaries. Owning qualification remains pending.

- Repair terminal record-arm HIR admission and native resume-only scope cleanup; preserve independent contour/authority proofs. Add whole-token ASCII validation with the unchanged UTF-8 fallback, and correct owning fixture shapes and bounded help without changing limits. Consolidated qualification remains pending.
- Author same-storage primitive String-slot lowering for interpreter, native and private Core Wasm, preserving whole-Vec loan expiry, Vec/2 failure, resume-scoped commits and separate owned-Str/Slice/foreign extent boundaries. Exact allocation/copy and hostile-provider regression definitions await executable qualification.

- Authored the bounded primitive `vec_str_at` frontend, fixed String signature,
  scoped whole-owner provenance, fused byte-view identity, and selective Prelude
  v17/Graph v80 replay. Owning regressions are unexecuted; backend/application
  qualification and cost evidence remain pending.

- Add lazy ordinary JSON scalar paths for ASCII UTF-8 and selected escape kinds. Preserve the original checked arithmetic at near-limit offsets and retain independent original kernels in owning differential definitions; backend qualification and measured work remain pending.
- Adopt explicit business sort keys over Catalog wire rows, removing the intermediate SortItem carrier and output Vec rebuild while retaining complete pre-selection validation, wire order, bounded metrics, and the independent original 23-case pipeline oracle. Owning qualification and measured benefits remain pending.
- Compose exact owned normalization Input with existing independently admitted flat collection outcomes at ordinary match tails. Preserve malformed-shape, ownership, provider, cleanup, ABI and quota guards; source/HIR and three-backend owning definitions await executable qualification.

- Generate direct ASCII scalar/advance checks for JSON identifier validation and owned UTF-8 prefixes, retaining original escape/non-ASCII validation and all grammar, size and fuel limits. Independent original-path differential and maximum-capacity backend gates await qualification.
- Retain inactive iterator Done storage in its exact authored region and confine
  owned record Bytes-field moves to authenticated match-arm bindings. Preserve
  full structural replay and path limits; grouped backend qualification pending.

- Authored scalar expression statements: intermediate Copy scalar `expr;` keeps canonical spelling and lowers to hygienic immutable ordinary lets. Final-tail, underscore, owning discard and lexical initializer boundaries remain checked; qualification pending.

- Retain actual lexical String temporaries until canonical settlement and authenticate iterator condition feasibility across construction, replay, native and Wasm routes. Make isolated help links self-contained, preserve compact diagnostic advice and restore Projects help within its existing budget. Grouped owning qualification remains pending.
- Author bounded private nominal layout reconstruction behind explicit library roots, with fresh synthetic aliases, unchanged authored visibility/edges and quotas, exact clone forecasts, and hostile owning definitions. OPT #754 owning executable qualification is pending.

- Repair exact owned-record clone loans, independently authenticated cross-row Vec renewal, selected lexical skeleton reservation, and Wasm continuation after certified bottom statements. Preserve owned Str carriers and derive npm's exact fixed memory extent independently of public result authority. Reconstruct compiler Vec facts for retained nominal fields without widening imports. Grouped owning qualification remains pending; quotas and public ABI admission are unchanged.
- Preserve exact native String-copy and encoder Bytes-OOM observations, all full-bound UTF-8 wire cases, ordinary-versus-lexical record authority and owning closure refusals. Clarify fresh discard names in agent guidance; `_` remains an ordinary binding.

- Repair borrowed-Str byte-writer proof signatures, exact-extent interpreter search, nested final-UTF8 native borrow arguments, and certified bottom-binding Wasm lowering. Consolidated owning qualification remains pending; foreign ingress, source admission and resource limits are unchanged.

- Replace value-proportional JSON byte and UTF-8 offset probes with existing checked numeric conversions; retain contracts, grammar and fuel limits, with all-byte source conformance awaiting grouped execution.

- Author OPT #750 linear saved-cursor work debits for selected primitive replay,
  renewal reconstruction and resolved byte-helper proofs, preserving work/depth
  and physical bounds with exact/one-short gates; owning execution remains pending.
- Keep complete original HIR authority for selected final-UTF8 resource ABI
  preflight while retaining the exact filtered emission closure and resource
  refusal gate; authored exclusion/forgery regressions await owning execution.
- Repair native owned String view validation to retain exact owned extent while keeping foreign root and internal Slice bounds separate; select constant-space linear contains only for owned-view programs. Author long-view, matcher, ingress and backend settlement controls; executable qualification is pending.
- Move scalar-match guard and arm-value cleanup replay onto the existing bounded heap continuation machine, retaining path order, failure selection, String result transfers and limits; owning regression definitions await grouped qualification.

- Authenticate the compiler-owned owned-Bytes borrow projection in the selected
  final-UTF8 profile, retaining exact intrinsic-call validation and refusing
  Array views or named aliases. Extend the JSON helper inventory oracle to
  visit admitted byte-array literal leaves without changing field-read, clone,
  wire or backend assertions. Grouped executable qualification is pending.
- Author OPT #748 collision-safe decoded-identifier duplicate prefilter in ordinary generated request source, retaining full equality on matching fingerprints and existing fuel, cardinality, grammar priority and domain refusals; owning execution remains pending.

- Propose the unimplemented OPT #746 owned Bytes consume-and-partition contract: bounded disjoint leases, exact staged transfer and selected-domain lifetime, without changing existing allocation quotas or admitting the maximum-row constructor loop.

- Authored consuming owned-record outer Vec renewal with independently recovered
  iterator authority, existing v15 reservation replay and selective Graph v79;
  native/Core-Wasm and hostile regression definitions await qualification.

- Author a separate selected-file resource profile with 256 raw argv and the
  existing v28 String/output envelope. Add a LogLens reference whose source
  owns usage and whose wrapper grants only the selected file, plus an opt-in
  capability-authenticated future setup. Preserve original CLI49, retained
  tests, historical evidence and TypeScript task; qualification remains pending.

- Add an invocation-selected native64 Unix file-input profile with an optional
  host selector that preserves complete application argv. The first checked
  read lazily acquires one held regular-file descriptor under an explicit
  follow policy; settlement precedes staged output publication. Retain the
  existing relative-root no-follow provider. Owning O0/O2 regressions are
  authored; executable qualification and efficiency measurements are pending.

- Correct lexical completion graph facts, exact iterator argument-slot reuse,
  scoped literal JSON writes and admitted workspace/cache fixtures. Add a
  selective authenticated lexical npm recipe while retaining frozen v8 bytes
  and refusals. Document the grouped contracts in the specification catalog;
  focused executable qualification remains pending.

- Render derived application JSON responses through ordinary functional Bytes
  writers after complete length preflight. Add exact runtime-sized bounded
  allocation, independently proved nonallocating helper renewal, selective
  cleanup v19 and graph v76, and retained-workspace/cache/backend composition.
  Preserve wire ordering, escaping, limits, source authority and old profiles.
  Grouped executable qualification and physical/task-cost measurements remain
  pending; no measured efficiency improvement is claimed.

- Repair Copy-record Vec shared-read classification, authored multi-key sort
  renewal arity, absent-sort workspace allocation, exact scratch-refusal
  witnesses and lexical latch replay order. Retain fixed budgets and independent
  hostile checks; replace malformed fixtures with admitted source cases.

- Specify recoverable String allocation and author a private explicit-context C
  kernel plus physical failure probes. Production proof, code generation,
  interpreter/Wasm injection and typed application outcome integration remain
  open; this private precursor does not complete OPT #724.

- Author statement-tail lexical break, continue and return with independently
  bound function/nearest-loop targets, source-for latches, selective cleanup v18
  and loan v3. Preserve accepted acyclic returns and old schema bytes; keep
  initializer/argument/aggregate/closure/unsafe/yields crossings closed. Add
  bounded `help language author:lexical-exits` and source/HIR hostile definitions.
  Executable qualification and full OPT #734 acceptance remain pending.

- Eliminate zero-argument nominal identity traversal carriers and duplicate
  retained-key allocations through an exact bounded stack probe. Charge its
  scratch storage and keep generic/oversized identity handling, retained facts
  and encoded identities unchanged. Correct the grouped fixtures and private
  String-view host, and preserve authenticated cleanup-history debits at call
  commit. Executable verification remains pending.

- Normalize acyclic function guard and terminal match returns to independently verified value
  control flow, moving each continuation once and retaining contextual loop
  and closure refusal. Add canonical, graph, ownership-plan, runtime and
  failure regressions for the grouped implementation batch. Execution is
  pending; general lexical exits and OPT #734 remain incomplete.

- Derive bounded application codec plans against one immutable authored Project
  revision and validate the complete combined candidate before returning one
  exclusive new bundle. Preserve exact authored sources, candidate inventory and
  per-entry profile/bounds receipts; adopt the real paired ShiftSim setup and add
  drift, overlap and no-partial-output regressions. Execution remains pending;
  no managed publication authority or efficiency gain is claimed.

- Derive bounded nested JSON responses with recursive length preflight, borrowed
  record paths and up to two existing Vec owners. Repair owned Vec renewal,
  projected Wasm borrow calls, stream-to-nested-result joins and independently
  authenticated workspace schema selection. Reuse final loan candidate storage
  for independent backing charges and preflight selected generic scratch once.
  Add scoped language help and checked application formatting. Full backing
  charges, canonical cleanup and runtime limits remain unchanged. Grouped
  executable verification is pending; no current efficiency gain is claimed.

- Intersect retained loan-plan backing keys with a bounded full HIR walk,
  reserving complete scratch capacities for distinct proof candidates while
  preserving legacy receipts and the unchanged builder cap. Align finite
  owning-match cleanup, projected String reads and byte-range failure status
  replay. Repair generated JSON ownership patterns, genuine stdin bootstrap
  readers and direct nested-type imports; derive authenticated concrete record
  Vec defaults and check nonallocating response reads on the actual HIR surface.
  Grouped executable verification and live efficiency measurement remain pending.

- Pre-size retained loan-census scratch once per module, keeping complete
  reservations and the 64-MiB builder limit. Compose finite owned collection
  matches, Copy-record loop renewal and nested record layouts across source,
  HIR, cleanup replay, native and Wasm paths. Correct shared Node fixture
  arguments and bound the JSON help card. Grouped executable verification
  remains pending; no token-efficiency gain is claimed from static checks.

- Hoist generated JSON key views before loops and authenticate finite imported
  decode/encode result shapes and flat Vec element aliases. Correct authored
  example identities and native UTF-8 fixture roots/readers while preserving
  assertions, hostile cases and profile refusals. Executable verification is
  pending.

- Repair generated JSON effect-binding names and move fixed decoder key arrays
  outside loops. Authenticate nested collection cleanup and finite typed Project
  import joins across source, HIR, replay and native ownership paths. Preserve
  earlier profile refusals and original application corpora; grouped executable
  verification remains pending.

- Read named String views without cloning their owner in the interpreter and
  replay the closed conversion status table. Retain full-capacity spare HIR slots
  only when their cumulative charge is cheaper than replacement storage. Add
  exact-limit and one-byte-short witnesses; no measured token or memory advantage
  is claimed before execution.

- Add read-only typed-installation verification and preserve completed-stage
  failure evidence. Import byte-authenticated formatter outputs and repair
  terminal help and private adapter fixtures without reducing acceptance checks.
  Current-source pin regeneration and application qualification remain pending.

- Generate scoped Vec-field reads for collection-response preflight and rendering,
  preserving direct Row helper APIs, complete validation, wire bytes and limits.
  Retain explicit owning-clone failure coverage and add a clone-refusing positive
  witness for the generated two-String path. Avoided deep copies are a source
  finding; grouped execution and measured efficiency remain pending.

- Repair nested-outcome admission for the documented pure, no-export Project v8
  JSON-codec route using the actual selected export roots. Preserve public and
  older command refusals before unused-helper cropping and all ordinary source,
  HIR and cleanup checks. The real derived-project regression is source-authored;
  grouped execution remains pending.

- Route Graph v73 projected String views and v74 nested owning outcomes through
  concrete ownership rendering even without incidental Vec or loan features.
  Preserve exact additive schemas, source replay and frozen legacy refusals;
  the new routing regression is source-authored pending grouped execution.

- Release completed JSON-codec parse/round-trip temporaries before the full
  candidate Project rebuild, and move its canonical source buffer through that
  unchanged admission path. The source-only handoff regression preserves full
  typing refusals and original inputs; measured memory savings remain pending.

- Transfer completed Project semantic graph JSON and digest into retained state
  without cloning their owned buffers. Keep rendering, hashing and cumulative
  budget charges unchanged; pointer/capacity, digest and refusal regressions are
  staged for the next grouped check. No measured memory or token gain is claimed.

- Remove the standalone text/format runtime renderer's full-HIR clone by
  borrowing its authenticated selected functions. Preserve import order and
  exact artifact bytes; a selected/unselected parity regression is staged.
  Execution and any measured memory or agent-cost benefit remain pending.

- Align direct owned formatter Place transfers across cleanup construction,
  independent replay, native and Wasm with the interpreter; preserve ordinary
  String clones, pre-commit failure cleanup and post-commit worker settlement.
  Bind standalone format status 34 separately from conversion status 21; source
  regressions are staged and grouped execution remains pending.

- Reuse fully selected exact HIR carriers and the final uncached workspace
  loan-inventory allocation across functions,
  retaining full capacity charges, source ownership and the unchanged 64 MiB
  pattern gate. Repair Graph v75 generic-render routing and native projected
  Vec move/drop fixture obligations; grouped execution remains pending.

- Stage OPT-731 bulk UTF-8 codec materialization after complete existing token
  validation, retaining escaped decoding and exact input bounds. Escape-free
  quoting uses a bulk String copy; native length-delimited concatenation writes
  directly to one final carrier. Add scalar/escape/bound and physical native
  allocation/copy witnesses; current-head runtime and efficiency remain unverified.

- Improve manifest authoring help for quoted dependency keys and unsorted source
  lists without changing the closed grammar or stable refusal codes/messages.
  Traverse scoped Vec-field arguments in all affected owning test walkers.

- Author OPT-730 scoped `vec_field` reads over authenticated owned-record Vecs.
  Preserve exact carrier loans and field/index provenance, avoid semantic owned
  clones, retain sticky Vec bounds failure and bind checked-cache v7 to canonical
  selectors. Join conditional Graph v75, native and Wasm/Node field reads,
  source-index/repair and scalar/view/alias/hostile allocation-budget regressions.
  Owning execution and application qualification remain pending; no efficiency claim.

- Author bounded nested-request streaming derivation with a source-derived fully
  escaped spelling envelope, unchanged strict normalizer and one-call typed owning
  result; limits stay fixed and owning/application execution remains pending.

- Author the finite bounded nested-request source decoder for OPT-724: explicit
  acyclic record paths, existing Vec element carriers, bounded Unicode strings,
  whole-grammar/schema validation before owning construction, and proper typed
  malformed outcomes. Stage independent derivation/hostile and three-backend
  configuration/order gates; execution and full streaming acceptance pending.

- Author OPT-729 properly tagged outcomes carrying authenticated nested owning
  records. Preserve scalar error cases without a default payload, canonical
  case-qualified cleanup, existing capacities and frozen command profiles. Stage
  source/HIR/cache/Graph v74 and three-backend success/failure/zero-allocation
  error regressions for v32; execution and nested codec qualification pending.

- Author OPT-728 rooted record-field String views: exact source/HIR path and
  loan authentication, fused byte provenance, no-copy interpreter reads and
  Graph v73. Stage no-clone and failure-settlement regressions on interpreter,
  native O0/O2 and Core Wasm; execution and application adoption remain pending.

- Author OPT-727 bounded nested record composition with existing Vec owners,
  authenticated projected reads, fieldwise cleanup, distinct native/Wasm
  layouts and Graph v72 replay. Stage same-source success/failure, structural
  boundary, cache/loan and frozen-profile regressions for the v31 private
  command successor. Execution and application qualification remain pending.

- Correct native borrowed-root charging to identify actual external function
  entry rather than the first private borrowed frame. Internal owned Bytes
  forwarding preserves its existing 131,072-byte capacity, while external
  Slice/str input retains the cumulative 65,536-byte bound. Stage interpreter,
  native O0/O2 and strict Wasm capacity/root-bound regression; execution pending.

- Close the reserved String/conversion identity alias gap: authored declarations
  and retained HIR cannot impersonate compiler intrinsics by stable ID or
  executable function name. Add independent source/HIR guards and hostile
  cache-origin/template/instance regression sources; execution is pending.

- Author OPT-725 checked `char_from_i64` Unicode scalar conversion across the
  source/HIR intrinsic contract, interpreter, C11 and scalar/aggregate Wasm.
  Preserve byte conversion behavior and existing failure status; stage exact
  scalar boundaries, hostile graph/cache/HIR, lazy evaluation and staged-owner
  cleanup gates. Current-head execution and codec qualification remain pending.

- Author the owned identifier-request successor for OPT-724: checked derivation
  now emits actual String and authored-record vectors, deterministic encoding
  without retained input spans, and the existing whole-stream normalizer under
  original authority. Add independently authenticated private owning outcomes
  while preserving Copy-only and older command profiles. Detached input,
  unrelated catalog, partial materialization, backend and native stream gates
  are authored; execution, general nested codecs and efficiency remain pending.

- Author a separate Catalog23 application cohort with the unchanged staged
  requirements/corpus/oracle, fresh Project v30 source/compiler/native
  qualification and matched Codex arms. Retain the strong dependency-only
  TypeScript bootstrap, independently compile its authored source with pinned
  tsc/Node and preserve complete runtime module bytes. Qualification, owning
  mocked checks and live measurements are pending; existing cohorts and
  historical evidence remain unchanged.

- Add an explicit ShiftSim round-4 Project v30 owned-data authoring condition,
  fresh source/compiler/native-bound all-15 qualification, and pre-dispatch
  drift guards. Preserve historical rounds and the strong TypeScript prompt
  and bootstrap; disclose changed SEM harness context with unknown token/billing
  fields. Owning mocked checks and actual current-compiler qualification await
  grouped validation; no new live cost or acceptance result is claimed.

- Author the remaining OPT-723 owned-leaf vector slice: explicit deep clone,
  grouped replacement, bounded reserve, stable scalar/text ordering and
  consuming traversal, with independent source/HIR descriptors and private
  interpreter/native/Wasm projections. Add Project v30 while retaining frozen
  stream/public boundaries, Bytes capacity charges and ordinary cleanup replay.
  Pointer-inventory, partial-clone failure, stale authority and profile gates
  are authored; grouped execution, application acceptance and efficiency
  qualification remain pending.

- Bound default language help and application-route discovery, preserve the full
  reference under `help language all`, and page exact checked library signatures
  with explicit prerequisites and deterministic continuations. Correct the
  starter command grammar; current-head help gates and live measurements await
  the grouped batch.
- Add closed checked-source identifier/request-view codec profiles and incremental
  stdin JSON normalization for #724, with bounded Copy-view collections, source
  span revalidation, raw-versus-normalized diagnostics and provider-observed
  boundary fixtures. Source implementation only; combined execution gates and
  full application acceptance remain pending.

- Add checked-source derivation of ordinary application JSON codecs for private
  flat scalar records, typed invalid-input outcomes, exact output preflight and
  exclusive-create CLI publication. Preserve original profile admission and
  scanner semantics; first-tranche backend gates remain pending.
- Add the source-checked `string_format` literal operation with bounded brace
  grammar, grouped owned-argument staging, raw-template HIR/graph projection,
  and private interpreter, C11 and Core-Wasm rendering. Current-head focused
  and owning executable verification are pending.

- Store immutable loan endpoint and edge identity lists as exact boxed slices,
  retaining list order and cache encoding while charging shrinking overlap.
  Preserve conservative construction prebounds and exact retained payload census.
- Borrow retained user-function and static String/Str parameter descriptors
  during HIR validation; preserve owning generic signatures, error identities,
  recursive parity checks, and the iterative frame bound.
- Author ordinary logical text-collection declarations for faithful application schemas, with independent source/HIR structural facts and unconditional transitive runtime-use refusal. Add exact v29 stream-input Bytes/length outcomes without changing grants. Declaration, graph/cache and hostile gates are authored; runtime String-vector support is not claimed.

- Extend OPT-723’s unqualified collection tranche with independently checked two-case results owning up to two flat Copy-record vectors, private layout/cleanup carriers, and Copy-record variant loop calls. Actual-cardinality, hostile replay and exact floating-payload gates are authored; execution and application/agent qualification remain pending.

- Author Project v29 `language-command-io.stream-data.v2`: independently
  authenticated private Copy-record/Vec transport and exact bounded codec
  outcomes, with unchanged scalar command roots, stream authority and caps.
  Keep v27 closed; add source/retained/prepared/native and hostile-profile
  regressions. Execution and benchmark qualification remain pending.

- Author the bounded Copy Record Collections v1 core tranche: nominal scalar
  records in Vec, Copy reads/writes, named-field loops and deterministic field
  ordering across interpreter/native/Wasm. Preserve the 65536-byte scalar
  storage ceiling and existing public/Project profiles. Focused execution and
  matched application benchmark qualification remain pending.

- Attach the final resolved-core builder phase's first sticky reservation
  evidence to SPX-G171 help, preserving the exact message, ledger behavior,
  independent retry budgets, and unknown inner-operation attribution.
- Bind Native Rust Interop accounting pins to exact old/current nine-component
  reservations on unchanged canonical fixtures. Verify every retained-byte
  delta and derived sum plus byte-identical complete hostile HIR/cleanup/loan
  data; retain all limits, minus-one gates and four source SHA pins.

- Fix Native Rust Interop's depth-512 reservation by separating the three
  possible HIR identity backings from each single cleanup identity reference.
  Preserve the full backing-growth allowance and unchanged 32 MiB limit.

- Fix the unchanged 64 MiB pattern workspace gate with a final uncached profile
  that reserves the complete asserted expression footprint and audited identity
  carriers, then independently replays call facts against borrowed immutable
  edges. Keep all live debits, hostile checks and earlier profile receipts.

- Refresh workspace artifact KATs only after exact byte reconstruction of 62
  complete historical documents, including nested operations and review inputs;
  retain every limit, domain, replay, no-write and hostile assertion.

- Bind the hostile cleanup capacity pin to the measured shared-identity layout;
  complete canonical HIR, cleanup, and loan proof bytes remain unchanged.

- Refresh target and patch-evidence KATs after full native-byte reconstruction
  reproduces all 18 prior pins from only the result initialization relocation
  and authenticated digest consequences; retain validator and replay hostiles.

- Refresh freestanding artifact pins after byte-for-byte proof of the native
  result initialization relocation and its authenticated envelope consequences.

- Preserve exact cold/warm workspace graph accounting by measuring only loan
  capacities that can shrink on HIR clone. Keep immutable identity storage and
  full census scratch charged by their owning retention/replay paths; invalidate
  prior cache capacity metadata with checked-HIR compatibility v6.

- Reduce validation allocation by borrowing byte-operation signatures and
  retained zero-argument nominal facts, constructing byte-slot labels only
  when retained, and omitting loan census scratch for HIR-covered identities.
  Preserve conservative fallback accounting and the 64 MiB builder ceiling;
  add exact-budget, refusal, hostile-HIR and backend-composition regressions.
- Explain unknown import identities with a bounded query for the validated
  provider. Bind the CLI library index assertion to its complete catalog rows.

- Share immutable expression-identity backing storage across HIR clones while
  preserving byte equality, ordering, hashing, cache encoding and graph output.
  Account retained loan-proof vector capacities and each distinct backing
  allocation, including headers and the temporary charged inventory. Keep all
  CFG points, edges, independent replay and builder limits; the current-head
  executable gate remains pending.

- Avoid allocating unused cross-file edge paths for import-free modules, borrow
  retained HIR expression identities and lazily derive authored type-site IDs.
  Preserve complete edge replay, capability facts, canonical bytes and every
  builder pre-charge/limit; add zero-allocation and forged-edge regressions plus
  the unchanged-budget standard pattern workspace gate.

- Compare canonical HIR expression and value identities directly with their
  retained bytes during validation, removing temporary comparison strings.
  Preserve exact length-delimited identities, cached-hash checks, forged-HIR
  rejection, source-graph bytes and every builder limit/pre-charge. Add encoder
  differential, UTF-8, collision, budget and frozen-graph regressions.

- Add an opt-in bounded native target for Project v26/v28 source-command
  tests. The route compiles the authenticated test-module roots, enforces
  per-root timeout and combined-output bounds, and reports
  `semaprax.native-test.v1`; the current-head executable gate remains pending.

- Avoid rebuilding and hashing the fixed rung-two handoff binding on every
  scalar operation. Authenticate it before immutable publication, retaining
  per-handoff execution and settlement checks and supplied-binding refusals.

- Admit authenticated full-root owned-String byte views in the additive Wasm
  Text Toolkit profile. Keep the default Web and standalone internal-String
  v1 profiles closed; exercise fused and named-view cleanup through the toolkit
  runtime.

- Add OPT-704 function identity and existing body context for the unchanged
  loan-analysis work refusal, plus a named-slice repair for loop call diagnostics.
  Preserve the selected code/message, existing blame, missing provenance and
  the million-unit guard. Focused diagnostics and boundary tests pass.

- Add OPT-702 whole-record loop renewal admission for independent named
  `Slice<u8>` and `str` input borrows. Preserve ordinary alias/escape rejection,
  exact owner transfer, and canonical cleanup history. Add source, hostile
  replay, graph, and three-backend regression witnesses. The combined focused
  verification batch and scoped clippy pass.

- Explain the native build/invoke route directly in source-command interpreter
  refusal diagnostics (issue #701). Exact G170/F102 help distinguishes source
  formatting, manifest formatting, bundled imports and native-only profiles.
  Focused diagnostic/help regressions and scoped clippy pass.

- Add explicit `fmt --manifest <semaprax.toml> [--check]` for canonical table
  layout. The mode shares complete manifest semantic validation, while ordinary
  `fmt` keeps formatting only selected `.spx` files. Eight formatter regressions, the CLI snapshot and scoped clippy pass.
- Restore internal owned-String helper admission for explicit owned-data Project entry/test closures while keeping legacy String refusals and effect/borrow exclusions.

- Add `semaprax help shapes kinds` as a complete exact selector index derived
  from the generated language-shapes companion (issue #699). The bare catalog,
  existing lookups, and guide byte limit remain pinned. Four focused CLI
  regressions and scoped clippy pass.

- Keep constructed variant tag domains complete while carrying cleanup flags
  only for reachable owned cases, including scalar yields and failed reductions.
  Match authentication still derives payload inventory from validated HIR.

- Restore the ordinary interpreter direct String signature refusal without
  excluding admitted nominal owned-data records.

- Flush generated webapp publication files through the Windows file handle
  and POSIX directories through their directory handle, retaining staged writes,
  atomic rename, restart validation, and propagated synchronization failures.

- Capture optional raw compiler-output evidence before acceptance builds, with
  fresh reproduction and immutable campaign/trial bindings for source-component
  recounting (OPT #696). Matching file contents remain a final-file proxy, not
  historical authorship. Original campaign evidence is unchanged.

- Provide an opt-in pinned, private TypeScript dependency bootstrap for future
  matched web campaigns (OPT #697), without reference application code or
  scripts. Record supplied tooling and fixed prompt bytes separately.

- Clarify that `help shapes` lists the full catalog and `help shapes function`
  narrows it to matching declaration shapes (OPT #694).

- Report generated-server permission-denied listener startup errors concisely
  with guidance to the limited schema-only offline check, while preserving
  nonzero failure and full server/browser acceptance requirements (OPT #695).

- Admit the exact Project v27 schema when authenticating pure entry/test
  execution envelopes. Preserve canonical reconstruction, digest checks and
  rejection of native-only source-command and unknown project schemas.

- Add a shared browser/API creation preflight using the compiler-derived
  partial permission predicate (OPT #687). Only definitive row denial rejects
  before payload validation; concrete authorization and principal renewal after
  body reads remain authoritative. The generated HTTP runtime regression passes.

- Add the canonical native Project v27 `stdin-stream-data` starter, with
  Scaffold Capsule v6, an immutable borrowed scalar-vector helper, and direct
  CLI/language discovery (OPT #688). Earlier capsule bytes and profile limits
  remain unchanged. Canonical replay, CLI/help fixtures, and native creation,
  checking, building, and streamed execution are verified.

- Preserve ordinary sign-in label whitespace and separate qualification
  contract metadata from the executable TeamDesk gate inventory (OPT #689).

- Accept equivalent field-labelled TeamDesk enum filters while retaining the
  legacy field-qualified clear option and rejecting unrelated `All` controls
  (OPT #691).

- Recognize unique TeamDesk Create/Edit/Delete links or buttons and restrict admitted field-label prefixes to native form controls (OPT #692).

- Add `node server.mjs --self-test-offline` generated-runtime checks for socketless agent
  environments, with bounded language help and regression guards against
  listeners, child processes and writes (OPT #693). Full server self-tests and
  independent application acceptance remain required.

- Repair TeamDesk acceptance readiness and equivalent CSV/audit representations
  (OPT #689), retaining all application obligations and case identities. Frozen
  paid results remain unchanged. Six selected gate regressions and ten hostile
  rescorer regressions pass; separately pinned reference qualification and
  full archival rescoring remain independent evidence.

- Add offline TeamDesk rescore dependency receipts and final-source component
  recounting (OPT #689, #690). Both retain original campaign accounting:
  dependency recovery is hash-bound but does not claim original-runtime
  equivalence, and component metrics remain final-file proxies rather than
  verified authorship or a ratio.

- Admit calls from bounded loop bodies to exact private helpers taking
  compiler-owned `borrow Vec<Copy scalar>` parameters (OPT #684), matching the
  existing Project v27 helper boundary. Owned/non-Copy/counterfeit Vec shapes,
  Vec results, generic aliases, effects, older profiles and public roots remain
  closed; focused verification is pending the combined source batch.

- Reduce repeated Shared Loan Plan checked work by retaining deterministic
  forward reachability within one function build and examining only outgoing
  edges of live loan nodes. The 1,000,000-unit ceiling, fail-closed boundary,
  canonical plan order, independent replay and Graph bytes remain unchanged;
  focused local proof, exact-budget replay and first-overflow checks pass.

- Add `std.data.json.scan` (OPT #680), a borrowed-byte strict whole-document
  JSON facade with bounded depth, UTF-8 and escape validation, explicit
  decoded-key duplicate policy, scalar member/array navigation, and exact
  decimal source spans. The older document and query APIs keep their existing
  behavior. Focused local interpreter/native/Core-Wasm package execution,
  ordinary-project bundling, catalog and help checks pass.

- Add same-owner byte-buffer renewal through CleanupPlan v17 and
  Graph v70. Exact `bytes_set`, `bytes_set5`, `bytes_set1_or5_from_slice`, and
  `bytes_set1_or6_or48_from_slice` assignments retain their prior cleanup
  position across conditional branches and bounded loops while v15/v16 retain
  their meanings. Focused local replay, cache, native and physical Core-Wasm
  success/failure checks pass, including same-function Vec/String composition.

- Add explicit native-only Project v28
  `source-command.resource-output.v1` (OPT #678): preserve the v26 argv/file
  provider and authority while admitting 1 MiB per-String/authenticated
  borrowed-text views, 1 MiB combined heap-staged output and bounded append.
  Shared Slice/Bytes limits and every v26 route remain frozen; focused LOCAL
  native owner checks and scoped clippy pass.
- Give the Project v26 `source-command-file-text` scaffold its own exact held
  publication authority: root `digits`, two source files, and the three common
  root files. Foreign entries still fail closed, and partial cleanup remains
  limited to held identities; focused verification is pending.
- Add compiler-owned checked `u8_from_i64` and exact `char_from_u8`
  conversions (OPT #673) across the interpreter, native C11, and scalar and
  aggregate Core Wasm. Values outside `0..=255` keep the existing checked
  conversion status; focused local cross-backend, source/graph, diagnostic and
  live-owner failure-settlement verification passes.
- Add table-only Project v27 `language-command-io.stream-data.v1`, preserving
  the exact v25 native streaming command/root ABI while admitting authenticated
  non-root helper parameters of `borrow Vec<Copy scalar>` and the existing
  private Copy-scalar surface. Keep v23-v25 frozen, retain the v25 runtime and
  quotas, and refuse owned/non-Copy/public Vec boundaries plus Web/npm targets.

- Tighten generated web protocol boundaries: entity APIs require JSON number
  tokens for integer, float and reference fields while browser forms retain
  decimal-text entry; session deletion checks identity before CSRF; sign-in
  accepts both canonical `login` and the declared login-field key. Add bounded
  explicit `webapp --title` presentation metadata. Focused generated-server
  and projection regressions are authored; verification is pending the shared
  implementation batch.

- Project row-aware write policies into conservative creation previews (OPT
  #666): current-account inputs remain exact, row inputs are unknown, and
  definite restrictions hide New without inventing a blank/default row.
  The same admitted AST supplies lazy Boolean, match, helper and contract
  semantics; the server still checks every actual write. Focused generated
  callback checks and all 912 independent reference browser/API cases pass.
- Add native-only Project v26 `source-command.v1` for ordinary source-library
  imports in argv/read-only file CLI programs (OPT #667). Preserve exact
  SourceCommand authority, checked status/cleanup and immutable publication;
  interpreter/Web/npm/Wasm refuse explicitly. Owning native import, malformed
  entry/authority, canonical projection and source-drift gates pass locally.

- Fix the TeamDesk v2 TypeScript reference's signed-i64 transport for OPT #662:
  preserve JSON number lexemes, use exact integer schema arithmetic and form
  values, and write numeric tokens through REST, audit, CSV and persistence.
  Local codec/schema, physical HTTP/restart, type-check and browser build gates
  pass; the independent full-SPEC qualification remains a separate gate.

- Add the Partial alloc `std.int.decimal` package (OPT #661): canonical
  unsigned decimal normalization, comparison, exact addition/subtraction and
  floor division, bundled dependency resolution and generated discovery.
  Checked contracts reject malformed input, unsigned underflow and zero
  divisors. The package lists interpreter/native C11, with no Core Wasm or
  primitive BigInt claim. Admit supported String-replacement graph v68 in
  Semantic Workspace preflight (OPT #664), retaining exact schema refusals.
  Focused interpreter/native and bundled Project gates pass locally. Manual
  LogLens adoption passes 148 own, 33 historical and 16 independent checks;
  its modest authored-token reduction does not establish live-agent savings.

- Fix native String condition cleanup anchors to distinguish dormant inventory
  slots from canonical runtime lifecycle references; mirror the distinction in
  aggregate Wasm and Copy-variant guards. Parameter-read success and real-owner
  parent-refusal regressions are authored for OPT #660; verification is pending.

- Record focused LOCAL source/graph/interpreter/C11 O0/O2 and physical Node
  Wasm gates for the bounded owned-String record, loop-match, String-condition
  and String-replacement slices. Preserve frozen-profile refusals and every
  prior hosted distinction. Selected collection and Toolkit evidence remains
  local; the final Native Map and Project v25 focused checks passed, with no
  browser, hosted, public-package or full-profile claim.

- Author typed Map/Set transport, removal and deterministic closed key/value
  operations, composing private Stream Text helpers and bounded record fields.
  Prelude v13 extends sorting v12; focused execution and pin regeneration await
  completion of the full OPT implementation batch.

- Author per-iteration String condition lifetimes: condition-local owners settle
  before both Boolean outcomes, failures keep their ordinary sticky status,
  and source/HIR admission rejects surrounding ownership drift before the body.
  Named reads retain their allocation-free path. Focused verification is pending.

- Author Copy-scalar `vec_sort<T>` with an allocation-free native heapsort,
  interpreter total ordering and an additive authenticated Wasm host operation;
  add unsigned UTF-8 String relational operators across source and HIR checking,
  interpreter, native and web projection. Focused regressions are authored;
  verification is deferred until the remaining OPT implementations are integrated.
- Author streaming Graph revision v2 hashing through a fixed buffer for
  ordinary AST callers, preserving canonical bytes and selected prelude contracts.
  Bounded callers keep their existing formatter-work debits and overflow path;
  byte-oracle, prelude, shadow and stale-source regressions await batch validation.

- Author General Loop Match v1: private Copy variant helper and match-result
  boundaries, ordinary checked case/wildcard/or guards, canonical temporary
  settlement before selection/fallthrough, independent replay and an explicit
  private Wasm selector. Focused all-engine/hostile verification is pending.

- Author Whole String Replacement v1 with CleanupPlan v16/Graph v68, independently
  replayed guarded old-owner release, consuming RHS calls and branch results,
  an explicit private Wasm selector and focused settlement/refusal regressions.
  Consolidated executable verification is pending.
- Add concrete Copy-scalar variant constructors within admitted loop matches,
  retaining ordinary identity/type/ownership checks and canonical cleanup.
  Author interpreter/native/Wasm settlement and refusal controls for repeated
  construction, nested String results, operand/guard failure and Vec traversal.
- Author the additive bounded monomorphic owned String record runtime lane:
  exact `own`/`borrow` parameters, results, constructors, immutable updates and
  destructuring reuse canonical String lifecycle leaves on interpreter, C11
  and aggregate Wasm. Independent source/HIR classifiers, hostile layout/HIR
  controls, source/graph round trips and allocator parity gates are authored;
  verification remains pending for the combined OPT implementation batch.
- Close the SG-01–SG-24 implementation gaps: enforce nested record invariants,
  snapshot Copy record byte arrays before later argument effects, select the
  declared source main, compose payload-free variant fields, and update owned
  byte buffers without whole-buffer copies on unshared writes. Preserve projected
  webapp postconditions; revalidate mutations after body reads; require one
  directory writer; publish rows, authentication and audit in one recoverable
  snapshot; and reject failed keys, route collisions and reserved computed names
  while preserving prototype-named fields. Retain complete broker omissions,
  parse foreign exports through their owning manifest, enforce adapter I/O
  deadlines, bind cache reuse to score thresholds, refresh timeout fallbacks,
  canonicalize Clef response identities, and discover Rust enum payloads and
  aliased module glob exports. Validate and freeze imported SDK observations,
  accept unknown compiler commit provenance in VS Code, and document retained
  Projects and selected library modules through the CLI and editor.

- Restore private semantic-cache round trips for the admitted CleanupPlan v14
  owner-admission and v15 Vec-renewal profiles, preserving closed static-token
  decoding and rejection of unknown or malformed versions.

- Repair strict lint failures in cleanup replay, native/Wasm record iterator
  helpers and workspace imports without changing verification or settlement
  behavior; retain all existing regression assertions.

- Restore bounded CLI language help without changing its topic limits; complete
  documentation metadata and navigation, and join relocated source into the
  contracts that audit it. Make the stream-text native probe completion marker
  independent of host newline translation.

- GAP integer and data corrections: exact named `u8`/`i32` widening and checked
  integer conversions execute on the interpreter, C11 and Core Wasm; byte helpers
  use constant work, and equal-width `i32`/`u8` remainder preserves normalized
  failures. Typed Err reconstruction permits changing an owned Result’s success
  type, and exact Reader/Writer owners may renew through checked loop calls.
  The existing two-Bytes-plus-Copy record vector gains consuming iteration,
  with additive Prelude v11/Graph v67 and a distinct checked Wasm host protocol.
  Executable invariants over unsupported owned record fields fail
  before backend admission. Bundled dependency registration, bare-CR EOF line
  framing, strict padded Base64 decoding and multiline CSV record decoding gain
  focused regressions. Harness snapshots authenticate complete oracle inventory;
  repair preserves parsed contracts/effects, and context facets bind full bounded
  work and canonical digest inputs. These additions carry local evidence only.

- Complete Project v25 owned-String helper execution in ordinary, named,
  cancellable and prepared tests; add the canonical stdin-stream-text scaffold
  and a portable borrowed-slice JSON decoding query package. Focused local
  interpreter/native/Wasm, profile-refusal and failure-status checks pass.

- Author Ordinary Vec Loop Renewal v1: exact scalar same-cell updates preserve
  their cleanup position among untouched owners through independently replayed
  CleanupPlan v15 and Graph v66. Consuming iterator v12/v40 remains frozen;
  focused interpreter/native O0/O2/Wasm and hostile-proof checks pass locally.

- Author preserved canonical statement-if spelling through explicit parser
  provenance and authenticated normalized-tree formatting. Authored lets and
  explicit zero alternatives remain distinct; HIR/runtime lowering is unchanged.
  Focused source/graph/backend, formatter-accounting and cache-roundtrip checks pass locally.

- Add native Project v24 streaming commands with explicit `i64` application
  exit statuses (0–255), staged output rejection for invalid results, and
  artifact-free Wasm/npm refusal. Project v23 Bool status mapping remains
  frozen. ShiftSim qualification now selects the explicit v24 route.

- Preserve complete owned byte-variant case domains after construction and
  contextual owned variant matches through canonical formatting. Attach source
  spans to record-update, field-assignment, record-pattern and Useful Data
  function-body profile diagnostics.
- Borrowed Text Byte Access v1: add direct `str_byte_at(borrow str, usize)`
  with the existing total `Option<u8>` byte-read contract. Native and aggregate
  Wasm share byte-result lowering; borrowed input and full-width bounds remain
  checked. Focused local backend and independent verifier gates pass.

- Byte Widening v1: add exact, allocation-free `i64_from_u8` through the shared
  intrinsic signature and interpreter/native/Core Wasm lowering. The frozen
  Conversions v1 catalog remains separate; focused regressions cover all byte
  values and direct/byte-view borrowed-text reads. Focused local backend and
  independent verifier gates pass.

- Copy variant guard execution: evaluate nominal guards on the reference
  interpreter before selecting an arm, and provide the explicit additive
  `emit_copy_variant_module` String-settling Wasm profile. The older Wasm entry
  keeps its nominal refusal. Canonical block cleanup now includes scalar String
  operands in empty/nested branches; fixed-array byte reads use private frame
  memory in the additive profile.

- Copy variant guards: exact cases with scalar payloads admit ownership-neutral
  scalar-operator guards. Guards evaluate after case binding, false guards fall
  through, and exhaustive unguarded coverage remains required. The focused
  interpreter/native/Wasm settlement and hostile-HIR gate is
  `tests/language/guarded_copy_variants.rs`; broader #589 guard work stays open.

- Native String scope completion: settle scalar branch operand temporaries
  before loop-cell reuse, using the exact block region normal finalizers after
  owned result handoff. Focused Find/Len regressions cover nested branches,
  guard failure, and allocation balance.

- Source checking: avoid environment copies and identity ownership joins for
  empty `if` branches containing integer or boolean literals. Condition and
  both branch values still receive ordinary type checks; statementful and
  ownership-changing branches retain the full join.

- Native String joins: replay the exact nested `if`-to-variant-match handoff,
  preserving branch transfers and ownership liveness. Focused branch-result
  regressions cover statementful tails and nested scalar/variant match arms.

- Loop input: repeated `args_len`/`arg_utf8`, named immutable String/`str`
  views and user helpers with declared argument, filesystem or environment
  read effects are admitted in loop bodies. Existing capability checks,
  borrowed-owner liveness and the one-read stdin restriction remain in force.
  Focused source/HIR and native allocation-settlement evidence is owned by
  `tests/language/loop_command_input_v1.rs`.

- Repair the unbuilt conversion and loop-body changes with focused interpreter,
  native C allocation-accounting, and Wasm evidence. Loop bodies admit user
  String calls and Copy scalar or Copy-payload variant matches; scalar guards
  and String results settle on success and failure. Local Copy-scalar variants
  share admission between loop validation and the interpreter. The diagnostic
  help shortlist stays within 256 bytes while exact lookups and the complete
  mistakes table retain new conversion, map, and String-record advice. See
  [Owned String Loops v2](docs/OWNED-STRING-LOOPS-V2.md).

- Conversions v1: `f64_from_i64` (nearest, ties to even), `i64_from_f64` (truncates toward zero), `usize_from_i64`, and `i64_from_usize` convert between scalar types, and `string_from_str(s: borrow str) -> string` copies a borrowed view, so an `arg_utf8` argument can be compared with `==` (`let raw = arg_utf8(1usize); let flag = string_from_str(raw); flag == "--top"`). A value the target cannot hold fails with the checked `semaprax.convert.v1` status (code 1 out of range, code 2 NaN), which `semaprax run` reports as one stderr line. The conversions are compiler-owned and reserved (`SPX-S113`), admitted in loop conditions and bodies, and the `x as T` parse hint and the card's diagnostic index now name them. The interpreter and native C (allocation-counted, zero leaks on every exit) agree on one corpus (`tests/language/conversions.rs`); Core Wasm refuses the family with `SPX-W116`. See [Language Ergonomics v1](docs/LANGUAGE-ERGONOMICS-V1.md#conversions-v1).
- Statement `if`: `if c { x = x + 1; }`, with optional `else if` and `else` branches whose blocks may end without a value, is admitted in statement position, including `while` and `for` bodies. It is parse-level sugar for the value discard agents spelled by hand: a valueless branch yields `0`, a missing `else` is `else { 0 }`, and the result binds to the next unused `_if<n>` name (a block admits no shadowing), so `fmt` writes `let _if1 = if c { x = x + 1; 0 } else { 0 };` and the AST, graph, cleanup plans, both verifiers, and every backend are those of the value form. A value `if` followed by `}`, `;`, or an operator parses exactly as before, and a statement `if` that ends a block needing a value keeps the value grammar's `SPX-P104`/`SPX-P203` diagnostics. The interpreter, native C, and Core Wasm agree on one corpus (`tests/language/statement_if.rs`). See [Language Ergonomics v1](docs/LANGUAGE-ERGONOMICS-V1.md).
- Strings selected by `if` and `match` now run everywhere they check. `let c = if n > 0 { a } else { b };` over owned `string` bindings aborted natively with an "owned plan transfer liveness" invariant failure, and `string_concat(if c { "a" } else { "b" }, "x")` failed natively with `SPX-B104`: the native `if` now joins a `string` result in its cleanup-plan slot, as it already did for Bytes. A `match` whose arms yield `string` over a payload-free variant (`match severity { Severity::Critical {} => "page", _ => "watch", }`) was refused with internal `SPX-H006` ("owning variant match result is not an exact generic template") on every backend; the cleanup plan now joins each reached arm's string into the match slot whatever the scrutinee. The reference interpreter admits user functions that take or return `string`, which `semaprax run` had refused with `SPX-F102 (unsupported_callee)`. A function that takes or returns a record with a `string` field, which no backend lays out, is now refused with the stable `SPX-T309` and a fix naming a separate `string` parameter, instead of internal `SPX-H006` ("invalid ownership mode"); the declaration and its invariants stay admitted for schema projections. The interpreter also runs a `match` over a Copy variant that ends in `_`, and Copy variant parameters, which it had refused. The interpreter, native C under the allocation-counting harness, and the String-settling Wasm profile agree on one corpus (`tests/language/string_branch_results.rs`).
- String Collections v1: `Map<string, i64>` keeps per-key counts and sums in ascending bytewise key order. `let mut counts = map_new(capacity);` creates one (at most 65,536 entries), `counts = map_add(counts, key, n);` inserts or adds (checked) and `counts = map_set(counts, key, n);` replaces, as same-owner updates admitted in loop bodies and branches; `map_get_or`, `map_has`, `map_len`, `map_key_at`, and `map_value_at` read it without consuming it, and `string_compare` orders strings bytewise (-1/0/1). A full map, an index past `map_len`, a capacity above the bound, and an overflowing add are the checked `semaprax.map.v1` status. A map is a local binding: parameters, fields, copies, branch results, and temporaries are `SPX-T275`; other instantiations are `SPX-T274`. Interpreter and native C agree under an allocation-counting harness; Core Wasm refuses the family with `SPX-W116`. A LogLens command-line report (distinct clients, top paths, per-hour counts) now runs in a single `.spx` file. See [String Collections v1](docs/STRING-COLLECTIONS-V1.md).
- Cleanup replay no longer counts independent decisions against `SPX-H006`. A function with many independent `if`s, lazy `&&`/`||` operands, or `match`es (a field parser, a dense predicate, a variant-equality `main`) multiplied its terminal paths past the 65,536-path ceiling and was refused even when no decision touched an owned value. Above 4,096 paths, replay now compares the typed-HIR skeleton with the cleanup plan factored by cleanup state: the HIR walk merges paths with identical cleanup state, and both sides are compared as acyclic automata by hash-consed weighted subset construction, which proves the same path multiset without enumerating it. Its cost follows distinct cleanup states, all of it charged to the unchanged program-wide work budget. Plans, graphs, and backend output are unchanged, and the plan side is still read from the plan alone. Test builds compare the factored and enumerated verdicts on every function small enough to enumerate. A corpus of formerly refused functions (thirty statement `if`s, twenty `&&` chains, a twenty-four-term sum, twelve-field `string_byte_at` and `byte_get` parsers, sixteen variant comparisons, nested `while` and block decisions, a live String across twenty decisions, and a selected overflow failure) returns the same result on the interpreter, native C, and Core Wasm. See [RFC 0003](docs/RFC-0003-CLEANUP-AND-RESOURCE-ABI.md#factored-skeleton-comparison).
- Text Toolkit v1 and command-line programs: `string_slice`, `string_find`, `string_to_i64` (returns `Option<i64>`, matchable in loop bodies like `byte_get`), `string_trim`, and `string_byte_at` cut and parse text by byte offsets, with out-of-range offsets and split characters as the checked `semaprax.text.v1` status; `file_read_text(path)` reads one UTF-8 file of at most 64 KiB under `fs.read`. A single file that permits `fs.read`, `process.args.read`, or `process.stderr.write` is a command-line program: `semaprax run tool.spx -- args` (and `--native`, and `build --target native`) passes argv to `args_len`/`arg_utf8`, publishes stdout and stderr after `main` returns, reads files only below the current directory, and exits with `main`'s result; a checked failure prints one stderr line and exits 1. Interpreter and native C agree under an allocation-counting harness; Core Wasm refuses the family with `SPX-W116`. Native loop bodies now release String temporaries nested in a statement (`total = total + string_len("ab");` in a `while` body aborted on its second iteration). See [Text Toolkit v1](docs/TEXT-TOOLKIT-V1.md).
- Owned String Loops v1: a program can now build text in a loop. `text = string_concat(text, more);` on a `let mut` string moves the old text into the call and stores the result back (no clone, no release at the assignment), in straight-line code, loop bodies, and `if` branches. String literals and `string_*` calls are admitted in `while` and `for` bodies, and each iteration releases its own strings. The interpreter, native C (allocation-counted, including failures inside the loop), and the String-settling Wasm profile agree. Whole string replacement stays `SPX-U105`, and a string value in a loop condition is `SPX-T252` with a fix hint. See [Owned String Loops v1](docs/OWNED-STRING-LOOPS-V1.md).
- Syntax habits that cost agents an edit-check turn are now admitted as sugar with unchanged canonical form: `else if` (formatted as `else { if … }`) and payload-free cases without `{}` (`Role::Admin`, formatted as `Role::Admin {}`). The web card documents the first-run account flow and the 8-byte password minimum, and the generated self-test prints one evidence line per role. On the 20-entity benchmark, SEMAPRAX now needs a median 3.0x less net task input than TypeScript/React (best run 6.1x), at about 2.2x lower estimated cost net of the fixed harness context.
- Record Invariants v1, variant equality, and case or-patterns. `requires` lines after a record's closing brace state invariants over its fields by bare name; every record literal, `with` update, and field assignment re-checks them, and a false one is the ordinary contract failure of a failing precondition on the interpreter, native C, and Wasm (`SPX-C101`..`SPX-C103` for non-bool, effectful, and generic-record clauses). `semaprax doc` lists them, the graph carries them as the `#invariant` function's preconditions, and `semaprax webapp` turns them into entity rules. `==`/`!=` now compare two values of one payload-free, non-generic variant (`status == Status::Done {}`); other variants stay `SPX-T207` with a `match` hint. `Status::Todo {} | Status::Doing {} => …` joins payload-free cases in one arm of a plain `match`, with exhaustiveness accounting; payload, foreign, duplicate, mixed, and guarded alternatives keep stable diagnostics, and `SPX-T254` now names the admitted forms. See [Record Invariants v1](docs/RECORD-INVARIANTS-V1.md).
- Web Application Projection v1 and v2: `semaprax webapp <file> -o out` turns a module's records, payload-free variants, and convention-named pure functions into a dependency-free full-stack web app: a JSON REST API, atomic file persistence, the same validation in browser and server from `requires` clauses, computed fields with checked BigInt `i64` semantics, and a browser UI. v2 adds unique keys (`<entity>_key`), workflows (`<entity>_<field>_step`), rollups (`count_<child>`/`sum_<child>_<field>` parameters), accounts (`<entity>_account`) with scrypt-hashed passwords and HttpOnly sessions, role- and row-level permissions (`can_read`/`can_write` with `me`/`my_<field>`), an audit history, and CSV export. `node out/server.mjs --self-test` checks every feature for every entity and role and prints the observed evidence. `semaprax help language web` teaches it in about 1,100 tokens. `SPX-WA102`..`SPX-WA105` fail closed. A declaration's last field or case may now omit its `,`. Benchmarks: building the 10-entity v1 app costs TypeScript/React 2.1x the tokens of SEMAPRAX (batched model; 2.4x net in live runs; SEMAPRAX was 3-7x worse before). The 20-entity v2 app costs TypeScript 4.4x the net task input and 4.3x the wall time of SEMAPRAX in live agent runs. Static models give 1.8-2.7x, bounded by the spec's own information content.
- MA-01..MA-10: harden the harness host and bridge from the 2026-10-05 main audit. A cached adapter handle is reused only under an identical launch identity (isolation, grant, executables, roots, forwarded env); errors and invalid payloads after dispatch keep side-effecting steps uncertain; cancellation and the original deadline are checked before dispatch and bound the handshake. Side-effect journals take an exclusive per-lineage `flock` for claim and `begin`; omitted `step` gets a unique per-session identity returned in the response; malformed `isolation`/`deadline_ms`/`step` are refused before any work; terminal journal write failures surface as `durable: false` with `journal_error`. Bridge and skills MCP stdio use one bounded frame reader (oversize closes the session), every transport-error exit cancels live work before joining workers, and long-lived bridge sessions drive the idle reaper.
- LAW-16: add a supplemental matched multi-module Boolean provider-edit capture: 30 ordinary-check processes per Bend/SEMAPRAX before and after state, separate Bend verdict-kernel outcomes, and unchanged-law signature-change refusals on both sides. Retain raw streams and exact tool/source pins without promoting the original checked-`u32` incremental cell or claiming cache reuse or a timing winner.
- TC-00..TC-12 (in progress): minimise billed cost per accepted harness task. TC-08: opt-in `[skills] cost_profile = "compact"` renders fixed invocations without the skill catalog, skips shipped-default skills on tiny structured tasks, honours `host_delivered` skills without duplicate copies, and reports snapshot, rendered and provider-token sizes separately (`semaprax.skill-cost-report/v1`); the default is unchanged until TC-12 qualifies a profile. TC-09: a supplied or completed same-lineage proposal is validated and used before routing (zero router/model calls, no new reservation), and a tampered or missing done artifact is refused rather than replayed. TC-11: tokenizers are host-approved with a fingerprint, tasks may name approved tokenizers, and identical counts are memoised per run. TC-05: an opt-in initial context target (`[budget] context_target_bytes`) with provenance-safe span deduplication, bounded justified escalation and a chosen/omitted report. TC-06: repair feedback reaching the model is a deterministic, size-bounded projection: the current failure verbatim, earlier failures compacted by digest, accounting kept in the report, and scratch-candidate failures labelled as such. TC-07: an opt-in Caveman 3.1.0 `command.view` adapter (loopback middleware-protocol client, mandatory runtime credential, raw fallback, upstream originals revoked after use). It is verified against a real Caveman v3.1.0 runtime (`caveman-proxy`, built from GitHub tag v3.1.0 / 8af1f1b9; npm has no 3.1.0) with a recorded, replayed exchange. It is not qualified or promoted. TC-01: provider usage receipts (cache reads/writes, reasoning subset, streaming merge) are normalized per protocol and carried through the real workflow with provider-reported and price-book-estimated cost kept apart; unknown stays unknown. TC-02: the accepted output reservation is sent as `max_output_tokens`, opt-in per-shape tiers and strict mode refuse unenforceable caps before dispatch, and truncated output is refused rather than applied. TC-04: an opt-in `ordered-v1` prompt renderer puts stable host and task content ahead of the per-attempt suffix. It binds a prefix identity and offers declared-cache models a closed `segments` boundary. The default rendering is unchanged. TC-12: an offline cost-profile qualification path. `bench app run --profile-arms --max-usd` runs the arms against a mandatory spend cap, and `bench app qualify` applies a predeclared criterion where unknown cost or no accepted tasks is never zero. A capped paid haiku-4-5 qualification (USD 3.10 of USD 5) found at most about 1% lower cost per accepted task, short of the 10% gate, so defaults are unchanged; `--production-adapter` runs the arms through a real adopted `model.generate` provider, and tiers, feedback allowance and ordered rendering are applied on the wire. TC-03: one durable task spend budget. Router and generator dispatches are reserved and journaled before they are sent and settled from receipts. Uncertain cost stays reserved, resume restores spend and fails closed on contradictory accounting, and the session or task token limit now admits each next request. Opt-in `[budget] strict_monetary`, `task_max_cost_micros`, `task_max_tokens` and `gateway_max_retries` add monetary caps. TC-10: opt-in cost-aware routing (`[routing] cost_aware`, `[routing.ladder.<family>]`) chooses by qualified total cost per accepted task from existing evidence. It never treats an unknown price or zero acceptances as cheap, and escalates at most a bounded number of rungs after classified terminal failures (never after an uncertain request, an authorization refusal or a missing dependency).
- HN-00..HN-19: turn the harness into a maintained, skill-native development product. `harness run` honours explicit change/plan tasks on healthy projects and runs bounded compiler-feedback repair sessions (`harness apply` is the separate application step); every model request is budgeted over its exact serialized text with named tokenizers. Official Ponytail v4.10.3 and Caveman v3.1.0 ship embedded with task-aware, per-session activation, kept current by `harness updates`, bound by artifact identity v2, and exposed through the bridge/MCP (real Claude Code and opencode sessions). `harness setup` adopts existing RTK/Graft/Graphify from bundled adapters; Graft 0.21.1 and Graphify 0.9.75 are qualified with user-index adoption; RTK views feed the repair loop; retrieval follows the task; routing has evidence gates (no-go: rules stay default); bridge cancellation is real; a gated WikiSkill experiment ran. A USD 10.52 haiku benchmark found no qualifying lift, so defaults are unchanged.

- HP-00..HP-17: add the development harness provider host (`crates/semaprax-harness`, private `semaprax-full harness`). Typed `semaprax.harness-provider.v1` capability contracts, per-project `semaprax.harness.toml`/frozen lock with explicit trust, a bounded stdio adapter host, a compiler-assisted workflow, native-first context, authoritative command results with compressible views, policy-first decision routing bridged to `ProviderPolicy`, local endpoint adoption over the existing Responses adapter, a lazy skill catalog, a Claude Code hook bridge, observation attribution, an adapter SDK and conformance kit, and real Graft/Graphify/RTK/Laya adapters. Evidence is local (macOS aarch64); Graphify and learned routing stay opt-in. The compiled `semaprax.plugin-manifest.v1` is unchanged.

- Complete the LAW16 proof/verdict cache evidence with 30 paired guest file-page-cache observations for pinned Bend `--verdict` on x86/Rosetta and the source-derived SMT obligation checked directly by native ARM64 Z3. Retain separate 30-run host source-to-SMT rendering samples, raw outputs, source and tool pins, and offline review. The two guest profiles use different architectures and have no cross-route timing comparison; the ARM route does not claim SEMAPRAX project-proof execution or native compilation.
- Retain a LAW16 Linux/Rosetta guest file-page-cache pilot and thirty cold/warm
  pairs for ordinary Bend and SEMAPRAX checking. Exact `mincore` observations
  qualify each guest reset; raw samples, runtime pins, provisioning, failures,
  and cleanup remain reviewable offline. Host/Rosetta caches and formal-proof
  routes remain outside this profile; AC5 and issue #392 stay open.

Project log follows a compact [Keep a Changelog](https://keepachangelog.com/)
format: `Unreleased` then release buckets, grouped by impact.

> For full historical detail of every entry, refer to
> [docs/CHANGELOG-ARCHIVE.md](docs/CHANGELOG-ARCHIVE.md).

## Unreleased

## 0.15.0 — 2026-12-30

### Language and execution

- Add indexed Project context output for shorter call edges while retaining the default projection.
- Find Unicode scalar positions in borrowed text.
- Preserve left-to-right interpreter evaluation when the right operand changes a vector index.
- Preserve live owners across nested joins and native text loops.

### Tooling and verification

- Preserve comments, contracts, permits, and incomplete edits in exact source packets.
- Keep scalar help within its existing byte and token limits.
- Authenticate source history and report fixtures across Linux, macOS, and Windows.

## 0.14.0 — 2026-12-25

### Language and Projects

- Import generic scalar functions across Project modules.
- Use inherited classes across modules and call imported functions from methods.
- Nest vector traversals and iterate over mutable vectors that remain unchanged
  throughout the loop.

### Diagnostics and tooling

- Export check and lint diagnostics as SARIF 2.1.0.
- Use typed holes to see which bindings and functions fit a missing expression.
- Check `decreases` clauses on sampled recursive calls and loop iterations.

### Execution

- Keep owned match results alive through native and WebAssembly calls.
- Use `f64_exp`, `f64_ln` and `f64_pow` across execution engines.
- Preserve the specific diagnostic for mutable byte views in traversal loops.

## 0.13.0 — 2026-12-22

### Editor and agent tools

- Replay multiple edits in persistent and batched proof sessions.
- Clear stale diagnostics when an editor buffer loses synchronization.
- Distinguish nested calls with different arguments when checking recursive repairs.

### Libraries and examples

- Round signed ratios with four integer rounding policies in `std.num`.
- Search and split binary fields, work with sorted multisets, and validate
  unpadded Base64url in the new example projects.
- Reuse a prepared JSON validator across documents. The runtime batch command
  can also accept new schemas within its supported subset.

### Execution

- Apply per-call operation budgets in standalone native and Wasm commands.
- Size Core Wasm memory for the entire string literal table.
- Correct the encoding of string pointers at signed LEB128 boundaries.

## 0.12.0 — 2026-12-21

### Editor and agent tools

- Inspect unsaved source with `semaprax editor-buffer`. Query symbols, preview a
  rename, or check a compact representation against the original source digest.
- Request diagnostics in pages and filter them by code. Terminal output escapes
  control characters while JSON preserves the original field values.
- Preview proof changes in VS Code before saving the file.

### Verification and execution

- Reduce and replay property counterexamples with the `property_witness` example.
  Use `--verify` to check a saved witness against its source.
- Set operation budgets for hosted commands. The interpreter supports limits
  per invocation and per call. Native and Core Wasm line commands support
  invocation limits through the opt-in Rust APIs.
- Track imported function aliases in editor navigation and checked renames.

### Packaging

- Align standalone Rust consumers with the workspace dependency versions.
- Refresh the agent skill bundle and version-bound native and Wasm fixtures.

## 0.11.0 — 2026-12-19

### Semantic patches and diagnostics

- Check loops, method calls, match guards and refutable patterns before applying
  standalone semantic patches. Rewrites now reach field assignments and calls
  inside class methods.
- Reject a function rename with `SPX-G111` if it would change which local value
  a call resolves to. The original source stays unchanged.
- Report the rejected output parent in `SPX-I301` diagnostics. A failed Web build
  removes the files it created so the same output path can be retried.

### Standard library and WebAssembly

- Use digit-wise remainder arithmetic for decimal division with bounded divisors.
  Larger divisors continue to use the arbitrary-divisor implementation.
- Support finite Bytes iteration in the import-free Wasm provider and reject
  legacy Web builds that require imports the browser loader cannot supply.

### Tooling and verification

- Show profile-aware task discovery in CLI help and refresh the agent skill bundle.
- Run the source-history audit separately on Linux, macOS and Windows so the
  remaining unit tests have time to finish.
- Update the private component test runtime to Wasmtime 48.0.12.

## 0.10.1 — 2026-11-06

- Replace the stalled Azure Ubuntu APT mirror in hosted CI with the canonical
  HTTPS mirror, bound network waits, and cap dependency-provisioning steps.

- Merge the v0.10.1 development work and prepare matching compiler, toolchain,
  consumer manifests, lockfiles, and CLI version contracts.
- Repair cross-platform source-history authentication, path handling, closed
  scalar purity, and host-profile controls while retaining their original
  rejection tests and historical evidence.
- Refresh the generated agent skill bundle and make read-only custody checks
  detect stale source-authority manifests and derived domain hashes.

- Add an explicit hash-bound current reference-qualification input to the matched webapp v2 campaign, preserving historical qualification and all 912 obligations; live execution remains pending.

- Add a smaller paid no-growth sequencing header while preserving the first work frontier and complete predecessor controls (#858). Private source-only candidate; paid/heap gains and unfavorable cases await scoped qualification.

- Share complete cleanup inventory validation with the ordinary schema summary receiver, avoiding discarded inventory storage while retaining the original materializer as an executable control. Source-only candidate; scoped runtime qualification remains pending.
- Bind dependent invalid owned-record pattern recovery to the original declaration diagnostic, preserving independent body/mode/declaration errors. Source-only #859 candidate; focused qualification pending.

- Source-only #808 moves an owned prefix into the sole HIR suffix or final
  two-edge plan sibling when its existing buffer has spare capacity. Original
  logical work, multiplicities and failure selection remain; complete old
  receivers and the earlier inline-fusion footprint claim stay independent.
  New whole-owner/capacity/removed-buffer and refusal/Drop controls are pending
  execution. Full-capacity plan growth remains unchanged; no application-fit,
  allocation-total or peak-memory improvement is claimed.

- Source-only #836 adds consuming `vec_update_field<Row>(rows,index,value,"field")`
  for exact Copy scalar slots of invariant-free flat owned-leaf records, with
  independent source/HIR/graph/cache checks, ordinary sticky preflight cleanup,
  interpreter/native/Wasm paths, typed ShiftSim Worker adoption and an unrelated
  inventory example. Owning gates remain pending; no efficiency result is claimed.

- Source correction for #780: ordinary and retained loan candidate discovery use the paid contextual byte slot before plan selection; preserve complete strict v1 candidate controls, typed child-ledger refusal, external setup observations and unreachable-fixture diagnostics. Executable qualification remains pending.

- Source-only nested record-pattern validation now streams exact binding paths
  from its existing depth-first continuation indices, removing owned root/field/
  record labels without another directory or quota. The complete old receiver
  remains saved for both full main oracles; Copy/Own/Borrow diagnostic, scope,
  decimal/depth and actual complete-drop controls are authored but unexecuted.

- Source-only HIR expected child labels now borrow authenticated parent text and
  stream static suffixes/indices into exact identity comparison. Saved full
  owned iterative and recursive oracles, frame bounds and forecasts remain;
  new byte/debit/allocation/hostile parity controls are authored but unexecuted.

- Compare complete canonical loan plans during their existing independent build,
  retaining an exact-program deferred mismatch for the original final validation
  boundary. Public standalone validation and diagnostic priority remain intact;
  owning qualification is pending.
- Add explicit named `string_take` owner transfer while preserving cloning
  reads, canonical argument staging, source move checks and backend forwarding.
  Owning qualification of this consolidated batch remains pending.
- Fund caller-owned canonical loan lookup storage before growth, borrow current
  identity keys, and reuse inserted declaration identities and closed Vec/Box
  compiler constants. Initial dynamic identity and loan-builder funding remain
  separate open work; no compiler budget or forecast is increased.
- Scope diagnostic attribution to one invocation and initialize exact byte-array
  literals directly in their binding slots. Preserve assignment/block-result
  copies and the fixed-array loop refusal, with repeated-call reinitialization
  controls. Owning qualification remains pending.

- Optimize changed HIR scope publications by cloning only changed/new bindings,
  preserving exact nested state and saved full-map publication controls.

- Author public `std.pattern` acceptance gates for #706: four compile-once fixtures independently exhaust ASCII bytes in header/KV key and value positions, plus four 8192-byte valid/nonmatching records under the unchanged 1,000,000-step interpreter default. The same authenticated project snapshot supplies native `-O0`/`-O2` capture results, four-invocation physical settlement and repeated Core Wasm settlement with adjacent arena refusal. These gates are unexecuted; the full issue, long-input usefulness and performance claims remain pending.

- Add phase-owned borrowed function and exact expression-ID directories to byte
  helper ModuleIndex queries (#738), retaining independent unseen-target proof,
  original census order and pointer authority. Fixed-pass radix work avoids
  allocator-address-dependent refusal; constructor-only textual ID discovery
  retains the first linear winner with actual byte and merge-copy debits. Sparse-module parity, logarithmic
  zero-backing queries, duplicate-ID and exact/one-short controls are authored;
  execution qualification remains pending.

- Retain one callee inventory and cumulative replay work ledger across captured primitive lexical module members; reconstruct each function lease independently. Executable qualification pending.

- Factor ShiftSim Copy-state scans and metric decisions into checked helpers, retaining the original semantic path-budget refusal and all 15 wire cases; qualification pending.
- Precharge geometric selected-replay FIFO frontier growth in full before allocation, preserving wrapped order, sticky refusal and the ordinary route; actual-layout regression definitions await qualification.

- Correct Catalog sorted-owner names, preserve canonical prefixed codec-plan digests, and reuse the canonical command manifest for the full 264-value UTF-8 oracle. Source-only Bytes writer imports independently authenticate their current nonallocating provider before forwarding an owner; public export profiles are unchanged.

- Generated identifier-view JSON encoders renew one String prefix through ordinary consuming append, avoiding scope-long immutable prefix owners without changing wire bytes or limits. The codec-plan regression now authenticates unchanged dependency bytes and SHA-256 separately from canonical generated members, and checks canonical idempotence for every candidate.

- Authored finite owned-iterator Bytes scratch capacity replay (OPT741): exact immutable Vec constructor provenance, cumulative allocation bounds and selective Graph v78; owning execution remains pending.

- Preserve authored JSON codec names and stable IDs containing template-marker
  spellings through one-pass expansion. Added generator and owning Project
  regressions for exact identities, policy replay and detached nested owners;
  executable qualification remains pending.

- Add a source-only stream UTF-8 owned request selector that requires the original stdin permit and reuses the unchanged incremental grammar normalizer, with native composition regressions for empty first arrays, Unicode/NUL and large legal whitespace; execution gates remain pending.

- Add source implementation and owning regressions for opt-in bounded UTF-8 owned request codecs, with distinct Unicode scalar decoding, empty/repeated value admission and exact escaped-output preflight. Existing identifier selectors remain separate; execution and the full-bound three-backend gate are pending.
- Refresh both semantic-change integration receipt KATs after complete historical/current byte proofs; retain exact replay, fixed-point accounting, shared locks, and no-write assertions.

- Generated webapp self-tests stop their child through private parent IPC so Windows
  releases the writer claim before restart; forced-crash recovery stays explicit.
  Node preload paths are converted to file URLs on every host.

- Authored webapp v3 sign-in limits, session-bound CSRF, explicit field migrations
  and pairwise candidate constraints (#607); focused verification pending.

- Add Project v25 `language-command-io.stream-text.v1`: existing streaming
  input and i64 process result with length-delimited native text/local maps and
  private owned String helper boundaries. Focused native O0/O2, manifest,
  boundary/refusal, allocation and provider-settlement checks pass locally.
  Anchor optional native stream helpers so valid operation subsets build under
  `-Werror`.

- Admit `string_len(namedString)` in while conditions without cloning the owner, preserving fuel and cleanup across interpreter, native C11, and admitted Core Wasm profiles. Allocating String conditions remain outside this narrow profile.

## 0.9.0 — 2026-10-06

- Installation: one-command per-user installers. `install.sh` (macOS and
  GNU/Linux) and `install.ps1` (Windows PowerShell 5.1 and 7) resolve a
  release once, download only the selected archive and its verification
  material, check it against `SHA256SUMS` and the release manifest, verify
  the publisher attestation with `gh attestation verify` when available
  (reported separately from checksum-only), smoke the staged binary, then
  activate atomically with a receipt, version pinning, upgrade, downgrade
  and receipt-scoped uninstall (`docs/INSTALLER-V1.md`; #552, #553).
- Releases: five native targets (`aarch64-unknown-linux-gnu` and
  `x86_64-apple-darwin` join the existing three). Linux archives are built in
  an `ubuntu:22.04` container and rejected above `GLIBC_2.35`, macOS
  deployment targets are pinned and checked, and every archive records its
  runtime requirements (#555, #560). Installers are explicit release assets
  in `SHA256SUMS` and the manifest's new optional `installers` inventory, and
  `doctor verify-release` re-hashes them.
- Releases are published only after every target's exact attested archive
  passes the installer journey (fresh prefix with a space, beginner
  project printing 42, daemon handshake, reinstall, damaged-archive control,
  uninstall) on its native host, Linux inside the glibc 2.35 baseline; the
  published `SHA256SUMS` and manifest must equal the tested candidate. The
  provisioned archive harness matches the current starter contract (#556).
- Release pages lead with an install table and the next command; the
  changelog is collapsed. Archive `README.md` files are rendered per
  platform with tag-pinned links and the first-project journey (#554).
- The handbook install page is the prebuilt-first beginner guide, with
  selected-archive checksums, PATH setup and a checkout-free first project;
  `release-reconcile.py` checks install claims against
  `packaging/channels.json` (#551). Homebrew: `brew install
  wavect/tap/semaprax` (Apple Silicon; #557). WinGet manifests are generated
  from release metadata (#558).
- VS Code: **SEMAPRAX: Configure Compiler** and a compiler status item
  select, probe and repair the compiler without editing settings JSON
  (#559); hot-reload stdin failures end the session cleanly (#571) and
  stdout is framed as LF-delimited bytes with strict UTF-8 (#572).
- Fixed: native code keeps an earlier operand's read of a `let mut` Copy
  value when a later operand assigns it (#561).
- Harness fixes: update-state writers are serialized so a stale check cannot
  erase a revocation (#563); strict update ranges with zero-major caret
  rules (#575); terminal Python adapter cancellation and a conformance suite
  that enforces it (#564); bounded bridge backpressure (#565); idle protocol
  violations stay quarantined (#566); strict chunked HTTP framing (#570);
  qualified evidence before the cost ladder narrows the model pool (#569);
  budget-fitted Graft envelopes (#573); request-scoped Graphify results (#574).
- The `SPX-U101` parameter hint no longer suggests `let mut value = value;`,
  which shadowed the parameter and failed with `SPX-T209`; it names a new
  local. New help for `mut` parameters (`SPX-U103`), a `-> str` result
  (`SPX-O116`), and methods called on scalars.
- Type-mismatch help: `string_concat("n=", 5)` names `string_from_i64`,
  `SPX-T207` names both operand types (and the literal suffix when one side
  is a literal), an `i64` passed to a narrower parameter names the suffix,
  `format!`/`println!` explain there are no macros, and reusing a moved
  `string` or `Bytes` (`SPX-O101`) names the borrow or copy route.
- More one-step fixes for agents. An unknown function that a listed project
  module declares gets the exact `use function @id("…") from … as …;` line,
  and a standard-library name gets its signature plus the exact dependency
  and `use` lines (an exact library name now outranks a near local spelling,
  so `min` no longer suggests `main`). New hints for `to_string`, `assert`,
  `if let`, `0..=5` patterns, `i++`/`i--`, and a missing comma between match
  arms; an interpreter admission refusal (`SPX-F102`) names `run --native`.
- Cut edit-check round trips for agents writing SEMAPRAX. New `help:` fixes for
  `c ? a : b`, `break`/`continue`, `as` casts, `and`/`or`, `|x|` closures,
  `use std::…`, `println(…);`, `[1, 2, 3]`, `Circle(i64)`, string `+` (`SPX-T250`),
  shadowing (`SPX-T209`), unsuffixed narrow literals and foreign type names in
  `let` (`SPX-T232`), `main -> bool` (`SPX-T104`), `?` outside a
  `Result` function (`SPX-T218`), a `let mut` `for` source (`SPX-T284`), an
  empty `for` body, and missing `permit`/`uses` (`SPX-E101`, `SPX-E102`, now
  naming both edits). View hints no longer suggest the rejected nested
  `str_as_bytes(string_as_str(x))`. Single-file `run` falls back to `fn main`
  under any `@id` and names runtime statuses (`… (division by zero)`); bare
  `semaprax help diagnostic` lists the indexed codes instead of failing. The quick reference gains a checked `lists` topic for
  `Vec<T>`, recommends one `fmt && run` call with plain output, and drops a
  stale row; the scaffolded `AGENTS.md` points agents at one language topic
  instead of the whole 33 KB card.
- MR-00..MR-15: model routing and runtime choice over pluggable decision
  adapters. `decision.evaluate` v2/v3 with disclosure, score semantics and
  call identity (MR-01..MR-03, MR-15); one shared decision core
  (`semaprax::model_routing`, `semaprax-decision-core`, MR-07); Jev, Laya,
  Mini Jev, hosted Clef/Clef-Flash and local Clef adapters plus a copyable
  SDK starter (MR-04..MR-06, MR-15); harness phase role routing and session
  decision reuse (MR-08, MR-12); runtime routing over approved deployment
  profiles with turn re-routing, handoff and delegation (MR-09, MR-10);
  `choice-select/v1` typed agent and tool selection with deployment-grant and
  specialist-registry candidate sets, an authorize-stage recheck
  (`SPX-HPJ026`) and two runnable examples (`examples/support-routing-project`,
  `examples/tool-choice-project`, MR-11); matched routing evidence
  (`bench routing-matrix`, MR-13: not evaluated, rules stay active); and
  routing setup, explainability and end-to-end examples (MR-14):
  `harness status --routing` profiles with a non-billable `--check` and an
  announced, metered `--probe`, `route.explain` in reports, parent-model
  ownership in the bridge handshake, service upstreams that adopt and trust
  from the checkout, an end-to-end routing CI lane and a dated current support
  matrix. No learned decision adapter is live-tested on this host.
- MF-01..MF-06, MC-01..MC-06: harden Graft/Graphify cache adoption.
- Resolve the conformance fixture's Node interpreter to an absolute host path
  on Unix CI, and refresh the pinned agent skill bundle after the diagnostic
  inventory changed.
- Align Windows standalone-lockfile dependency prefetch with the same harness
  exclusion used by its test shard, so the offline lockfile gate sees every
  required package.
- Keep CI workflow contract checks aligned with the Windows harness exclusion,
  and give the local TLS provider enough time to accept and handshake on busy
  runners while retaining its bounded shutdown and duplicate-delivery checks.
- Repair the 0.8.0 CI matrix: keep the Unix-only harness out of Windows Cargo
  targets, restore its strict Clippy checks, align release and workspace known
  answers with current artifacts, correct the indexed owner physical link and
  static reference-service acceptance setup, and serialize native SDK cases
  that contend when run as separate libtest threads.
- Restore CI's focused dependency and formatting checks: admit the locked
  `foldhash` Zlib license and format the harness sources checked by rustfmt.
- Complete and retain the preregistered 20-trial LAW16 Claude Boolean campaign:
  19 candidate/attack trials passed, one Bend candidate failed verdict, and
  provider-reported cost was $0.291235. The adverse result remains visible.
- Freeze a separate LAW16 Claude campaign configuration that retains failed
  trials, requests a higher per-call budget after the first CLI overrun, and
  can resume after provider rate limiting without pooling configurations.
- Retain the first preregistered LAW16 Claude campaign: four costed matched
  Boolean pairs passed, then a fifth Bend call exceeded the requested $0.03
  per-call limit before source admission. Preserve its sanitized provider and
  replay streams as an adverse incomplete campaign.
- Freeze a separate LAW16 Claude Haiku Boolean campaign plan and bounded runner
  with schema-checked edits, observed provider token/cost fields, sanitized
  events, and independent proof/attack replay.
- Retain 30 LAW16 local Boolean check/build/run phase samples per route with
  raw streams and generated-artifact digests; keep SEMAPRAX's internal build
  work combined and exclude cross-route performance claims.
- Retain a real three-module SEMAPRAX project-incremental cache control for
  LAW16, with a provider body edit, signature-change refusal, exact test-binary
  identity, and raw outputs. The matched Bend and large-project comparison
  remains open.
- Execute and retain six LAW16 unified fresh non-agent routes plus their
  failed first attempt. Fix the forwarded compiler digest prefix and support
  offline verification after copying the raw capsule, including strict RSS
  command/provenance binding. Agent evidence remains retained replay; AC1 and
  issue #392 remain partial/open.
- Preserve LAW16 unified replay command receipts and partial stdout/stderr on
  timeout or failure, including a digest inventory of earlier output. Failed
  routes remain nonresults and never become successful attack rejections.

## 0.8.0 — 2026-10-04

- Re-pin all three generated Rust ownership caller digests to the 0.8.0
  package identity after the physical moves, allocating, and nested-moves
  controls passed on the current source. Release manifests and GitHub
  publication now mark beta builds as regular releases.

- Re-pin the private Wasmtime Component runner's four independent known-answer
  sets to the 0.8.0 package identity. The owning contract test now reports
  all mismatches together; unchanged source descriptor digests stay pinned.

- LAW-16: retain pinned Bend U32 universal insertion-sort verdict/kernel
  evidence and pinned SEMAPRAX LAW15 Lean sortedness/permutation/multiplicity
  evidence over the U32 subset. A versioned guarded-i64 profile records their
  matched semantic laws, separate source identities and trust boundaries;
  bounded balance controls and source-Z3 obligations remain separate. Agent
  token events are authenticated across ten Boolean pairs, while monetary
  cost events and cache-isolated cold measurements remain unavailable. The
  original checked-u32 cells and LAW-16 closure remain open.
- RI-13: retain clean locked offline macOS arm64 and Linux x86_64 guest
  M1/M2/M3 application receipts. Each has 22 passed, 0 failed, 0 skipped
  stages/measurements and 44 verified raw streams. The linked consumer,
  copy/friction ledgers, and adverse-throughput investigations are published.
  Exact target checks refuse unsupported M1/M3 Wasm routes while the separate
  M2 scalar Project builds; generated Rust Serde/iterator adapters are not
  claimed on Wasm. Linux performance remains guest evidence.
- Repaired current-main CI regressions in command help, task-service semantic
  fixture setup, source-local manifest refusals, standalone generated-package
  lockfile classification, SMT proof guards, review digests, and Windows durable
  writer contention. The network handle-capacity test now splits its source
  across bounded helper calls while still exercising the ninth-handle refusal.
- Pinned native tool setup to the real Linux Clang image, scoped the checked-in
  macOS arm64 Regex/URL registry envelopes to their host, and checked both
  carrier-specific generated context names. Linux service packaging acceptance
  now builds and supplies a static service executable.

- Fixed the patch-receipt evidence pagination regression to exercise a
  renameable declaration in the app module; the fixture now preserves its
  cross-file identity check without attempting to rename `main`. Both renamed
  functions now carry contracts so the contract-delta page checks their IDs.
- Made the paired affine callback's flipped-source control change the paired
  return expression, so its physical consumer detects the substitution.
- Recorded the durable job writer's harness-aware child selector in the
  self-invocation inventory.
- Added the explicitly bounded SMT solver process module to the audited unsafe
  quarantine inventory, including its production and test-only Unix calls.

- RI-08: admit one synchronous parameter-rooted borrowed-text source capture.
  Source/HIR scope validation rejects aliases and escape; interpreter, native C
  and Core Wasm preserve the borrowed descriptor. The generated Rust scope
  executes the actual source closure under an RI-06 URL owner-view guard, with
  real iterator, pointer/copy controls, contract and lifetime regression gates.

- HR-07: complete the macOS arm64 cross-layer hot reload evidence at
  `9a9db7a81`. Twenty-two exact selectors and a real installed VS Code
  Extension Host gate pass; 11 raw samples distinguish save-to-ack, full
  restart, and authenticated warm restart. The observed interpreter reload is
  slower than full restart on this fixture. Other platforms, native/Wasm state
  swap, and production rollout remain unclaimed.

- RI-08: admit the narrow noncopyable `FnMutI64(i64) -> i64` receiver with the
  specified direct transition literal. Source/HIR ownership and alias refusals,
  success-only state commit, interpreter/native/Core Wasm parity, generated Rust
  FnMut consumers and failure/drop controls cover the transactional profile.

- RI-08: stage the transactional scalar mutable carrier across HIR, interpreter,
  native C, Wasm and the generated Rust owner. State commits only on checked
  success; internal guard/copy tests and Rust borrow/thread-bound negatives
  cover the carrier seams. Source and retained-HIR admission stay closed.

- RI-08: reserve distinct `FnMutI64(i64) -> i64` and `mut fn` syntax with
  canonical source preservation, private AST/HIR codec tags, exhaustive leaf
  classifications and independent source/HIR refusal. The mutable runtime
  remains unadmitted; this foundation does not claim stateful execution.

- RI-08: permit a direct mutable `i64` binding as the scalar half of the
  private retained `FnOnceI64() -> i64` profile. Construction copies the value
  into the existing environment, so later source mutation cannot alias the
  callback; interpreter, C, Core Wasm and generated Rust regressions cover the
  snapshot boundary.
- Add an RI-13 combined application measurement gate. It runs the existing
  locked M1 Regex/Url, M2 Serde record/iterator callback, and M3 local HTTP
  generated consumers in one ordered receipt; it separately records each
  Cargo build-and-run stage, M3 route timing and M3 allocator requests. The
  receipt explicitly preserves the separate source-profile boundary and does
  not claim copied bytes, a nontrivial batch result, Linux evidence, or one
  linked M1/M2/M3 Project.
- Add the LAW-16 Bend 2 benchmark harness. It pins Bend's reviewed revision,
  keeps ordinary and `--verdict` execution separate, requires separately
  declared SEMAPRAX SMT/Lean/runtime paths, and retains raw cold/warm timing
  and seeded law-gaming controls under exact local source/environment inputs.
  No Bend fixture or result is claimed: missing, drifted, timed-out, or
  semantically mismatched cells remain unavailable or failed.

- Bind six checked-`u32` semantic fixture corpora into LAW-16 benchmark
  results, including distinct acceptance and law-gaming inputs. SEMAPRAX's
  admitted scalar profile lacks `u32`, so an `i32` substitute is explicitly
  unavailable rather than represented as an equal implementation.

- RI-08: add a distinct private `FnOnceI64() -> i64` source profile for retained
  owned Bytes plus immutable i64 captures, with graph v63, versioned cleanup
  identities, and aligned interpreter, C, Core Wasm and generated Rust carriers.

- Add a bounded RI-08 same-thread foreign-registration lease to the generated
  affine FnOnce() -> i64 Rust projection. A physical Rust consumer retains
  the source-created environment inside a stateful safe registry, dispatches it
  once, and proves unregister drops an uncalled owner before later dispatch
  reaches callback state. The generated lease remains !Send and reports a
  closed registration rather than entering C after teardown. Mutable, borrowed
  and mixed source capture modes remain open.

- Save an RI-13 M1 mixed Regex/Url application. One held, canonical Project
  source authenticates four selected imports and two exports, then generates
  separate source-bound SDK carriers with distinct C owner symbols. Exact
  admission and stale-lock/source controls pass 1/1; locked offline prepare
  and a single-process Rust/C consumer pass locally on macOS arm64. The
  general Project SDK CLI, fresh-checkout/Linux run, and wider RI-13 acceptance
  remain open.

- Repair main CI's current constructor and discovery contracts, frozen help
  snapshot, source-locked coverage, standalone lockfile checks, and selected
  project fixtures. Keep native Rust interop replay on its wire ABI, scope
  real registry evidence to its recorded target, and make the local benchmark
  daemon's integrity fault deterministic. Format the new Rust and collection
  sources, export the project hot-reload lifecycle, and preserve fail-closed
  repair receipt recovery after malformed candidate observations. Restore the
  Windows checkpoint API, documentation catalog and editor activation snapshot,
  and split over-budget source modules while retaining source-locked coverage.
  Cover the checkpoint-waiting branch in the source-agent handoff test fixture.
  Keep the native Regex/Url lint allowance valid under non-Clippy builds with
  warnings denied. Canonicalize Rust formatting after the merged v0.8.0 work.
  Repair the durable-job recovery fixture's byte request and the list-proof
  fixture's borrowed evidence slices. Keep the source-local Future Project
  fixtures free of Clippy warnings without changing their runtime checks.
  Scope physical Url test helpers to their supported target and document the
  independent fixture inputs used by the guarded foreign-law repair test.
  Align verifier-hint and CLI help fixtures with admitted lists and the public
  `dev` command. Mark the list sort proof's type spelling as code so rustdoc
  accepts the module documentation with warnings denied. Catalog the RI-13
  indexed Rust Future profile and state its intended audience.

- Repair the current main CI fixtures for owned-byte Wasm imports, constructor
  schema counts, the pinned iOS action, and authenticated Everyday Agent
  examples. Regenerate the Agent skill bundle, refresh exact workspace
  artifact digests, and keep Rust modules within their size budgets. Correct
  owned-wait test fixtures and platform-specific host/compiler assertions.

- Keep explorer response branch schemas under the root document identity so
  generated clients can normalize them, and trim generated Rust source
  indentation to keep the selected client within its byte limit. Complete
  documentation metadata and catalog navigation, align VS Code syntax and
  activation checks with the manifest, fix a Unix-only proof import on
  Windows, quote container types in native interop Rustdoc, and supply the
  owned-byte interval imports in the iterator Wasm fixture.

- Scope the linked agent migration test's backend-only import to macOS and
  Linux so the Windows Clippy build has no unused import.

- **LAW-15 collection laws and unchanged-law repair:** added a saved immutable-list insertion-sort pack with source-authenticated pinned Lean sortedness, permutation and multiplicity proofs; empty-output and length-preserving duplicate mutants refuse, while separate kernel-checked counterexamples expose their lost multiplicity. Certificates bind source, proof/semantics versions, complete coverage and standard axiom reports; runtime resources and lowering remain explicit limits. The money/state gate now restores body-only no-op edits and reproves all three original clauses.

- Bind LAW-08 structural induction to checked immutable `List<i64>` append/reverse source and a separate authored Lean proof module. A selected Project/LawSet gate replays exact v9 prelude, source, proof, theorem association and strict evidence through installed Lean 4.34.0 (1/1); wrong reverse and stale proof controls refuse. The workspace linker now retains List compiler-owned declarations and operations without treating proof as lowering authority.

- Save an RI-13 M2 record/iterator Rust application. An opt-in native builder
  projects one checked record and scalar callback from the same source revision;
  the locked offline consumer parses and serializes generated Serde records and
  executes generated `Fn`/`FnMut` adapters under `std::Iterator`. Ordinary
  callback admission still refuses record declarations. This is source-local
  projection, with selected Project publication and broader RI-13 acceptance
  still open.

- Add the bounded RI-08 affine `FnOnce() -> i64` source profile: one owned Bytes capture survives helper returns, moves and single invocation across interpreter, native C and Core Wasm. A generated Rust owner executes the checked callback body with physical drop/failure controls and rustc move/Clone/Send refusals. Mutable, borrowed and foreign-retained registrations remain open.

- Canonicalize the checked money/state law-pack source, list both new example
  directories in the index, and check selected native-law modules with their
  own parser and canonical formatter in the example inventory gate.

- Remove redundant proof clones in the workspace law tests and simplify the
  remaining test-only types for the Ubuntu Clippy job.

- Record an exploratory RI-13 M3 local HTTP comparison with 90 raw samples
  each for direct Rust, equivalent handwritten checks, and generated checked
  source, plus a 30-call preparation/await attribution probe. Generated versus
  handwritten normalized throughput was 0.1242 (paired bootstrap 95%
  interval [0.1207, 0.1276]); measured registration/preparation accounted
  for 52.26% of generated total time in the separate probe. This triggers
  investigation. The tiny loopback workload cannot satisfy the nontrivial
  batch threshold; copied bytes and allocations remain unmeasured.

- Lower checked immutable `List<i64>` / `ListStep<i64>` source to native C11
  using invocation-scoped persistent cons cells. Shared tails stay immutable;
  each list has the same 8192-node success bound as the interpreter, and a
  root call releases every allocated node. Focused source/interpreter and
  real C11 O0/O2 gates passed 2/2, including shared-tail and bound controls.
  Core Wasm and List-bound Lean proof export remain open under LAW-08.

- Admit a narrow checked `List<i64>` / `ListStep<i64>` immutable source profile
  through a versioned prelude, HIR, graph and interpreter. Exact `list_nil`,
  `list_cons` and `list_uncons` calls use a persistent cons carrier. Native C
  and Core Wasm explicitly refuse until physical lowering is implemented;
  the existing LAW-08 Lean theorems remain bound to the older `Iter` source.

- Save a bounded RI-13 M3 local HTTP application with canonical checked
  Project source, a generated Rust Future registration module, pinned offline
  Cargo inputs, and an explicit Tokio/reqwest host effect. The focused Project
  gate runs real local requests for success, typed 503/parse/timeout failures,
  source postcondition failure, timeout omission, cancellation, no retry, and
  held source drift (1/1 on macOS arm64). The standalone generated-module
  application also prepared and executed under locked offline Cargo, while
  timeout-omission and stale-registration mutants produced the expected
  results. M1/M2 integration, measurements, and Linux evidence remain open
  for RI-13.
- Add a bounded HR-01 prepared-Project hot reload session with checked candidate
  admission, read-only compatibility planning, opaque generation-bound plans,
  and activation through the existing whole-state worker pivot. This is a
  partial local profile: source-Agent checkpoint handoff and complete
  compiler-derived closure/state compatibility remain open.

- Add an internal persistent `Nil`/`Cons` list value with immutable shared tails,
  a failure-before-commit 8192-element limit, and iterative cleanup. Its exact
  unit gate passed 1/1. This is a LAW-08 source-carrier prerequisite; `.spx`
  syntax, source/HIR admission, native C and Core Wasm lowering remain open.

- Close the bounded RI-09 Future bridge lifecycle with a real executor
  shutdown control. A pending local Future drops exactly once when the
  caller-owned Tokio `LocalSet` and runtime shut down, and its cloned late
  waker becomes inert. The matrix records the focused acceptance evidence
  while keeping public package and authored import expansion explicit.

- Add a LAW-15 finite request-identity Project using the existing LAW-10
  source checker. An active request 101 may retry; mismatched request 202
  reaches a terminal refusal. A body-only erased identity check fails exact
  protocol coverage with a concrete wrong-return witness; restoring the body
  repairs the unchanged law, and version-only drift invalidates cached evidence.
  The example states its finite identity domain and no external exactly-once claim.

- Render an exact Project-selected Rust async module and compile its one-shot
  source-yield callback registration in a locked local consumer. The generated
  code pins Project revision, function identity and suspension plan, and
  refuses a changed source before invoking the callback. Public SDK package
  publication and authored native Rust import syntax remain open.

- Bind the LAW-15 foreign-boundary pack to the real guarded indexed Project
  SDK harness. Saved canonical source and explicit versioned assumptions drive
  correct, bad-return and repaired native consumers under one unchanged range
  law; a zero-return control exposes that law's limited strength. The report
  walkthrough separates checked caller routing, accepted foreign assumptions
  and observed native results without claiming a foreign-body theorem. The
  exact physical gate passed 1/1; the bounded LAW-09 profile satisfies its
  stated frontier criteria, with managed ACTIVE and foreign theorem tokens
  outside its admitted route.

- Exercise the selected interpreter-backed Project async export through a
  real locked local `reqwest` request under an explicit Tokio current-thread
  runtime. The resumed checked source computes `84` from a server-returned
  `43`; a second request is cancelled after server receipt without a retry or
  rollback claim. Generated Rust SDK publication remains open.

- Start LAW-08's source-bound list induction lane: an exact pure monomorphic
  `Iter<i64>` tail match may return `Vec<i64>`, and a separate proof module
  discharges fixed append/reverse laws with real pinned Lean. A versioned
  certificate replays source, definitions, proof text and law associations;
  a wrong-reverse control refutes the selected order law and generated native
  C11 executes the admitted source at O0 and O2. Runtime capacity, call depth,
  Core Wasm execution and public aggregate ABI remain outside the theorem.

- Add an interpreter-only Project async selection with a distinct
  `rust_async` manifest inventory, Phase-A source signature, retained
  revision and explicit Web/npm/native refusals. The focused held-Project
  gate covers checked Rust Future completion, source drift and wrong export.
  Generated async SDK publication remains open.

- Bind the experimental Result callback adapter to exact selected Rust
  trait/index/package identities. A captured rustdoc fixture and a separately
  compiled safe implementation exercise retained state; unsafe, sealed,
  incomplete and mismatched trait obligations refuse. Source mutable and
  owned capture modes remain open.

- Add a canonical finite retry Project to the LAW-15 examples and bind the
  LAW-10 positive model test to its checked source. The retained negative
  mutation replays `charge, success, charge` from changed source. The example
  states the finite command-safety boundary and leaves request identity and
  external provider effects open. Add a second architecture Project whose
  unchanged `forbid_reaches` claim flips from held to a three-node violated
  path under a saved call-edge mutation. The source protocol gate passed 7/7
  and the architecture gate passed 8/8.
- Remove a redundant formatting call in the explorer Markdown export so the
  macOS Rust build passes Clippy with warnings denied.

- Keep the Native Rust interop builder's test-only seams out of production
  compilation and resolve the Clippy findings exposed by the current CI
  toolchain. Check the Windows output-limit fixture's constant bounds at
  compile time.

- Repair main CI after the toolchain action update: align the AArch64 tracking
  contract with the pinned action, remove redundant borrows in the shared Rust
  API index tests, and update the isolated Component runner and its locks to
  patched Wasmtime 48.0.5. Include the private index crate in the runner's
  exact workspace inventory. Supply the owned-byte imports in the JSON Wasm
  round-trip fixture.

- Start LAW-15 with a checked money/state example used directly by the
  finite-structured-law Z3 harness. The pack proves exact debit, credit,
  conservation, and insufficient-funds behavior on bounded checked integers;
  a no-op transfer still proves conservation but refutes both amount clauses.
  The structured proof lowering now selects same-record conditional results
  field by field under their original execution guards. The focused real-Z3
  positive/mutant selector passed 2/2.

- Add an ephemeral checked-source `Future` adapter for one direct scalar
  suspension. A caller-owned Rust Future answers the request; the interpreter
  resumes under its exact in-memory binding. Focused pending/wake/ready,
  source-refusal and cancellation-drop controls pass. Project-authenticated
  async SDK admission and external rollback remain open.

- Exercise a real locked reqwest response through the generated local Future
  bridge and an authenticated Project v8 owned-Bytes SDK. The checked `.spx`
  body transforms `hello` to `ello`; an over-limit second response cannot
  reach that body. Rust still owns the await point and source-level async
  import/export remain open.

- Add checked named Result callbacks to the experimental native Rust adapter. Real O0/O2 iterator and safe-trait consumers preserve signed domain errors, contract/semantic/panic separation and state rollback; forged-success and authored-body controls fail as intended. Source mutable/retained capture semantics remain open.

- Exercise LAW-12 `unknown`, `timeout`, `unsupported`, and `stale` diagnostic
  states through held local process fixtures in both selected-law summary and
  detail without losing strict required counts. The existing agent-workflow MCP
  adapter and token observer carry a failed law as one measured tool payload;
  successful delivery does not mark the law valid or create a reward stream.

- Make the bounded RI-09 local Rust Future handle directly awaitable by an
  explicit caller executor, including shared local waiting for cancellation.
  The locked reqwest fixture now awaits the generated bridge directly; this
  does not admit source-level Semaprax async import or reverse export.

- Finish bounded LAW-17 acceptance with an emitted-Core-Wasm Node benchmark
  for the proved add-zero rewrite, plus call-operand, numeric-kind, and stale
  artifact refusals. The installed-Z3 focused gate passed 1/1; the read-only
  reduction report continues to state that no parallel execution occurred.

- Add a fixed two-tool MCP stdio catalog over the selected-law Project agent
  route. It shares current-revision and host-policy replay with direct JSON-RPC,
  requires MCP initialization, and cannot select an executable or root from a
  request. A real installed-Z3 selector exercises failure, stale revision,
  body repair, recheck, and protected-law drift through the MCP wrapper.

- Complete the bounded RI-06 native loan acceptance with precise unchanged-import refusals for unsupported Url reference/lifetime shapes. The owning source/rejection matrix passes alongside retained real Regex/Url, callback, sanitizer and Miri evidence; broader mutable source syntax and hosted support remain outside the claim.

- Compare actual emitted Core Wasm before and after the LAW-17 proved add-zero
  candidate in the focused installed-Z3 gate. Node confirms the same return
  value and checked-overflow failure; the test moves into the owning nested
  workspace harness to keep its Rust module within the size budget.

- Complete the bounded RI-06 native loan acceptance with precise unchanged-import refusals for unsupported Url reference/lifetime shapes. The owning source/rejection matrix passes alongside retained real Regex/Url, callback, sanitizer and Miri evidence; broader mutable source syntax and hosted support remain outside the claim.

- Add an opt-in selected-law Project v7 stdio agent route using the existing
  bounded JSON-RPC codec. `law/status` returns the authenticated current
  revision and policy digests; `law/check` shares one strict-report evaluator
  with the CLI and refuses stale candidate revisions without a proof query.
  An installed Z3 gate covers direct-library use and a persistent daemon's
  edit, failure, stale request, repair, recheck, and protected-law drift. An
  MCP catalog and editor delivery remain separate work.

- Complete the main CI fixture follow-up: keep the shared index parser's Regex
  compile check available to the public crate tests, teach all three filesystem
  Wasm facades the owned-byte interval imports, refresh the calculator browser
  graph known answers against explicit import ownership metadata, and use the
  equivalent `?` propagation required by current Clippy in owned publication.
  Format the files added by the concurrent v0.8 merge so its Rust build jobs
  pass the repository format check.

- Repair the follow-up main CI failures: package Rust API index replay with the
  public compiler, add the full toolchain's direct index dependency, update the
  embedding example lockfile, and complete the Node Wasm owned-byte harness.

- Restore `main` CI after the Rust API index and Sigstore dependency updates:
  pin the local index dependency for cargo-deny, refresh the three standalone
  Cargo locks, adapt offline release verification to Sigstore 0.14, and keep
  the Unix-only owned-wait fixture out of Windows tests. Apply the repository
  formatter to the affected workspace.

- Add a read-only LAW-17 reduction-eligibility report for one exact checked
  `i64` CPU fold. It replays the bound artifact and installed identity proof,
  checks live disjoint buffers and a no-overflow nonnegative domain, and
  separates regrouping from reordering. The real-Z3 focused gate covers
  eligible and explicit overflow/alias refusals; no parallel dispatch occurs.

- Run the production Url carrier and exclusive lease under strict-provenance Miri with live backing reads, the bounded hostile-carrier corpus and owner/view cleanup. The explicit offline Rust-only gate passes with default leak checks; native C and panic quarantine remain separate evidence.

- Gate selected guarded Project SDK publication on a host-held LAW-09
  conditional strict policy. The builder replays source and law before package
  staging, checks the actual staged manifest digest before the no-clobber
  pivot, then returns the opaque publication token and conditional report.
  Mismatched policy leaves the requested output absent; core managed Workspace
  publication continues to refuse foreign strict coverage.

- Start LAW-17 with an opt-in `i64` add-zero candidate rewrite. It accepts a
  real installed-tool proof of the exact assumption-free scalar identity,
  replays its Project/LawSet binding, recognizes only an authored place plus
  literal zero, and uses ordinary candidate revalidation without source
  publication. The focused real-Z3 positive and stale-input gate passed;
  reduction eligibility and target benchmarking remain open.

- Add an explicit builder-owned LAW-09 conditional strict report for one
  protected foreign law with a unique Project source owner. It requires the
  guarded SDK publication token, exact host-pinned adapter/summary and all named
  assumptions; forged report bytes and narrower condition policies refuse.
  The ordinary core strict route stays open, and no foreign theorem is claimed.

- Add a selected-host LAW-12 CLI failure and repair workflow. The additive
  `project-proof-check --workflow` route replays the complete strict law verdict
  after protected-baseline admission, reports bounded summary/detail views,
  and checks concrete Z3 models against source semantics before labeling a
  counterexample. Values default to redacted. A real installed-Z3 CLI gate
  repairs only a function body, rechecks a new Project revision, and refuses
  a protected law edit. General agent transport and editor delivery remain open.

- Exercise the Url bridge with a fixed 1,024-case hostile-carrier corpus and null/alignment/UTF-8/width/stale-generation controls. The checked generated C and callback relay pass ASan/UBSan; a deliberate heap overflow is detected. Rust dependencies remain uninstrumented and Miri evidence is still pending.

- Retain a guarded foreign frontier in the private authenticated Project SDK
  bundle and issue an opaque conditional caller publication token only after
  exact source, summary, target, manifest and file replay. A changed summary
  refuses token creation and package drift refuses token replay. Protected and
  strict LawSet attachment is still pending.

- Add a per-owner exclusive Url callback lease to the generated Rust companion. Real C/Rust nested callbacks refuse same-owner access before target entry, allow independent receivers and restore owners after panic. Source move/drop/replacement/escape/checkpoint and cross-crate Rust lifetime controls pass; selected Semaprax &mut imports remain outside this primitive.

- Add a bounded LAW-09 source-derived caller certificate for direct public i64
  forwarding of a guarded Rust import. It replays exact Project source and
  retains every foreign assumption. A read-only published SDK verifier checks
  the manifest, listed files and guard against an independently held digest;
  forged digests and changed guard files refuse. Protected and strict LawSet
  coverage remains open pending builder-owned evidence attachment.

- Add a resealed LAW-13 trust-link negative ladder for changed source body,
  law statement, Lean statement, compiler identity, fixed profile, target,
  artifact bytes and unauthenticated adapter requests. The bounded Core Wasm
  certificate refuses each mismatch before publishing a trust-chain view.
- Complete bounded LAW-11 installed proof-task reuse for modular scalar,
  finite structured, native relational and direct Project postcondition laws.
  Authenticated private entries bind checked transitive subjects, tool/profile,
  model, axioms and budgets; selected native laws recheck in prerequisite order.
  Fresh current Project/artifact evidence is rebuilt after logical reuse, and a
  canonical per-law report separates verdicts from fresh, validated-reuse,
  stale, unsupported and inconclusive work. Focused real Z3/Lean gates and
  poisoning, cancellation, dependency and artifact-drift controls passed.

- Add an inert exact Url 2.5.8 Project package route with checked Semaprax body execution and receiver-tied returned views. Local locked/offline O0/O2 consumers prove authored-result changes, direct pointer identity, canonical owner/view cleanup and guard-removal controls. Source and HIR retain the owner relation through byte inspection; RI-06 remains partial for its remaining lifetime and safety acceptance.

- Add an opt-in LAW-09 guard to the authenticated indexed Project Rust SDK.
  The generated adapter checks an exact declared i64 return range before
  publishing the value to Semaprax and reports a stable import status on
  violation. A real compiled consumer exercised both good and seeded bad
  returns; the conditional frontier is bound to the published SDK manifest.
  Caller certificates and protected LawSet association remain open.
- Exercise one authored record and variant law-runtime fixture through the
  interpreter and emitted Core Wasm with a hand-written result reference and
  seeded body mutation. The scalar public export remains narrower; this is
  bounded runtime differential evidence, not an aggregate lowering proof.

- Add a versioned LAW-13 proof-to-runtime trust-chain view with exact source,
  artifact and optional kernel replay, explicit trusted lowering and unexecuted
  runtime status. A scalar reference/interpreter/emitted-Wasm fixture exercises
  checked failure semantics and detects a seeded wrong runtime value. Record,
  variant, foreign-adapter and full mutation-ladder coverage remain open.
- Complete the bounded LAW-13 trust-chain gates: the record/variant emitted-Wasm
  fixture and resealed negative ladder now pass, and the owning specification
  names foreign calls as explicitly unsupported in the Lean proof profile.
  Runtime guards remain exercised by the scalar differential fixture; no
  compiler-preservation or foreign-adapter theorem is claimed.

- Add an inert authenticated Project-to-native Regex package route that executes the checked Semaprax body and canonical cleanup plan. Pinned real Regex consumers pass at O0/O2, including authored-result changes, domain errors, zero adapter copies, exact String construction counts, and missing-finalizer controls. Url returned-view integration and the remaining RI-06 safety criteria stay open.

- Complete the bounded LAW-07 structured proof profile with a selected
  four-module Project and managed Workspace. A private record-body law
  executes under exact installed Z3 evidence; a fresh candidate proof permits
  strict publication, while stale or missing proofs leave `ACTIVE` unchanged.
  Reordered fields and added variant branches invalidate source-bound replay.
  Public authored aggregate ABI remains outside the scalar export profile.

- Add bounded RI-08 checked callback and source-driven registry projections. Real C/Rust iterator and stateful safe-trait consumers pass at O0/O2, with cross-crate lifetime controls, shared nested-call guards, distinct failures, and uncertain-teardown quarantine. Source mutable, borrowed, and owned capture admission remains open.

- Add a LAW-07 versioned Project certificate for finite record and variant laws. Reparse exact retained source, bind field/case and query identities, rerun installed Z3 or pinned Lean on replay, and attach only opaque proof to exact Project assurance. Distinct strict profiles reject scalar-to-structured method substitution. A 196-state reference corpus and real installed Project Z3/Lean gates passed; selected physical publication remains open at the public export profile's `SPX-W115` aggregate refusal.

- Add a straight-line LAW-06 checked-summary path: separately prove exact callee contracts, instantiate fresh typed results, stage caller-side preconditions before summary assumptions, and prove the caller using installed Z3. A weakened-summary negative control fails the caller proof without claiming a concrete runtime witness.

- Add LAW-06 Project-bound linked-HIR admission and a bounded scalar-call inlining proof fallback. Preserve caller precondition checks as ordered checked obligations, report replayed Z3 witnesses, and bind proof metadata to exact transitive source digests. The reusable summary and LAW-04 attachment work remains open.

- Lower LAW-05's shared typed scalar VC subject directly into SMT and Lean,
  preserving binding identity and both public proof formats. Add a small
  checked-i64 model interpretation corpus as test evidence. Stage precondition arithmetic by evaluation order, require a
  checked satisfiable-domain witness before new proof export, guard Lean's
  lazy boolean ranges, and refuse nonlinear multiplication under QF_LIA.
  Focused unit and installed Z3/Lean negative controls passed locally.
  Source-bound v1 certificate replay now reconstructs a checked domain
  witness or returns unknown. Structural v1 replay remains envelope-only.

- Enforce host-selected strict laws for native-law v2 Projects. Persist the independently held baseline and method policy under a private host marker, refuse generic Project and Workspace protected routes, and replay exact opaque proofs through selected execution, build and managed publication. Managed Workspace generations retain native law source bytes and facts with no executable law nodes. Focused library 2/2 and real Z3 selected publication 1/1 passed, including omission, drift and bypass controls.

- Add explicit bounded installed Lean/Z3 checking for new exact Project
  postconditions and native typed relational laws. Opaque proof tokens bind the
  Project, law inventory and semantic proposition; strict candidate replay
  preserves open assumptions/prerequisites and refuses missing, forged, stale
  or wrong-method evidence. The installed CLI checks one selected subject
  without running application code. Global protected-route admission remains
  open LAW-04 work.

- Complete the RI-14 stable Rust-source experiment with a no-go promotion
  decision. The feature-gated checked-HIR owned-Bytes island executed through
  pinned stable Rust at O0/O3, while the same source's scalar entry ran in the
  interpreter and C11 at O0/O2. Six focused cases passed, including a generic
  Rust callback and forged-cleanup refusal. Shared physical cleanup traces and
  matched allocation/overhead measurements are unavailable, so default targets
  and support claims remain unchanged.

- Extend private generated Regex/Url adapters with invocation-scoped owner-tied
  string views. Keep re-entry guards through forgotten views and unwind, reject
  moves/mutation/escaping views at Rust compile time, and execute pinned-library
  O0/O2 plus guard-removal/copy controls. Semaprax loan/borrowed-ABI admission and
  full RI-06 acceptance remain open.

- Add the first Strict Law Assurance v1 library and candidate gate: independently
  selected complete law inventory, exact method/trust requirements, bounded model
  separation, and intent plus coverage replay at managed publication. Caller
  proof-reference strings cannot grant formal acceptance. Global protected-route
  admission remains open LAW-04 work; installed adapters are recorded above.

- Add an experimental bounded native String renderer with checked source/HIR
  ownership, graph v57, exact selected signature binding, canonical helper
  cleanup, and core-compatible String cloning. Focused physical controls cover
  allocation/admission refusal, panic, stale carriers, missing cleanup, and
  allocation abort. String Project publication and full RI-05 remain open.

- Protect law intent with independently held revision-bound baselines, conservative
  specification closure, explicit editable implementation bodies, and exact
  host-approved specification-change proposals. Candidate review reports unknown
  semantic changes and protected publication rechecks approval under the ordinary
  Workspace lock; protected advisory repairs never suggest weakening contracts.

- Add LawSet v1's independently protected inventory of named scalar contract,
  architecture, protocol-realizer and reference-model laws. Bind exact Project,
  ProgramRoot, proof profile and provenance; reject ambiguous or retargeted
  identities and replay missing/open coverage without shrinking expected laws.
  Existing assurance report bytes and obligation identities remain unchanged.

- Extend the experimental native owner renderer and indexed Project package with
  checked owner-returning Semaprax helpers. Replay each helper cleanup plan,
  preserve provisional-result guards and sticky failures, and exercise counted
  destruction plus missing-cleanup and early-publication controls. Public SDK
  exports remain scalar; full RI-05 support remains open.

- Add an explicit CLI handoff from pinned rustdoc extractor output to a
  canonical prepared Rust API index. Bounded selected-import context and
  candidates now expose a scalar callback escape hatch for rejected items;
  an installed VS Code Extension Host gate matches Regex hover metadata to
  the compiler CLI without preparing build tools.

- Exercise the explicit local Semaprax builder from a standalone, locked,
  offline Cargo consumer. A source change rebuilds the generated SDK and
  changes the observed result; a wrapper gate rejects nested Cargo. Model
  owner-tied returned string views and per-resource callback refusal with
  focused Rust checks. Rich package relocation and generated borrowed ABI
  remain open RI-10/RI-06 work.

- Map captured generated-wrapper rustc trait, feature, and lifetime errors to
  the selected `.spx` import with bounded, read-only diagnostics. Keep raw
  compiler detail and mark external captures unverified; generic context,
  impact, and review still refuse native Rust imports.

- Add experimental selected-index opaque-owner Project packages over the
  existing explicit indexed-project route. Bind resource/type/package identity,
  compile exact Rust signatures, and publish generated owner glue through the
  held archive and no-clobber package publisher. The scalar and owned-data v1
  package contracts remain unchanged; general RI-05 support remains open.

- Expose replayed prepared Rust API index facts through a 4 KiB bounded CLI
  context and candidate projection. VS Code reads the same pure compiler
  metadata for selected-import hover, completion, declaration navigation, and
  candidate import fixes. Oversized docs truncate visibly without changing
  support or rejection status; no editor request invokes a tool or build.

- Add an explicit `indexed-project` Native Rust SDK CLI route over a bounded
  selection file and prepared Rust API index. A focused physical CLI test
  generates a selected Project package and runs its Rust consumer; read-only
  context inspection stays separate from build authority.

- Add experimental native Rust opaque-owner rendering from checked Semaprax
  and canonical cleanup plans. Preserve owned constructor results and native
  argument moves through source/HIR verification; generate an opaque C carrier,
  Rust ownership table, consuming method and destructor glue. The physical gate
  covers ordered Rust destruction, failures, and compiled negative controls.
  Project/CLI owner builds and RI-05 completion remain open.

- Bind explicit indexed Rust imports before Project/workspace frontend
  checking, include selected facts in additive graph v5 projections, and
  invalidate frontend reuse on metadata drift. The authenticated Project SDK
  now verifies selected plans and compiles generated package adapters; a
  physical Project regression retains success and a flipped-result control.

- Disclose the consequences of a later trusted native build separately from
  read-only CLI inspection: build scripts and proc macros have host filesystem
  and network access, Cargo's offline flag is not confinement, and the later
  explicit invocation selects its environment and roots.

- Add a private CLI integration negative control: check, format check, query,
  and graph run beside a hostile Rust build script and proc macro with Cargo
  and rustc marker shims, leaving every marker and source byte unchanged. No
  rich Native Rust index replay CLI route exists in this profile.

- Add a read-only private `native-authority-check` CLI route over explicit plan,
  crate, and selected tool files. It exercises the native profile's build or
  dispatch admission and reports actual unsupported target, missing tool,
  missing capability, untrusted behavior, and unavailable sandbox refusals.
  It never launches Cargo or a callback and labels audited effects as a
  maintainer assertion rather than compiler verification.

- Add explicit rich Native Rust host wrappers for admitted Cargo build,
  capability grant, and callback dispatch. Render unsupported API, missing
  tool, missing capability, opaque native code, and unavailable sandbox as
  distinct human/JSON diagnostics. The full CLI has no rich-Cargo route yet.

- Add RI-01 bootstrap negative controls for plan/descriptor disagreement,
  unsupported target/signature refusal, stable-ID source facts, Rust Result
  failure, and a caught fixture unwind. Bind missing-effect refusal to RI-11's
  profile dispatch before callback entry.

- Implement RI-01's local generated scalar round trip: a canonical
  BindingPlan now renders the Rust callback adapter for an ordinary fixture
  crate, and the native harness compiles and runs it through the existing C11
  bridge. Preserve the v1 bridge and leave Result/panic, automatic indexing,
  Cargo preparation, and target promotion to their separate gates.

- Define RI-01's additive rich-Rust BindingPlan contract and generated
  C-compatible bootstrap boundary. Reserve its schemas and diagnostics, retain
  the scalar v1 bridge unchanged, and defer automatic indexing, Rust-source
  lowering, and patched-rustc monomorphization to their separate issues.

- Use verified #321 guard forwards as dispatch authority while retaining native
  CLI turn counts as metadata. Preserve cohort07's two trials separately; its
  guard correctly refused excess bytes before a legacy turn check halted it.

- Add the #321 fixed-TLS request guard and one-use MCP FIFO bridge, with physical
  network confinement and exact-model/work bounds. Keep unknown-cost incomplete
  trials under full reservations while preserving integrity/overrun halts; state
  the provider framing limitation without claiming an invoice ceiling.

- Account for the pinned Claude CLI final non-tool turn on exact terminal
  success, retaining the same model-request turn/cost limits. Preserve the
  prior eight-position packet and require a fresh full protocol cohort.

- Freeze a final #321 300-second wall profile while retaining 32 turns and
  existing token/cost ceilings. Bind MCP temporary files to its private state
  root; retain the earlier timeout packet and unknown-cost halt unchanged.

- Distinguish exactly observed native turn exhaustion from integrity failures
  in a new #321 protocol: score the retained partial candidate as a failed task,
  preserve max-plus-one terminal turn accounting, and bound cached-read tokens
  separately. Unknown/overrun cost, timeout and model drift still halt dispatch.

- Freeze a separately authorized #321 cohort at 120 seconds, 32 turns,
  131,072 reported tokens, $0.25 per trial and $9 aggregate API-equivalent
  reservations. Preserve both earlier halted/aborted packets and unchanged
  no-refund/admission-halt rules; subscription invoice cost remains unknown.

- Preserve the #321 native compiler MCP under explicit isolated settings;
  native safe-mode had disabled even the explicitly supplied server. Add a
  zero-user-turn confined MCP discovery gate alongside hostile-hook refusal.
  Retain the first two-position packet as aborted evidence without retries.

- Add an explicitly authorized Claude Team coding-agent pilot transport with
  18 frozen positions per model, separate native receipts, confined compiler
  gateway, private disjoint authority roots, and durable aggregate reservations.
  Preserve existing OpenCode evidence and distinguish technical scoring from
  operator-recorded review waiver metadata. Native admission failures halt
  further dispatch; no provider inference was needed for the focused gates.

- Provision the #332 Linux provider guest with exact CPython 3.12.14 and a
  credential-free committed source projection, retaining archive/file hashes
  without guest Git claims. Add exclusive interactive-login custody and orphan
  auth cleanup. Pure provider/runtime gates passed 6/6 and 4/4; native Python
  metadata matched the pin. No model calls or guest restart were performed.

- Admit #332 guest-native generation from an externally pinned controller
  source snapshot without requiring a guest Git executable. Recompute exact
  implementation/source/prompt and plan fields, record controller revision
  provenance explicitly, and preserve ordinary Git-based controller scoring
  plus one-use cell custody. Focused local fixtures passed 12/12 in 3.479s;
  no provider inference was performed.

- Add explicit #332 Linux arm64 Apple Container scoring admission with official
  Node/TypeScript provenance, immutable image and launcher pins, Landlock and
  seccomp confinement, and physical read/write/fork/socket denial controls.
  All five focused checks passed in 42.296s, including real guest success and
  wrong-result/early-exit failures in both phases. This is a local VM scoring
  fixture with zero provider calls, not independent physical hardware or a
  second-environment model-generation claim.

- Bind the #332 frozen pilot to distinct native host executable digests, auth
  homes, kernel/boot identity and shared Claude CLI version/models/caps. Split
  native generation from controller scoring, revalidate exact provider bytes
  and consume one create-new ledger entry per model/host cell before scoring.
  Correct completion evidence for the silent frozen validation harness. The
  focused protocol/transport/handoff/bridge gate passed 11/11 in 2.231s; no
  provider inference was run and independent generation remains required.

- Admit only the exact undated Sonnet 5.5 model version ID alongside dated
  snapshots in the #332 pilot. Preserve family-alias and guessed-version
  refusal, with a focused protocol regression; no model request was made.

- Add the #332 laboratory pilot route: freeze the full 182-row inventory and
  two-model/14-adapter pilot dispositions; require disjoint candidate/hidden
  paths; bind native Claude subscription calls to explicit executable/model
  authority with bounded capture and truthful usage/cost receipts. The new
  Darwin candidate session isolates numeric evaluation from fixed assertions
  and rejects early-exit success forgery. Local fixtures passed 8/8, supported
  scope preservation 29/29, and existing v3 pure provenance 11/11. No provider
  trial or second-host admission is claimed; the fixed-source v3 route remains
  unchanged.

- Pin unsupported native/C11 and Core-Wasm admission for the checked source
  Agent owned-wait fixture: SPX-B116/SPX-W126, with both scalar artifact
  projections refusing SPX-H006 before an artifact or effect. The focused gate
  passed 1/1 in 6.61s on local macOS. Record three narrow cached preservation
  passes from a62101c84: exact SDK prompt (0.02s), shared Copy/scalar ABI
  spellings (0.04s), and inert observation SDK refusal/usize bounds (0.00s).
  These results do not claim native execution or a broader wire suite (#330).

- Add an opaque public first-model prepare/finish/shutdown boundary. Explicit
  abandonment and cancellation before Authorize settle the same actual State
  through HostAbandoned, Started, observed receipt and Cancelled Stop ACKs,
  without evaluator work, target dispatch or new funding. Uncertainty retains
  custody and cannot retry. Local macOS 2 MiB gates passed explicit/cancel
  success 1/1 (two scenarios, 64.84s), failure/Started faults 1/1 (four scenarios,
  129.71s), receipt/Stop faults 1/1 (four scenarios, 129.87s), observer-failure
  Stop refusal 1/1 (32.75s), and existing cancel/denied-policy preservation 1/1
  (two scenarios, 52.96s). No full profile was run; current-head Linux process
  evidence remains a separate closure gate (#330).

- Settle actual first-turn source Refused through its original State, exact
  compiler cleanup vector and acknowledged State receipt before sticky
  StageRefused Stop. Empty scalar-only Decision cleanup stays empty; uncertain
  append or observer failure retains custody without retry. Local macOS 2 MiB
  gates passed public success 1/1 (33.85s), Started pre/postwrite faults 1/1
  with two scenarios (54.97s), and observer failure plus failed-receipt Stop
  refusal 1/1 (33.62s). Broader shutdown remains separate work (#330).

- Add exact first-TransferCompleted public recovery with a consuming State
  restoration permit, authenticated current-prefix pins and ordinary charged
  Authorize. Post-restoration failures retain actual State/Decision custody;
  fresh, terminal and missing-authority recovery refuse before new work. Public
  subprocess success passed 1/1 (366.52s), State/Decision ACK-fault custody
  passed 1/1 with two scenarios (131.30s), and settled-without-transfer refusal
  passed 1/1 (65.97s), all on explicit 2 MiB workers on local macOS (#330).

- Select live candidate-test evidence when an interrupted repair resumes and
  executes tests; derive replay-only evidence only when no live observation
  exists. Avoid reporting one observation twice as a receipt conflict, while
  terminal replay still performs zero provider and effect dispatches (#323).

- Keep the physical repair post-settlement pause parked through queued tokens
  and spurious or explicit wakes. A process regression exercises the durable
  ACK/marker path and repeated unpark signals without crossing into subsequent
  work; interrupted effect intents remain refused on recovery (#323).

- Settle a real second-turn target failure through the original State owner,
  shared physical CleanupStarted/receipt/Stop ACK adapter and cumulative funding
  registry. Public `FailedEffectStopped` admits close only after the checked Stop;
  uncertainty retains custody without redispatch or repeated cleanup. The public
  2 MiB success gate passed 1/1 in 316.81s; State Started before/after-write faults
  passed 1/1 (two scenarios) in 615.61s. Receipt and Stop before/after-write
  selectors passed 1/1 each in 629.13s and 632.35s; State-observer panic and
  cancelled Stop passed 1/1 each in 317.10s and 315.94s. These six selectors
  used the same emitted macOS binary for the e97bd0828 core packet. Required
  transferred-owner recovery and broader shutdown remain open (#330).

- Admit the exact observed `json` fence around a native Claude JSON-string
  proposal as explicit transport framing. Reject other labels, nested fences,
  prose and trailing bytes; preserve decoded proposal bytes and strict compiler
  validation. Private diagnostic08 establishes the framing mismatch (#323).

- Frame native Claude proposal results as one explicit JSON string, preserving
  the provider-authored escaped final LF through CLI output. Reject unframed
  objects and trailing JSON; keep exact decoded bytes and the strict compiler
  decoder unchanged. One private diagnostic observed a missing final LF (#323).

- Raise the native Claude repair V3 per-call ceiling to 90 seconds, bounded by
  remaining configuration time and checked cumulative deployment budgets.
  Preserve OpenCode limits and test native ceiling admission, shorter deadlines,
  timeout termination, output limits and cancellation with local processes (#323).

- Supply native Claude response guidance from the compiled proposal schema,
  including the exact envelope identity and digest omitted from the frozen
  source request. Keep provider result bytes and the canonical decoder
  unchanged; local decoder and executable fixtures cover this boundary (#323).

- Preserve validated USER/LOGNAME login metadata in the native Claude host
  so its existing keychain subscription login survives environment clearing.
  A local auth-status diagnostic and credential-free executable regression
  distinguish this from inherited credential or endpoint variables (#323).

- Bound owned-Agent terminal driver stack retention by carrying owners and
  typed failures on the heap between each selection, append, ACK, release,
  transfer and Report claim. Pin the fresh public regression to a 2 MiB worker
  independently of suite stack settings. At `46d99ddfb`, the local macOS fresh
  public gate passed 1/1 in 395.90s and the independent prepared-process restart
  plus hostile-tail gate passed 1/1 in 445.90s with 2 MiB workers. The terminal
  body frame fell from 1,860,528 to 1,280 bytes; its ACK driver fell from 690,192
  to 240 bytes. Linux and broader failure/shutdown evidence remain separate
  (#330).

- Add a private native Claude print-JSON repair V3 route with exact model
  binding, bounded shared process capture and provider-reported usage. Preserve
  V1/V2 config meanings and checked source/candidate/journal authority; local
  fixture gates do not establish live-provider or hosted repair evidence (#323).

- Author a public first-Prepared process recovery entry for Source owned-Agent
  runs. Strictly parse complete host-retained registration facts, recheck the
  compiled Project binding and physical store pins, and consume separate
  recovery and continuation host grants into the existing two-turn runtime.
  A preparer/relauncher regression covers Report completion and pre-effect
  refusal for fresh, forged and hostile histories; it awaits execution (#330).
- Add an authored fresh public Source owned-Agent entry around the existing
  checked two-turn runtime. It derives the binding from retained Project source,
  requires complete physical registration retention before append, and returns
  an opaque custody handle whose terminal projection carries only checked
  Report data. A real public two-turn regression is authored; its default-stack
  run overflowed and the corrected fixture rerun hit local disk exhaustion.
  Broader failure shutdown remains pending (#330).
- Extend owned-Agent heap transfer boundaries through each second-turn join
  and each Decision-cleanup append/ACK, preserving typed failure custody and
  cleanup order. This addresses a late 2 MiB worker-stack overflow; executable
  validation of this follow-up remains pending (#330).

- Reduce owned-Agent two-turn driver stack retention by transferring physical
  owners between short heap-backed phases. Preserve existing consuming joins and
  failure custody, and pin process-restart regression children to a 2 MiB Rust
  worker stack so larger suite settings cannot hide a regression (#330).

- Fix first Prepared restart admission to compare the authenticated request
  digest written by the live wait, preserving the frozen wire format. The
  process regression now explicitly distinguishes that digest from the ordinary
  observation digest; its Model ACK assertions and fault injection are bound
  to the actual Prepared sequence. This correction is source-checked, with
  behavioral rerun pending (#330).

- Preserve real second-turn failed Observe and first-turn Decision-observer
  failure in private owned-Agent runtime custody, with distinct checked State
  cleanup/receipt/Stop tails. Earlier target failure remains sticky, normal
  authority stays poisoned after observer failure, and incomplete boundaries
  refuse close and retries. Add owning runtime success, cancellation, callback
  panic and all cleanup before/after-write fault regressions; authored but
  unexecuted. Public constructor and full shutdown remain open (#330).

- Route an actual first-turn owned-Agent failed target from private runtime
  custody through its checked State cleanup, receipt and sticky Stop. Failed
  cleanup boundaries retain the reached owner without retry; owning success
  and three append-fault regressions are authored but unexecuted. Public entry
  and full failure/recovery settlement remain open (#330).

- Join the exact authenticated first Prepared restart into private owned-Agent
  runtime custody before Model execution. The restored owner can continue
  through the existing two-turn terminal path; continuation failures retain
  their actual owner and refuse close or retry. Add process-relaunch,
  terminal/no-redispatch, cancellation, hostile-tail and append-fault regressions,
  authored but unexecuted. Public construction and full shutdown settlement
  remain open (#330).

- Fix successful owned-Agent Report projection poisoning its journal when the
  inherited Reduce hold was dropped. The physical claimed Report now permits
  one checked retirement of the matching authenticated terminal registry entry;
  incomplete and failed paths keep quarantine armed. Composed success/reopen
  and failure-retention regressions are strengthened, unrun in this source-only
  change (#330).

- Owned Agent v8 now has private typed runtime custody for Initialize through
  Model/Resume, independent of disposable caller session handles. Runtime-driven
  failed-Observe cleanup uses the existing acknowledged cleanup/receipt/Stop
  chain, retains exact failures, and admits no cleanup or dispatch retry.
  Pending owners refuse normal runtime close; forced teardown retires the
  journal before backing release without claiming semantic settlement. Six
  owning regressions are authored, unrun; public lifecycle and restart remain
  incomplete (#330).

- Define the public owned-Agent entry contract for #330. It records the
  authenticated two-step fresh-registration boundary, the required ownership
  transfers, and the conditions for a future bounded two-turn SourceLive-v8
  driver. Private drivers now join initial, continued, and later failed Observe
  plus initial failed-target cleanup through acknowledged receipt and sticky
  Stop, retaining reached owners on incomplete boundaries. A private terminal
  path consumes the live Report claim into a bounded projection with exact
  authenticated evidence. Public multi-turn entry, remaining failure tails,
  and recovery remain open, so this source-only work does not close #330.

- Disable implicit OpenCode title, summary and compaction model work in the
  private fixed-model host policy, and pin its default, small and selected-agent
  models. The process-stub regression checks the policy actually staged before
  dispatch. A refused local #323 attempt exposed title-model selection outside
  checked attempt accounting; this fix is not successful live-provider evidence.

- Complete #328's exact `f99c76dc2` Kernel-0 accepted-profile record: the
  124-case Kernel selector, 10-case owned-handoff selector and required Lean
  gate passed locally. Record the reviewed rung-1 retention decision, raw
  receipts and bounded proof/authority claims. The baseline alone carries the
  user's local full-profile waiver; no full-profile pass or rung-2 promotion
  is claimed.

- Establish the Windows doctor image-binding argument from continuous NTFS
  deny-write/deny-delete sharing and the existing native retained-section
  initial-open receipts. Preserve every production guard; add concurrent
  section/open races and hostile writer attempts at all five launch boundaries
  to the native selector. The two new cases still require native execution;
  production Windows support and release trust remain unpromoted.

- Extend the standalone Windows doctor confinement primitive with a two-second
  per-process CPU ceiling, a 256 MiB committed-memory ceiling, and 64 KiB
  combined anonymous-pipe output accounting. The 31-case selector preserves a
  CPU-limit nonzero exit code without unsupported attribution, requires an
  allocation refusal, and floods both streams below their individual cap but
  above their shared cap. This source-only change has no Windows runtime
  receipt and does not wire an ordinary Windows provisioner route.

- Connect private owned-Agent runtime custody across the complete two-turn
  lifecycle: first Model completion through authorization, target execution,
  Decision cleanup, Reduce/Continue, the second turn and authenticated Report
  consumption. Reopened session handles cannot repeat dispatch, cleanup or
  append; incomplete joins retain their exact owner and refuse runtime close.
  Add success/store-reopen, all 19 first-bridge prewrite boundaries, later
  Model/terminal faults, cancellation, policy, target and observer regressions.
  These tests are authored but unexecuted. Public construction, complete
  shutdown settlement and general restart recovery remain open (#330).

- Harden the Windows doctor request/bundle carriers against duplicated write
  access and owner-mediated DACL changes using a protected OWNER RIGHTS deny
  policy. The existing native child handoff case now rejects `FILE_MAP_WRITE`,
  `WRITE_DAC`, and `WRITE_OWNER` duplication. This source-only correction keeps
  all 26 selected Windows cases and still requires native execution evidence.

- Distinguish initial file-open admission from later oplock refusal in the
  Windows doctor #333 binding corpus. The retained writable-section and
  surviving-view cases now require refusal before the first successful open;
  the launch control requires all five checkpoints in order. The existing
  24-case selector is unchanged. This source-only tightening needs native
  execution and does not close exact image/request/bundle binding.

- Compose the private owned-Agent second turn from the actual first Continue
  Step through Observe, Model, authorization, target dispatch, Reduce, and
  authenticated terminal Report projection (#330). Every failed join retains
  its physical owner in an opaque quarantine and retires the same journal;
  cancelled and unsupported iteration admission performs no new effect.
  Add owning success, prewrite, cancellation and profile-refusal regressions,
  unexecuted at this change. Public construction, initial-turn orchestration,
  runtime quarantine lifetime and general restart recovery remain open.

- Retire the failed exploratory Windows OWNER RIGHTS image experiment (#333),
  preserving the 24 established native cases and every production guard.
  Native run 36983893062 observed `SetSecurityInfo` access denial; Microsoft's
  sharing contract also rules out the proposed metadata-only deletion pin.
  Exact signed-image binding remains open.

- Add source-only process-restart regression coverage for the private prepared
  owned-wait continuation (#330). An exited preparer and independently rebuilt
  relaunch use the original pinned directory plus test-held registration facts;
  the relaunch dispatches once, while hostile tail bytes refuse before any
  owner or adapter. This test transport is unavailable outside `cfg(test)` and
  its new regressions are unexecuted.

- Add the sealed first-turn Prepared restart continuation (#330). A second
  trusted-host grant rechecks the exact source/checkpoint/tail/lease facts
  before it consumes fresh restored backing into the original model path. The
  Prepared prefix has no AttemptIntent, so the path cannot redispatch; refusal
  or model failure quarantines the reopened journal. Cleanup, effects and
  public Agent execution remain outside this private route.

- Add a sealed first-turn prepared owned-wait v8 restart owner (#330). After
  close/reopen, one trusted-host grant can authenticate the exact registered
  Prepared tail and checkpoint before allocating fresh process-local Bytes
  backing. The recovered lease stays read-only; later turns and StartReserved
  uncertainty refuse without model dispatch or append authority.

- Fence recovered source-owned-wait v8 leases to authenticated read-only
  history (#330). Retained registration, matching pins and the MAC chain can
  inspect evidence but cannot append a successor before a sealed physical
  owner-restoration permit exists. The store regression proves the bytes stay
  unchanged after a rejected restart append; physical owner restoration and
  public multi-turn entry remain open.
- Strengthen the #333 Windows no-view writable-section regression: a retained
  section must actually mutate an observed signed-image byte after the expected
  pre-spawn refusal, then restore the fixture. Native Windows execution remains
  required; exact image/request/bundle binding remains open.

- Reconcile the full-profile rustfmt gate and two private-interface visibility
  warnings exposed while validating the #327 Linux migration sanitizer. The
  formatter changes only Rust layout; stage and cleanup behavior is unchanged.

- Run the Linux held-native migration sanitizer gate through a test-only ELF
  compiler launcher, preserving exact ASan/UBSan flags and symbol checks when
  the process provider refuses held shebang scripts (#327). Add a physical
  refusal regression; production held-executable rules are unchanged.

- Include owned record and variant field transfers in cleanup skeleton work
  reservations (#337), preserving the global replay limit and refusal before
  unbudgeted materialization. Add nested generic record and owned variant
  regressions for the derived bound and one-unit-short diagnostic.

- Preserve the frozen public-generic native byte-runtime and generated-package
  bytes by emitting newer buffer-store helpers only for resolved calls that use
  them (#337). The legacy runtime pin and selected-helper regression now run
  together.

- Add a private consuming turn-two Complete closure through actual Step cleanup,
  field transfer, terminal ACK and original Report claim (#330). Every refusal
  retains its reached owner and spent funding. Focused local success and
  terminal-prewrite refusal passed 1/1 each; the receipt-prewrite case remains
  unrun. Public delivery and physical owner restoration remain open.

- Expand the Windows doctor hostile/runtime selector to 22 cases (#333),
  covering retained writable-section refusal cleanup and anonymous carrier
  handle lifetimes. All 22 ran and passed on Windows Server 2025 at
  `e15c16202`; exact launched-image binding remains open.

- Join the private turn-two Completed owner into the existing authorization,
  effect, Reduce and staged Step pipeline (#330). The join retains its physical
  Resume, exact ACK history and actual later Step hold. Focused local success
  and foreign-wait refusal passed 1/1 each; the authorization-prewrite
  regression awaits execution. Public
  multi-turn execution and restart restoration remain open.

- Bind recovered target-migration finalizer rows to the exact prepared pure
  migration closure (#327). A structurally valid row for an unrelated source
  function now refuses before the durable destination can use the handoff.

- Add a branch-scoped Ubuntu/Podman reference-service OCI gate (#336) that
  builds the exact static Linux artifact, checks source/artifact identity, and
  exercises refusal plus login/CRUD/job/restart paths. Its selected hosted
  Linux/Podman journey passed at `c3d5dead8` with a retained artifact digest
  and evidence record; broader deployment and service acceptance remain open.

- Assert ordered target cleanup-event parity for durable fresh, ordinary
  recovery, migration-seeded, and seeded-recovery Agent runs (#327). Checkpoint
  prefix/current-suffix and independent evidence controls passed locally 2/2;
  hosted migration and the full target profile remain open.

- Resume the actual turn-two Parked wait after its exact reservation ACK and
  append `OwnedWaitCompleted` only from a checked Resumed State (#330). The
  owning success and Completed-prewrite refusal selectors passed locally;
  later Effect/Reduce/Step and public recovery remain open.

- ACK actual turn-two Model Usage and a full-fuel Resume reservation from the
  retained physical owner (#330). The owning success and both distinct
  prewrite-refusal selectors passed locally; physical Resume, Completed, and
  public recovery remain open.

- Add an isolated Windows anonymous request/bundle carrier experiment (#333).
  It authenticates signed artifact bytes into read-only inheritable mapping
  handles and adds a native hostile-write selector. The provisioned Windows
  selector passed 18/18 at `06c0090d9`; production child transport remains open.

- Reject producer-impossible target cleanup receipts during durable Agent
  recovery (#327): oversized finalizer inventories, invalid function identities,
  and liveness flags outside `u32`. The focused negative-control gate passed
  locally; hosted migration and full target-event parity remain open.

- Extend the selected Windows doctor launch test with post-binding hard-link
  creation and writable-section probes (#333). Those selected cases passed in
  the eighteen-case native run at `06c0090d9`; exact launched-image binding
  remains open.

- Check optional inbound version-00 trace metadata through the reference
  service's source decision before clock or state work (#336). Five focused
  success, denial, compatibility, and oracle cases passed locally; no trace
  propagation is claimed.

- Bind outward durable semantic-work evidence to the selected target (#327).
  Evidence v3 carries the same target binding as the metered checkpoint;
  fresh and both recovery paths assert parity. Three focused selectors passed
  locally.

- Dispatch turn-two Model work through the retained physical owner (#330),
  then append its actual settlement ACK with the fixed writer and cumulative
  hold. Focused success and settlement prewrite-refusal selectors passed
  locally; later Usage/Resume and public recovery remain open.

- Bind durable metered Agent recovery to the selected execution target (#327).
  Metered checkpoint v2 records the target binding; v1 remains inspectable
  but cannot resume live work under an unbound target. Focused codec,
  cross-target refusal, and migration-replay selectors passed locally.

- Add opt-in signed-timestamp JSON-event v2 completion delivery (#336),
  checked against the scaffold webhook decision using authenticated prior
  intent facts before export, state, or physical delivery. V1 and OTLP remain
  available to older projects. Focused delivery (4/4), policy (6/6), and
  decoder (1/1 each) selectors passed locally.

- Append the turn-two Model Intent ACK from the retained physical Prepared
  owner (#330). The checked request builder uses its actual State, request,
  observation and ordinal; the fixed writer and cumulative hold retain the
  parked owner before SDK dispatch. Focused success and prewrite-refusal
  selectors passed locally.

- Retain authenticated HTTP intent facts for checked webhook admission (#336):
  the native host records an HMAC-bound body digest, signing timestamp, and
  first-attempt reservation under the existing no-redispatch marker name.
  Legacy and invalid records cannot supply invented prior facts.

- Append turn-two `OwnedWaitPrepared` from the retained physical Parked owner
  (#330), using the existing fixed writer and cumulative hold. The focused
  success and prewrite-refusal selectors passed locally; later Model and
  public recovery remain open.

- Enter the physical turn-two source wait from the retained two-ACK Start owner
  (#330), preserving the State, Copy observation, fuel accounting, and original
  Start reservation. The focused success and prewrite-refusal selectors passed
  locally; later checkpoint and public recovery remain open.

- Bind actual OTLP completion logs to the checked structured-log policy
  (#336), with source denial before delivery and six explicit credential flags.
  Correct the default metric wrapper so successful completion evaluates under
  the public decision seam. Five log-policy, metric oracle, delivery protocol,
  and six separate-process provider selectors passed locally.

- Carry the actual later-turn Observe owner into `OwnedWaitCreated` and Start
  reservation (#330), retaining its State/Copy observation and two ACKs. The
  focused success and prewrite-refusal selectors passed locally; later source
  entry and public recovery remain open.

- Cover lost terminal acknowledgement during metered target migration recovery
  (#327). The integration regression checks paired replay fuel reservations and
  semantic-work receipts, one retained Complete transition, and no host
  redispatch; its focused selector passed locally.

- Gate reference-service completed-job delivery through the checked
  `completed_job_metric_is_admitted` source decision before outbound delivery
  or snapshot mutation (#336). Source denial preserves the pending job and
  outbound inventory.

- Settle the later physical Observe result through `OwnedObserveSettled` and
  `TurnObserved` (#330), retaining the actual owner and reservation on a
  rejected append. The focused success and prewrite-refusal selectors passed
  locally; later Start and public recovery still require their owner joins.

- Verify reference-service outbound delivery against a separate local TLS
  provider process (#329). Success, provider refusal, and close-after-request
  settle through the actual service/store and retain one provider-observed
  request across restart. An optional operator-held DER root enables private
  provider trust without disabling TLS hostname verification.

- Claim the actual physical Complete Report after its authenticated terminal
  ACK (#330). The private owner keeps the store borrower and checks a borrowed
  delivery projection against the terminal carrier. The owning success and
  prewrite-refusal selectors passed locally. Public Report delivery and
  restart owner restoration remain open.

- Carry the real continued Step into turn-two State and Observe (#330):
  a separate later owner selects the State row, ACKs the exact Observe
  reservation, and enters physical Observe through the existing engine. The
  owning three-turn success and State-prewrite refusal selectors passed locally.
  Public multi-turn entry, terminal delivery and owner restoration remain open.

- Bind reference-service job completion to the checked source decision (#336):
  the host admits only the source-selected Completed status before preparing
  delivery or a snapshot; source denial and evaluator failure leave committed
  state and outbound inventory unchanged. Both focused completion-policy tests
  passed locally. Broader service decisions and storage remain open.

- Add a distinct `otlp-http-json` reference-service telemetry adapter (#336):
  checked configuration and host replay select OTLP/HTTP JSON-Protobuf logs at
  `/v1/logs`, with strict full-success response handling and no webhook
  signature alias. Four focused config, mapping and delivery checks passed
  locally. SQLite/PostgreSQL storage and physical OCI execution remain open.

- Authenticate read-only terminal recovery for source-owned waits (#330):
  reopening the real journal with retained registration and an explicit host
  grant returns copied terminal status and evidence only after the complete
  terminal row. The real-chain success and terminal-prewrite refusal selectors
  passed locally. Multi-turn public delivery remains open.

- Complete the catalog-normalizer maximal application gate at the original
  100,000,000-step bound (#324). Bounded owned-buffer stores, a scalar writer
  cursor, validated quantity lookup, and one-pass label layout preserve the
  frozen oracle, target parity, and capacity ceilings. The complete local
  selector passed across interpreter, native C11 `-O0`/`-O2`, and Core Wasm.

- Carry the actual turn-1 Step through transfer reservation, physical field
  move, completion and terminal Transition ACKs (#330). The corrected
  real-chain transfer selector passed locally. A private owner-backed
  `TerminalSnapshot` writer and fold join passed both the success and
  prewrite-fault selectors locally. Public entry, delivery and recovery remain
  open.

- Add an opt-in packaged reference-service OCI runtime journey (#336): an
  offline layout can be imported into local Podman with explicit state,
  outbound, secret, and bundle mounts, then exercise auth, task/job mutation,
  restart, and no redispatch. Separate `Entrypoint` and default-port `Cmd` so
  an operator-selected port replaces the default. Structural packaging tests
  passed 3/3 locally; the Linux Podman runtime selector still needs a trusted
  static Linux executable and has not run on this macOS host.

- Restrict the Windows doctor confined child to its three declared standard
  handles through an explicit process handle list (#333). Add a selected
  inheritable-sentinel child probe, raising the provisioned runtime selector
  to 17 cases. The gate self-test and source formatting passed locally;
  native Windows execution and exact launched-byte binding remain open.

- Carry the real continued Step cleanup-start owner through the existing
  physical cleanup engine and durably ACK its actual settled receipt (#330).
  Success and receipt-prewrite fault real-chain selectors each passed locally;
  a failed append retains the released owner and cannot release twice. Result
  transfer, public entry, and restart recovery remain open.

- Close the reference-service authenticated-route clock boundary (#336):
  unknown route and method shapes now refuse before acquiring a session clock,
  and exact idle/absolute expiry selects only the checked terminal session
  transition before any protected route mutation. The five-case focused
  session selector passed locally; broader service acceptance remains open.

- Append the real turn-1 `OwnedReduceCleanupStarted` row after the continued
  Step ACK while retaining its evaluated owner and spent Reduce hold (#330).
  Focused success and prewrite-fault real-chain selectors passed locally;
  physical Step cleanup, result publication, public entry, and recovery remain.

- Append the first real continued turn-1 Step ACK under the retained physical
  owner and spent Reduce hold (#330). The focused success selector passed;
  the corrected prewrite-fault selector also passed. Later Step phases, public
  entry and recovery remain separate gates.

- Route reference-service task creation through checked
  `create_is_committed(0)` before task ID allocation or candidate state (#336).
  Generated-source parity and denial/evaluator-failure nonmutation passed 2/2
  focused selectors; broader service acceptance remains open.

- Charge cleanup-replay skeleton preflight by actual reachable block
  transitions and edges instead of a global widest-transition multiplier
  (#324). Two focused bounds tests passed and the candidate catalog conversion
  cleared `SPX-H006`; the unchanged 100M catalog selector still returned
  `FuelExhausted`, so catalog acceptance remains open.

- Consume the real continued Outcome once after the turn-1 Reduce reservation
  ACK and run the existing checked reducer under the retained spent hold
  (#330). The private real-chain selector passed 1/1 with full Step facts,
  unchanged accounting, one host call, and no synthetic Step row. Durable Step
  ACK, public entry, and restart recovery remain open.

- Route reference-service task deletion through checked
  `delete_is_committed(0)` before candidate state or snapshot commit (#336).
  Generated-source parity, denial, evaluator failure, and nonmutation passed
  two focused local selectors; remaining service routes and OCI execution stay
  open.

- Refuse a tampered semantic-work event during metered migrated durable
  recovery before a new host call or checkpoint commit (#327). The focused
  Runtime-facade regression passed 1/1 locally; the full parity and sanitizer
  profile remains open.

- Route reference-service task status updates through the scaffold's checked
  `update_is_committed` decision before candidate state or snapshot commit
  (#336). Source denial and evaluator failure leave the committed state
  untouched; the two focused service selectors passed locally.

- Bind the private owned-wait v8 continued physical State/Outcome handoff to
  its actual successful Decision CleanupSettled ACK (#330). The one-use pending
  effect holder is consumed under fresh source, policy, clock, and cancellation
  checks before turn-1 Reduce reservation; failure retains the reached owner
  and cannot repeat Decision release. The focused Outcome selector passed 1/1
  locally; public entry, Step, and restart recovery remain open.

- Exercise the reference service from an independently copied development
  package through local register/login/task/job/restart and refusal paths;
  canonicalize owned temporary roots before Project v1 checks (#336).

- Reject migrated durable target receipts whose semantic fuel exceeds the
  declared limit or claims exhaustion before consuming that limit (#327).

- Route new immediate reference-service job enqueues through the checked
  scaffold's `enqueue_is_legal` decision, with source denial and evaluator
  failure leaving committed state and outbound work untouched (#336).

- Add offline reference-service packaging for operator-selected development and
  static Linux OCI executables, with a digest-bound copy, real project/config
  preflight, deterministic OCI layout, and bounded refusal tests (#336). Runtime
  installation and container execution remain pending.

- Add the private one-or-five owned byte-buffer primitive for #324. Its wide
  path reads five ordered bytes from an authenticated distinct borrowed source
  and zero-fills absent source positions; its one-byte path never reads that
  source. The catalog source conversion was reverted after it exceeded the
  replay preflight budget, so the original 100M catalog acceptance remains
  open.

- Add the private owned-wait v8 continued Decision cleanup driver (#330). It
  durably records Started, executes the explicit cleanup observer once, and
  records the sticky Settled receipt while retaining the reached owner on every
  failure. The focused real-chain selector passed 1/1 locally; public entry and
  restart recovery remain open.

- Durably ACK the private owned-wait v8 turn-1 Reduce reservation after
  continued Decision cleanup (#330), advancing its hold from CleanupSettled to
  SpentReduce once. The focused real-chain selector passed 1/1 locally with no
  extra host dispatch or cleanup; Step, public entry, and restart recovery remain open.

- Add the internal Owned Bounded Byte Buffer v2 `bytes_set5` operation (#324).
  It preflights one contiguous five-byte interval before the canonical owner
  transfer. Its focused language and Core Wasm selectors passed locally; the
  unchanged 100M catalog application gate remains open because the attempted
  source conversion exceeded the fixed workspace graph builder budget.

- Dispatch the real owned-wait v8 next-turn effect through an explicit host
  handler once, then persist ordinary settlement and settlement-record ACKs
  (#330). The focused real-chain selector passed 1/1 locally; public entry,
  durable process recovery, and later cleanup remain open.

- Advance the real owned-wait v8 next-turn effect owner through guarded
  preparation and a durable Intent ACK (#330). The focused real-chain
  selector passed 1/1 locally with no effect host dispatch. Actual effect
  dispatch and public durable recovery remain open.

- Add a Linux held-clang ASan/UBSan gate for metered v4 Agent migration and
  durable recovery; its Linux execution remains pending.

- Bind v4 pure-migration target execution to the metered durable destination
  route (#327). Missing, unmetered, changed-fuel, and mixed held targets now
  refuse before destination handoff or host work. Two focused refusal selectors
  and same-target Interpreter, held native, and held Core Wasm recovery
  selectors passed locally; sanitizer and full-profile acceptance remain open.

- Advance the real owned-wait v8 next-turn authorization into two durable
  effect ACKs through promotion (#330). The focused real-chain selector
  passed 1/1 locally. Actual effect dispatch and public recovery remain open.

- Cover the migrated runtime's metered durable recovery on the same
  caller-held native target (#327). The focused selector passed 1/1 locally
  with receipt pairing and zero retained host-work redelivery; mixed target
  refusal and full acceptance remain open.

- Cover the migrated runtime's metered durable recovery on the same
  caller-held Core Wasm target (#327). The focused selector passed 1/1
  locally with receipt pairing and zero retained host-work redelivery;
  mixed target refusal and full acceptance remain open.

- Expose an explicit metered durable route on fresh and resumed migrated
  runtimes (#327), binding stage semantic-work evidence to a distinct
  migration root. The focused same-Interpreter recovery selector passed 1/1
  locally with no retained host-work redelivery. Cross-target acceptance
  remains open.

- Advance the real owned-wait v8 next-turn Completed owner through five
  durable authorization ACKs (#330), including transfer at the second and
  guarded stage entry at the fifth. The focused real-chain selector passed
  1/1 locally. Effect execution and public recovery remain open.

- Add a crate-private migration-seeded durable metering route (#327) that
  retains authenticated per-stage semantic receipts across recovery. The
  focused seeded interpreter selector passed 1/1 locally and verifies no
  redelivery of retained host work. Public migrated runtime association
  remains open.

- Durably ACK the owned-wait v8 next-turn Completed row after the single
  resumed-program entry (#330). The real-chain selector passed 1/1 locally;
  authorization and public multi-turn recovery remain open.

- Advance a real owned-wait v8 next-turn Model holder through Usage and
  Resume-reservation ACKs before one actual resumed-program entry (#330).
  The focused selector passed 1/1 locally. Completed-row publication,
  authorization and public recovery remain open.

- Dispatch a real owned-wait v8 next-turn Model request once and durably ACK
  its settled response before Usage or Resume (#330). The focused selector
  passed 1/1 locally with one provider start, one Settled row, and no source
  resume. Public multi-turn recovery remains open.

- Select completed-job retry refusal through the checked source terminality
  decision (#336), with an explicit mapping from persisted reference-service
  states to durable-job codes. The focused completion selector passed 1/1
  locally and verifies no second outbound marker on retry.

- Gate reference-service registration through the checked source admission
  decision (#336) before password work, using the live account count, persisted
  capacity and selected Argon parameters. Focused capacity refusal and
  existing successful register/login route passed 1/1 each locally.

- Advance the real owned-wait v8 next-turn Prepared owner through one checked
  Model intent and durable Model acknowledgement (#330). The focused selector
  passed 1/1 locally and proves no provider construction or source resume at
  this boundary. Dispatch and public multi-turn recovery remain open.

- Gate reference-service completion delivery with the checked source export
  policy (#336), using the canonical signed-event length and configured
  telemetry origin before any outbound attempt. Focused refusal and existing
  successful completion routes passed 1/1 each locally. OCI and remaining
  service decisions remain open.

- Advance a live owned-wait v8 next-turn Start owner through its sole source
  entry and durable Prepared acknowledgement (#330). A real-owner selector
  passed 1/1 locally, including single-entry and holder-release checks.
  Model dispatch, later turn completion, and public restart recovery remain
  open.

- Cover the reference service's source-selected absolute session expiry (#336):
  a focused host regression verifies the checked state transition, persisted
  terminal state, HTTP refusal, and replay stability (1/1 locally).

- Advance a real owned-wait v8 `Step::Continue` holder through its State and
  next-turn Observe journal acknowledgements (#330), retaining the unique
  live owner on each failure path. The focused real-owner selector passed 1/1
  locally. Later turns and public restart recovery remain open.

- Route reference-service idempotent enqueue through the scaffold's checked
  scalar decision (#336), removing the Rust truth-table mirror. Focused
  decision admission, source/host parity, and actual enqueue selectors passed
  1/1 each locally; the project formatter check passed. Remaining service
  decision paths and OCI execution remain open.

- Authenticate a recovered owned-wait v8 journal before admitting a fresh
  first-turn State (#330). A real held-store restart regression verifies that
  an existing prepared prefix refuses reinitialization, preserves the exact
  journal bytes and sequence, and keeps the reopened lease valid. The focused
  selector passed 1/1 locally; multi-turn public recovery remains open.

- Make the reference service's narrower database contract explicit (#336):
  checked configuration and independent host requests reject SQLite,
  PostgreSQL, and DSN selections with stable diagnostics. Snapshot remains
  the named durable state profile. Focused source tests passed 8/8 and the
  process-level pre-write refusal passed 1/1 locally; SQL support and the
  runnable OCI route remain open.

- Add #327's explicit metered durable typed-effect checkpoint profile. The
  caller-trusted store retains hash-chained stage receipts; recovery validates
  retained deterministic work, appends newly charged replay receipts, and does
  not redeliver retained host effects. Focused metered recovery evidence passed
  4/4 and ordinary-route crossover refusal passed 1/1 locally. Digests bind
  bytes and grant no cryptographic authority.

- Cache immutable owned-wait capacity maxima under exact checked-binding
  identity (#330). The focused cache reuse and crossed-proof refusal regression
  passed 1/1 locally; continued lifecycle acceptance remains open.

- Bind the reference service's accepted `semaprax-json-events` telemetry
  profile to the closed `semaprax.json-event.v1` completion envelope and its
  fixed `/v1/events` route. The generated configuration still admits only
  `snapshot` plus that telemetry profile and refuses SQLite, PostgreSQL, DSN,
  and OTLP selections. Focused event and scaffold selectors passed 1/1 each
  locally; no hosted, OCI, SQL, or OTLP support is claimed.

- Record the Windows doctor #333 binding decision and native mechanism/corpus
  plan. Reject advisory oplocks, repeated hashes, byte-range locks and an
  unproven copy/reopen transition as exact image-binding repairs. Image-section
  exclusion, request/bundle transport and resource/handle corpus work remain
  open; this documentation change adds no execution or support evidence.

- Correct the historical effect-capacity phase regression (#330) to assert
  distinct exact Reduce and Decision-observer State cleanup reserves. The
  observer branch checks typed authenticated widths, legal cleanup edges,
  premature/wrong-status Stop refusal and failed-State-observer quarantine.
  The old equality predated the separate observer closure; production capacity
  and the fixed-row cache are unchanged. The strengthened selector is unrun.

- Memoize the three immutable v8 effect-room aggregates (#330) through their
  existing canonical serializers. Compiler-dependent cleanup, current closure,
  authenticated inventory and physical checks remain live. Fixed-prefix parity
  and malformed-cleanup refusal coverage is added but unrun; timing remains
  unverified.

- Retain the immutable cumulative v8 fresh-turn capacity forecast under exact
  context and checked-proof identities (#330), avoiding repeated maximal
  checkpoint and effect-result template serialization. Current prefix and
  physical checks still run. Added parity and refusal tests are unrun; no
  speedup or owned-Agent lifecycle acceptance is claimed.

## 0.7.0 — 2026-10-01

This alpha candidate gathers development work since v0.5.0: checked session
endpoints, private owned-Agent continuation and cleanup, local package and
resolver work, and host/tooling repairs. The completion matrix remains the
authority for executable support; local or private evidence does not become
public support through a release tag.

- Preserve the selected host failure and physical authority-loss retirement
  when cancellation and lease corruption coincide during continued
  owned-effect dispatch. Keep the
  refused authorization proposal fixture in canonical wire order, and check
  failed cleanup against its own reserved capacity edge.

- Repair main CI regressions in the example index, Rust formatting and module
  budget, Unix-only owned-wait test selection on Windows, the desktop linker
  pin, generated-package Cargo coverage, generic Wasm entry-wrapper count,
  and sanitizer omission-control cleanup. Keep the browser fixture's exact
  revision mismatch visible for the next hosted run. Follow up on hosted Clippy
  diagnostics for owned-wait context matching and private phase visibility.
  Restore the owned-wait outcome visibility required by parent modules and
  accept the three exact linker builds observed on hosted Windows runners.
  Keep platform-independent owned-wait tests active on Windows while limiting
  tests that require the Unix physical lease fixture to Unix; resolve the
  hosted Clippy diagnostics in workspace and catalog acceptance tests.
  Retain cross-platform settlement test helpers, refresh the browser
  baseline's exact graph digest, and admit the shared workspace fixture in
  the offline package test harness.
  Resolve native-host rustdoc links on Windows and remove redundant explicit
  targets from the reference-service documentation.
  Keep the generated TypeScript fixture aligned with its ABI-version field,
  and send large native parity inputs through bounded stdin framing so the
  full 64 KiB cases run without exceeding process argument limits.
  Select the native ASan/UBSan hostile corpus only on its documented local
  macOS arm64 target; the hosted sanitizer lanes keep their separate gates.
  Refresh the browser rename fixture's exact graph digest after hosted
  generation exposed its current known answer.
  Index the Kernel-0 accepted-revision validation document and highlight the
  session-protocol `endpoint` keyword in the VS Code grammar.
  Give the Source Agent owned-wait contract a separate audience field and
  catalog entry so the documentation gate covers it.
  Use a checked length conversion for the native parity probe's bounded
  stdin frame on 64-bit hosts.

- Refresh workspace artifact known answers for the current deterministic
  projections. Correct the bounded complete Semantic Impact JSON so embedded
  workspace review evidence matches the direct single-file report exactly.

- Repair Windows unit CI fixtures: gate native stage parity tests on the
  supported process hosts, use the current snapshot and JSON-event host
  adapters, retain the source entry in the checked-cache reuse test, and
  refresh the pinned agent skill bundle for the current diagnostic catalog.
  Resolve the compact CLI's plain-project test fixture from either package
  manifest so the root and full-toolchain binaries test the same project.

- Add a closed acceptance-record format for #328's Kernel-0 rung-2 decision.
  It requires every local receipt to bind to one selected revision or an exact
  unchanged subject, keeps all rows pending, and separates an eventual reviewer
  decision from historical local counts and hosted evidence. No gate was run,
  and rung 1 remains the only accepted rung.

- Add a read-only validator for #328's accepted-revision record. It enforces
  canonical record bytes, the complete ordered receipt inventory, immutable
  commit bindings, and byte-exact declared-subject reconciliation including
  `Cargo.lock`; success and drift/inventory refusal regressions are present but
  unrun. It cannot run receipts or validate a rung-2 promotion.

- Connect actual continued owned-Agent Decision cleanup to the existing v8
  fixed append and physical release path (#330). Preserve the same State,
  reservation hold and accounting across Started/Settled, cancellation and
  observed release failure. Continued Outcome/Reduce, public execution and
  restart recovery remain unfinished. Compilation passed; bounded test runs
  were interrupted without completed results, so this increment is unverified.

- Add partial signed-image checks to the standalone Windows doctor spawn using
  held NTFS file/path guards and a retained advisory read oplock (#333).
  Preserve the ten historical native cases and add six substitution/settlement
  cases. Writable-section mutation can still race; exact binding acceptance,
  native Windows execution and request/bundle transport remain open. No
  production or release-trust support is promoted.

- Retain catalog-normalizer's 100,000,000-step maximal-response requirement
  (#324) in the complete application selector. Its one-call scalar phase
  encoder omits redundant per-byte token-length, terminal-shape and enrichment
  arguments; the bounded fixture outcome is represented only in the enriched
  tail phase. Record the 160,000,000-step library ceiling only as the current
  execution capacity and retain the separate 2,000,000-step source-suite
  bound. The frozen oracle, corpus, response capacity, mutation controls and
  backend lanes are unchanged.

- Add the explicit `endpoint Bytes` session profile, connecting checked protocol
  order to a unique source carrier through local moves and terminal consumption.
  Refuse stale aliases, use after close, replacement carriers and escapes before
  backend emission; preserve the existing declaration-only profile.
- Pass all eight source/HIR/graph/cache and interpreter/native O0/O2/generated
  Wasm endpoint success and terminal-failure settlement tests locally at
  `c714e7c6c` on 2026-09-30. Endpoint/compiler/backend paths remain unchanged
  through `e9019e9e1`; that later comparison is source equivalence, not a new
  execution receipt. [Session Protocol Types v1](docs/SESSION-PROTOCOL-TYPES-V1.md#local-execution-receipt)
  records the command, scope, and separately pending legacy preservation and
  broader integration evidence.

- Add an opt-in local Ollama specialization runner for #326 around the frozen
  control schedule and scorer, with public-only prompt projection, exact model
  pins, explicit independent-review gates and immutable outcome receipts.
  Keep the unresolved discount cells unavailable; synthetic tests and offline
  receipt checks are not actual model execution or experiment acceptance.

- Add #326 read-only specialization cell accounting using the existing v1
  protocol. Retain the original 81-cell inputs byte-for-byte from `ebe4235e`,
  distinguish today's nine added cells and oracle drift, and report every
  missing authority, unexecuted outcome and unrecorded independent review.
  No provider or training work is dispatched; the experiment remains blocked.

- Resolve comparison-adapter scope #322 through explicit exclusions: retain
  only the already-admitted official TypeScript v3 lane, without promoting
  local fixtures. Add a read-only, source/correction-bound support inventory
  and offline regression gate preserving all 182 task/adapter rows. Correct
  stale status prose while retaining the original 54/54 execution subject.
  No executor, scorer, frozen source, wire profile or resource bound changes.

- Reconcile generated-package support decision #325 with ADR 0003: retain
  ordinary owned-data Rust-only maintenance, the fixed unpublished preview
  identity and five-target boundary, and real SemVer before any future publish.
  Distinguish genuine Rust/npm consumer and exact local MSRV evidence from npm
  maintenance, public promotion, publisher identity and release provenance.
  npm remains deferred to its own ADR; no publication or machinery change.

- Add private continued Transfer and Authorize transport into actual Granted or
  Refused Staged outcomes, retaining the same token, ledger and measured source
  consumption. Owning runtime gates and full public execution remain pending.

- Add private continued model SDK settlement and Resume transport through actual
  durable ACKs, retaining authenticated accounting and the same spent token.
  Owning runtime gates, next authorization and full public execution remain pending.

- Add private fresh-cell acquisition certificates and native host custody,
  rollback and retirement on the existing owner registry. Owning runtime gates
  are pending; source endpoints and interpreter/Wasm admission remain unfinished.

- Add private continued Start and Prepared ACK transport around the actual
  retained owner and existing evaluator, preserving its ledger and hold.
  Owning runtime verification and the next real SDK exchange remain pending.

- Add private actual failed-Observe State cleanup ownership, per-action release
  capture and fixed durable ACK transport. Owning runtime verification and
  public lifecycle acceptance remain pending.

- Add private actual Decision-observer State cleanup through a monotonic seal
  and fixed ACKs, plus retained continuation preparation foundations.
  Integrated runtime verification and public lifecycle acceptance are pending.

- Add private initial and continued Observe settlement producers with actual
  State provenance, evaluator consumption and fixed durable ACKs. Owning
  integration verification and cumulative lifecycle execution remain pending.

- Add private actual Continue State/Observe ACK carry and irreversible observer
  cleanup-seal foundations; retain static Reduce capacity templates per exact
  Context. Cumulative physical execution and integration gates remain pending.

- Retain immutable checked Reduce proof per invocation and add private actual
  failed-target State disposal through fixed durable ACKs with unchanged
  accounting. Focused integration verification remains required.

- Add private owned-wait v8 authenticated effect history, retained-container
  append checks and physical effect/reducer ownership foundations. Fresh
  initialization uses exact typed Task and acknowledged stage reservations;
  historical data cannot mint owners. Actual held Authorize/Consumed/Intent
  ACKs now preserve the same owner and exclusive future-Reduce credit through
  consuming host dispatch, settlement/Recorded ACKs, physical Decision cleanup,
  and guarded Outcome handoff with retained invocation accounting. Actual reducer
  stages expose inert compiler-checked Step/failure facts and observed fuel.
  Original Reduce now spends that same hold only at its actual full-F reservation
  ACK and enters the existing evaluator with the actual State and Outcome roots.
  Public owned Agent execution and durable recovery remain incomplete; full integrated
  acceptance is pending.

- Add candidate embedded ordinary Agent operation bodies and same-module model-wait helper associations, with original-source replay before checked HIR cache reuse. Source graph v50 and workspace/package graph v4 preserve their selected legacy bases and carry descriptive execution associations. The owned Agent lifecycle remains incomplete; integrated acceptance gates are pending.

- Add an opt-in interpreter model wait through one combined Source Live v7
  journal, with checked Copy carriers, precharged evaluation/replay, crash
  recovery, and exact joined evidence. Migrate an explicit offline repair
  example through the public route; retain existing SDK malformed-response
  failure and frozen journal profiles. Full owned Agent state remains open.

- Extend the local public-generic settlement corpus with versioned physical
  input/result commit and result-root acquisition failures, strict Rust error
  category checks, and an opt-in complete artifact/provenance inventory.

- Add an opt-in held-target selector for the v2 in-memory migrated Agent
  continuation. Interpreter, native C11, and Core Wasm retain the same
  migration result and reservation accounting; backend instruction counts
  remain distinct in evidence. Pure migration evaluation and general durable
  metering remain interpreter-selected.

- Admit bounded Copy-only record or variant parameters and results through a
  separate sequential interpreter `yields` entry point. Bind aggregate
  arguments to replay, preserve the existing scalar API and bounded Bytes
  request channel. Add a distinct aggregate durable invocation with a v2
  authenticated journal and v7 checkpoint, checked answer refusal before
  append, and success/failure crash recovery tests. The Agent-operation
  bridge remains open.

- Carry one direct sequential `yields` request with bounded `Bytes` leaves
  through interpreter suspension, a v6 authenticated checkpoint, and the
  durable journal. Reject a second Bytes request site and Bytes responses at
  checked admission; Agent operation migration remains open.

- Add an opt-in public Agent live target route that records bounded semantic
  work, ordered cleanup events, and settlement for interpreter, native C11,
  and Core Wasm stages through the sealed dispatch. Focused local parity tests
  cover the selected backends; durable routes retain reservation accounting.

- Reject missing, empty, or byte-identical hidden overlays before scoring
  cross-language benchmark tasks, including caller-supplied inventories.
  Fixed scoring, agent scoring, and dry-run planning share the preflight;
  invalid fixtures cannot invoke the solver transport or produce a false
  hidden-test success. Same-path replacements remain supported. This is
  structural fixture validation, not a test-coverage or model-quality claim.

- Add caller-held native and Core Wasm selectors to durable Agent checkpoint
  and checked migration execution. Both reuse the existing journal, preserve
  target-neutral checkpoint identity, and refuse unavailable retained Wasm
  source before a migration handoff is staged. Local parity and refusal tests
  cover the new route; hosted target evidence remains open (#293).

- Share cleanup-plan replay skeleton observations behind `Rc`. Sequencing a
  path prefix with each suffix deep-copied every identity and place, so a
  function with tens of thousands of paths materialized gigabytes: the
  catalog-normalizer test's `tests.main` enumerates 65,533 paths and is
  replayed 37 times per project authentication. Budget charges, sorting and
  comparison are unchanged. Locally the
  `catalog_normalizer_application::batch_boundaries_and_string_normalization_agree_across_backends`
  test drops from 862 s and 6.51 GiB peak to 210 s and 0.71 GiB; on hosted
  Windows it had exceeded the six-hour job limit.
- Run all twenty-six AArch64 offline-doctor lifecycle fixtures against real
  carriers (#334). `doctor-provisioned-linux-aarch64-carriers.sh` provisions
  pinned Clang 17.0.6, Node 22.23.2 and Rust 1.88.0 and bundles them with the
  packager's new explicit `--architecture aarch64`; the lifecycle driver now
  requires those inputs instead of probing for their absence. The AArch64
  syscall rows gain the traced Node and rustc `fcntl` rules, rustc's `ppoll`
  and `pipe2`, and its exact pthread `clone`. 26/26 passed locally on native
  AArch64 (Linux 6.18.35 with `CONFIG_PROC_CHILDREN`); not hosted, not a
  signed-release gate.
- Move the isolated Component runtime runner to Wasmtime 48.0.3 for
  RUSTSEC-2026-0315 and RUSTSEC-2026-0316, which failed its `cargo deny`
  advisory audit. 49.0.1 carries the same fixes but breaks the runner's
  same-Store recovery after a refused call, so it is not adopted here.
- Split the longest CI legs. `verify-tests` gains `integration-5`; the Unix
  source-repair matrix runs two shards that `ci-msrv.py --repair-shard` fills
  round-robin from the listed cases; Windows repair cases leave the Windows
  unit shard for a dedicated `windows-source-repair` blocker; and AGENT-06
  runs its `lifecycle` and `revisions` halves as separate legs, which together
  had reached the six-hour job ceiling.
- Carry `$ORIGIN`-resolved libraries in the doctor bundle's system library
  directory (#320). The confined root has no `/proc`, so the loader never
  expands `$ORIGIN` and real rustc exited 127 before `main`; the same
  inventory now starts `rustc --version` in a `/proc`-less root locally.
- Let the confined x86-64 rustc doctor role start the Ctrl-C watcher thread
  that rustc 1.88 requires (#320). Its `clone3` now returns `ENOSYS` so glibc
  falls back to `clone(2)`, admitted only for the exact pthread flag word;
  Clang, Node and AArch64 keep denying both. Local evidence is the BPF-oracle
  suite on Linux; the real-carrier gate has not yet been rerun.
- Give Linux source-repair tests the same dedicated blocking lane as macOS,
  preserving once-per-host coverage. Author the UTF-8 capacity fixture from a
  formatter-pinned canonical template so setup does not replay proof-only
  scalar renderers for each of its 25,000-plus characters. Keep all three
  capacity boundaries, Project authentication, artifact replay, publication,
  and independent Node byte checks; add phase timings for timeout diagnosis.
  Meter npm recipe String literals under the existing 1 MiB bound so their
  source writer uses the bounded Rust-authority path without changing bytes
  or bypassing recipe/HIR replay.

- Repartition slow macOS repair and Windows agent-runtime tests into distinct
  release blockers without duplicating their coverage. Use a real macOS Git
  executable for publication tests, keep unsupported Windows stage hosts
  fail-closed, correct a Linux offline-worker fixture, and speed up the two
  independent macOS desktop reproducibility builds.

- Restore source-locked test coverage after recent HIR, graph, scaffold, and
  workspace-graph splits. The tests now bind the new submodule text or verify
  its quality-route classification; the existing coverage threshold is not
  raised.

- Continue the concise documentation rewrite through the language tour,
  development guide, agent protocols, project manifests, and design decisions.
  Clarify that the workspace generation pivot is atomic visibility, not by
  itself power-loss durability, and update the historical Graphify ADR to the
  current Graft navigation workflow.

- Compose the local, caller-authorized mirror-to-held flow with the existing
  signed resolver-cache bridge and deterministic Resolver-v2/Lock-v3 root/leaf
  replay. Cache reads are bounded, receipt-named and held nofollow reads; cache
  partial effects remain distinct from pre-effect, held-publish-uncertain and
  receipt-bearing post-commit outcomes. This is local evidence only and adds
  no hosted registry, ambient network/cache, installation or execution support.

- Rewrite the documentation entry path—overview, install, quickstart, CLI
  guide, and first contribution—in shorter task-based language for new
  developers. Preserve the tested commands, diagnostic examples, and
  versioned contracts; update the v0.6.0 release-gate status without claiming
  publication.

- Remove a stale coordinator-only ABI handoff and deduplicate the 0.3.5/0.2.0
  changelog history, retaining the full older record in the linked archive.

- Record exact-job, old-head partial hosted evidence for the in-progress
  v0.6.0 tag gate without promoting it to a signed or published release.

- Compose caller-authorized bounded mirror bytes through signed Registry-v3
  proof, a held-generation-v3 authenticated timestamp-age anchor and one live
  Lock-v3 artifact read. Resume state is derived from the live held generation,
  not caller checkpoints; identical timestamp replay retains the original
  observation and a newer signed timestamp is the only anchor advance. v2
  history remains readable with no automatic migration. Receipt-bearing
  post-commit read or confirmed-pivot uncertainty remains distinct from
  no-effect refusal; lower held-publish uncertainty carries no receipt. This
  is local evidence only; it adds no hosted registry, resolver-cache, root,
  filesystem or execution authority.

- Allow the unchanged GEN-05B hosted generic-instance corpus enough job time;
  the v0.6.0 release gate reached its former 90-minute ceiling before the
  authored-variant and owned-result checks could finish.

- Persist and restore semantic caches for admitted Projects whose bundled
  standard-library closure exceeds the authored-source manifest limit. The
  private snapshot now validates the complete bounded source inventory before
  warm replay; no source or cache authority is widened.

- Reduce repeated catalog-normalizer control-escape work within the admitted
  Project graph budget. Fifteen independent-oracle cases pass across the
  interpreter, native C O0/O2 and Core Wasm; the exact 256-record maximum
  remains unproven under the unchanged fuel limit.

- Compose acquired exact mirror metadata through Registry Trust v2's signed
  timestamp/snapshot/publisher-manifest verifier and its existing rotation,
  revocation, expiry and checkpoint controls. The local mirror policy refuses
  a follow-up update after seven days without a checkpointed timestamp; this
  remains local proof, not hosted distribution support.

- Add a capability-explicit native HTTPS registry-mirror byte acquisition
  boundary. It accepts only caller-named origin-relative digest-bound metadata
  and artifact paths with disabled proxy discovery, credentials, redirects and
  retries; returned bytes still require the existing signed Registry-v3 and
  held-store admission flow. Local scripted transport controls are not hosted
  registry, TLS-peer, availability or production evidence.

- Steer agents to the cheapest sufficient semantic command. The repository
  guide now orders `query`, `doc`, `context`, then `graph`, with the measured
  cost of each step on the committed examples: one line per declaration,
  roughly the source bytes, a caller-chosen byte budget, and roughly forty
  times the source bytes.

- Attach an actionable hint to the `compact api-surface` refusal on projects
  without the owned-data-api.v1 profile. The `SPX-J105` diagnostic keeps its
  code and message and now points at `semaprax doc` and `semaprax query`;
  a CLI regression test pins the hint on the committed calculator project.

- Point the agent command ladder at `doc --json` for machine consumers. The
  contracted `semaprax.doc.v1` skeleton carries signatures, contracts, and
  identities at roughly the source bytes, eighteen to thirty-four times
  smaller than the full graph on the measured examples.

- Merge the pending Dependabot bumps (`wasm-encoder`/`wasmparser` 0.259.0,
  `argon2` 0.6.0, `x509-cert` 0.3.0, `rustix` 1.1.5, `reqwest` 0.13.5, the
  pinned `dtolnay/rust-toolchain` action, and `actions/upload-artifact`
  7.0.1; #264-#267, #311-#313) and fix the resulting API breaks (x509-cert's
  private `tbs_certificate` field, argon2/password-hash 0.6 APIs, wasmparser
  wire pins and KATs). Admit the transitional duplicate versions these bumps
  introduce in `cargo-deny` (`deny.toml` skips for `x509-cert@0.2.5`,
  `der@0.7.10`, `der_derive@0.7.3`, `spki@0.7.3`, `base64@0.22.1`) and
  refresh the five standalone lockfiles the bumps left stale.

- Pin single-runner CI jobs, and the Android JNI matrix entries, to
  `ubuntu-24.04` ahead of GitHub's `ubuntu-latest` migration to Ubuntu 26
  (2026-10-19). The six three-OS matrices keep their `ubuntu-latest` matrix
  value, so required check names such as `Rust ubuntu-latest` are unchanged;
  only `runs-on` resolves to `ubuntu-24.04`.

- Prove the compiled public-generic Core Wasm provider's own ABI hostility
  through the generated TypeScript consumer (#287): call-after-close, an
  over-capacity/out-of-bounds declared length, a byte-mutated canonical
  frame, export-before-call, release of a foreign/stale/already-consumed
  handle, double release, and a handle foreign to a second simultaneously
  live instance all refuse at the provider's own exact status with no
  leaked handle and no duplicate dispatch. The regression drives the real
  compiled `WebAssembly.Instance` through an intercepted `instantiate`,
  never a hand-written re-read of `instance.exports`; the shipped generator
  template is unchanged. Local, proof-only evidence; no PG-9 or support
  decision changes.

- Fix four defects the differential harnesses found in the compiled
  public-generic Core Wasm provider (#288): a stubbed owned-byte runtime
  that trapped on any allocating subject (`bytes_copy`/`bytes_zeroed`/
  `bytes_set`) now has a real invocation-local implementation; `input_prepare`
  no longer grows linear memory before the carrier frame is validated; the
  input-payload window moved off the input aggregate record into its own
  128 KiB region, fixing a silent overwrite of combined payloads above
  2 KiB while the call still reported success; and the provider now emits
  Wasm adapter ABI v2, reporting a semantic carrier-replay failure as its
  own raw status 14 (`SPX-PG803`) instead of collapsing it to raw 5.
  `result_export`'s destination pointer/length is now bounds-checked before
  the memory copy (status 13), and the classifier's baked-in leaf count is
  const-asserted against the endpoint's actual leaf count so the two can no
  longer drift apart silently. Local, proof-only evidence.

- Execute one closed, versioned settlement-matrix corpus
  (`semaprax.public-generic.settlement-matrix.v1`, 14 cases over the checked
  `Pair<Bytes>` identity/refusing/allocating subjects) across the retained
  interpreter, raw authenticated native C11 (O0/O2 plus local ASan), the
  compiled Core Wasm provider, and the generated C11/Rust/C++17/TypeScript
  callers built from the same descriptor bytes (#301). Each engine reports
  one receipt per case/cycle (primary/secondary status, returned bytes,
  dispatch count, live/peak resources, physical release order); the harness
  asserts an exact, non-vacuous 126-cell split. Following #288's provider
  fixes, the matrix's former 8 known-defect cells now pass: 105 pass, 0
  known-defect, 21 documented not-applicable. Local, proof-only evidence.

- Add a Wasmtime 47.0.4 differential-conformance submodule to the private
  Component runner (#292): the reference interpreter, the standalone
  compiled Core Wasm provider, and the typed Component must agree on
  returned leaves for two checked-in projects (a non-identity leaf swap,
  and `requires false`), including stale-Component and stale-descriptor
  refusal before instantiation, Core open refusal of a stale descriptor,
  resource-arena recovery after both success and failure, and an
  oversized-list trap followed by fresh-instance recovery. The differential
  found the standalone provider's payload-overlap defect #288 later fixed.
  Re-pinned all four component-runtime fixtures' provider/component digests
  and raw component SHA-256 after #288 changed the compiled provider's
  bytes (each fixture's descriptor digest, a pure function of checked
  source, is unchanged); un-ignored the large-payload regression the fix
  closed. Local, proof-only evidence.

- Give Core Wasm call-depth admission equivalent to the interpreter's
  `MAX_CALL_DEPTH` and native C11's `SPX_MAX_CALL_DEPTH` (256), across both
  the aggregate byte/scalar-export emitter and the separate legacy
  scalar-core emitter (#293). Both emitters use an always-on live-frame
  counter reset at every genuine external entry, so a refused deep
  recursion cannot poison a later, shallower call on the same module
  instance; the executor-side status decode reports
  `RetainedCallOutcome::CallDepthExceeded` consistently across native and
  Core Wasm. Also add semantic fuel/cleanup metering parity across the
  interpreter, native, and both Wasm Agent Stage executors, and fix a
  macOS held-tool spawn issue. Local, proof-only evidence; the affected
  Wasm-byte pins were re-derived field-by-field for the changed private
  global.

- Replace the durable HTTP-delivery library entry point's
  whole-checkpoint-digest provisional probe with an identity-keyed
  (deployment/invocation/idempotency-key) atomic create-new intent marker,
  independent of capacity, policy, and restoration state (#295): an
  existing marker, or any create/sync/recheck error, surfaces `Uncertain`
  and never enters the adapter, and the marker commit is one atomic
  create-new with no preceding read, so concurrent fresh workers cannot
  both win. Loopback fixtures only; this remains a library entry point with
  no caller in a runnable application or service policy package.

- Add a Reference Service Host v1 (#303, `docs/REFERENCE-SERVICE-HOST-V1.md`):
  the existing service scaffold (`examples/task-service-project`) now runs
  as a real local loopback process — HTTP/1.1 serving, content-addressed
  write-once snapshot persistence, held file-backed secrets, and durable
  outbound webhook delivery over #295's identity-keyed marker — reusing
  existing decision and adapter machinery and granting no new authority. No
  SQL wire protocol (SQLite/PostgreSQL DSNs are held, never connected to),
  no TLS server provisioning, no OTLP protobuf, and no hosted or production
  support is implemented or claimed.

- Add a resumable-effects continuation contract v1 (#296,
  `docs/RESUMABLE-EFFECTS-CONTINUATION-V1.md`): a durable, fsync'd,
  HMAC-chained, single-writer (flock) journal-backed library driver
  (Unix only), extending the source-level resumable profile with
  control-dependent yields (`if`/`else` branches and `while` bodies; v3
  plan/envelope, up to 8 static sites, up to 16 suspensions; `SPX-T305`/
  `SPX-T306` refusals) and a whole owned `Bytes` local carried across
  `if`/`else`-nested yields in a v4 envelope with driver-enforced per-item
  cleanup settlement. Loop-embedded carrying is refused (`SPX-T303`), not
  silently narrowed. Native and Wasm code generation still refuse `yields`
  (`SPX-B116`/`SPX-W126`); this is a library contract with local evidence
  only, not a runtime scheduler or public continuation ABI.

- Session protocol declarations (`session protocol`) are parsed,
  canonically formatted, verified (`SPX-K101`-`SPX-K106`), and erased with
  unchanged native/Wasm bytes (#297), and are bound to their `@id`, span,
  and checked HIR `via` functions in the per-source graph
  (`semaprax.graph.v48`, declaring programs only), `context`
  (`session_protocol_kernel.declared`), Architecture Claims
  (`protocol_realizers_bound`, attesting only that `via` targets are
  checked call-graph nodes, not ordering), and Assurance Manifest v1 (a
  closed `session_protocol` obligation kind, `compiler_proved` static
  validation only; older verifiers reject such envelopes with `SPX-Z103`).
  Canonical declarations of `project-agent-session-v1` and
  `database-transaction-v1` are gated field-for-field against the kernel
  specs the two live subsystems run. Legal declaration order grants no
  runtime authority. Project semantic cache compatibility bumped to
  `semaprax.project-checked-module-hir.v2`. Fixed a stale
  `context --filters session_protocol` note that had claimed no subsystem
  calls the kernel.

- Add a Compute Kernel Profile (#306, RFC 0005): a deterministic CPU
  reference executor (`semaprax.compute-cpu-reference.v1`) for
  elementwise-map and sequential-fold kernels bound to checked functions by
  `@id`, with capability-gated owned device-buffer lifecycle, sticky
  failure selection, stale-artifact refusal, and diagnostics
  `SPX-GC014`-`SPX-GC021`. Add an optional macOS `metal-device` Metal
  backend (`objc2-metal`) for the elementwise map on `i32`/`i64` with
  dispatch-time admission parity, including a fix for a 64-bit `ulong`
  division that crashed the Metal compiler service. Local physical-device
  evidence on one Apple M3 Pro only; no hosted, multi-device, or production
  accelerator claim.

- Add cross-language runnable-adapter contract v2 (#284,
  `docs/CROSS-LANGUAGE-RUNNABLE-ADAPTER-V2.md`): C, Python, Swift and Java
  lanes with independent ports of all twelve comparison tasks (48 of 48
  pairs run `ok`, each port checked against a task-specific broken
  candidate), and real execution of the already-admitted TypeScript lane, all bounded, offline and pinned to
  exactly observed local toolchain paths and digests (local provenance only,
  never official). v1 and its Rust lane are unchanged; the six reserved
  external languages stay blocked with their recorded reasons.

- Execute the genuine compiler-built npm package journey (#290): pack,
  offline install into a clean project, strict TypeScript build, import and
  real Wasm calls, plus tampered-file, swapped-Wasm, path-traversal and
  stale-integrity refusals applied to that same tarball. The stale-integrity
  check uses an npm cache the genuine tarball never touched, because a warm
  cache masks `file:` integrity failures. Local evidence only; the npm
  support decision stays open (ADR 0003 answer 8).

- Fix Core Wasm agent stages never reporting the settlement of an owned
  `Bytes` leaf returned inside a multi-leaf variant (#293): the byte-stream
  driver did settle the leaf but returned a hex string, so no
  `CopyOutAndSettleBytes` receipt was recorded. Cleanup events are now counted
  for the selected case only, and the Core Wasm special case that accepted
  empty cleanup events in `rich_target_backends_preserve_raw_grant_and_continue_byte_payloads`
  is removed, restoring the strict cross-backend assertion.

- Make the Kernel-0 interpreter differential corpus finish (#294): each
  self-hosted canonical-token renderer (int, bool, char, operator, string)
  re-derived its fixed embedded Kernel-0 component on every rendered token.
  Renderers now derive once and reuse the program only for byte-identical
  source, keeping drift detection intact.
  `reference_interpreter_agrees_with_the_compiler_over_the_kernel_zero_corpus`
  drops from over four hours to about nine minutes locally (854 comparisons,
  0 disagreements, unchanged corpus and seed).

- Extend public-generic Component conformance (#292): native C11 -O0/-O2 as
  a fourth parity column (over an equivalent flat fixture, since native
  admission does not yet accept the nested record the other columns use), and
  mid-call fuel interruption for the Component and the Core Wasm provider,
  which traps, discards the store without publishing and recovers on a fresh
  instance. Private profile; no public-support claim.
- Record the benchmark's issue #211 category coverage, observed local
  toolchain identities and the reserved languages' provisioning needs (#298);
  the "Agent workflow" category's coverage awaits a maintainer scope decision,
  and the real two-model and second-host pilot remains open.
- Admit nested owned records on the native boundary through a new, separately
  versioned `authenticated-native-moves-nested.v1` profile (#292), with
  positional leaf-path equality against the verified descriptor and the hostile
  corpus rerun against a nested descriptor; the Component parity suite's native
  column now uses the same checked endpoint and byte-identical descriptor as
  the interpreter, Core Wasm and Component columns. `moves-v1` is unchanged.
- Extend the optional Metal backend to sequential folds and to `u8`, `usize`
  and `bool` (#306), with an order-preserving single-thread fold and a
  division-free binary long division for 64-bit unsigned `/` and `%`, covered on
  the local M3 Pro across divisor classes up to `u64::MAX`.
- Add the benchmark's thirteenth task, `iterative-repair-workflow-v1`, for the
  "Agent workflow" category (#298): two sequentially masked defects and a
  preserved sibling behaviour, ported to every runnable lane. The maintainer
  directed a dedicated task over orthogonal orchestrator coverage.
- Admit an owned `Bytes` local carried across a loop-embedded resumable
  yield when it is defined outside every enclosing `while` and never touched
  inside it (#296), on the existing v4 envelope. The per-slot check walks
  every nested expression and statement exhaustively and refuses otherwise;
  reassignment inside the loop stays refused (SPX-T252).
- Prove the composed registry path over a real loopback socket (#304): ten
  acceptance cases drive mirror fetch, held commit, signed cache and
  Resolver-v2/Lock-v3 replay through a 127.0.0.1 listener, covering clean
  reproduction, swapped artifact, tampered metadata, stale timestamp,
  rollback, publisher reassignment, yanked package, connection refusal and
  timeout, each leaving the held store unchanged. Plain HTTP test transport
  only; the mirror-flow spec now records its trust decisions and scope.
- Bind resumable `requires`/`ensures` obligations for control-dependent
  (v3/v4) functions, which previously failed obligation generation (#296).
  The Agent lifecycle migration stays open; the continuation spec records
  why no existing Agent example fits the admitted yield profile.
- Restore ordinary and migration-seeded durable Agent checkpoints across
  interpreter, native -O0 and Core Wasm in test-only routes (#293).
  Checkpoint identity no longer binds the executing backend; a mismatched
  Wasm stage source is refused explicitly. Production routes stay
  interpreter-selected.
- Project declared session protocols into the Package Semantic Graph
  (`semaprax.package-semantic-graph.v2` for declaring packages only;
  protocol-free graphs stay v1 byte-identical), the help shape catalog and
  the agent quick reference, and report protocols whose `via` targets a
  changed declaration in semantic impact/review (#297).
- Admit a resumable function whose later top-level yield follows an if/else
  when no owned value is live: the branch-join refusal (SPX-H006) now applies
  only to a genuine owned-`Bytes` join (#296).
- Serve the Reference Service Host over TLS on loopback when the operator
  holds certificate and key material (`--tls-certificate-secret`,
  `--tls-private-key-secret`) (#303). TLS 1.2+ only, no plaintext fallback;
  a request for TLS without held material is refused before bind. The full
  login/CRUD/job/restart flow and wrong-issuer, wrong-hostname, expired and
  plaintext-client cases run against a test CA. Local evidence only.
- Generate C++17 and Rust calling consumers for the
  `authenticated-native-moves-nested.v1` profile and drive them through the
  same O0/O2 positive controls and seven hostile recipes as the other
  authenticated profiles (#288). The native hostile corpus and positive
  controls for all four profiles now also run under local Clang
  AddressSanitizer and UndefinedBehaviorSanitizer on macOS arm64 with zero
  reports; LeakSanitizer is unsupported there and the live-allocation
  counters remain the leak oracle. Not hosted or Linux evidence.
- Check `.spx` endpoint typestate (#297): a function that declares
  `follows session protocol "<id>"` must call the protocol's `via` functions
  in a legal order along every straight-line and if/else path, ending in a
  terminal state (`SPX-K107`-`SPX-K109`). Loops, recursion, closures,
  indirect calls and branching `choice` continuations that reach a `via` call
  are refused rather than approximated. The clause is erased before codegen.
  The project semantic cache tag is now
  `semaprax.project-checked-module-hir.v3`. Legal order grants no authority.
- Refuse a record or variant `yields` request/response type with the
  dedicated `SPX-T307` ("aggregate yield channel not yet admitted") instead of
  the generic scalar refusal, and record the bounded aggregate shape and the
  runtime work it still needs (#296).
- Project `follows session protocol` bindings (function `@id` to protocol
  `@id`, typestate checked) into the per-source graph (`semaprax.graph.v49`,
  only for programs that use the clause), `context`, the Workspace and
  Package Semantic Graphs (`.v3`) and the Assurance Manifest as a
  `compiler_proved` call-order obligation (#297). `semaprax doc` shows the
  binding on the function and the protocol, and `semaprax query` finds it
  through the existing entry facts. A `follows` clause on a class method is
  refused (`SPX-K109`) instead of being accepted unchecked.
- Run a bounded, flat record or variant of Copy scalars (at most 8 fields,
  or 8 cases of at most 8 fields) as a `yields` request/response channel for
  top-level yields on the interpreter, the source-checkpoint driver (new
  signature-bound v5 envelope; v1-v4 unchanged) and the durable journal
  driver (#296). A `yield` inside `if`/`while` and any aggregate with a
  `Bytes` leaf still refuse with `SPX-T307`. Journal lock acquisition now
  retries briefly so a descriptor held across a concurrent fork no longer
  reports a spurious `JournalBusy`.

## 0.6.0 — 2026-09-24

- Keep the frozen private Component v7 WIT identity at `0.5.0` while the crate
  advances to `0.6.0`, and repin the version-bound public-generic Component
  known answers against independently emitted success and contract-failure
  fixtures. The four exact Component CI contract tests pass locally; hosted
  release evidence remains pending.

- Pin the Wavect GmbH release verifier to GitHub's immutable owner/repository
  OIDC subject and require matching subject and ID extensions in the verified
  Fulcio certificate. This is local offline verification, not hosted signature
  evidence until the authorized v0.6.0 tag gate publishes immutable assets.

- Observe Core Wasm record-`Bytes` copy-out only after the generated Node
  facade returns owned bytes from its settled JS arena, with strict transport
  refusal controls. Physical Wasm free, instruction-fuel parity and hosted
  target acceptance remain open.

- Project a frozen malformed-result carrier recipe through generated TypeScript
  against the compiler-produced checked Wasm provider, alongside exact
  descriptor/binding and once-only result-release controls. This is local
  compiled-provider evidence, not the full hostile or hosted R06 matrix.

- Bridge explicit held signed root/leaf generations into the existing resolver
  subject cache after fresh lock-bound artifact reads. CLI lock-bound fetch and
  the bridge share the extracted held cache writer; copied subjects carry no
  persistent signature/freshness authority and failures retain uncertain prefixes.

- Add explicit offline artifact reads from a held signed Registry-v3 generation,
  bound to exact Lock-v3 and independently admitted manifests. Reads replay
  trusted-time freshness and recheck ACTIVE before returning immutable bytes;
  no reusable bearer token, ambient path read or execution authority is added.

- Add an explicit local Registry-v3 generation store coordinating signed trust,
  full root/leaf Lock-v3 selection and exact core artifacts, with one-way v1
  migration and exact interrupted-commit recovery. Receipts remain evidence;
  no fetch/read/execution capability or hosted registry support is added.

- Add pure offline signed metadata-v2 verification for producer-backed
  Registry-v3 linked roots and leaves, exact lock/artifact checks, and a one-way
  Checkpoint-v2 protocol floor preserving prior version/digest high-water marks.
  Candidates remain non-authoritative; managed-host/fetch integration is separate.

- Add independently verified dependency-free Build-v1 leaf manifests and an
  additive producer-backed Registry-v3. A real linked root/leaf catalog now
  reproduces Lock-v3 bytes and checks exact source/report/dependency closure;
  focused tamper, yank, missing-leaf and API-claim controls pass locally.
  Existing profiles remain unchanged; trusted v3 distribution is separate.

- Add a separate private authenticated-native-allocating.v1 handoff for a
  closed checked Bytes body/callee subset. An explicit-context reservation,
  canonical lease settlement and all-leaf result preflight preserve sticky
  failure through generated C11/C++17 callers. Focused controls cover real
  allocating callees, reservation/body/postcondition refusals, oversized
  results and missing-drop/dispatch controls; the actual legacy runtime
  emitter retains its frozen bytes. General-body, cross-backend, hosted and
  public acceptance remain open.

- Add a separate private authenticated-native-moves.v1 handoff that executes
  checked flat-`Bytes` record movement bodies through generated C11/C++17
  callers. Focused physical controls cover both branches, malformed/legacy
  refusals, identity-body omission, and postcondition-failure settlement;
  allocating/status-producing bodies and public acceptance remain open.

- Add an explicit local registry trust host with held owner-private storage,
  independently pinned bootstrap, immutable signed-evidence/checkpoint and
  selected-artifact generations, one durable `ACTIVE` pivot, and exact
  fail-stop recovery. Focused local crash-point and hostile-state tests pass;
  this adds no fetch/network authority or physical power-loss claim.

- Correct catalog-normalizer JSON control escapes at `\\u0010`–`\\u001f`
  and exercise ten oracle-frozen controls across interpreter, native C and
  Core Wasm. The maximal 65,536-byte response still exhausts the unchanged
  100M-step fuel bound, so the catalog acceptance milestone remains open.
- Add a TUF-style local registry verifier with independently installed roots,
  namespace-delegated Ed25519 thresholds, dual-threshold root rotation, exact
  registry/manifest bindings, freshness, rollback and yank checks. Results are
  non-authoritative checkpoint candidates; the managed durable host above is
  separate, and trusted distribution remains open.
- Compact catalog-normalizer scalar projection helpers and avoid a repeated
  label walk when summing accepted record quantities. The 18-case focused
  interpreter/native C O0/O2/Core Wasm oracle selector passes, but the exact
  65,536-byte/256-record plain response still exhausts 100M fuel; enriched
  maximal output and the full owning gate remain unverified (#286 open).

- Add a dispatch-only Windows confinement runtime gate that requires nonzero
  execution of restricted-token child launch, job limit/membership, scratch
  DACL, descendant refusal and test-owned descendant timeout, normal/nonzero
  settlement, timeout cancellation, and filesystem-stage refusal with
  handle-count cleanup. The gate uses
  test-key-signed capsule fixture bytes (not a release trust anchor), requires
  successful `taskkill /T` and direct Cargo PID absence on
  timeout, and checks exact marker/scratch cleanup. Descendant quiescence is
  not independently enumerated. The original two-test slice passed on exact
  checkout `c6bf9902`; the historical five-test selector passed in hosted
  Windows run `35988348061` at `3d4220b6`. Current source uses the shared
  signed-capsule verifier and capsule-v1 architecture codes 3/4 for Windows,
  with a historical nine-test selector (six runtime cases plus three admission refusals).
  That selector passed on exact checkout `c608b8d8` in hosted Windows Server
  2025 run `35992373373` (9 passed, 0 failed, 0 ignored). Artifact-byte binding and production
  support remain unverified. A tenth selected Windows case now exercises a
  real inheritable broad ACE on a private parent and requires the created
  scratch DACL to stay protected with only its intended explicit ACE; the
  expanded selector passed at `f4d3291f` in hosted Windows Server 2025 run
  `35993882814` (10 passed, 0 failed, 0 ignored).

- Harden additive lock-bound offline fetch with held-directory authority,
  bounded retained inputs, private staging and no-replace cache publication.
  Failures retain stages or a published prefix for explicit reconciliation,
  without pathname rollback or a misleading success receipt; unsupported
  hosts refuse before cache effects.

- Re-pin exact Semantic Workspace Change and Operations artifact/evidence/receipt
  KATs to the expanded Project graph and serialized limits while retaining
  domain, reference, API/CLI parity, tamper, replay, budget, and stale/no-write
  assertions.

- Keep the standalone compiler archive independent of unpublished crates by
  moving the private OCI emitter and all hostile tests into one internal
  compiler module. Preserve the typed input boundary, exact artifact bytes,
  credential refusal, and unchanged no-signing/no-registry-publication scope.

- Keep the private public-generic Component runtime inside its ambient-authority
  source contract: acquire a checked-in canonical project explicitly, replay
  against pinned identities, and authenticate exact Component bytes before
  typed execution. This does not widen public Component support.

- Generate canonical descriptor-bound TypeScript/Wasm carrier frames and run
  the generated package against the compiler-owned provider lifecycle. Add the
  private `semaprax.authenticated-native-identity.v1` C profile, which rejects
  malformed or drifted frame metadata before physical work and invokes one
  compiler-checked flat owned-`Bytes` identity endpoint across C, C++, and Rust.
  These are local, unpublished profiles; broader shapes, shared-corpus and
  hosted acceptance remain open.

- Settle borrowed arguments and returned `Bytes` at the native Agent stage
  boundary, retaining sticky failure and strict post-drop receipts. Local
  controls cover success, contract failure, cancellation, omitted drops,
  malformed receipts, and duplicate calls; native instruction fuel, complete
  finalizer accounting, compound cleanup failures, and Wasm parity remain open.

- Emit the internal `public-generic-wasm-provider.v1` endpoint as a
  deterministic zero-import Core Wasm module with exact descriptor/binding
  replay, normalized artifact binding, canonical carrier SHA-256 validation,
  module-owned scratch and opaque lifecycle handles, checked HIR invocation,
  two-pass result export, and explicit release/close operations. The generated
  TypeScript runtime now delegates provider lifecycle to those exports. The
  subsequent canonical carrier migration makes that package interoperable;
  #229 and the broader #162 matrix remain open for their larger acceptance
  scope.

- Add the internal `public-generic-wasm-provider.v1` Project profile as the
  first compiler-owned target foundation for #229. Package Manifest v1 now
  selects exactly one concrete checked generic owned-record endpoint, derives
  its Public Generic Descriptor v1, independently replays it against the exact
  linked program and project revision, and binds the verified digest into
  Project Lock v1. Web, npm, native, and Agent Transport artifact routes remain
  fail-closed until the Core Wasm provider emitter exists. The #162 native
  generated-caller settlement gate now shares this compiler-derived descriptor,
  binding, instance, cleanup, and leaf identity across C, C++, Rust, and the
  executed reference provider; the endpoint body remains the explicit reversal
  fixture, so neither issue is closed by this phase.

- Make the push-driven CI and Docs workflows latest-ref only: a newer run now
  cancels its in-progress predecessor instead of spending hosted runner minutes
  completing already-superseded matrices or documentation builds.

- Extend the bounded resumable-effect source profile from one site to one to
  eight direct sequential Copy-scalar `yield` sites. The deterministic plan now
  carries ordered per-site states and yield-free resume projections; the public
  interpreter uses an opaque in-memory request/answer history, while private
  native `-O0`/`-O2` and Core Wasm runners replay the same projections. Every
  historical request is checked, and bindings commit exact arguments plus
  prior answer bits. This remains pure replay, not live-frame/liveness
  lowering: control-dependent yields, owned state, durability, scheduling and
  public target ABIs remain open. Distinct request/response assignment sites
  fail closed with `SPX-T299`; `let` and tail sites retain distinct types
  (#204). The original one-site `ResumablePlan`, exhaustive `ResumableStep`
  and start/resume functions remain source-compatible; sequential lowering and
  execution use additive plan, step and start/resume surfaces.

- Add the initial deterministic compiler-owned three-state HIR plan for the
  single-top-level, Copy-scalar `yield` slice (subsequently widened above).
  Resume state now binds the exact
  checked program, yield site, and bit-exact original arguments. Closed
  projections now isolate disconnected yielding functions while retaining the
  selected and authored-entrypoint direct-call closures; retained non-scalar,
  effectful, owned-cleanup, generic and function-reference surfaces, all
  authored nominal/authority surfaces, reachable yielding callees, retained
  incoming callers, forged projections,
  and stale bindings fail closed. The interpreter consumes the plan identities,
  while `cfg(test)`-only
  native `-O0`/`-O2` and Core Wasm runners execute independently validated
  yield-free projections, preserving exact normalized prefix/suffix arithmetic
  and pre/postcondition failures. Ordinary native/Wasm emitters still refuse
  `yields`; arbitrary NaN-payload preservation across the JavaScript Wasm test
  adapter, public continuation ABI, external-await runtime seam, durable source
  checkpoint, Agent migration, and general live-frame/control-dependent yield
  lowering are not claimed. The reference v1 journal additionally completes
  an already-observed partial turn without redispatch and never repeats cleanup for an in-memory
  replayed terminal; its unchanged wire has no durable append or cleanup
  settlement, so decoded terminal cleanup and crash recovery remain ambiguous
  and unclaimed (#204).

- Add a deterministic, non-executing cross-language benchmark reproduction
  capsule that binds exact task and adapter inventories, equivalence files,
  public and hidden trees (including empty directories), and per-language
  adapter policy. Stable descriptor-backed reads reject path swaps, and a
  matching capsule says only that scoring inputs match, never that a model or
  toolchain ran (#211).

- Compose the task-service reference application and generated service
  scaffold with `std.tracing`'s pure trace-context and secret-classification
  policy now that reachability pruning admits the dependency closure. Valid,
  malformed, and caller-classified-secret cases join the existing backend
  parity gate; no logging, span emission/export, or host authority is added
  (#194).

- Record the first hosted Windows compilation evidence for the production
  provisioner confinement module. The successful Windows Server 2025 job
  compiled the `cfg(windows)` code at the exact recorded revision but selected
  no confinement test function, so runtime confinement evidence remains open
  (#236).

- Add an offline, unavailable-only admission gate for future external coding-
  agent baselines. It binds the owner-pinned task inventory bytes and Zero
  source revision to closed toolchain, interface, model, and reviewed-port
  provenance without running a model or treating provenance as execution
  evidence (#107).

- Carry exact empty `Bytes` arguments through source-native Core Wasm Agent
  stages using the existing named slice/range/copy ownership path, with
  interpreter, native `-O0`/`-O2`, and Core Wasm parity plus a retained
  malformed-carrier refusal (#143).

- Harden generated package preview verification around a flat physical-file
  inventory and private verified snapshots before optional npm or Cargo dry-
  runs. Package publication, signing, registry credentials, and support-policy
  promotion remain outside this tool (#145).

- Harden the paired-agent pilot's stale-recovery metric so only an exact,
  well-formed conditional write to the drifted source can count as recovery,
  and only the gateway's exact stale-precondition refusal can count as a
  rejected stale write. Reads, unrelated paths, malformed commands, and other
  failures now fail closed instead of producing optimistic evidence. Fresh
  cohorts now have a digest-bound reviewer packet and exact 18-tuple audit:
  direct treatment labels are withheld, task content remains visible, and
  hostile or drifted evidence fails closed without backfilling the historical
  cohort (#105).

- Preserve `i64::MIN` when source-native Agent stage arguments are synthesized
  for Core Wasm and native C11 execution. A four-leg regression now exercises
  the value through the interpreter, native `-O0`, native `-O2`, and Core Wasm,
  while empty byte literals retain their stable refusal (#182).

- Add a binding-first Lean-kernel certificate recheck that re-derives the
  source, exact obligation selector, Lean document, and Wasm artifact before
  consulting caller-supplied kernel authority, then requires exact recorded
  axiom results. Kernel-confirmed evidence can now be associated with one exact
  retained Project `ProgramRoot` and appended to its assurance manifest through
  an opaque verified token; sibling projects, altered source, subset
  certificates, and replayed revisions fail before attachment. No process,
  filesystem, network, or tool-discovery authority is added to the compiler
  (#186).

- Preserve every failing real-distribution role in the provisioned Linux
  doctor diagnostics instead of stopping at Node's first failure. Hosted run
  35472257722 remains red (12/13 in both suites): Clang passed, Node received
  `SIGSEGV`, and Rust's exact termination awaits the next instrumented run;
  confinement policy and WP-05 status are unchanged (#61).

- Track AArch64 Linux doctor confinement separately with a dispatch-only native
  Arm runner and an exact 24-case plan. The committed evidence is limited to a
  historical local Docker Desktop Arm VM run (24/26); the two real-distribution
  fixtures remain excluded for missing selector/bundle preconditions, and no
  hosted, current-head, or physical-device support claim is made (#279).

- Compose `std.tracing` trace-context field admission with the existing
  `std.log.redact` six-flag caller classification, preserving
  malformed-context refusal and left-to-right lazy evaluation. It does not
  inspect bytes or tracestate and remains a pure policy layer with no span
  generator, exporter, sink, or transport authority (#193).

- Version and digest the public-generic hostile corpus, pinning 17 shared case
  outcomes plus exact bytes for 9 structured-descriptor and 6
  malformed-trusted cases in one deterministic manifest while correcting
  stale evidence counts. Persistent compiled source mutants now prove that
  five previously untested descriptor-envelope refusals are individually live
  in the generated Rust, shared C11/C++17, and TypeScript consumers, and that
  weakening each branch reaches the provider before clean settlement.
  Exact-current-head hosted evidence, carrier-side consumer hostility, and real
  generated endpoints remain outstanding (#173).

- Drive the private frozen iterative Agent loop through the existing sealed
  interpreter, native C11 `-O0`/`-O2`, and Core Wasm stage backends. The local
  parity gate covers proposal admission, fresh consumed grants, injected binary
  reads, continued and terminal reductions, cancellation, malformed proposals,
  lifecycle ceilings, and semantic evidence settlement while leaving production
  wrappers interpreter-only. It also fixes canonical lexical selection of ten-
  plus synthesized Wasm projection exports without reordering driver, decode, or
  cleanup plans. Native/Wasm interpreter-fuel and hosted evidence remain open
  (#182).

- Extend the source-live repair preview with an explicitly selected OpenCode
  Provider-Adapter route, durable V2 receipts, a restart-stable absolute
  deadline, and checkpoint identity bound to the chosen executable and
  scratch path. Terminal recovery now replays recorded provider bytes without
  pre-deriving fixture diagnostics or redispatching, binds corrective turns to
  the actual canonical prior effect, and rejects tampered settled responses.
  A public embedding seam can now inject one opaque, host-selected,
  fixed-buffer candidate-test observer: its canonical result is bound to the
  exact candidate/base/source/capability, settled as typed feedback for a later
  provider turn, and replayed without redispatch. Executable bytes and metadata
  are bound, run/export scratch state is cleaned before reuse, and foreign or
  tainted observations fail closed. The ordinary CLI still grants no test or
  publication authority; the scripted V1 seam stays frozen for offline
  regression coverage (#116).

- Add whole-line UTF-8 validation and checked nonnegative `i64` total helpers
  to the catalog-normalizer example, with malformed-scalar, boundary-total,
  backend-parity, and mutation-control regressions. This is a
  bounded foundation tranche; the complete record parser, canonical writer,
  duplicate handling, and independent oracle remain open (#124).

- Have tag release jobs produce pinned GitHub build-provenance attestations
  for each platform archive and keylessly sign the final aggregate provenance
  with pinned cosign tooling. Release publication now carries those bundles
  beside the manifest and provenance, while policy and tests distinguish the
  GitHub OIDC `sub` claim from the Fulcio workflow-URL certificate identity.
  A bounded offline verifier now closes the Sigstore v0.3 framing, GitHub
  workflow-v1 predicate structure, exact archive inventory, and aggregate
  manifest/provenance/claim bindings before invoking an explicit verifier
  capability. `SigstoreOfflineVerifier` supplies the standalone CLI's default
  pure implementation, checking certificate-chain and pinned identity,
  DSSE/message signatures, signed time, and transparency-log evidence against
  exact caller-supplied historical trusted-root bytes. An embedding host can
  still inject another capability. Verification performs no network or root
  refresh and does not establish current revocation state, publication,
  reproducibility, or support. No signed hosted release is claimed yet (#168).

- Stop Universal Semantic Transaction v1 from refusing every project with a
  commented bundled dependency (#274). `ProjectCandidate::apply`'s
  `materialize` step re-derived *every* source in the revision through the
  comment-dropping canonical formatter, so the comment-free precondition had
  to span the complete workspace -- including compiler-bundled dependency
  source (`std.auth` carries 253 comment lines, `std.jobs` 34) that no project
  can edit, making `SPX-G525` unsatisfiable by construction rather than by
  authoring. `materialize` now preserves an untouched program's exact base
  bytes, and the new `src/project/semantic_transaction/canonical_sources.rs`
  enforces comment-free canonical source differentially, of exactly the
  sources a transaction rewrites or drops. A comment in a rewritten source is
  still refused with `SPX-G525`, and the `SPX-G525` regression that proves it
  is unchanged.

- Run a real Lean kernel against the `proof_export` obligation export for the
  first time (#186). The module shipped with no `LeanKernel` implementation and
  no evidence Lean accepts its generated proofs -- every test replayed
  synthesized output. `scripts/lean-export-gate.py` is that implementation,
  deliberately outside the crate so the compiler gains no ambient process
  authority: it confirms the host runs the pinned `leanprover/lean4:v4.34.0`
  (the same pin `proofs/kernel0-lean` uses), checks the committed golden
  document plus two seeded variants, and compares each result byte-for-byte
  against transcripts committed under `src/proof_export/testdata/`, so recorded
  evidence cannot silently go stale. Results: `omega` discharges both the
  checked-range obligation and the postcondition, axiom-clean and
  byte-reproducible across runs; a seeded `sorry` is refused; and a vacuously
  weakened conclusion is *accepted* by the kernel with an axiom set cleaner
  than the honest proof's -- recorded as data, because it is precisely why a
  certificate binds `lean_source_sha256` and `verify_certificate_against_source`
  re-renders the document from source instead of trusting the embedded bytes.
  Fixes one real fail-open the real kernel exposed: Lean 4.34.0 prints
  ``declaration uses `sorry` `` with backticks, so both single-quoted spellings
  `kernel_report::parse` was written against (from synthesized fixtures) were
  dead against the very toolchain the module pins, leaving only the `sorryAx`
  clause load-bearing; quoting is now normalized. All kernel evidence is
  **local-host only** -- hosted CI provisions no Lean toolchain, the gate is not
  in `scripts/quality.sh` and not in `release-gate`'s blocker set, and every
  certificate now carries that as an explicit nonclaim.

- Narrow `ProjectFrontendCache`'s AST-level invalidation (`src/project/incremental.rs`):
  a provider module's own changed/added/removed source still invalidates its
  frontend cache entry, but an unrelated consumer that only imports from that
  provider no longer loses its entry through the old transitive reverse-import
  closure. Parsing and canonicalizing one file is a pure function of that
  file's own bytes, so a reused entry is bit-identical to a fresh reparse
  regardless of what any provider did, and every cross-module check (import
  stub validation, the checked-HIR cache's own exact `synthetic`-equality
  gate) still reruns unconditionally against the current build's sources, so
  a provider's exported-surface change is still caught -- narrowing this set
  only decides which unaffected files skip a redundant reparse. On
  `examples/calculator-project`, a provider body edit went from 0 modules
  cloned / all 3 reparsed (80 AST nodes) to 2 modules cloned / 1 reparsed
  (32 AST nodes), matching the existing local-body-edit case instead of being
  its expensive opposite (#130, #131).

- Add `scripts/generated-package-release.py` (`prepare`/`check`), a
  release-preparation and dry-run-only layer around the existing Project v8
  `owned-data-api.v1` generated npm/Rust packages: closed-inventory,
  secret/local-path, and no-private-dependency admission; deterministic
  README/LICENSE/checksum-manifest wrapping; and a `check` step that only
  ever runs `npm pack --dry-run`/`cargo publish --dry-run` (never
  `--publish`, never near a live registry credential). Prepares (but does not
  make) the maintainer publication decision drafted in
  `docs/GENERATED-PACKAGE-PUBLICATION-DECISION-DRAFT-V1.md`; nothing is
  published by this change (#145).

- Refuse a bundled dependency member that names an authored type at the Useful
  Data workspace linker boundary, by name, rather than admitting it into a
  declaration set that deliberately holds no authored type and letting it
  surface much later as `inline-array slot references an unknown type` inside
  inline-array capacity analysis. Drop such a member from the retained
  dependency inventory when nothing reaches it, so a bundled package may still
  declare a generic record. This restores `semaprax new --template service`,
  which the `record Secret<T>` added to the bundled `std.auth` had broken for
  every scaffolded project (#268).

- Execute the unchanged native reference provider inside freestanding Core Wasm
  at O0/O2 under both V8 tiers, with in-module allocation, ownership registries,
  multi-call copy-in/export/release and no host imports. Add a bounded private
  transport, exact native/corpus comparison, allocator self-tests, hostile-range
  and lifecycle tests, deterministic artifacts, canonical replay, and compiled
  semantic mutation controls for #162. This is a C11-reference fixture, not a
  Semaprax-generated generic endpoint, public Wasm ABI, PG-7 completion or hosted
  promotion. Actual Rust-renderer equality remains a separately selected gate.

- Enforce single-owner, non-reentrant native reference-provider admission with
  one atomic owner/entry word; retain ownership until the last provider closes,
  and isolate failure injection, traces and sticky diagnostics per caller thread.
  Reject misuse without touching caller output/owning aliases or reporting false
  zero-resource counters. Extend #162 with deterministic pthread misuse/handoff,
  exact/+1 thread-identity admission, sanitizer, replay and mutation gates. This
  enforces the existing synchronous restriction, not concurrent execution,
  compiled generic-provider support, PG-7 completion or hosted promotion.

- Harden the host-owned TypeScript/Wasm reference caller: authenticate immutable
  module-byte snapshots, reject unverifiable precompiled modules, isolate private
  descriptor/binding authority, enforce one in-flight owner and exact framed
  payload bounds, preflight complete result frames, and propagate primary plus
  secondary cleanup failures. Extend #162 with 108 settlement cases, 32 host
  regression groups, 13 authenticated module subjects, two V8 Wasm execution
  tiers, fresh C/C++ semantic comparison, strict replay and twelve type-checked
  behavioral mutants. Add actual-generator byte-equality gates without claiming
  those Rust gates have run, compiled-provider support, PG-7 completion or hosted
  promotion. No existing native ABI or public rejection profile is widened.

- Propagate explicit native release failures through C11/C++17 calling consumers
  without exposing a decoded success or overwriting earlier failures. Add
  checked close with retained ownership, reverse caller rollback, bounded
  encoding/export/decode, and per-invocation injection isolation. Implement
  corresponding Rust settlement and fallible codecs, with separate Cargo
  regressions. Extend #162 by 112 shared consumer cases, independent caller
  counters, replay evidence and eleven compiled semantic negative controls;
  actual generator/Rust execution remains a distinct gate, and full PG-7,
  compiled Wasm and hosted promotion are not claimed.

- Return real native input/result release failures without overwriting an earlier
  call's settlement. Extend #162 with actual per-leaf result allocation/copy and
  export preflight failures, pre-rollback byte checks, exact 16 MiB success,
  compound reverse cleanup, and 72 pinned physical-phase cases with a third
  independently replayed evidence artifact. Legacy logical trace bytes and
  public ABI declarations remain unchanged; full PG-7 and generated-consumer
  failure propagation are not claimed.

- Prevent stale native public-generic handles from reviving when heap addresses
  are reused; validate provider identities before access/close and pin bounded,
  non-recycled identities plus exact/+1 live-resource admission. Isolate
  settlement between sibling prepared inputs so an earlier success cannot mask
  a later failure as success-without-result. Extend #162 with lifecycle/recreation,
  identity-exhaustion, 8,192-call stress and paired replay evidence; public ABI
  signatures and unsupported/unpublished status remain unchanged.

- Share one bounded, digest-pinned public-generic settlement manifest across the
  existing model/native harnesses; preserve primary failures before cleanup and
  reverse every native result rollback. Add per-case native observations, real
  allocation/compound-failure regressions, retained trace expectations, and
  portable sanitizer/replay evidence. This advances the fixture subset of #162;
  it does not close PG-7 or widen public ownership support.

## 0.5.0 — 2026-09-14

- Bind effect-free retained source job handlers to persisted deployment
  descriptors before claim, using the existing durable job runtime and
  checked interpreter; refuse stale roots and handler substitutions (#192).

- Complete the ten-row feature-composition inventory, exact ownership-profile
  refusal regression, and provisioned strict differential campaign route
  with explicit CI selections and nonzero-case enforcement (#103).

- Add exact SDK-envelope byte reservations to durable retries with frozen V2
  journal preservation, canonical V3 recovery, and post-poll cancellation
  checks (#179). Tighten provider conformance around request admission,
  completion, final bytes, and usage regressions with corpus V2 (#181).

- Add a checked two-call offline repair loop and private CLI demo with
  bounded candidate edits, diagnostic feedback, read-only review evidence,
  and terminal journal replay (#116). Extend imported owned cursor failure
  composition with exact Wasm cleanup-order and sticky-status controls (#103).

- Account compact workspace validation clones before allocation and schedule
  the final uncached graph phase by temporary HIR overhead without raising
  its cap (#124). Add decoded ID bounds and allocation-free token equality
  to the catalog helper application with cross-backend oracle checks.

- Add generic durable retry/failover with acknowledged attempt journals,
  exact retained execution/schema/model bindings, non-widening source and
  deployment limits, request-seed checks, and conservative recovery (#179).
  This is local host composition; checkpoints do not prove provider identity
  or billing.

- Add V6 durable source-model quote accounting with nonrefundable observed and
  unknown usage, absolute deadlines, cumulative migration carry, and optional
  request/response byte ceilings (#113). Retain observed quote overages in
  ordinary source-model admission as well.

- Retain exact generic model request/response reservations in the additive
  priced I/O envelope, cross-bind successor carry, and reject noncanonical
  recovery requests (#113). Add store-backed typed source-model execution with
  acknowledged intents, exact raw settlements, and no uncertain redispatch
  (#177). Release full sequential workspace HIR after compact validation facts
  and selected output carriers are extracted (#124).

- Pair generic live work reservations with durable monetary accounting (#113),
  and enforce opt-in source-model ceilings before adapter construction (#177,
  #179). Add a final uncached graph retry that charges retained output vectors
  while preserving earlier successful budget receipts (#124).

- Bind typed live model operations to deployment selection and commit their
  redacted attempt evidence in an additive execution root (#177). Propagate
  remaining host deadlines and distinguish reserved, observed and unknown
  provider charges in a separate Runtime v1 receipt (#113).

- Add counterbalanced pilot scheduling, isolated MCP tools for both comparison
  lanes, retained candidate source bytes and exact transport archives (#105).
  Trial capture remains separate from eligible observations and review.

- Preserve pre-dispatch OpenCode cancellation as a zero-call cancellation
  failure (#113). A changed journal or claimed dispatch without a receipt
  remains a model failure; unresolved attempts cannot become clean refusals.

- Add direct owned String variant payloads (#216), with canonical String
  lifecycle replay, own/borrow matching and backend cleanup. Scalar-match guard
  and arm temporaries settle through exact cleanup regions. Generic String
  substitutions and nested owned-record variant payloads remain restricted.

- Add explicit Rust-host Argon2id password hashing, authenticated sessions and
  signup/login/logout composition (#191). Persist job cancellation and recurring
  schedule advancement with checked arithmetic and replay evidence (#192).

- Add checked-source HTTPS POST across explicit provider, native C11 and
  Core-Wasm/npm fixture paths (#193), with bounded body/response bytes, explicit
  destination authorization and no automatic retry or redirect for POST.

- Add an explicit native HTTPS transport for provider adapters (#181), with
  injected credentials, bounded buffered responses and conservative dispatch
  uncertainty. Extend compact task context with ordered seeds, revision binding
  and selectable token accounting (#197). Add a host-driven single-job
  checkpoint runtime and evidence-based recovery (#192).

- Drive bounded retries and ordered failover through injected provider adapters
  (#179), preserving charged attempts and stopping on uncertain outcomes.
  Add host-transport protocol adapters for Responses and Messages (#181).
  Recheck cancellation and deadlines when streaming settlement returns.
  Add an eighth cross-language task family exercising owned byte mapping and
  hidden-oracle rejection in Rust, TypeScript and SEMAPRAX (#106).

- Import bounded provider invoice evidence through explicit verifiers and retain
  reconciliation results (#180). Enforce source usage consistency and complete
  audit-view disclosure, payload association and truthful privacy claims; add
  canonical audit replay and direct receipt emission from live run evidence.

- Decode canonical model receipts with strict bounds and enrich actual generic
  and source attempt journals using retained root, request and host metadata (#180).
  Join explicit adapter observations and provider usage without inventing
  missing measurements; preserve failure and unresolved lifecycle evidence.

- Capture ordered provider adapter attempts and replay retained chunks against
  actual generic/source runtime schemas (#178/#180). Bind generic settlements
  to validated journal requests and responses; compare provider token and cost
  observations independently during invoice reconciliation.

- Validate streamed nested Proposal fields, variant cases, exact scalars and
  text/byte bounds from compiled type tables before final decode (#178).
  Expose read-only grammar states and bounded work counters; extend the
  generated TypeScript/Python/Rust client harness with adversarial chunking.

- Add versioned selective-dictionary model-text projections to CLI, retained
  service and compatibility negotiation (#201). Connect streaming proposals to
  Direct Runtime v2 typed effects and reject mismatched compiled schema envelopes
  while streaming (#178); nested semantic admission remains in the full decoder.

- Expose compact projections through CLI replay and retained service/MCP routes,
  with explicit format/profile negotiation and offline model-token measurement
  tooling (#201). Introduce Rust embedding API v2 for mandatory analysis/execution input caps, add
  cooperative request cancellation, and verify opaque session release (#203).

- Add authoritative task-context, Project API, candidate-diff, and Agent graph
  compact profiles with regeneration-bound replay (#201). Extend Rust embedding
  negotiation, cancellation, and the external consumer (#203). Connect the
  source Proposal grammar to incremental decoding and an explicit per-attempt
  provider adapter factory with bounded iterative context (#178).

- Connect the streaming Proposal decoder to the provider adapter and generic
  live-kernel seams (#178), and compose token/cost/call policy with the live
  work-budget hook (#179). Extend the embedding facade with opaque in-memory
  Project sessions, atomic refresh, semantic query, and candidate replay (#203).

- Add journal-derived model-call receipts (#180) for generic live runs and
  authenticated source checkpoints, including exact replay and Audit Capsule
  object references. Unrecorded timing and billing stay unknown. Harden enriched
  receipt replay against contradictory response states and decode refusals.
  Extend the Rust source embedding facade (#203) with bounded context v1/v2
  queries and explicitly authorized, cancellable, fuel-bounded interpretation.

- Implement additive Project Assurance Manifest v1 (#214): a canonical,
  integrity-bound envelope bound to one retained Project, workspace
  revision, ProgramRoot, and complete ordered source inventory. The profile
  deduplicates shared entry/public/test HIR obligations, records explicit
  unselected coverage, and admits only held `forbid_reaches` architecture laws;
  the existing single-file Assurance Manifest v1 bytes remain unchanged.

- Add additive source-journal I/O v5 accounting and private CLI config/receipt
  v3 (#113). Authenticated attempt rows reserve exact prompt bytes and bounded
  response capacity cumulatively; recovery and compatible migration retain
  reservations without profile conversion. Legacy source journal and CLI
  profiles remain unchanged. Add #103's result-allocation rejection case with
  ordered input release in interpreter/Wasm and status/resource parity in
  native C11 O0/O2, including a wrong-order oracle control.

- Extend #113's priced adapter regressions with exact retained retry I/O,
  invalid quote preflight, and deadlines reached at journal acknowledgements.
  Add #103's imported `std.bytes` view-composition oracle across the Project
  interpreter, native C11 O0/O2, and Core Wasm, including temporary cleanup.

- Add an explicit priced source-journal v4 route and private CLI config/receipt
  v2 (#113). Integer currency-bound reservations remain separate from work
  quotas and provider observations; replay retains unknown exposure and refuses
  quote drift. Add the private CLI's one-hop priced-to-priced migration carry,
  preserving cumulative reservations, observations, overage, and global money
  ordinals under a non-widening compatible quote. Legacy source profiles remain
  unchanged; unsupported profile conversion is refused.

- Construct ordinary imported function stubs from signatures without cloning
  discarded bodies (#124). Preserve fitting graph receipts and add an uncached
  fallback charging retained HIR plus the peak of sequential synthetic ASTs,
  within the existing builder limit; cached frontends retain summed charges.

- Add opt-in, bounded current-thread workflow stage observations and an offline
  campaign runner; compare exact cold/warm frontend products and prepared
  traced/untraced products before timing. Measurements remain local evidence,
  separate from canonical artifacts and authority (Refs #85).

- Pin cumulative durable source reservation boundaries at zero, exact, and
  one-unit-over ceilings; terminal recovery retains accounting with zero
  new proposal, model, or effect dispatches (Refs #113).

- Exercise eight borrowed byte-view call compositions across interpreter,
  C11 O0/O2 and Core Wasm, including offset-sensitive forwarded views,
  comparator rejection and the stable escaping-view diagnostic (Refs #103).

- Validate bounded Descriptor-v1 frames and versions in generated calling
  consumers before exact pairing and provider admission; exercise canonical
  shared mutations and byte-identical malformed configured descriptors in
  Rust, C11, C++17, and TypeScript/Wasm (Refs #173).
- Add independent sensor-conjunction and stable three-job ordering benchmark
  families with candidate-preserving hidden overlays and three-port negative
  controls (Refs #106).

- Add private `semaprax-full source-live run|resume|migrate` commands
  (#113/#116), with held-directory checkpoints, exclusive writers, bounded
  explicit task/read inputs and retained-Project bindings. A migration carries
  the predecessor clock floor and nonrefundable work into one claimed
  destination. Recorded-provider tests cover run, recovery and checked migration;
  monetary pricing and the actual source repair workflow remain separate.

- Extend the catalog-normalizer source application with bounded JSONL record
  counting and line/body limits (#124). Seven application cases execute on
  the interpreter, C11 at both optimization levels and Core Wasm; a terminal
  newline counting mutation is rejected. Full record normalization remains.

- Reduce the last-resort workspace graph construction estimate (#124) by
  charging the largest sequential temporary import clone once. Imported
  stubs release their discarded contract-vector buffers. Earlier accepted
  receipts and the 18 MiB cap are preserved; core retries stay bounded.

- Add a fifth held-out cross-language benchmark family for half-open booking
  conflicts (#106). Rust, TypeScript and SEMAPRAX share candidates across
  public and hidden runs; an inclusive-end mutation passes public cases and
  fails hidden adjacency cases on each port. Actual coding-agent trials remain.

- Migrate suspended source-mode agents through checked retained-Project A→B→C
  handoffs (#115), preserving schema provenance and cumulative charged work.
  Acknowledged migration results resume at Observe; initialization and completed
  effects do not repeat. Lost acknowledgements, cancellation, deadline drift,
  and malformed recovered State fail closed under explicit host-store freshness.

- Add private filesystem v3 checked atomic writes (#228), with inspectable
  Published, NotPublished, and Uncertain outcomes and an exhaustive std.fs
  variant wrapper. Interpreter, native C11 and Core Wasm preserve the separate
  callback failure channel and legacy v2 behavior. Graph v46 binds the new
  operation; compact conformance fixtures keep the existing construction limit.

- Add a fourth cross-language benchmark family for a multi-module invoice
  calculation (#106). Candidate-preserving hidden entry modules distinguish
  whole-subtotal rounding from per-item rounding in Rust, TypeScript, and
  SEMAPRAX Project execution. This adds corpus coverage, not coding-agent trials.

- Separate native public-generic allocation accounting from the 16 MiB
  logical carrier limit (#250), allowing metadata and overlapping full input
  and result payloads. Exercise exact-byte boundaries across local native,
  interpreter, and Wasm fixtures, with bounded allocation failure and cleanup.

- Pin Cargo, rustc, and rustdoc in the generated Rust consumer's MSRV gate
  (#226). Selecting Cargo alone had allowed the ambient newer compiler to
  satisfy the check. Native allocator capacity remains tracked in #250.

- Cover drop-free nested variant payloads through interaction-schema derivation,
  canonical decoding, and hostile nested-field refusal (#216). Correct the
  proposed checked-write taxonomy to distinguish proven non-publication from
  phase-ambiguous legacy I/O errors (#228); missing-parent provider regressions
  preserve the current fail-stop operation.

- Add a separate structured-envelope validation task to the cross-language
  corpus (#106), with candidate-preserving hidden tests and a negative control
  for wrong error precedence and removed visible assertions. The additive
  SEMAPRAX Project adapter leaves the original pilot and task routes intact.

- Connect source checkpoint execution to the checked iterative driver (#113).
  Journal v2 reserves fresh fuel on replay, shares one model-budget ledger,
  persists optional usage and terminal evidence, refuses uncertain redispatch,
  and retains partial failure evidence. The OpenCode durable source borrows
  that ledger; source migration and a durable CLI remain pending.

- Exercise lazy boolean operands containing checked division failure through
  the differential corpus (#103), including interpreter, native O0/O2, and
  Core-Wasm observations with explicit lane results.

- Derive Assurance Manifest result-ownership and resource-cleanup obligations
  from independently revalidated HIR (#214), and keep candidate summaries
  aligned. Architecture-law derivation and workspace binding remain pending.

- Complete the documented-limit decision for compiler capacity (#241): name
  the distinct checked-cache ceiling in SPX-G256, pin its inclusive boundary,
  and state graph/replay limits and the source-versus-runtime byte-copy guard.

- Run TypeScript/Wasm consumer Node entry points with relative fixture paths
  to avoid Windows extended-path main-module resolution failures. Complete
  private OpenCode/source-journal documentation metadata and catalog entries.

- Include Cargo example targets in the CI unit shard, preserving exhaustive
  workspace inventory and refusal of unknown target kinds.

- Add an explicit OpenCode proposal-attempt checkpoint boundary over the same
  source journal and accounting ledger (#113). It validates bound context and
  phase before charging, acknowledges intent before transport, and persists
  the outcome before exposing response text. Full source replay remains pending.

- Add bounded source checkpoint primitives with strict causal validation,
  poisoned writes after acknowledgement loss, and restoration through the
  existing charge/deadline ledger (#113). Source runtime replay, provider
  receipt persistence and migration integration remain pending.

- Derive cached Project Agent interaction facts from retained authenticated
  source programs, fixing false SPX-G564 failures without reparsing (#85).
  Repair the embedding-example index and Clippy CI blockers, and provision
  pinned Clippy for the public-generic consumer job.

- Provision pinned TypeScript 5.8.3 for the public-generic hosted job and
  fail closed on missing consumer tools; record platform/toolchain identities
  with separate Unix and Windows preflights (#163). Fresh hosted evidence
  remains pending.

- Check the OpenCode source route's shared deadline around deterministic stages,
  proposal admission, effect dispatch and result publication (#113), preserving
  earlier selected failures. Durable source failure evidence remains pending.

- Require explicit cumulative reservations for OpenCode source attempts and
  retain their bounded usage observations across malformed retries and failures
  (#113). Check the shared absolute deadline at settlement and later kernel
  boundaries; source recovery and migration accounting remain separate work.

- Connect one explicitly configured free OpenCode provider to the existing
  source-feedback driver, preserving canonical proposal admission (#112).
  Bound Unix process output/cancellation, bind real CLI receipts, preserve
  reported usage and redact provider error categories. The fixed local live
  smoke reached Complete; broader hosted/provider support remains separate.

- Reuse exact retained source ASTs during cached Project finalization and
  prelude-bound revision replay (#85). Remove nine hidden public parser calls
  from unchanged calculator builds in both cache modes, preserving revision
  hashes and admission checks; no timing improvement is claimed.

- Add explicit untraced prepared Project execution with unchanged traced
  behavior, fuel, cancellation and revision replacement. Add matching cold
  and prepared benchmark products and truthful platform-specific memory
  observations (#85); no new performance measurements are claimed.
- Persist migrated live-kernel handoffs, state and destination journals in one
  bounded canonical checkpoint before dispatch, with recovery and store-failure
  regressions (#115). Checked source migration and cumulative-chain integration
  remain open.
- Add a non-editing OpenCode availability smoke and bind archived event streams
  to the matching exported session and frozen prompt (#105/#112). This is
  provider availability evidence, not a coding-agent trial or live-driver adapter.

- Correct the Workspace Semantic Graph and Context/Impact/Review workspace
  limit projections to report the enforced 18 MiB builder ceiling from one
  renderer (#248). The 16 MiB analysis/cache ceilings remain separate. Re-pin
  exact artifact hashes after verifying that restoring only the old limit
  and dependent digests reproduces every previous known answer.
- Repair standard-library conformance registration for guarded logging and
  `std.metrics`, and synchronize the generated auth/TOML catalogs (#102).
- Exercise frozen execution evidence around a live fixture invocation and
  clarify that terminal journal replay preserves its case and carrier digest,
  not the original carrier payload (#108).
- Add a standalone Rust consumer for the public check/format/graph embedding
  facade, with its own offline lockfile and explicit checkout-only scope (#203).

- Rewrite the `SPX-H006` cleanup-replay path-budget diagnostic's message to
  name the actual cost driver instead of only the budget it exceeded. The
  previous wording ("cleanup replay path bound exceeds the global path
  budget") told an author nothing about *why*: the real driver is
  combinatorial multiplication of independently-combined branch outcomes
  within one function (2^N terminal paths for N such branches), not raw
  branch count, so the natural fix an author reaches for on reading the old
  message - splitting into helper functions - does not help unless it breaks
  the combination. The new message states the measured path count and budget,
  names the combinatorial driver, and names an actionable remedy (make the
  branches mutually exclusive, or combine their results across separate
  calls). The diagnostic code is unchanged; per issue #241, neither
  `SPX-G171`'s workspace-graph byte budget nor `SPX-H006`'s path budget was
  raised, because no session has evidence that a higher value keeps the
  workspace graph or the semantic cache finite - both remain documented,
  regression-pinned limits in the completion matrix rather than raised
  ceilings. A boundary fixture pinning the exact measured terminal-path count
  at the crossover (98,300 paths for 15 independent branch terms, not the
  naive `2^15 = 32,768` estimate the previous fixture comment assumed without
  checking) replaces the earlier code-only assertion, plus a dedicated
  regression that fails if the message regresses to the old cause-free
  wording.

- Freeze the Public Generic Boundary Profile, Descriptor and Carrier v1, and
  add a reference codec for the descriptor and carrier wire formats. The same
  callable generic boundary had been described three times by three
  overlapping issue packs, with a real scope conflict between a minimal
  one-owned-`Bytes` slice and a contract admitting nested finite records. One
  admission profile now settles it with an explicit in, deferred and excluded
  table, so downstream implementation work has a single contract to build
  against rather than three. Two classifications - owned generic variants and
  public generic templates - are recorded as contested and awaiting review
  rather than silently decided.

- Specify and implement the Live Invocation Contract v1: invocation identity
  that survives retry, resume and recovery, a causal journal with
  table-driven validation, and a provider-independent `model.invoke` effect
  with an explicit capability requirement, a closed failure domain and
  cancellation checkpoints. Replay makes zero dispatches, and an unrecorded
  result can never be reconstructed by hashing because the journal carries
  response bytes rather than only a digest. Fixture transport only: no
  provider binding, no deployment wiring and no live model call.

- Introduce Assurance Manifest v1, a deterministic per-obligation manifest
  bound to exact source bytes that fails closed on drift. Obligation identity
  keys to a declaration's persistent stable id rather than a byte offset, so
  it survives a pure formatting change, and the assurance lattice is a
  genuine partial order rather than a single ranking - compiler-proved,
  SMT-proved and model-checked are deliberately incomparable. External
  records let later formal-method backends contribute without this module
  changing, so a simple candidate summary never waits on formal proof.

- Freeze the catalog-normalizer acceptance application and an independent
  oracle: 25 requirement ids, 51 known-answer cases split into published and
  hidden, and six runnable negative controls that each provably diverge from
  the correct output. The hidden-case boundary is a review policy rather than
  cryptographic isolation, and the specification says so plainly instead of
  implying a guarantee the repository cannot enforce.

- Preserve comments and unrelated bytes in the v2 `ReplaceExpression` route.
  The transaction previously rejected any workspace containing a comment
  before it even selected an expression, because the shared candidate rebuild
  always reprinted through the comment-oblivious canonical formatter. The
  edited file may now carry comments, preserved by a span-scoped splice that
  is independently reparsed and required to match byte for byte; a comment
  overlapping the edited span is refused rather than silently relocated.
  Every other source keeps the exact comment-free requirement.

- Resolve `core.option` in the `useful-text-consumer.v1` linker, which never
  seeded the compiler prelude its Useful Data sibling relies on, so any
  `match byte_get(...)` in a Project-linked text package failed validation.
  The profile's public signature restrictions are unchanged and pinned by a
  test.

- Bind release publication to the exact-tag gate explicitly, and add a
  reconciliation check for release claims. This caught a live defect: the
  README claimed v0.4.1 was the published tag while citing v0.4.0's date,
  commit and anchor.

- Connect an external coding-agent runner to the existing comparison ledger,
  reusing its plan, trial, ledger, observation and audit schemas unmodified.
  A candidate cannot escape its sandbox, write the finalized ledger, or claim
  its own acceptance: a backend that reports every criterion passed while
  leaving the work undone is still scored as failed. Offline fixture backend
  only; the paid paired pilot needs an approved model budget.

- Correct a stale claim in the doctor provisioner specification, which stated
  the provisioned gate had never executed when nine real runs exist, the most
  recent of which failed.

- Give the MSRV shards the same time budget as the identical `verify-tests`
  command. Both run `scripts/ci-msrv.py --shard`, but the MSRV job had 40
  minutes against that job's 90 while compiling the same workspace on an
  older toolchain. The `integration-1` shard was cut off mid-test on two
  runs while finishing in about 35 minutes on others, so its result reported
  the runner's speed rather than the shard's outcome - and a cancelled
  blocker fails the release gate exactly like a real failure. The coverage
  guarantees are unchanged: the contract still forbids `continue-on-error`,
  `--no-fail-fast`, `--exclude`, `--skip` and caching, and still requires
  the full check and every shard.

## 0.4.1 — 2026-09-11

- Record cross-platform hosted evidence for the public generic ownership
  milestone. The `public-generic-ownership-milestone` job is green on
  `ubuntu-latest`, `macos-latest` and `windows-latest` for implementation
  commit `2ef043ba1b989f49b256e456f71fb6e89068bf33` in [run 34594793245](https://github.com/wavect/semaprax/actions/runs/34594793245), with each leg's log showing all four consumer
  toolchains exercised rather than skipped. Gate PG-8 and the four gates
  whose corpus that job runs - the type grammar, template and ordered
  argument identities, the compatibility rules and the candidate delta -
  move to `Hosted green`. PG-5, PG-6 and PG-7 stay open because the corpus
  contains none of what they ask for, and PG-9, the support and publication
  decision, stays open: public generic ownership remains unsupported and
  unpublished.

- Fix a temporary-path collision between two copies of the same owned-data
  native test helper. `owned_vec_bytes_runtime/native.rs` is
  `#[path]`-included by two modules of one test binary, so it is compiled
  twice and each copy owns a separate case counter starting at zero - while
  both named their scratch files from the process id and that counter alone.
  Two tests in the same process therefore shared a `.c` path and a binary
  path, which is exactly what the hosted shard reported twice: one run could
  not execute a binary a concurrent `clang` still held open (`ETXTBSY`), the
  next could not read a `.c` file the other copy's cleanup had already
  removed. The name now includes the module path, so the two copies cannot
  collide. The generated public generic consumer gate, which also compiles
  and then executes, retries a launch refused with `ETXTBSY` rather than
  adding another way for a foreign fork to redden an unrelated shard.

- Make the generated C and C++ public generic consumers build on Windows.
  The hosted leg found two things a Unix-only run could not: the UCRT marks
  the standard `fopen` deprecated in favour of its own `fopen_s`, which a
  `-Werror` build turns into an error, and a compiled consumer needs the
  host's executable name because Windows resolves a bare `consumer` by
  looking for `consumer.exe`. The generated sources now opt out of that
  deprecation, and the gate names the executable per host.
  The C++ consumer also drops `std::span`, which it used only to carry a
  pointer and a length together: a pointer and a size are the same
  information, so the generated artifact no longer needs a C++20 library
  header and builds under C++17. The compile check now fails on a warning
  or an error in the toolchain's output rather than on any output at all,
  because "compiles warning-free" is the claim; a linker note about
  something else is not evidence about the generated code.

- Make generated public generic consumers independent of the checkout that
  produced them. The fixed part of each consumer is an included template,
  and a Windows checkout delivers `.txt` with CRLF, so every placeholder
  whose match included its newline silently stopped substituting: the
  generated files kept their literal placeholders and lost both their type
  declarations and their embedded metadata. Templates are now normalized at
  generation time, `.gitattributes` pins `.txt` to LF like every other
  embedded text asset, and the generator itself asserts that no generated
  file carries a carriage return or a surviving placeholder — so this class
  fails where it happens rather than as a downstream expectation on one
  platform. A generator that only worked because of a checkout setting was
  not the deterministic generator the milestone claims.

- Guard the Windows checkout of the public generic ownership milestone job.
  Its first hosted run failed on `windows-latest` before any gate executed:
  the checkout itself cannot write this repository's retained evidence paths
  without `core.longpaths`, which every other Windows job already sets. The
  cross-platform leg was therefore reporting a checkout limit, not a
  milestone result.

- Add Public Generic Candidate Delta v1, milestone gate PG-4: a
  candidate-bound delta that describes the selected exports of an immutable
  Project candidate's base and final revisions over the public generic
  grammar, classifies the pair with the PG-3 rules, and binds the candidate
  digest, both Project and workspace revisions, both graph digests and a
  domain-separated facts digest. Inclusion is grammar-strict, so an entry in
  the delta is exactly a candidate public generic signature: no admitted
  export has one today, which makes the generic fixture all-excluded with
  the closed reason `borrowed_byte_view` - and the gate asserts its rendered
  bytes carry no template identity, instance term, record identity, or even
  the grammar's instance sigil. The substantive evidence rides on a Project
  v9 record-returning export, where a real `add_record_field` change is
  `breaking` with the finding on the record that changed and ordered
  arguments, substituted fields and owned leaves retained across mutation,
  recovery-capsule restoration and byte-exact independent replay
  (`SPX-PG301`-`SPX-PG303`).
  The grammar now also exposes `Rejection::ALL` and `Rejection::of`, so a
  consumer recovers a typed reason from the owning artifact instead of
  re-spelling its message, and the compatibility report exposes its digest.

- Add Public Generic Settlement Obligations v1: for one owned admitted
  instance parameter, which owned leaves a boundary is accountable for, in
  which order, how each is discharged, and what is released when a transfer
  fails part way - each fact bound to the compiler's own cleanup facts
  rather than derived beside them. The grammar's owned-leaf paths must equal
  the inventory's structural leaf order; each obligation is paired with its
  liveness flag in flag order and carries that flag's checked drop
  lifecycle, because an obligation whose flag does not match it has no
  stated way to be discharged; and the transfer unit is the cleanup plan's
  single whole live owned place, since reading leaves out of the plan would
  invent a per-leaf transfer the compiler never performs. Release order is
  the exact reverse of the canonical order, and every disagreement is a
  refusal (`SPX-PG501`, `SPX-PG502`) rather than a sort or a repair.
  This is the specification half of milestone gate PG-7, which stays open:
  nothing here allocates, transfers, releases or observes a runtime, and
  there is no public generic boundary to exercise on any engine.

- Wire the public generic ownership milestone corpus into CI as the
  `public-generic-ownership-milestone` job on `ubuntu-latest`,
  `macos-latest` and `windows-latest`, and declare it a release blocker so
  it cannot be satisfied vacuously. It runs the grammar, template-identity,
  compatibility and metadata-consumer projections, the separation gate, the
  frozen Project v9/v11 descriptor refusals of a selected generic result,
  and the four-language consumer gate, and it resolves and prints the
  consumer toolchains each host actually has - a language whose toolchain is
  absent is skipped, which is a narrower run rather than a pass.
  Milestone gate PG-8 stays open: the harness exists, the hosted evidence
  does not, and the gate moves only when the owning document records a run
  and job for an exact implementation commit.

- Add Public Generic Metadata Consumers v1: a Rust, TypeScript/Wasm, C11
  and C++ consumer generated from a candidate public generic surface, plus
  the length-framed canonical metadata format they read. Before a foreign
  toolchain can call a public generic export, several of them have to agree
  on what its types are and refuse everything else - and that is
  falsifiable without a calling convention. All four consumers are compiled
  warning-free and run for real against nine hostile documents, and each
  must report the same closed refusal (`malformed`, `term`, `mismatch`) as
  the others and as the Rust reference reader; the gate fails when no
  toolchain was available rather than passing silently. Identifiers come
  from term bytes rather than display names, nested instances are declared
  before their holders so C and C++ never see an incomplete type, and
  regeneration is byte-identical.
  This closes the grammar half of milestone gates PG-5 and PG-6; both stay
  open for their descriptor half, because no public generic descriptor,
  carrier or calling convention exists. No generated consumer receives a
  SEMAPRAX value, allocates one, frees one, or links against anything, and
  every generated file says so in its own banner.

- Add Public Generic Compatibility v1, gate PG-3 of the public generic
  ownership milestone: candidate surfaces over the type grammar, and a
  closed thirteen-reason classification of one ordered pair of them. The
  rules are deliberately stricter than source compatibility, because a
  foreign consumer reads the whole substituted field tree and owned-leaf
  shape of what it receives: adding a Copy field to a nested reachable
  record is breaking even though no canonical term, parameter position or
  owned-leaf path moves, and it is reported once on the record that changed
  rather than on every position mentioning it. Presentation is never
  compatibility - renaming records, type parameters, fields, exports and
  parameters yields `unchanged` with an identical surface digest - and a
  parameter's value identity is excluded for the same reason the repository
  excludes it elsewhere: a revision-scoped fact must not move a verdict.
  A signature position that is not a data type gets its own closed
  `view:` vocabulary instead of widening the grammar. Both artifacts are
  canonical JSON with directional byte-exact replay
  (`SPX-PG201`-`SPX-PG204`), and both record that no semantic-version,
  support, publication or runtime conclusion follows from a verdict.
  A candidate surface is a description, not an admission: no public generic
  signature is admitted, and local evidence is the only evidence.

- Add Public Generic Type Grammar v1, gates PG-1 and PG-2 of the public
  generic ownership milestone: a versioned, target-neutral term for the
  types a public generic surface could name, plus the explicit template and
  ordered argument identities derived from it. Identities are
  length-prefixed in bytes, so an identity holding the grammar's own
  punctuation still round trips and two distinct types can never render
  alike; digests are computed over persistent identities, declared arity and
  ordered parameter positions, so a record, parameter or field display
  rename changes nothing while argument permutation, duplication or
  substitution changes the instance identity and omission is an
  `arity_mismatch` refusal. The vocabulary is closed to the eight Copy
  scalars, direct `Bytes` and fully concrete authored records; the other
  twelve reasons reject, bounds refuse instead of truncating, and replay is
  byte-exact against an independent recomputation. It is deliberately not
  the compiler's internal, unversioned `identity_key` spelling.
  Local evidence only: no hosted run, no descriptor, carrier, package or
  consumer selects the grammar, and public generic ownership remains
  unsupported and unpublished.

- Make public generic ownership a separate milestone instead of a side
  effect of the internal generic closure. The new
  [Public Generic Ownership milestone](docs/PUBLIC-GENERIC-OWNERSHIP-MILESTONE-V1.md)
  owns nine prerequisite gates - a versioned target-neutral type grammar,
  explicit template and ordered argument identities, semantic compatibility
  rules, candidate ABI-delta evidence, generated Rust/TypeScript-Wasm/C/C++
  consumers, hostile metadata replay, owned allocation and failure
  settlement, cross-platform hosted evidence, and the explicit support and
  publication decision - plus separation invariants and an executable
  separation gate. The gate selects a generic template, a concrete
  generic-instance result and an owned generic parameter through the
  canonical ABI report, C header emission and the public scalar Wasm export
  edge, and pins each closed refusal, so an internal admission that starts
  producing a public generic surface reddens the build rather than becoming
  a silent public claim. Public generic ownership remains unsupported and
  unpublished; no grammar, descriptor, carrier or consumer is added here.

- Add effect-free listing cursors to `std.fs`, so the canonical
  immediate-name listing `list` already returns can be walked without a
  provider or any further authority: entry counting, per-entry span offsets,
  and an entry-name validity predicate rejecting an empty name, an embedded
  separator or NUL byte, and the two traversal names. No function gained an
  effect and the module's capability list is unchanged; recursive traversal,
  streaming and richer metadata remain Missing.

- Add the bundled `std.env.policy` package: a portable environment-variable
  name predicate, a value predicate, and a `NAME=VALUE` assignment cursor, all
  effect-free offset computations over borrowed bytes. It is a sibling package
  rather than more of `std.env` because the completion gate requires every
  `std.env` function to declare `process.environment.read`, and these functions
  read no environment - declaring that effect to satisfy a gate would claim a
  capability they never exercise.

- Add effect-free settlement and argument policy to `std.process`:
  classification of an existing settlement value as a normal exit or a signal
  termination - the only two kinds the termination encoding defines, per the
  `low2-kind-0-exit-u32-or-1-signal` graph fact - exit-code extraction defined
  only where the process exited normally, and argument-vector admissibility
  over borrowed bytes. A deadline expiry is deliberately not a settlement
  class: it is a call-level failure that prevents an output from existing, so
  classifying an unused bit pattern as one would invent a value no provider
  emits. Only `std.process.run` still carries `process.execute`; the new
  functions perform nothing and grant nothing, and broader physical-provider
  and general process support remain open.

- Add a checked lifecycle policy to `std.agent`: an admitted stage-transition
  predicate total over the lifecycle vocabulary, a terminality predicate
  consistent with it, and a deterministic bounded retry policy whose backoff is
  a pure function of the attempt count. These describe checked meaning only:
  no clock is read, no stage is executed, and the package gains no capability,
  effect or permit. Native and Wasm execution of these ordinary library
  functions still does not execute Agent stages.

- Add quoted-key validation and value cursors to `std.data.toml`, closing the
  key half of its recorded gap. `basic_quoted_key_end` admits the TOML
  basic-string escapes and rejects an unterminated string, a raw control byte
  and any other escape; `literal_quoted_key_end` admits `'...'` with no escapes;
  `key_end` dispatches the bare, basic-quoted and literal-quoted forms; and
  `value_start`, `value_content_end` and `value_end` bound a value quote-aware,
  so a `#` inside quotes does not open a comment and trailing spaces and tabs
  are excluded. Every scanner is an allocation-free offset computation and
  reports failure through the `byte_len + 1 + offset` sentinel the
  `std.data.json` family already uses for arbitrary-start scanners. Values stay
  uninterpreted bytes; tables, decoding, typed values and encoding remain
  Missing. Bare-key admission walks bytes directly instead of testing a growing
  `byte_range` sub-slice: that shape is admitted by the checker and executes on
  the interpreter and native C11, but emits a corrupt slice carrier on the Core
  Wasm lane, filed as issue #100 with a single-variable reproduction.

- Add `decoded_token_eq` to `std.data.json.dec`: two JSON string tokens in one
  input compared by their decoded bytes through the existing pull surface, with
  no buffer, so `"a\u0062"` and `"ab"` are equal keys and `"\n"` equals
  `"\u000a"`. Tokens of different decoded length are unequal without decoding
  either fully. Duplicate-key detection over a whole document still needs the
  object walk in `std.data.json.doc` and remains Missing.

- Add the bundled `std.encoding.base64` package,
  [Base64 v1](docs/BASE64-V1.md): pull-based padded standard Base64 encoding
  over a borrowed byte view. `len` gives the padded output length and `byte`
  gives its byte at one index, both computed from the input alone with no
  buffer, so a caller writes the digits into capacity it already owns. It is a
  sibling package because `std.encoding` sits on the default Project v1 route,
  which admits only Copy scalar boundaries and rejects a borrowed view.
  Decoding of padded input, streaming, and URL-safe or unpadded alphabets
  remain Missing.

- Add `wrapping_mul` to `std.num.overflow`, closing the wrapping-multiplication
  gap its own required scope recorded as Missing. The result is exact
  two's-complement wrapping for every operand pair, including `i64::MIN * -1`,
  `i64::MIN * i64::MIN` and `i64::MAX * 2`, and it never evaluates an
  overflowing intermediate under the language's checked arithmetic.

- Add a failure-mask discipline to `std.test`, so a nonzero test result names
  the failing check instead of merely being nonzero: `bit_for` is the bit an
  indexed case owns, `bit_is_set` reports membership, `record_failure`
  accumulates one case's verdict, and `first_failure` and `failure_count`
  report the lowest failing index and the number of failures. Indexes run 0 to
  62, `record_failure` refuses a bit another case already claimed, and the
  accumulated mask is monotonic, so two cases cannot silently share a bit and
  hide one another. The package's own conformance and examples modules now use
  the discipline they document.

- Add quote-aware field cursors to `std.data.csv`: `field_end` stops at the
  first comma outside quotes, `field_start` opens the next field,
  `field_is_quoted` reports the quoted form, and `content_start` and
  `content_end` bound a field's content excluding its surrounding quotes. A
  `""` inside a quoted field is one escaped quote that never ends the field and
  stays in the content bytes, so decoding remains the caller's step. Empty
  records, empty quoted fields and consecutive commas yield exact offsets, and
  a walk terminates because the last field's `field_start` is the record
  length. The offsets compose with the `std.io.lines` record content and the
  `std.bytes` trimming offsets, and the package conformance adds a `cursors`
  bit to its failure mask on the interpreter, native C11 `-O0`/`-O2` and Core
  Wasm. Typed fields, decoded content, dialects, streaming and writing remain
  Missing.

- Add explicit level filtering to `std.log` under the existing
  [Log Writer v1](docs/LOG-WRITER-V1.md) contract: `level_enabled` compares a
  level against a threshold on the existing 0-5 scale, `event_admitted` is the
  borrowed observer that is true only when the event both passes the threshold
  and fits the writer's live capacity, `discard_event` is the named drop path
  that consumes the event and returns the Writer untouched, and
  `append_event_if` writes a passing event exactly as `append_event` does.
  Capacity is required only for an event that is actually written, so a small
  buffer with a high threshold is a valid composition rather than a contract
  failure, and a filtered event releases its name and message bytes through
  ordinary lexical cleanup instead of being buffered. Three named cases join
  the logger corpus as individual bounded projects on the interpreter, native
  C11 `-O0`/`-O2` and repeated Core Wasm. No sink, queue, timestamp source,
  redaction or concurrency is added.

- Add span cursors to `std.bytes`: `is_space`, `trim_start`, `trim_end` and
  `is_blank` for ASCII whitespace, and `field_end`, `field_start` and
  `field_count` for delimiter-separated fields. Field walking preserves empty
  fields, so `a,,b` is three fields and a trailing delimiter opens one final
  empty field, and every operation is a borrowed-view offset computation with
  no allocation and no copy. The offsets compose directly with the
  `std.io.lines` line content, so a bounded caller can walk a delimited record
  and trim each field without a buffer. Whitespace is exactly space, tab,
  carriage return and line feed; no Unicode whitespace class, quoting or
  escaping policy is implied.

- Add field padding to `std.format` under the existing
  [Format Writer v1](docs/FORMAT-WRITER-V1.md) contract: `pad_len` is the field
  width actually written (never narrower than the content), `append_fill`
  writes one repeated byte, `append_str_left` writes left-aligned text and
  `append_usize_right` right-aligned decimals. Each padded operation
  preflights the whole field rather than only its content, so a buffer that
  could hold the content but not its padding fails before any byte is written,
  and content longer than the field is written in full rather than truncated.
  Five named cases join the existing corpus as individual bounded projects on
  the interpreter, native C11 `-O0`/`-O2` and repeated Core Wasm, and four
  further short or forged-output cases reject padded writes with the exact
  `requires`-false status. Alignment is byte alignment and the fill byte
  carries no character or locale policy; general format strings, arbitrary
  alignment modes, grouping separators and floating-point rendering remain
  Missing.

- Add the bundled `std.path.normalize` package,
  [Path Normalization v1](docs/PATH-NORMALIZATION-V1.md): lexical normalization
  of the typed `Path` values `std.path.value` owns. `normalized_len` and
  `normalized_byte` give the exact normalized length and each byte of a
  borrowed view with no buffer, and `into(borrow Path, own Bytes) -> Path`
  writes the normalized form into caller-supplied capacity after an exact
  preflight while preserving the borrowed input. A separator run collapses, `.`
  vanishes, `..` cancels the nearest retained segment, an uncancelled `..` is
  kept for a relative path and dropped at an absolute root, a trailing
  separator is removed, and an empty result is `.` or `/`, so a normalized
  Path is never zero bytes. Retention is decided without a stack, as the
  clamped maximum prefix sum of a forward walk that scores `..` as `+1` and an
  ordinary segment as `-1`. Ten named cases run as individual bounded projects
  on the interpreter, native C11 `-O0`/`-O2` and repeated Core Wasm, with
  hostile cases rejecting a short buffer, a forged Path and out-of-range
  offsets, and a graph check replaying the projection and its per-shape
  cleanup-schema selection. No public export, descriptor, platform conversion
  or filesystem authority is added, and `std.path.value` stays byte-identical.

- Add the bundled `std.io.lines` package, [IO Lines v1](docs/IO-LINES-V1.md):
  bounded line processing over the unchanged `std.io` Reader and Writer
  cursors. `line_end`, `line_terminated` and
  `line_content_len` observe a borrowed byte view; `reader_line_len` and
  `reader_line_complete` observe a borrowed Reader; `reader_line_into` copies
  one line's content into caller-supplied Writer capacity after an exact
  preflight; `reader_next_line` is the consuming transition past the line and
  its terminator. One line feed terminates a line, whose content excludes that
  byte and one immediately preceding carriage return, so LF and CRLF inputs
  yield identical content and a bare carriage return stays content. Eight named
  cases run as individual bounded projects on the interpreter, native C11
  `-O0`/`-O2` and repeated Core Wasm, and nine hostile cases reject short
  capacity, forged cursors and out-of-range view offsets with the exact
  `requires`-false status. A graph check pins the selected cleanup schema per
  shape: v5 for the copy and the record observers, v2 for the pure view
  helpers, with the caller's Writer as the copy's one owned parameter. No public export, descriptor, stream, standard
  stream or host authority is added, and existing cursor signatures, contracts
  and identities are unchanged.

- Add the private owned iterator payload profile for `Iter<Bytes>` and
  `IterStep<Bytes>`. Prelude v8, Graph v45, and CleanupPlan v13 bind the exact
  detached-prefix item/rest transfer and preserve prior scalar iterator,
  vector, and cache bytes. Focused library, interpreter/native C11 `-O0`/`-O2`,
  workspace, and Core Wasm checks pass, including graph/Prelude and cache
  replay, exact failure settlement, and malformed-provider output rejection.
  Hosted promotion, public generic iterator ABI, and broader iterator scope
  remain pending. Also close the omitted Graph v44 process-profile rejection
  in frozen evidence admission without changing serialized graph bytes.

- Extend `std.test.bytes` with reusable named snapshot fixtures and Copy
  comparison results containing equality, lengths, and the relative first
  difference. Borrowed fixtures and Reader cursors remain unchanged, with no
  new allocation or filesystem authority. Focused source-package and bundled
  consumer cases pass locally across the interpreter, C11 O0/O2, and repeated
  Core Wasm, including invalid-cursor cleanup.

- Add authenticated Project-linked State migration and workspace typed binding.
  A single declared or explicitly imported migration function extends the
  checked role closure; additive migration root v3 binds its exact source
  association while legacy root v1/v2 bytes remain unchanged. Durable recovery
  reconstructs the closure without evaluating migration again, preserves
  cumulative usage, and skips destination initialization. Focused local linked
  migration, selection refusal, recovery, and workspace currentness cases pass.

- Add the private `std.agent` source package and the linked Project lifecycle
  boundary. Task, Context, Observation, and Outcome records plus checked
  lifecycle and outcome helpers compose as ordinary source data; the linked
  path derives the Proposal schema from the retained Project closure and binds
  it to the additive typed iterative runtime while preserving the existing
  scalar/public package bytes and direct Runtime v2 binder. All six linked-role
  cases pass locally, and the four standard-library testing cases pass across
  interpreter, native C11 `-O0`/`-O2`, and Core Wasm, including epoch boundary
  cases and the byte-assertion regression. Linked migration, native/Wasm
  Agent-stage execution, live providers, hosted support, and full `std.agent`
  completion remain open.

- Add the sibling private `std.test.bytes` assertion package while preserving
  the existing scalar `std.test` facade and public descriptor. Exact slice and
  Reader-suffix comparisons, cursor validation, unchanged Reader positions, and
  failure-bit wrappers use the private `useful-data.v2` profile with no exports
  and exact `std.io` plus `std.test` dependencies. Execution and invalid-cursor
  gates pass locally; richer fixtures, property tests, fuzzing, and snapshots
  remain open.

- Record the private `std.process` bounded process slice. Example, conformance,
  and bundled-consumer commands pass locally on the interpreter, native C11
  `-O0`/`-O2`, and Core Wasm. Five focused physical Darwin provider cases also
  pass, covering the registered local provider path. Linux physical-provider,
  hosted, public, and broader process support remain open; this does not promote
  the full process profile.

- Record the nested record-match entry/result phase ownership fix. The named
  `nested_record_match_entry_and_result_phases_settle_across_engines` gate now
  passes interpreter, native, and Core Wasm success and postcondition-failure
  cases while preserving canonical cleanup vectors.

- Add the private `std.env` environment snapshot package and Project
  `environment-io.v1` composition. The bounded operation vocabulary, immutable
  UTF-8 snapshot constructor, capability checks, graph facts, package metadata,
  catalogs, and source links are in place. Four focused carrier cases cover
  empty, success, failure, and malformed Wasm paths; fourteen selected library
  checks cover the snapshot and environment admission surfaces, including the
  provider constructor on Node. The named gates
  `environment_manifest_is_canonical_and_authority_is_closed` and
  `environment_package_executes_all_functions_with_injected_snapshot` pass:
  the two Project commands pass on the
  interpreter, native C11, and repeated Core Wasm, including the bundled
  consumer; five focused useful-data environment checks also pass. The package
  is local/private evidence only, with no hosted CI or public ABI claim.

- Add the private `std.log` structured JSON-lines Writer. Its owned `Event`
  carries level, sequence, name, and message fields; append preflights level,
  UTF-8, and complete caller-owned Writer capacity before emitting one exact
  line. It composes bundled JSON UTF-8, JSON writing, and IO helpers without
  hidden allocation or ambient effects. The canonical package and fifteen
  expanded fixtures pass on interpreter, C11 `-O0`/`-O2`, and repeated Core
  Wasm with exact zero-to-three live Bytes bounds. Nine invalid-event/output
  cases pass twice with exact contract status. A direct ASCII validation path
  keeps the 300-byte message within unchanged interpreter fuel; the existing
  UTF-8 package conformance passes on all three backends. Catalog, metadata,
  formatting, links, and module-size checks pass. Broader Everyday logging
  remains Partial; no public ABI or hosted support is promoted.

- Add the private `std.format` Writer append slice: `append_str`,
  `append_i64`, `append_usize`, and `append_bool` preflight exact caller-owned
  `std.io.Writer` capacity and return the advanced writer. Checked digit,
  decimal-byte, and length helpers supply deterministic output without hidden
  allocation or effects under the private `useful-data.v2` profile; the
  package has no public exports. Local verification now passes seven
  owned-function-import unit tests,
  including borrowed-`str` and ordinary owned-byte-record positives plus
  non-byte-record refusal; eight individually runnable named SPX tests pass on
  the interpreter, native C11 `-O0`/`-O2`, and repeated Core Wasm with a strict
  two-entry byte arena (the pure helper case uses zero allocation). Five
  short/forged-output preflight cases pass twice with exact `requires`-false
  status through the bundled `std.format` consumer and transitive `std.io`;
  metadata and catalog regeneration pass. Named tests run individually
  because the per-function static allocation limit is unchanged. General
  format strings and floating-point rendering remain outside this slice, with
  no hosted or production claim.

- Add allocation-free JSON cursor adapters: `decode_into` and `quoted_into`
  consume an owned `Writer` after exact capacity preflight while borrowing a
  `Reader`, and `count_into` renders a `usize` value into that writer. The
  additive Project v16 `useful-data.v2` profile keeps private owned cursor
  composition separate from the frozen Useful Data v1 byte-export boundary.
  Legacy byte-only consumers retain their public boundary while unused newer
  dependency members stay outside the linked program.
  The standalone decoder/writer corpus passes on the interpreter, native C11
  `-O0`/`-O2`, and repeated Core Wasm, including a 300-byte decoded input; six
  malformed-input, insufficient-capacity, and forged-cursor contract-rejection
  cases pass. The named Project v16 gate
  `profile_admission::project_v16_json_cursor_public_facade_replays_and_executes`
  passes deterministic npm reconstruction, replay, and Node execution.
  The named cross-package gate
  `private_json_cursor_roundtrip_executes_across_project_backends` passes the
  local interpreter entry and repeated test, native C11 `-O0`/`-O2`, and
  repeated Core Wasm with a strict two-entry arena under the unchanged 16 MiB
  budget. These are local observations and do not claim hosted or public
  support.

- Refine workspace build-memory prebounds using bounded dependency identities
  and proven AST storage facts. Earlier successful budget receipts and fixed
  limits remain unchanged; a refused production build may retry once with the
  tighter bound after discarding its partial core and staged cache entries.
  Explicit smaller limits and nested budgets keep their original single-attempt
  behavior. JSON conformance scratch directories now remain distinct when
  decoder and writer checks run concurrently.

- Extend private `std.fs` with typed metadata, canonical immediate directory
  listing, directory creation/removal, and atomic file replacement through
  explicit providers. Project v15 and Graph v42 preserve the v1 profiles.
  Typed commands run on the interpreter, C11 O0/O2 and Core Wasm; malformed
  directory results fail before owned publication. Unix providers retain a
  directory descriptor and use same-parent rename for atomic replacement,
  without a durability claim. Private owned-input calls can return checked
  Copy-only records such as FileInfo; public ABI boundaries stay unchanged.

- Add bounded filesystem reads and create-new writes through explicit providers,
  with source-authored `std.fs` composition of Path, Reader and Writer, bundled
  dependencies, Graph v41 replay, and the private Project v14 execution profile.
  Interpreter, C11 O0/O2 and Core Wasm cover typed operations, byte/operation
  limits, failure priority, repeated calls and owned-result cleanup. The Unix
  provider retains a directory descriptor and rejects symlink traversal; writes
  never overwrite and do not promise rollback of physical effects. Broader
  filesystem facilities and cross-platform promotion remain open.

- Add the source-authored `std.path.value` owned Path library with checked
  logical prefixes, lexical queries, consuming parent traversal and joins into
  caller-supplied buffers. Bundled dependency composition preserves the original
  `std.path` byte helpers and adds no filesystem authority or public nominal ABI.
  Shared-loan replay now authenticates completion of synchronous borrowed calls
  used directly as contract roots, preserving previously accepted plan bytes.

- Add source-authored `std.io` Reader/Writer cursors over caller-owned Bytes,
  checked bounds, consuming transitions and bundled dependency use. Internal
  Project calls now compose explicit owned-record signatures, and empty-export
  owned-data libraries run in both manifest layouts without a public descriptor.
  Independent cleanup replay and interpreter/native/Wasm lanes retain result
  transfers before arm cleanup. Focused tests cover binary roundtrips, contract
  failures, borrowed-owner escape, forged identities and missing transfers;
  generated catalogs now include the record declarations.

- Preserve both immutable workspace generations through typed Agent migration,
  durable recovery and chained migration using additive provenance receipts.
  Recovery rechecks compiler-owned bindings and exact receipts; current-run
  paths refuse stale destinations before host or store work. Focused local
  tests cover recovered A→B→C chains, forged receipts, stale destinations and
  preserved terminal failures after checkpoint acknowledgement loss.

- Bind acyclic, iterative, and typed Agent runtimes to exact immutable semantic
  service generations through additive workspace execution receipts. Replaying
  a receipt reselects compiler-owned state; current execution rejects drift
  before host calls while historical bindings retain their original generation.
  Join only actual producer evidence and preserve typed durable checkpoint
  replay. Twelve focused execution-root tests pass locally, including the new
  V1/V2/V3, forgery, refresh, and zero-host replay cases.
- Complete private native-builder cleanup test visitors for the additive
  iterator renewal transitions; the private test target compiles locally.

- Add private one/two-parameter generic iterator operations with ordered Copy
  substitutions, explicit argument permutation, and authored map/filter/fold.
  Conditional same-owner Vec updates inside consuming loops use additive
  CleanupPlan v12 reservation/renewal facts and Graph v40; ordinary loops keep
  v11/v39 semantics. Replay rejects missing renewal facts and schema downgrades.
  Native layout discovery now includes retained concrete function bodies.
  Focused local runtime and projection evidence is recorded in
  [Generic Iterator Operations v1](docs/GENERIC-ITERATOR-OPERATIONS-V1.md);
  public generic ABI and hosted promotion remain separate.

- Separate cross-platform Rust build validation from focused runtime evidence
  in CI, retaining both as release blockers. Run the complete MSRV check once
  across its four test shards and remove two identical generic-lane test
  repetitions. Cache the pinned mdBook tool and upload the book only for Pages
  deployment. Hosted timing and platform validation remain pending.

- Add private consuming `for own` traversal over scalar iterators, including
  generic callbacks and same-owner vector accumulation. The hidden Step
  protocol preserves exact loop ownership with additive CleanupPlan v11 and
  Graph v39. Fix native conditional owner materialization and Wasm borrowed
  remainder/aliased-move handling. Focused interpreter, C11 O0/O2, Core-Wasm,
  graph and ProgramRoot replay checks pass locally; hosted promotion is pending.

- Compose private generic iterator helpers with scalar callbacks and step
  reconstruction. Source and HIR retain scoped `Iter<T>`/`IterStep<T>` ownership;
  existing Prelude v7, CleanupPlan v10, and Graph v38 remain authoritative.
  The eight-scalar runtime corpus passes interpreter, C11 O0/O2, and Core Wasm,
  including callback contract failure and repeated settlement. Graph and
  ProgramRoot reject forged instance/scoped identities and changed source.
  Public iterator ABI and consuming loops remain separate work.
- Repair the prior head's CI failures by consolidating Closure test visitors,
  keeping production iterator/prelude helpers before test modules, and
  completing closure/iterator documentation metadata and catalog entries.

- Repair local-only iterator step construction across prelude selection, graph
  classification, cleanup case-state replay, backend runtime activation, and
  canonical owning matches. Add repeated cross-engine regressions for bound
  and direct `Done` constructors; preserve legacy graph and prelude selection.
  Retain complete iterator declaration and cleanup facts in both workspace
  linkers, restore Box's frozen prelude slice, and verify ProgramRoot replay.

- Add the private Owning Iterators v1 implementation tranche for scalar
  `Iter<T>`/`IterStep<T>` and consuming `vec_into_iter`/`iter_next`, with
  Prelude v7, CleanupPlan v10, Graph v38, and ProgramRoot binding. Local
  interpreter and C11 O0/O2 observations cover all eight scalar types, order,
  empty/exhaustion, early drop, `Done`/`Yield` reconstruction, contracts,
  private returns, and forged native cursors. The same corpus passes Core Wasm with exact scope settlement; hosted promotion and the
  broader iterator, owning-payload, lazy-adapter, and public-ABI work remain
  pending.

- Repair Closure exhaustiveness in projection and semantic test traversals and
  native-builder mutable AST traversal, plus narrowly mechanical `-D warnings`
  hygiene exposed by the cancelled CI run. Hosted revalidation remains pending.

- Add scalar closure construction inside generic collection functions and bounded
  loops, with concrete instance identity remapping, independent scoped HIR
  validation, and source-only template body facts in Graph v37/ProgramRoot.
  Preserve per-iteration snapshots and collection settlement across interpreter,
  native C11, and Core Wasm; extend native Rust builder accounting while keeping
  its public callable boundary closed.

- Add private scalar snapshot Closures v1: exact AST/HIR cache carriers,
  Graph v37 and SemanticProgram v5/ProgramRoot replay, and local interpreter,
  C11 O0/O2, and Core-Wasm evidence for snapshot timing and captured generic
  Vec map/filter/fold composition. Owning captures, public callable ABI, and
  hosted promotion remain pending.

- Add private noncapturing Function Values v1 with checked declaration-identity
  references and indirect invocation, Graph v36 projection, and retained
  SemanticProgram v3 callable closures. Public ABI and hosted promotion remain
  outside this additive profile.

- Add the private generic-collection callback profile for Function Values v2;
  focused collection execution and ownership checks remain pending.

- Extend argument inference through nested omitted calls and generic callers, retaining scoped symbolic forwarding identities, independent bounded evidence, exact graph/root replay and ordinary evaluation-once ownership settlement.

- Extend private generic argument inference to complete ordered vectors and bounded expression type evidence, with independent source/HIR derivation and unchanged concrete instance, ownership and cleanup admission.

- Add durable Agent migration handoffs, trusted-store destination recovery and repeated revision chains with cumulative call, byte, stage and fuel accounting; preserve frozen operation checkpoint v2 bytes and bind additive migrated evidence to the handoff.

- Add private `Vec<Bytes>` push, replacement, reserve, clear and lexical cleanup across checked source/HIR, interpreter, C11 and Core Wasm. Mutations stage vector and payload owners together and fail before transfer; successful replacement drops the old payload once. Prelude v6 and explicit v2 host imports bind the new meaning, including graph and ProgramRoot replay. Scalar storage and prior prelude contracts remain frozen; focused local evidence is separate from hosted and public promotion.

- Add private owned `Box<Bytes>` allocation and consuming extraction across source/HIR, interpreter, native C11 and Core Wasm. Prelude v5 binds the additive contract; v2 Wasm imports prevent a legacy scalar host from silently leaking the payload. Allocation refusal keeps the staged Bytes owner live until ordinary cleanup, independently replayed before lowering. Focused local probes cover success, contract failure, allocation refusal, repeated settlement and frozen scalar compatibility; hosted and public promotion remain pending.

- Added exact argument-directed generic inference at monomorphic call sites,
  preserving explicit concrete HIR instances and ownership transfer boundaries.
  Seven language checks, private ProgramRoot replay and all-eight-scalar runtime
  success/failure settlement pass locally.
- Added consuming State migration from actual durable Suspend evidence into a
  differently rooted retained Agent, through a pure checked function replayed
  twice. Destination execution skips initialize, binds fresh authorizations and
  retains prior call, byte, stage and fuel charges, including failed migration
  fuel reservations. Focused unit and joined-runtime checks pass locally.
- Fixed YAML interpretation of unquoted Rust test-prefix selectors in CI run
  steps; GitHub had rejected the workflow before creating jobs. Added focused
  inference and migration selectors. Hosted execution remains unobserved.

- Added trusted-store checkpoints around each typed iterative effect, with
  persisted stage fuel reservations, intent/observation/transition generations,
  exact call and byte accounting, fresh-authorized recovery, and fail-closed
  uncertain delivery. Terminal failure survives a lost final store acknowledgement.
  Four execution and eight hostile decoder checks pass locally.

- Added private authored generic variants with one owned Bytes case and all
  eight Copy substitutions, including owning match/branch/call composition.
  Native selected-case destructuring now precedes arm construction, with
  outgoing ownership transferred only after the result exists. The 18-profile
  runtime corpus passes on interpreter, native O0/O2 and Core Wasm.
  Exact private variant/collection signatures now survive HIR linking; attempted
  public owning results reach the unchanged Scalar Export Profile and reject
  with its SPX-W115 diagnostic instead of the earlier private-linker SPX-H006.

- Added a deployed typed scalar operation registry with exact argument/result
  contracts, per-turn authorization, and call/byte ceilings. Direct Runtime v2
  compiles retained Agent source into this iterative product and joins its actual
  execution to deployment, instance and evidence roots. Five registry checks and
  the three-turn/two-operation Runtime integration pass locally.

- Added private generic Box/Vec functions over all eight Copy scalars, with
  exact source/HIR materialization, graph and ProgramRoot replay, and runtime
  success/failure settlement on interpreter, native O0/O2 and Core Wasm.
  Native intrinsic arguments now stage through the canonical transfer boundary;
  owned collection parameters reference their live cleanup slots. Interpreter
  report replay recognizes only the finite existing Box/Vec status tables.
- Added bounded iterative Agent Step execution with fresh per-turn authorization,
  cancellation and budget ceilings, exact source-Agent binding, and immutable
  invocation-bound evidence. Joined roots associate retained ProgramRoot v1-v3,
  deployment, invocation and actual one-pass or iterative execution. Iterative
  execution obeys both deployed turn and call ceilings. Copy-only Observation
  results use a narrow retained-call extension. Focused local checks pass;
  typed multi-effect checkpoints and migration remain follow-on work.
- Made the generated Proposal-client execution gate portable across Linux,
  macOS and Windows with exact UTF-8/LF output and provisioned TypeScript JS
  execution through Node. All three clients compile and execute locally on
  macOS; the added blocking CI matrix awaits exact-head hosted evidence.

- Added structural nested generic record composition and multiple owning
  parameters, with explicit reconstruction into different nominal result types.
  Source and HIR validate substituted fields, recursive patterns and complete
  ownership; nested update construction and replay select cleanup v9 after
  concrete substitution. Native owning branches now emit their canonical join
  and staged-call transfers. Focused all-eight-scalar runtime corpora pass on
  interpreter, C11 O0/O2 and Core Wasm, including both branches, nested owner
  replacement, contract and second-argument failure, repeated execution,
  allocation settlement and no additional aggregate memory.copy.

- Added explicit generic argument permutations, repetition and concrete
  substitutions with independent source/HIR proof, cycle rejection and the
  existing 256-instance closure bound. Additive Graph v35 binds symbolic
  caller-parameter/concrete mappings by authenticated expression paths;
  identity-only programs retain v34 bytes. ProgramRoot and bounded context
  expose the same mappings. Focused source, hostile graph, workspace replay
  and interpreter/native O0/O2/Core-Wasm checks pass.

- Extended generic Result propagation to `Result<T, Bytes>` for all eight Copy
  success types. Cleanup consumes the conditional owner without inventing a
  success cleanup slot; interpreter, native and Wasm preserve scalar Ok values
  and owned Err settlement. Forty focused cross-engine success/failure profiles
  pass, with forged empty-case flags and missing residual transitions rejected.

- Added generic `Result<Bytes, E>` relay, explicit forwarding and postfix `?`
  for every Copy error scalar plus `Bytes`. Independent HIR proofs validate
  unused substitutions without requiring a discovered call instance. Existing
  conditional cleanup handles empty scalar-error ownership paths; native
  residual return now preserves those scalar values before publishing the tag.
  Graph v34 and ProgramRoot bind concrete variant and residual facts across
  private function boundaries. Focused local runtime evidence covers 45
  success/failure profiles on interpreter, C O0/O2 and Core-Wasm; public generic
  descriptors remain closed. This begins GEN-06, not the end of the full goal.

- Completed Graph-v34 type facts for concrete generic instance signatures and
  bodies, including template-only context selection. Frozen legacy graph
  collection remains unchanged. Added focused hosted compatibility selectors
  for existing Component byte known answers and closed public mappings.

- Added Graph v34 concrete generic-instance ownership, revision-bound semantic
  identities, forwarding facts and exact source replay, with independently
  selected cleanup schemas preserving existing CleanupPlan bytes. An additive
  SemanticProgram v2 node binds linked generic closures into ProgramRoot;
  frozen graph consumers and public ABI descriptors retain their prior
  contracts. The independent `GEN-05B generic instance semantic closure` Linux
  job combines the eight-scalar flat and
  nested corpus, graph/schema hostility, expression composition and scalar
  cross-package execution. Focused graph and workspace replay checks pass;
  the bounded GEN-05B/GEN-05C Linux tranche passed for implementation commit
  `c27d06f0cf74749804237a43cc71c248b319cfe0` in
  [CI run 34058787739, job 101555489228](https://github.com/wavect/semaprax/actions/runs/34058787739/job/101555489228).
  This documentation-only successor records that implementation result and
  does not claim a new test run, full-CI passage, or a public generic ABI.
  Semantic instance identities survive
  comment-only edits while ProgramRoot still binds exact source. Preserved
  existing workspace known answers and ownership/range diagnostics.

- Added a source-native Agent-to-Lifecycle v1 bridge and executable generated
  Proposal-client evidence. One checked `.spx` Agent is selected by stable
  identity, lowered through the frozen AgentDefinition-v1 compiler, and bound
  to the existing one-pass lifecycle; replay now requires both exact lifecycle
  bytes and the semantic source revision, so role-body drift fails closed.
  Focused regressions cover completion, refusal, injected-effect failure,
  missing-Agent/incompatible-role cases, stale source, and fail-first oversized or
  malformed replay selectors. A named Linux step also materializes generated
  record and variant clients in isolated temporary projects, strict-compiles
  TypeScript 5.8.3, byte-compiles Python, builds Rust offline with a private
  target, executes all three, and submits their exact integer/UTF-8/case output
  through the canonical decoder. This changes no frozen Agent or Runtime wire
  and adds no provider, tool, filesystem, publication, or ambient authority.

- Extended Exact Program Context v2 with candidate-safe ProgramRoot-v3 refresh.
  A host-authenticated successor context is independently replayed against a
  separately compiler-admitted candidate Project; successor external facts are
  freshly supplied and replayed rather than implicitly copied from the current
  generation. The persistent service selects the active
  workspace/v3 root first, stages the complete candidate generation, cache,
  indexes, unchanged refresh-v1 receipt, and history entry, then adopts them
  together. Stale selectors, cross-paired facts, invalid source, or replay
  failure preserve the active generation and history; old snapshots remain
  exact. This adds no wire, filesystem acquisition, execution, commit, or
  publication authority.

## 0.4.0 — 2026-09-06

- Added Universal Semantic Transaction v2 for one exact, authority-free
  `ReplaceExpression` over an authenticated revision-scoped body-expression
  identity, including explicit monomorphic `main`. Validation rebuilds the
  complete Project Candidate, preserves exact source bytes outside the selected
  span, and emits deterministic separately versioned result/evidence. The
  persistent service adds ordinary and ProgramRoot-v2/v3 validation/replay,
  with exact selection before parsing/history and no replay history append;
  `change preview ... replace-expression` returns exact core output or the
  Candidate structural diff without writes. V1 transaction and CLI bytes are
  unchanged; contract/implicit/generic/synthetic/imported editing, composition,
  commit, publication, and authority remain unavailable.

- Added the product/package contract for Owned Bounded Box v1 and the
  alloc-tier `std.mem` package. Compiler-owned `Box<T>` is limited to the eight
  explicit Copy scalars with `new`, synchronous `get`, consuming `into_inner`,
  one unique non-Copy owner, a 4,096-live-allocation bound, and sticky
  allocation refusal. Additive prelude v4 is Box-selected while v1-v3 and
  authored inline `record Box<T>` programs remain frozen. `std.mem` contains
  exactly three authenticated aliases, explicit 3-by-8 conformance,
  scalar-only example/test results, and no public exports. Focused local
  package, catalog, interpreter, native C11, Core-Wasm, cleanup-replay, and
  hostile-carrier evidence passes; contract-failure cleanup, owned payloads,
  allocator interfaces, public generic ABI, regions, arenas, ARC/shared ownership,
  Iterator integration, hosted evidence, and production support remain open.

- Specified Owned Bounded Vec For Traversal v1: the source form
  `for item in values { body }` accepts one simple immutable `Vec<T>` binding
  over the existing eight Copy scalars, snapshots its length once, visits
  indices in ascending order, freezes the source, and discards each body
  result. Resolver lowering reuses the existing len/get/while HIR, so this adds
  no stable identity, schema, prelude or backend operation, standard-library
  declaration, or public ABI. Focused local language and all-engine runtime
  selectors pass; hosted evidence remains required before promotion. The
  lowering has no origin marker, so ordinary HIR-node validation applies
  instead of a traversal-specific canonical-shape rule. This is not Iterator
  support: objects, `next`,
  adapters, closures, associated types, lifetime inference, consuming
  traversal, owned elements, and `std.iter` remain open.

- Added bounded acyclic generic-to-generic forwarding between already-admitted
  templates. A direct call must pass the callee exactly the caller-owned type-
  parameter vector in declaration order; each concrete caller instance derives
  the deterministic transitive callee-instance closure, bounded at 256 entries. The existing
  direct-scalar and one-owner-identical-result relay profiles, Graph v14, and
  CleanupPlan v2/v5/v7 remain the limits. Focused evidence covers
  chained source/HIR identities in authored FIFO order,
  interpreter/native C11 `-O0`/`-O2`/Core-Wasm settlement, concrete
  non-identity/permutation/cycle rejection, and missing/reordered/forged HIR
  instance rejection.
  This adds no inference, constraints, construction, projection, variants,
  resources, effects, package signature, or public generic ABI.

- Added the exact flat generic owned-record expression-composition tranche.
  One owning parameter returns the identical record while all eight explicit
  Copy substitutions exercise Copy-field projection, top-level immutable
  update, `match borrow` returning a bound Copy field, and `match own`
  reconstructing the same owner. Focused local evidence covers update and
  reconstruction failure settlement, hostile HIR/backend mutation replay,
  repeated interpreter, native C11 `-O0`/`-O2`, and Core-Wasm execution, and
  no added aggregate `memory.copy` against the direct-relay baseline. Generic
  variants, nested expression-result composition, standalone constructors,
  consuming projections, public generic ABI, and Graph/schema widening remain
  closed or unclaimed.

- Added a dedicated Linux CI step for the additive nested generic-owned relay
  and identity-forwarding tranche. It names the exact source/HIR boundary,
  transitive-instance hostility, all-engine settlement, and scalar-only Project
  dependency selectors, and removes their duplicate invocations from the
  adjacent generic-owned step. New locally passing hostility regressions cover
  all eight Copy scalars through a three-template nested relay, forged HIR
  carrier and cleanup vectors, source vector changes and cycles, and the exact
  256/+1 instance-closure bound. The named step is hosted green in CI run
  34048713967, Ubuntu job 101528399406; the older run 34031917437 remains the
  evidence for the pre-nested-relay corpus.

- Re-derived the offline doctor carrier ceiling from measured distributions.
  `DOCTOR_OFFLINE_INPUT_MAX_BYTES` was 536,870,912 bytes, and on a hosted
  `ubuntu-24.04` runner the loader closures of Node v22.23.2 and Rust 1.88.0
  alone encode to 462,424,370 of them, 86% of the ceiling, leaving 74,446,542
  bytes for a whole Clang role. No official LLVM release that runs on 24.04 is
  that small: clang 9.0.1 reaches a 568,339,434-byte carrier, 14.0.0 reaches
  618,411,514 and 17.0.6 reaches 652,142,493, and Ubuntu's own clang-18 closure
  is about 713,000,000. Since `render_rows` admits only Node 22 or newer and
  Rust 1.88 or newer, the two non-Clang roles cannot shrink, so the two
  real-distribution lifecycle fixtures could not be satisfied by any current
  real distribution set. The ceiling is now 1,073,741,824 bytes: 1.65 times the
  measured clang-17 three-role carrier, 1.51 times Ubuntu's clang-18 closure,
  and still 6.25% of a hosted runner's 16 GB. It stays a hard bound and remains
  a resource bound rather than an authority boundary, since seals, digests, the
  release signature, the ELF contract and the closed inventory decide admission
  and none of them depend on size. The delegated cgroup-v2 scope's `memory.max`
  moves with it, from 2 GiB to 4 GiB, and is now derived rather than
  coincidental: an admitted carrier of N bytes costs 2N of unswappable
  residency inside that scope -- the worker's whole-carrier snapshot, which the
  root plan borrows and so cannot release before the tool children run, plus
  the page-rounded tmpfs root written out of it -- while `memory.swap.max` is 0
  and `memory.oom.group` is 1, so an overshoot kills the whole scope instead of
  refusing cleanly. The signed capsule's `MAX_ARTIFACT_BYTES`, the release
  directory's `MAX_ARTIFACT_BYTES` and the signed store's `MAX_FILE_BYTES` are
  held equal to the new ceiling because they bound the same bundle and request
  bytes and the smallest of them is always the effective limit. The derivation
  is recorded beside the constant and in Doctor Sealed Input v1.

- Fixed the offline doctor collector retaining its whole-carrier snapshot
  across the blocking collect. Every fact the collector keeps is already an
  owned copy by that point, and the launcher and provisioner both release
  theirs before creating a child, so the omission left three whole carriers
  resident in the confined scope at once instead of two.

- Fixed the provisioned Linux doctor gate failing before any lifecycle fixture
  ran, with `input permissions or link count are unsafe`. Cargo uplifts each
  binary out of `deps/` as a hard link, so the artifact in the target root has
  link count 2, and `semaprax-doctor-release` refuses an input a second name
  can still reach. The workflow now copies the four images to private
  single-link files and asserts the link count; the packager's check is
  unchanged. The gate also carries all three real roles again, which the
  re-derived ceiling admits.

- Added `std.data.json.dec`, the seventh JSON sibling package, which expands
  JSON string escapes. All eight simple escapes, `\uXXXX`, and surrogate pairs
  decode to their exact UTF-8 bytes; a lone or unpaired surrogate, an unknown
  escape letter, a raw control byte, and an unterminated string are rejected at
  the offset of the backslash or byte that opened them, in the family's
  `usize` result encoding. `decoded_len`/`decoded_size` size the output,
  `token_end`/`emit_len`/`emit_at` stream the decoded bytes with no allocation,
  and `decoded_eq` fills one owned bounded byte buffer of a fixed 256-byte
  capacity through the loop-carried same-owner replacement and compares it to a
  caller-supplied view. The conformance module runs on the interpreter, clang
  C11 `-O0`/`-O2`, and Core Wasm, where the standard-library closure now
  supplies the `env.spx_bytes_zeroed`/`env.spx_bytes_set` host-arena imports and
  asserts that the package's module reaches them, that the arena holds at most
  one live entry, and that it is empty after each of four re-entries. Three
  admission facts were measured rather than assumed and are recorded in the
  specifications: `owned-data-api.v1` is the only project profile that admits
  both a borrowed byte view and the buffer, the buffer must stay out of the
  entry program because a public web build containing it is `SPX-W115`, and a
  `Bytes` value does not cross a module boundary (`SPX-G172`), so a
  caller-provided output buffer is not expressible. The package is committed at
  17,620 B against a measured 18,480 B admitted / 18,653 B first `SPX-G171`;
  `decoded_at` and `decoded_same` were written, measured over that bound, and
  cut.

- Added the bounded ScalarV1 internal flat generic-owned body path. Admission is
  based on the exact reachable ResolvedProgram rather than source or dependency
  provenance; callable and selected-public signatures remain value-scalar. One
  exact project-local Subject-v3 dependency provides cross-package evidence by
  retaining the concrete generic owned-byte record composition internally while
  exposing exactly one no-argument `i64` function. Focused local evidence covers
  exact Report-v2/Subject-v3 resolution, linked-HIR identity and
  cleanup, Project check and repeated entry/test, native C11 `-O0`/`-O2`,
  Core-Wasm, the unchanged scalar Web build, `SPX-W115` public-selection escape
  and `SPX-J123` dependency tamper. This evidence is unhosted. Manifest, report,
  Project, public descriptor, Wasm and package-evidence schemas remain frozen;
  no generic record, owner or aggregate signature crosses a call, package or public
  boundary, and no acquisition, publication or production support follows.

- Extended the bounded concrete generic owned-record relay from its flat
  carrier to any acyclic authored-record template tree within the existing
  64-level, 256-owned-leaf, and 4,096-field work limits. Each template has one
  `own` parameter and an identical return type, requires explicit Copy-scalar
  arguments, and preserves exact template/instance identity and recursive
  ownership through source verification and independent HIR validation.
  Focused local evidence exercises `Box<Pair<Bytes, T>>` and
  `Pair<Box<Bytes>, T>` across all eight scalars in source/HIR, including
  representative source and forged-HIR rejection. The representative
  `bool`/`i64` runtime instances cover success plus
  requires/ensures/staged-call failure settlement on the interpreter, native
  C11 `-O0`/`-O2`, and Core-Wasm.
  Graph v14 and CleanupPlan v7 remain unchanged. The pre-nested-relay
  generic-owned corpus is hosted green in CI run 34031917437, Ubuntu job
  101482963175; this additive nested-relay evidence remains local until its own
  pushed run. Nested-nonflat multiple-owner or non-identical-return
  composition, Project/package/public ABI exposure, and production support
  remain closed; the legacy flat generic-function admission is unchanged.

- Admitted the loop-carried owned byte buffer fill. `bytes_set` gains one
  same-owner replacement shape, `buffer = bytes_set(buffer, index, value)`,
  whose assignment target and buffer operand are the same `let mut` binding:
  the call moves the single owner out and the assignment publishes the returned
  owner back, so exactly one generation is live at every point. It is the only
  `bytes_set` a bounded `while` body admits, so a loop can fill a buffer it did
  not allocate; `bytes_zeroed` stays outside the loop and is still rejected
  there by both the byte-family rule (`SPX-T252`) and the owned byte allocation
  rule (`SPX-T267`). Every other named buffer operand remains `SPX-T271`, a
  borrowed view live across the replacement remains `SPX-T265`, and independent
  HIR validation re-derives the same fact so hostile HIR that swaps two
  replacements' targets fails closed with `SPX-H006`. The fill and a store one
  element past the capacity execute on the reference interpreter, native C11,
  and Core Wasm under Node against a one-entry owned-byte arena across four
  re-entries with no linear-memory copy or growth, and the out-of-range store
  selects the identical `semaprax.byte-buffer.v1` code 1 status on all three
  engines before the owner transfer commits. Capacity growth stays out of
  scope: the allocation capacity is still a literal.

- Added the bounded AGENT-04 generated Proposal-to-Runtime v1 compatibility
  adapter. One exact checked Proposal record or Copy-scalar variant now passes
  the existing decoder before its complete canonical bytes, including the
  terminal LF, become the escaped message of the frozen Runtime v1 final
  action. The adapter performs no case or field translation, reaches no host,
  and cannot select a Runtime tool; `SPX-G578` rejects cross-pair and complete
  escaped-action-bound failures while Proposal `SPX-G550`/`SPX-G551` remain
  unchanged. AgentDefinition, AgentGraph, Proposal Schema, and every Runtime v1
  schema, API, digest and known answer remain frozen. Direct provider Proposal
  input, Runtime tool-action/schema generation, broader Proposal, public ABI,
  and Runtime v2 support remain open.

- Added authority-free Exact Program Context v2, which independently replays
  exact context v1, Contracts and Tests Facts v1, and ProgramRoot v3 before
  requiring the enriched workspace and v3-root selectors across typed query,
  transaction, service, and history paths. The same appended facts descriptor
  is retained in memory; query/result, transaction/evidence, history, service
  receipt, exact-context-v1, and ProgramRoot wires remain unchanged. Exact
  transaction history keeps the authenticated default base workspace identity,
  selector and replay failures append nothing, and exact service refresh plus
  candidate ProgramRoot v3 remain unavailable.

- Added the authority-free Contracts and Tests Facts v1 association and
  ProgramRoot v3. The standalone fact bundle binds one admitted Project,
  semantic Graph, and legacy workspace revision to stable-ID-sorted function
  and function-template rows with ordered checked `requires`/`ensures` facts,
  plus only the declared test `main` and ordinary executable named tests. Its
  closed document explicitly denies coverage, execution, result, and source
  authority claims. ProgramRoot v3 freshly retains all eleven ProgramRoot-v2
  descriptors and three unbound relationships, then appends only the fact
  schema/digest/byte-count descriptor. Canonical Semantic Workspace v1 and
  ProgramRoot v1/v2 identities and bytes remain unchanged. This is inventory
  and association only: contract proof, coverage, test execution, runtime
  roots and authority remain absent; the separate Exact Program Context v2
  entry above records the later typed selector integration.

- Extended the additive Exact Program Context v1 lifecycle through exact query
  replay, transaction replay, and persistent-service history selection. Every
  exact route requires both the enriched workspace revision and ProgramRoot-v2
  digest, retains the selected `ProgramRootV2` only on typed in-memory results,
  and fails closed on stale, reminted, cross-paired, or mutated inputs. Exact
  transaction history records the authenticated default Project-derived base
  workspace identity; read-only replay appends no entry. Universal Semantic
  Query v1, Universal Semantic Transaction v1, service-history v1, receipt,
  ProgramRoot v1/v2, canonical-workspace v1, and other legacy wire bytes remain
  unchanged. Candidate ProgramRoot-v2 derivation and exact refresh remain
  unavailable pending candidate-safe Project Lock replay.

- Corrected the cleanup-plan storage ownership rule so the Owned Bounded Vec
  v1 loop-carried fill is reachable from source, and added
  `examples/vector-stats-project`, the first example that accumulates a
  **variable** number of scalar values and filters them. A storage now belongs
  to the cleanup region that first introduced it. It was previously re-homed
  into whichever region asked for it second, so `values = vec_push<T>(values,
  value)` inside a bounded `while` moved the enclosing binding's slot into the
  loop body's own region: the body's scope exit finalized the vector on every
  iteration, one linearized body pass no longer preserved owned liveness, and
  every such program fail-closed with `SPX-H006` even though source
  verification, HIR validation and independent cleanup replay all admitted it.
  The example initializes one `Vec<i64>` outside a bounded loop whose body
  pushes a computed number of readings, then walks it back through `vec_len`
  and `vec_get` summing only the readings over a threshold. Its gate drives the
  accumulating function at seven element counts and three thresholds and runs
  both the entry and the conformance module on the interpreter, native C11 at
  `-O0` and `-O2`, and Core Wasm under Node against a one-generation host
  arena; the owned-data harness carries the same shape as a focused language
  regression.

- Admitted a computed `usize` element index for the Owned Bounded Byte Buffer
  v1 `bytes_set` store, so a value can be written at an offset a scan
  discovers. The allocation capacity is still one literal at the
  `bytes_zeroed` site (`SPX-T271`), and a literal index at or above that
  capacity, or any index into an empty buffer, stays `SPX-T272`; only what the
  compiler cannot decide moved to run time. `bytes_set` therefore became the
  first fallible compiler-owned byte operation: it carries an ordinary
  `PropagatedCall` status source whose failure is selected **before** the owner
  transfer commits, so an out-of-range store writes nothing, is not a backend
  accident, and leaves the buffer in the canonical call-argument slot that the
  exit's single `core.bytes.drop` finalizer already owns. Independent replay
  re-derives the same ordering. The reference interpreter, native C11 through
  the new `spx_bytes_set_check_v1`, and internal Core-Wasm through a generated
  comparison against the carrier's byte length all select the identical
  `semaprax.byte-buffer.v1` code 1 adapter status; the Web wrapper reserves
  internal value 16 for it. The deferred-owner-commit decision the bounded Vec
  lane introduced for `vec_push` now lives in one `cleanup_plan::deferred_commit`
  module that both operations share. The Core-Wasm host import keeps its own gate, now
  unreachable from admitted source. Local focused evidence covers a computed
  in-range fill and a computed out-of-range store on all three engines,
  including a one-entry Core-Wasm arena that still balances across four failing
  invocations. Elements wider than one byte, a loop-driven fill, a computed
  capacity, and a public FFI layout stay open and unclaimed.

- Restored the cross-platform CI gates after the owned algebra expansion by
  refreshing the checked Core-Wasm, component, artifact-DAG, browser project
  graph, and macOS provider symbol KATs; aligning Project admission regressions
  with the newly supported generic and byte-bearing shapes; and keeping the
  POSIX native network fixtures Unix-only. The TCP deadline regression now
  constrains the client send buffer so it cannot spuriously complete before the
  peer-side timeout is exercised, and newly enabled strict Clippy lints are
  clean.

- Executed the VS Code Extension Host execution evidence v2 gate for the first
  time, on exact subject `3fccd30b861d48c9d404eb2698fa2eff510569af` in a locally
  provisioned Visual Studio Code 1.136.1 on Darwin arm64 with Node v24.3.0. The
  97 standalone controller cases and the single Extension Host scenario passed,
  producing bundle
  `29660fc88dac4d3bd11098f7facfe1bd05fda23b378d519d9590f028a3fdc7dd`, whose
  envelope and four artifacts are archived under `docs/evidence/`. The run found
  two defects the mock-backed suites could not: `runCandidateTests` and
  `suggestHoleFill` awaited non-modal notifications that resolve only when a
  human dismisses the toast, hanging the command and holding the busy latch;
  and the host assertion for a cleared diagnostic expected `undefined` from
  `DiagnosticCollection.get`, which the real host never returns for an absent
  URI. Those commands now fire the notices without awaiting, and absence is
  observed through `has`. This is one local product on one platform; VSIX or
  Marketplace packaging, manual UI, accessibility, minimum-version, remote,
  hosted and cross-platform evidence remain open, and the run covers its exact
  subject rather than any later head.

- Added internal Owned Bounded Vec v1 across source, HIR, Graph, cleanup-plan
  replay, the interpreter, native C11, and Core Wasm. `Vec<T>` and eight explicit
  generic intrinsics admit exactly the eight Copy scalars, any `usize` capacity
  expression with a hard runtime maximum of 8192 and sticky code 3 on dynamic
  overflow/allocation failure, consuming push, deterministic exact reserve,
  indexed set, capacity-retaining clear, borrowed length/capacity/get, exact
  same-owner reopening, and deterministic settlement on all three engines.
  Reserve uses `max(old_capacity, len + additional)`, set reuses bounds status
  code 2, and all three new mutators consume and return the one owner. Additive
  compiler prelude v3 is selected only when one of those operations is used;
  frozen prelude v1/v2 contract bytes remain unchanged, and collision-free
  legacy Vec programs keep selecting their prior bindings. The three new
  intrinsic names and core identities are now reserved language vocabulary. The
  alloc-tier `std.collections` package now authors the exact eight
  authenticated aliases, an explicit eight-scalar conformance module, bundled
  dependency metadata, generated catalogs, focused local Project/package
  evidence, and no public exports. Owned/aggregate elements, inference,
  iterators, public generic ABI, hosted support, and broader collections remain
  closed.

- Admitted the exact internal Owned Bounded Byte Buffer v1 write-once profile
  on Core-Wasm. The frozen host-arena imports allocate a literal-bounded zeroed
  `Bytes` value and mutate the same opaque token at literal indices; focused
  local Node evidence covers deterministic valid modules, three writes and
  reads, repeated success and contract-failure settlement/re-entry at one live
  arena entry, and absence of `memory.copy` and `memory.grow`. Source/HIR and
  cleanup hostiles preserve exact capacity, callee, transfer and call-commit
  authority. The public byte adapter remains rejected with `SPX-W115`; this
  adds no loops, growth, wider elements, Project/public ABI, `std.*`, browser,
  hosted, or cross-platform support.

- Added one exact cross-file Project product gate for an internal concrete
  generic owned record. The retained Project keeps `Pair<Bytes, bool>` inside
  its linked closure while its frozen v8 descriptor remains scalar-only; the
  gate repeatedly executes Project entry and test functions, generated native
  C11 at `-O0`/`-O2`, and an external Node consumer calling the generated
  npm/Core-Wasm scalar API for empty and nonempty inputs. This does not expose
  a generic record, widen v8/v9/v11, or add a public generic ABI or Project v14.

- Added `agent_lifecycle::durable`, the Agent Checkpoint v1 revision-bound
  durable slice over Agent Lifecycle v1. `bind_durable_agent` anchors one
  checked module, one AgentDeployment v1 bound product and one caller-supplied
  policy epoch, and every checkpoint generation binds nine recomputed facts -
  the policy epoch, the semantic definition, deployment and bound-product
  digests, the State role identity, the proposal-grammar digest, the lifecycle
  digest, the exact module source digest and the caller's task digest - so
  definition, deployment, source or state-schema drift and a revoked epoch each
  reject a stale checkpoint by its own reason, re-running no stage and writing
  no generation. A durable run splits the lifecycle at its single external
  boundary: it commits an intent before crossing it and a settled observation
  after it, so a crash between the two leaves delivery uncertain. An uncertain
  operation is never retried automatically - it ends in a terminal `unknown`
  state, or the host reconciles it with a settled observation or an
  abandonment - and a read that reports failure is treated as uncertain too,
  because a reported failure is not evidence of non-occurrence. Neither budget
  ledger is refunded: the effect grant is consumed at the intent whatever the
  operation's fate, and re-executing the deterministic prefix on a resume spends
  interpreter fuel from the same remaining total.
- A resumed run cannot forge an authorization. A checkpoint carries no
  `Authorized`, no grant seal and no state carrier, only digests, and there is
  no decoder from checkpoint bytes back to a retained value; a resume recomputes
  the state from the caller's task and mints a fresh grant through the crate's
  single mint site before comparing the derived operation identity against the
  journal. Checkpoint bytes are self-verifying - closed key set, strictly
  advancing journal ranks, recomputed chain link, program counter agreeing with
  the journal, and exact canonical re-rendering - so a partially written
  generation fails closed with `SPX-G573` rather than being adopted, and
  atomicity itself stays the caller's `CheckpointStore` contract. Caller inputs
  are retained as digests only; the settled observation is the sole retained
  external datum, and `Retention::ObservationDigestOnly` redacts that too. The
  checkpoint is deliberately unauthenticated and republishes that dependence in
  its own nonclaims, alongside the standing provider-billing and
  external-exactly-once nonclaims. The `agent_runtime_v1` harness gains
  `agent_checkpoint_v1` covering crash injection at all five boundaries with
  their recoveries and total boundary-crossing counts, the drift and
  caller-input rejections, seven malformed-document rejections, the redaction
  sentinels, and an atomic write-and-rename store against a contract-violating
  torn one; the crate-internal gate additionally proves that an internally
  consistent rechained journal forgery still mints nothing. No CLI surface was
  added: `semaprax agent` still refuses `resume` and `reconcile`.

- Added `agent_lifecycle`, the Agent Lifecycle v1 compiler and runner: it binds
  an AgentDefinition's four deterministic operation identities - `initialize`,
  `observe`, `authorize`, `reduce` - to actual verified `.spx` functions in the
  same HIR ordinary execution uses, and executes one acyclic lifecycle over
  them through `interpreter::retained_call`. Binding validates each stage's
  parameter count, parameter ownership modes against the AgentGraph v1
  relationships, declared effects, role types, the derived two-case
  grant/refusal decision variant, and the acyclic and uniquely ordered stage
  graph, and it rejects an unresolved identity, an incompatible signature, an
  incorrect ownership mode, a declared effect on a deterministic stage, an
  unadmitted proposal field representation, and an unadmitted decision shape
  with an `SPX-G570` diagnostic naming the exact failing field - all before any
  host work is reachable. The authorizing transition mints `Authorized`, an
  opaque one-use value bound to the exact lifecycle policy digest, the
  identity-keyed encoding of the state carrier, the exact proposal document
  bytes, the grant case identity, and the seal the program itself constructed.
  Its fields are private to one module, it derives nothing and has no public
  constructor, it is consumed by move at the effect boundary, and the crate's
  single mint site is reachable only from the function that runs the validated
  authorize stage - which requires an `AuthorizeStage` only the stage binder
  builds, requires the retained product to name that exact validated function,
  and mints only on the validated grant case. A proposal, an observation and a
  reduction therefore have no route to one. Spending an authorization
  independently recomputes its binding from the state and proposal presented,
  so a substituted state or proposal is `SPX-G571` before the injected read
  operation is called. `propose` is a scripted offline document admitted only
  through Proposal Schema v1, and `execute` is one explicitly injected
  `AgentReadOperation` and nothing else. The six terminal conditions -
  `completed`, `rejected`, `model_failed`, `effect_failed`, `cancelled`,
  `budget_exhausted` - each produce a canonical
  `semaprax.agent-lifecycle-evidence.v1` document carrying identities, outcomes
  and cleanup-event counts but no payload bytes, byte-identical on replay.
  Stage values stay inside the retained seam's closed vocabulary, so `string`
  cannot cross a stage boundary and the Proposal role crosses as its exact
  ordered scalar projection instead. The frozen AgentDefinition, AgentGraph and
  Runtime v1 profile digests are re-asserted unchanged; `AgentDefinition` gains
  two additive read-only accessors and no other change. Iterative `AgentStep`
  execution, typed language effects beyond the injected read, durable
  checkpoint/resume, and a CLI surface remain Missing.

- Re-derived the `SPX-G171` identity term. The builder pre-bound charged
  every declaration identity slot the longest identity in scope times 64, a
  factor whose enumeration of retained resolver structures overlapped the
  occurrences the slot count already enumerates, so each slot was billed for
  the whole resolver twice. Measured with a counting global allocator around
  the core build, lengthening every identity in a package by one byte raises
  the heap that build retains by 0.87 to 1.11 bytes per identity slot
  (`std.test` 460 over 416 slots, `std.core` 1,378 over 1,385, `std.bytes`
  2,080 over 2,378, `std.data.json.token` 2,409 over 2,755), so the factor is
  now 16: eight retained structures, each able to hold the identity as a map
  key and as a value. The structural factor stays 24 against a measured 3.8,
  because the sixteen it is built from is a compile-time bundle assertion
  rather than an estimate, and the string factor stays 64 because that term is
  1.2% to 2.5% of the estimate. Padding the six `std.data.json.*` packages
  until `SPX-G171` fires now admits 19.7 KB to 22.1 KB of total package source
  where the same measurement gave 12.3 KB to 14.2 KB, so `std.data.json.doc`
  has headroom again. Nothing about the retained-memory bound is relaxed: the
  pre-bound and the structures the core build actually retains are reserved
  against the same 16 MiB budget and either overflow is still `SPX-G171`.
  Whole-document KATs that embed `used_builder_bytes` were re-pinned;
  rendering the same workspace document under both factors and diffing it
  field by field shows `used_builder_bytes` and the digest over it as the only
  changes. Standard Library v1 also records two limits that were written down
  nowhere: `match` is not admitted in a `while` body (`SPX-T252`) outside a
  two-arm `Option` match on `byte_get`, and replay path counts multiply across
  sequential statements while only summing across `match` arms, so packing
  small tables into one function can trip `SPX-H006` where splitting them
  does not.

- Added `interpreter::retained_call`, the retained multi-argument call seam
  Reference Interpreter v1 was missing: `prepare_resolved_zero_arg_i64` is
  zero-argument and additionally requires `entry_id == program.entrypoint`, so
  it can run only `main`; `interpret` re-reads and re-verifies source on every
  call; `ArgumentValue` is scalar-only; and `evaluate_resolved_owned_data` is
  restricted to a borrowed `Slice<u8>` entry with bytes-shaped results.
  `prepare_retained_call` admits ONE explicitly identified function - the
  entrypoint or any other - through the interpreter's own admitted-function map
  and closure scan, restricts its signature to a closed value vocabulary, and
  retains the authority-free dispatch index; `evaluate_retained_call` then
  invokes that product repeatedly, reading no source, re-resolving nothing, and
  re-running neither `hir::validate` nor the closure scan, re-checking only
  that the retained vector positions still name the same identities and that
  the admitted signature is unchanged. Arguments and results are the
  monomorphic scalar record/variant subset of Agent Proposal Schema v1 the
  interpreter actually executes: `bool`, `i32`, `i64`, `u8`, `usize`, owned
  `Bytes`, and bounded acyclic records, classes, and owned-byte variants over
  exactly those leaves; `string`, `char`, `f32`, `f64`, borrowed carriers, and
  generic shapes fail closed with a located `SPX-F102` diagnostic in the
  existing closed reason vocabulary rather than widening the cleanup shape the
  shared machinery and the native and Wasm backends own. Execution enters
  through the same evaluator call frame, a staged owned `Bytes` argument is
  charged against the same verified byte-data capacity a `bytes_copy` consumes,
  a Copy carrier is harvested by reference while an owned one must be uniquely
  held, and result leaves settle in declared field order without being sorted
  or repaired. The frozen zero-argument entrypoint product keeps its exact
  admission and known answers; both products now share one owner for the
  retained dispatch index. `string` fields, admitted by the proposal schema but
  by no interpreter record or variant classifier, remain Missing here.

- Added `std.data.json.doc`, the structural document layer of the bounded JSON
  slice: the object and array grammar driven by six modes over a base-2
  container stack held in one `i64`, an explicit `depth_limit` clamped to 32
  open containers and rejected at the offset of the container that exceeds it,
  a closer that does not match the innermost container rejected at its own
  offset, and trailing-byte rejection that reports the first trailing
  non-whitespace byte. `document_end` scans one value, `whole_end` requires
  only whitespace after it, and `is_document` is the whole-input form; the
  RFC 8259 number grammar, the exact `true`/`false`/`null` words, and string
  framing that rejects raw `0x00`-`0x1F` and an unterminated string are scanned
  in the same pass, allocation-free, returning only scalars in the family's
  end-offset/rejection encoding. Escape-character and surrogate validity stay
  with `std.data.json`, raw UTF-8 with `std.data.json.utf8`, and duplicate keys
  are accepted rather than rejected - all three stated in
  [Bounded JSON Scanner v1](docs/BOUNDED-JSON-SCANNER-V1.md) rather than left to
  inference, because the `SPX-G171` pre-bound admits 12,216 B of this package's
  source and rejects 12,292 B. The package deliberately depends on nothing: a
  `[dependencies]` edge on `std.data.json` alone puts it over that bound, since
  vendored dependency source is charged in full against the consumer.

- Extended the bounded JSON slice from one package to five sibling packages,
  because the Workspace Semantic Graph pre-bound is charged against a whole
  package - library, examples, and conformance modules - and no single library
  module can hold the slice. `std.data.json.token` adds the RFC 8259 number
  grammar as composable integer, fraction, and exponent scanners, `true`,
  `false`, and `null` recognition, and exact `i64` decoding that refuses
  overflow and refuses a fraction or exponent rather than rounding it, so
  `-9223372036854775808` decodes exactly and no value passes through an `f64`.
  `std.data.json.utf8` adds raw-byte UTF-8 validation that rejects invalid lead
  bytes, missing or malformed continuations, overlong encodings, raw
  surrogates, and scalars above `U+10FFFF`. `std.data.json.write` and
  `std.data.json.digits` add a pull-based, buffer-free writer: the exact length
  and each byte of a quoted JSON string, and the exact decimal bytes of any
  `i64` plus the literal words. All four carry the existing scanner's `usize`
  end-offset/rejection encoding and pass interpreter, native C11 at O0 and O2,
  and Core Wasm conformance. Two new gate cases link the siblings from one
  consumer. Structural document validation - nesting limit, trailing-byte
  rejection, and duplicate-key policy - decoded strings, an owned document
  tree, and an output buffer remain Missing.

- Extended concrete generic owned-`Bytes` records across the complete direct
  Copy-scalar set: `i64`, `i32`, `u8`, `usize`, `char`, `f32`, `f64`, and
  `bool`. Source verification, resolved HIR, cleanup inventory/replay,
  Native64/Wasm32 layout and native/Core-Wasm lowering retain the exact
  owner-and-index substitution. Concrete generic immutable updates now retain
  unchanged fields, replace owned fields left to right, and settle both partial
  construction and partial update failures without replacing the selected
  status. Focused local interpreter, Clang O0/O2 and Node/Core-Wasm evidence
  covers borrow-then-own execution, update execution, both partial failures,
  repeated entry, one-live-owner capacity, and hostile plan mutation. Explicitly
  instantiated generic functions can now consume and return the admitted flat
  owned-record template, with exact instance dispatch and failure settlement in
  the interpreter, native C11, and Core-Wasm. Real cross-file Project linking,
  semantic-recipe replay, candidate rename/recovery, and ABI-delta replay retain
  the internal generic identity while frozen public descriptors stay closed.
  Bounded acyclic concrete nesting now composes those records as
  `Box<Pair<Bytes, bool>>`, `Pair<Box<Bytes>, i64>`, and a two-owned-leaf
  instance. One global worklist authenticates depth, owned-leaf, and field-work
  limits; recursive cleanup retains complete stable field paths; Native64 and
  Wasm32 layouts independently replay complete concrete identities; and local
  interpreter, native C11, and Core-Wasm evidence covers whole moves, exact
  owner capacity, partial-prefix settlement, and repeated recovery. Generic
  variants, classes, resources, general nested storage, public generic ABIs,
  and hosted execution remain unchanged or unclaimed; the required Linux steps
  are authored but have not yet produced hosted evidence.

- Added a bounded authored generic owned-variant path for exact
  `Either<Bytes, i64>` and `Either<i64, Bytes>`-equivalent instances. Source,
  HIR, conditional cleanup, layout, interpreter, native C11, and Core-Wasm
  retain owner/index substitution and one authenticated owned case. Local
  evidence covers opposite live-case vectors, inactive cases, borrow then own,
  partial construction, owned-arm failure, exact semantic status, repeated
  recovery, zero native leaks, and rejection of shallow native/Wasm copies. A
  partial-construction fix now stores each completed Wasm field before
  evaluating the next initializer and still publishes the tag last. Hostile
  index/type layout drift is rejected. The compiler-owned two-sided `Result`
  is handled by a separate exact profile; nested/resource variants, public
  ABIs, and hosted promotion remain closed or unclaimed.

- Proved an exact authored two-owned-branch generic variant shape with two
  parameters, `[Bytes, Bytes]` arguments, and two owned cases. Existing
  conditional cleanup represents both case-qualified owners without a schema
  change. Local interpreter, C11 `-O0`/`-O2`, and Core-Wasm evidence covers
  both constructors, borrow/own matching, dynamic parameter/result/call
  transfer, branch-specific partial construction and arm failure, precondition
  settlement, repeated recovery, tight capacity, zero native leaks, invalid
  carriers/tags, and native/Wasm shallow-copy rejection. Hostile replay changes
  inactive liveness, case authentication, and guarded finalizers in both
  directions. Compiler-owned `Result<Bytes, Bytes>` is admitted separately
  below; broader multi-case generic sums, Project/public ABIs, and hosted
  promotion remain closed or unclaimed.

- Admitted the exact compiler-owned `Result<Bytes, Bytes>` instance for
  ordinary internal construction, explicit own/borrow matching, parameters,
  results, and calls. Its authenticated prelude identities reuse the proven
  conditional two-branch cleanup machinery. Focused local interpreter, native
  C11 `-O0`/`-O2`, and Core-Wasm evidence covers both active branches,
  dynamic forwarding, staged-call and arm-failure settlement, capacity-one
  execution, hostile cleanup-plan mutation, invalid tags, tag-last result
  publication, and native/Wasm shallow-copy rejection. The same exact internal
  instance now supports `Result<Bytes, Bytes> -> Result<Bytes, Bytes>` postfix
  `?`: the operand evaluates once, Ok moves its selected payload, Err transfers
  the complete residual, and ownership-only replay joins preserve shared
  postconditions, sticky failure, and both guarded finalizers. Focused local
  interpreter, native C11 `-O0`/`-O2`, and Core-Wasm evidence covers both
  branches and re-entry. Mixed/general/nested and generic-function owned
  propagation, Project/public ABIs, and hosted promotion remain closed or
  unclaimed.

- Bounded native C11 name resolution by the same aggregate operation deadline
  as the rest of the operation. A numeric endpoint is answered under
  `AI_NUMERICHOST` with no name service, no budget and no worker; a name is
  resolved on a POSIX-thread worker the emitted translation unit owns, waits
  only for what is left of the deadline, and leaves an abandoned worker
  registered, joined and freed by the next reap or by settlement rather than
  detached — the same model as the Rust `SystemResolver`, and the same
  non-claim: this bounds waiting, not `getaddrinfo`, which POSIX cannot cancel.
  A host may now select a shorter native deadline by defining
  `SPX_NETWORK_OPERATION_DEADLINE_MILLIS_V1`, clamped to the fixed maximum.
  Four executed native gates drive an injected 300 ms name service, a spent
  budget, an always-`EINTR` read and an interrupted-then-successful read
  through the emitted text in milliseconds, over loopback and an `AF_UNIX`
  socket pair with no outbound traffic; an always-interrupted whole program
  still selects `semaprax.network.v1` code 5 under a 250 ms deadline. The
  `_WIN32` branch is now cross-compiled where a Windows toolchain exists and
  keeps the inline resolver; Windows execution is explicitly scoped out rather
  than claimed.

- Added deterministic grammar-driven differential compiler tests with shrinking
  as a module of the existing `scalar_status_backend_equivalence` harness. A
  seed names one module in the admitted scalar subset — nested operands,
  parameterized helper calls, branches, bounded loops, mutation, contracts,
  checked failure and lazy evaluation — and every lane answers in one closed
  vocabulary: canonical parse-format-parse stability, graph identity,
  verifier/HIR agreement, the reference interpreter, native C11 at O0 and O2,
  and Core-Wasm on Node. Sixteen fixed seeds run in PR CI; a larger bounded
  campaign runs separately. A disagreement is classified, minimized by a
  structure-preserving shrinker, and rendered with the seed, source, compiler
  commit, toolchain identities, exact commands, expected and observed outcomes
  and the minimized module. Unsupported profiles and absent provisioned tools
  are explicit `Unavailable` outcomes, never parity passes, and failure
  injection proves the checker notices a wrong backend value, an incorrect
  failure selection and an abort. Generated modules declare no effects and no
  `unsafe`, so no fuzzer-generated file executes with ambient network,
  filesystem, process or signing authority. Owned cleanup and task schedules
  remain out of this first tranche.

- Added the bounded AGENT-04 interaction-contract slice. Source-owned Agents
  now derive exact Proposal and Observation grammars from checked same-module
  record or variant declarations, including closed bounded decoders and a
  deterministic provider-neutral JSON Schema/TypeScript/Python/Rust Proposal
  client bundle. Project revisions retain independently replayed contract facts
  and expose them through the existing AgentDefinitions node, ProgramRoot,
  typed query, and semantic service without changing closed transport schemas
  or legacy agent-free and explicit-association bytes. Generated client source
  is structurally verified but is not claimed as compiled, packaged, or run;
  cross-module role resolution remains follow-up work.

- Fixed `semaprax run` refusing bounded Copy record construction that `check`
  verifies and that the native C11 and Core-Wasm backends execute (#75). The
  single-file interpreter route was the only route asking
  `record_construction_is_admitted` for the narrower owned-byte answer, so
  reading `p.x` was admitted while building the `p` it reads from was not. The
  admission predicate is now the single bounded acyclic classifier every route
  already shared, and the parameter that split them is gone. Field Mutation v1
  stores now replace one direct scalar field instead of the whole binding —
  the previous store left a later projected read failing closed on `SPX-F105`
  — and a shared Copy carrier is copied before the store, so a sibling binding
  keeps the value the other two backends give it. Record shapes still outside
  the profile keep their exact closed reason at admission: a record-typed
  callee signature is `unsupported_callee`, and `with` over a Copy record is
  `record_update`.

- Added the bounded AGENT-03 language-native source Agent slice. A closed
  `.spx` declaration with explicit identities and fixed deterministic/model/
  effect roles now parses, round-trips canonically, lowers through the unchanged
  AgentDefinition v1 compiler, and retains byte-identical AgentDefinition,
  AgentGraph, and Runtime Profile products on the admitted Project revision.
  Default canonical workspace derivation populates its existing
  AgentDefinitions segment, with the same node selected through ProgramRoot,
  exact context, a typed in-memory query, and the persistent service. The three
  focused compatibility/hostile/integration cases pass locally; role execution,
  provider authority, opaque authorization, and durability remain absent.

- Fixed the Workspace Semantic Graph `builder_bytes` pre-bound charging every
  imported function's contract and body as resolved structure in the importing
  module. The synthetic projection retains an import as a stub — rewritten
  signature, no contract, default body — so a conformance module that imports
  everything its library exports was costing a second complete copy of that
  library, expanded by the structural factor. Imports are now charged as the
  stub they become, plus the largest single transient provider clone at the raw
  AST rate. `SPX-G171` still refuses before mutation and the estimate remains an
  upper bound of resolver memory. Documented the practical authoring limits,
  including the `SPX-H006` cleanup-replay path budget, in
  [Standard Library v1](docs/STANDARD-LIBRARY-V1.md).
- Added ProgramRoot v2 and Exact Program Context v1. The versioned root retains
  the enriched canonical workspace's nine v1 segments, appends exact interface/
  artifact and Project Lock association descriptors, and explicitly binds the
  distinct default Project root. Additive service, query, transaction, and
  structural-diff entry points select the same dual-keyed v2 root in memory
  without changing legacy wire bytes. Exact candidate-root derivation and
  refresh remain fail-closed pending candidate-safe lock replay.

- Added locally exercised SEG-02 input bundles for exact source-interface and
  pathless generated-artifact facts plus exact Project Lock v1 association.
  Both freshly replay their existing owning compiler artifacts, retain bounded
  content identities without authority, and preserve ProgramRoot v1 and every
  legacy Project/Image/Graph/lock byte. Versioned exact-root integration remains
  explicit follow-up work.
- Added the provisioned Linux offline doctor lifecycle gate: one dispatch-only
  workflow, `scripts/doctor-provisioned-linux-gate.py`, and
  [Provisioned Linux gate v1](docs/DOCTOR-PROVISIONED-LINUX-GATE-V1.md). The
  gate asserts host, kernel, delegated cgroup-v2, held-image, release and
  trust-anchor preconditions before any test runs, selects the twenty-six
  existing ignored lifecycle fixtures exactly and serially, binds commit,
  platform, tools, fixture identity, bounded capture and final cgroup
  emptiness into one evidence document, and keeps failure selection sticky
  over cleanup. Absent provisioning is a failure, never a skip: unmet or
  unobservable preconditions, still-ignored tests, an unmatched filter and a
  narrowed selection are each rejected, and `--self-test` drives that logic
  with synthetic inputs on any host. **The gate itself has never been
  executed**; no provisioned Linux x86-64 host exists, no completion row
  moves, and the private provisioner stays out of every ordinary CLI route.

- Added the SEG-02 explicit AgentDefinition association bridge. A bounded,
  stable-ID-ordered set of exact compiler-admitted definition/graph/profile
  bundles can populate the existing Canonical Workspace AgentDefinitions node
  for one exact Project revision and flows into ProgramRoot automatically.
  Default empty derivation remains byte-compatible; the new route explicitly
  does not claim `.spx` Agent syntax, intrinsic Project ownership, execution,
  or authority. Its three focused Workspace-harness cases pass locally.

- Added the SEG-02 ProgramRoot v1 foundation as a small segmented,
  content-addressed projection of Canonical Semantic Workspace Revision v1.
  Nine independently digested descriptors bind the existing typed node bytes,
  while DeploymentRoot, InstanceRoot, and EvidenceRoot remain typed unbound
  placeholders. Existing canonical workspace, Project, Image, and Graph bytes
  and identities are unchanged. The 33-case combined focused gate and strict
  all-target clippy pass locally.

- Added the Project-v13 native C11 HTTPS lane. Generated commands link through
  a narrow libcurl route, embed a pinned 146-certificate Mozilla trust bundle,
  require hostname/certificate validation with TLS 1.2 or 1.3, negotiate
  HTTP/2 with HTTP/1.1 fallback, bound redirects/connections/headers/body and
  time, suppress ambient proxies, canonicalize the complete response, and
  settle before publication. A real encrypted loopback gate and an opt-in
  public-PKI smoke exercise the generated executable.

- Added a locked Project-v13 HTTPS browser fixture and provisioned Chromium CI
  gate. It executes the real generated npm/Wasm package, verifies exact
  fixture-v3 output, one-shot invocation and tampered-Wasm rejection, and
  proves every browser request stays on the loopback harness origin.

- Added a descriptor-derived safe C++17 adapter for Project-v9 flat owned
  records. Its thread-bound noncopyable client preflights borrowed inputs,
  authenticates private carrier values, copies and settles the sole byte
  handle, closes the provider context, and only then returns a value-only C++
  record. A real separately compiled C11 provider and C++17 consumer execute at
  O0/O2. The C header now preserves its C11 static-array minimum while using
  C++-legal syntax when included from C++.

- Added `std.data.json`, the first JSON facility a SEMAPRAX program can call.
  [Bounded JSON Scanner v1](docs/BOUNDED-JSON-SCANNER-V1.md) specifies a pure,
  allocation-free JSON string-token scanner over `borrow Slice<u8>`:
  whitespace skipping, escape classification, `\uXXXX` code-unit decoding,
  strict surrogate-pair rules that reject a lone or unpaired surrogate, RFC
  8259 control-byte rejection, and the byte offset of the first rejection
  carried in the same `usize` result. Number and literal tokens, structural
  document validation, UTF-8 validation, decoded strings, an owned document
  tree, and a writer stay Missing: the `SPX-G171` workspace-graph pre-bound
  admits roughly 4.7 KiB of library source for a package of this density, and
  rejects a consumer that links two such packages, so the remaining scope
  needs that bound raised rather than more library code.

- Added invocation-owned HTTPS work to the bounded structured-task runtime.
  Providers now settle exactly once across success, HTTP failure,
  cancellation, panic, deadline expiry, and registration rejection; results
  publish only after settlement, while started blocking I/O drains and late
  responses are discarded.

- Added authored Universal Semantic Query v1 checked-fact projections for one
  expression's ownership/loan facts and for direct retained-HIR declaration
  consumers. Both are exact revision-bound canonical requests with replay,
  paging/walk/output bounds, and explicit static-analysis and export-visibility
  nonclaims; the focused evidence passes locally.

- Extended Universal Semantic Transaction v1 with typed `AddDeclaration`.
  It authenticates the exact anchor-module path, source digest, and ordered
  declaration identities, rejects Project-wide identity reuse, delegates the
  closed function/record/variant constructor to Project Candidate, and proves
  one source insertion with unrelated bytes preserved. The read-only
  `change preview add-declaration` adapter and focused regression evidence pass
  locally.

- Added the Project-v13 HTTPS Core-Wasm and npm lanes. The new replayable
  `semaprax.project-npm-build.v12` package authenticates one
  `spx_https_get_v1` import, a distinct HTTP status marker, owned response
  carriers, fixture-v3 authority, and success-only output; the generated
  package executes the committed HTTPS project under Node without sockets.

- Added frozen Project Manifest v13 with the exact `https-command-io.v1`
  profile and `network.http` authority. Its authenticated `network-run` route
  replays fixture v3, while Project v12 and all prior manifest bytes remain
  unchanged.

- Repaired the VS Code Extension Host inventory and widened its scenario. The
  host test asserted exactly 28 contributed commands while the manifest
  contributes 37, so a provisioned run failed before its workflow. The
  assertion is now the exact 37-command inventory in manifest order, every
  contributed command must be registered, no registered `semaprax.` command may
  be undeclared, and the forbidden authority-bearing list is checked against
  both contribution and registration. The scenario additionally covers
  check-on-save positions past a supplementary character, retention of previous
  diagnostics across an unclassifiable run, project-routed navigation across all
  three calculator sources, and the dirty-buffer and project-rename refusals.
  The provisioned runner's node-controller inventory, recorded inputs, and
  command count were updated to match. The Extension Host gate itself was not
  run for this change: no Visual Studio Code product is installed here.

- Routed VS Code declaration navigation, callers, code lenses, and ownership
  through the project that owns the saved file, resolved exactly as
  check-on-save resolves its subject. A module with `use` imports has no
  standalone meaning (`SPX-G172`), so those commands previously failed on every
  importing file, including the shipped calculator project. The
  `semaprax.project-query.v1` result is parsed with its per-match `path` and
  `source_revision`, matches outside the project root are dropped, and a
  selection opens the authenticated file the match was found in. Safe rename
  reports that a project-owned file belongs to the saved-source session's
  replay-checked typed intent rather than to a standalone patch, and the
  module-only `doc` and `graph` routes name their boundary.

- Made VS Code MCP frame assembly linear in received bytes. The receive path
  concatenated the whole retained response with every incoming chunk and
  rescanned it from byte zero, so a legal response fragmented into 1 KiB pieces
  copied about 2.1 GB for 2 MiB received. Retained fragments are now counted for
  the cap check and copied once into the frame they complete. The byte cap,
  strict UTF-8, CR rejection, response-identity validation, serial request
  semantics and terminal failure are unchanged.

- Fixed VS Code editor ranges mixing three coordinate systems. The compiler's
  UTF-8 byte spans are now translated against the exact saved source into
  zero-based UTF-16 positions that may cross lines, through one mapper
  (`editors/vscode/positions.js`) shared by diagnostics, declaration
  navigation, and code lenses. Torn, reversed, and out-of-range offsets fall
  back to the reported line and column instead of underlining the wrong text,
  and a document changed while the compiler ran receives no positions at all.

- Fixed the VS Code check-on-save adapter reporting a clean project from
  output it could not read. `check --json` output is now classified into
  diagnostics, the verified record, and malformed lines, and the exit status is
  validated against them; a killed child, a foreign status, an unparsed line, an
  error with status 0, or a verified record with status 1 is a check failure
  that retains the previously published diagnostics instead of clearing them.
- Made the `Release gate` CI aggregate fail closed. It ran under
  `if: ${{ success() }}`, which skips the job whenever a blocker did not
  succeed, and GitHub scores a skipped check run as a satisfied required status
  check. It now always runs and asserts every `needs` result through
  `scripts/ci-required-checks.py`, rejecting failed, skipped, cancelled,
  malformed, vacuously empty, and foreign-commit inputs; a local test drives
  those cases and a second derives the blocker inventory from the workflow so a
  new job cannot escape the aggregate. Added
  [Required CI checks v1](docs/CI-REQUIRED-CHECKS-V1.md) recording the observed
  unprotected `main`, the branch-scope, bypass and recovery policy, and the
  exact ruleset request. The ruleset is a proposal: no repository setting,
  ruleset, membership, credential or branch permission was changed, and no
  required check is in force.
- Added Persistent Semantic Workspace Service MCP v1 through
  `semaprax service <project> --mcp`. Its closed seven-tool MCP catalogue exposes
  protocol/status, universal, retained-index, and bounded history queries,
  transaction validation, and caller-owned refresh through one process-retained
  service generation.
  Startup is the only host-path boundary; MCP tools add no authority and frozen
  Project Agent Transport v5 bytes and MCP catalogue remain unchanged.
- Added Persistent Semantic Workspace Service Transport v1 and the
  `semaprax service <project>` adapter. One authenticated Project and one
  incremental semantic service remain alive across bounded JSON-RPC-lines
  universal-query, retained-index-query, transaction-validation, and
  caller-owned refresh requests; failed or stale refresh rolls back before the
  in-memory generation/cache/index CAS. Four focused Workspace-harness cases
  pass locally.
  This is a single-client local stdio process, not MCP/LSP, a socket, daemon,
  durable/shared state, source writer, execution service, or authority broker;
  frozen Project Agent Transport v5 remains separate and unchanged.
- Extended Universal Semantic Transaction v1 with typed whole-function
  `ReplaceBlock`. It binds an exact old source block, delegates the replacement
  expression to complete ProjectCandidate validation, proves byte-identical
  source outside the selected span, and exact-replays the ordinary transaction
  artifacts without commit authority. The focused transaction/composition
  selection passes 10 cases locally; nested expression replacement,
  multi-operation transactions, and ReplaceBlock composition remain open.
- Added refresh-atomic retained semantic-service indexes for tests covering a
  stable declaration and functions that can reach a named effect. Canonical,
  revision-bound query/results are bounded, deterministic, replayable, and
  available through both the service core and `workspace/index-query`.
  Persistent-core focused evidence passes five cases locally.
- Extended `semaprax review` with the closed Project form
  `review <project> <transaction.json> [--evidence]`. Default output is the
  exact concise semantic review; evidence is displayed only when requested.
  The existing source-patch form remains unchanged, no files are written, and
  the focused three-case CLI gate passes locally.

- Fixed the macOS held-Git process boundary to preseed CoreFoundation's
  user-text-encoding key with the process UID and fixed encoding fields. This
  prevents CoreFoundation from reading the user-home encoding file or rewriting
  the child environment, while the exact environment assertion remains closed.

- Added Signed Minimum Literals v1: `-9223372036854775808` and
  `-2147483648i32` are ordinary literals in expressions and match patterns, so
  boundary constants no longer need a `-MAX - 1` workaround. The magnitude
  survives tokenization as its own token and is claimed only by a directly
  applied unary `-`, so tokenization stays context-free and subtraction is
  unchanged; the bare magnitude, a parenthesized one, and `MIN - 1` all keep
  the stable located `SPX-P003` rejection. `-MIN` and `MIN / -1` still select
  checked arithmetic failures, and the native C11 backend now spells both
  signed minimums as a negated maximum less one so no C literal names an
  unrepresentable magnitude.
- Fixed `run <file> --json` publishing human diagnostics on stderr when its
  preliminary load or verification failed. Parse errors, unreadable inputs, and
  type/effect/ownership failures now emit the same diagnostic records on stdout
  that `check --json` does, including for the bounded stdout profile. Human
  mode and every execution envelope are unchanged.

- Added `semaprax.network-fixture.v3` as an ordered, bounded HTTPS
  request/response replay carrier. V1 and v2 reject the new member, URL or
  response mismatches do not consume queue entries, and hosted `https_get`
  conformance now uses the serialized carrier shared with generated lanes.
- Added Installed Fix Plan v1. `semaprax fix --plan` returns the exact bounded,
  version-bound one-operation installed catalog, while `semaprax fix <file>
  assign-function-id <automatic-function-id> --plan` wraps the existing
  source-authenticated `SPX-S103` Diagnostic Repair discovery in a canonical,
  replayable plan. Five focused semantic-harness cases pass locally. Planning
  does not select a persistent ID, instantiate or apply a patch, write source,
  rank repairs, or grant host/publication
  authority; existing `repairs`, `repair`, and Diagnostic Repair bytes remain
  unchanged.

- Admitted a bounded internal concrete generic owned-byte record slice. Exact
  authored instances such as `Pair<Bytes, bool>` now substitute fields through
  source verification, HIR facts, cleanup inventory and replay, interpreter,
  Native64 C11, and Wasm32 lowering. Focused local evidence covers borrow then
  own, repeated success, and failure after owner creation across interpreter,
  C11 `-O0`/`-O2`, and Node/Core-Wasm; stable diagnostics keep nested generic,
  class, variant, and non-Copy record shapes closed. This record slice does not
  authorize prelude carriers; exact `Result<Bytes, Bytes>` support was added
  later under the owned-variant contract. It does not expose a Project, C,
  Rust, WIT, Component, or package ABI.
- Named the exact `Option<Bytes>` and `Result<Bytes, i64>` tags in the public
  Project-v8 C11 header. A separately compiled C consumer now executes all four
  cases at O0/O2, proves inactive cases grant no handle authority, and copies,
  drops, and stale-rejects each active byte handle before context closure.
- Exposed the shared descriptor-derived C11 provider header for Project-v10
  owned UTF-8. A separately compiled consumer links against the actual provider
  at O0/O2 and copies, drops, and closes an exact-length result containing both
  embedded NUL and multibyte UTF-8, without exposing native String layout.
- Added Installed Diagnostics v1: an offline build-time scan embeds the exact
  static `SPX-*` token inventory from compiler and workspace-member Rust
  sources while separately reporting unresolved dynamic diagnostic
  constructor sites. Authority-free library constructors expose bounded,
  canonical, compiler-version-bound catalogue and per-code explanation
  artifacts with exact replay; `semaprax explain` prints the exact concise or
  JSON explanation. Five focused projections-harness cases pass locally.
  Static presence is not runtime reachability, message or repair inference,
  binary attestation, or a stable cross-version
  registry, and legacy diagnostic bytes remain unchanged.
- Added a descriptor-derived C11 header for the Project-v11 nested
  owned-record provider. Its fixed-width leaf carrier preserves full
  descriptor occurrence order without exposing native record layout. A
  separate C consumer links and runs at O0/O2, copies and settles two distinct
  byte owners, rejects both duplicate drops, and closes their shared context.
- Added a descriptor-derived low-level C11 header for the Project-v9 flat
  owned-record provider. It publishes fixed-width carrier field counts,
  ordinals and kinds without exposing native record layout. A separate C
  consumer compiles, links and runs with the actual provider at O0/O2 while
  checking poison preservation, scalar decoding, byte copy/drop, stale-handle
  rejection, and context closure.
- Added source-level `https_get` through an explicit `network.http` capability,
  a closed `semaprax.http.v1` status domain, canonical bytes consumable by
  `std.http`, and a reusable authenticated HTTP/1.1/2 host provider; added
  `net_tls_accept` for source-controlled server-side TLS without changing the
  existing network status domains or prior HIR cache tags.
- Added a pure C11 consumer gate for the authenticated Project-v8 owned-data
  package. The generated provider and a translation unit using only the public
  C header compile separately, link, and execute at O0/O2 while checking
  invalid-bool output poison, owned-byte copy/drop, stale-handle rejection, and
  context closure. This establishes a local linkable C ABI slice without
  promoting Objective-C, cross-platform support, distribution, or compatibility.
- Added the locally exercised Universal Semantic Transaction Composition v1
  core. It derives a bounded canonical workspace structural diff, rebases one
  validated display rename onto an exact independently admitted revision, and
  merges two distinct-target sibling renames in an explicit order through the
  existing Project Candidate conflict and replay machinery. The five focused
  integration cases pass locally. Four focused Workspace-harness cases also
  prove that the read-only CLI forms print the exact core structural-diff,
  rebase, and merge reports; no general multi-operation
  transaction, behavioral equivalence, source commit, transport, or authority
  is claimed, and all Semantic Transaction v1 bytes remain unchanged.
- Added Installed Agent Guidance v1: six deterministic, version-matched,
  authority-free skill documents are available through `skills get`, and
  `query --capabilities` reports the exact installed five-operation Universal
  Semantic Query catalogue with no host grants. Core and CLI return identical
  canonical, bounded, digest-bound artifacts assembled only from embedded
  compiler resources. The focused projections integration gate passes 5/5;
  no binary attestation, live discovery, skill execution,
  host authority, registry, network, MCP/LSP, or legacy-query change is claimed.
- Added exact `semaprax help diagnostic <SPX-code>` lookup and the bounded
  `semaprax help diagnostic codes` inventory. A generated JSON companion keeps
  the CLI response identical in meaning to the compiler-checked quick
  reference's correction table, and the documentation gate now requires every
  marked failing example to have indexed help. The guarded `SPX-T208` answer
  is 111 bytes and 32 lexical units versus 2,513 bytes and 916 units for the
  complete diagnostic index.
- Added the locally exercised Universal Semantic Workflow CLI v1 read-only
  adapter. Five Project-only `query` subcommands print exact
  Universal Semantic Query results, while `change preview rename-display-name`
  prints the exact Universal Semantic Transaction result or evidence. Each
  one-shot invocation retains and finally rechecks one authenticated Project;
  no source write, commit, persistent transport, or MCP/LSP route is added, and
  frozen Project Agent Transport v5 remains unchanged. The five focused
  integration cases pass locally.
- Added the authority-free, transport-neutral Universal Semantic Query v1
  core. Five exact canonical, workspace-revision-bound operations cover bounded
  declaration paging, symbol, context, impact, and truthful transaction
  eligibility; results bind Project, image, canonical component, payload, and
  request identities and support fresh exact replay. The six focused integration
  regressions pass locally. No wire, CLI, MCP, LSP, mutation,
  publication, or frozen Project Agent Transport v5 change is claimed.
- Added exact `semaprax help language <topic>` lookup and the bounded
  `semaprax help language topics` selector list. An installed compiler can now
  return one compiler-checked section of the agent quick reference without
  transferring the whole card; every topic is guarded at more than five times
  smaller in both bytes and repository lexical units. The `scalars` result is
  793 bytes and 296 units versus 26,140 bytes and 7,418 units for the full card.
- Added a hosted Network Services v1 extension with Rustls-authenticated TLS
  clients, explicit listener/accept lifecycle, deterministic fixture v2, five
  effect-gated source operations, and a bounded real structured-task runtime.
- Restored the frozen legacy Project-v3 Wasm byte projection by keeping the
  data-export profile's unused `spx_contract_fail` import at its historical
  void signature. Data exports continue to publish typed arithmetic, contract,
  and byte-range failures through status globals; the ordinary entry wrapper
  retains its status-carrying failure import. The byte-capacity unit module now
  names its test submodule path explicitly so both its library owner and the
  consolidated cleanup harness remain resolvable by `cargo fmt --all`.
- Added an explicit reusable native-host HTTPS client with bounded redirects,
  keep-alive pooling, HTTP/1.1 and HTTP/2 negotiation, stable typed responses,
  body limits, and an opt-in public-PKI smoke; the TCP provider can now accept
  server-side TLS with caller-installed Rustls certificate policy.
- Added the developer-preview `network-command-io.v1` Project v12 profile,
  native and deterministic fixture-only npm/Web build lanes, the bounded
  `semaprax network-run --fixture` command, and a committed HTTP Project
  fixture. Browser and npm packages receive no ambient or real socket
  authority.
- Added Graph v32/v33 for exact composition of owned-variant conditional
  cleanup with unprojected or stable-field-projected Shared Loan Plan facts.
  Semantic Workspace now preserves those source schemas, unknown spellings and
  evidence flows remain closed, and the formerly ignored checked-HIR cache
  regression executes cold/warm Graph v32 accounting and replay.
- Added scoped `semaprax help shapes <kind|stable-id|path#stable-id>` backed by
  a generated JSON companion to the unchanged Markdown catalog. Exact IDs can
  be source-disambiguated, and a kind returns its smallest canonical exemplar
  instead of every declaration. The guarded `calculator.add` result is 114
  bytes and 33 lexical units versus 22,888 bytes and 7,571 units for the full
  catalog, while every kind exemplar stays within 512 bytes and 128 units.
- Added the authority-free, transport-neutral Persistent Incremental Semantic
  Workspace Service v1 core. A process can retain one immutable Project,
  Canonical Semantic Workspace Revision, Semantic Workspace Image, and semantic
  cache generation; serve revision-bound bounded snapshot queries; stage a
  complete source-exact incremental successor; and install it through one
  expected-current in-memory generation/cache compare-and-swap. Transaction
  validation returns Universal Semantic Transaction artifacts without adopting
  their candidate. The three focused lifecycle regressions pass locally; no
  wire, CLI, MCP, LSP, disk persistence, build, execution, commit, publication,
  or broad operation-algebra claim is added.
- Corrected the pathless public C-artifact projection after entry and public
  target closures were separated: native inspection now emits the independently
  admitted entry-plus-export program, so unsupported owned exports remain
  explicit header exclusions instead of failing because they are absent from
  the executable entry-only closure. Native useful-data, language-I/O, and
  line-I/O command products likewise emit that public closure so the
  manifest-selected command and its exact permits remain present. Entry
  execution semantics remain unchanged.
- Admitted explicit nongeneric resource-free record and variant type imports
  containing owned `Bytes` in owned Project profiles. Stable-ID HIR and cleanup
  plans now survive that module boundary, and an owning nominal function can
  move with one exact type import; imported callables exposing owned nominal
  arguments, borrowed storage, resources, generics, cycles, runtime execution,
  and public carrier widening remain closed. Promoted the focused cleanup
  dependency image/transport corpus into the ordinary suite.
- Promoted the focused nominal record/variant rename regressions into the
  ordinary candidate suite after correcting an invalid shadowed pattern
  fixture; the corpus now executes owning and generic nominal renames, stable
  member identities, immutable rejection, recovery, conservative rebase, and
  the existing transport surface; runtime and hosted gates remain unrun.
- Hardened `std.http.status_code` so an HTTP/1.x status code is accepted only
  when the required space before the reason phrase is present; truncated lines
  such as `HTTP/1.1 299` now return `-1` consistently on the interpreter,
  native C11, and Core Wasm lanes.
- Added `semaprax help shapes`, which prints a generated language shapes
  catalog: every declaration of every committed example with its `@id` and
  canonical header, rendered through the `semaprax doc` model and pinned by
  the projections harness, so the bundled reference of admitted shapes is
  derived from the graph rather than hand-written.
- The VS Code adapter adds `Safe Rename by Stable ID` (authors the semantic
  rename patch, shows `impact`, applies through the replay-checked `patch`
  route), `Show Cleanup Plan` (the module graph's canonical cleanup plan for a
  function), and `Run Agent Transcript` (trace, evidence, or receipt of a
  scripted `agent run`), all bounded like check-on-save.
- `semaprax doctor` is now admitted by the standalone compiler: the pure
  offline-profile admission and version-policy module moved from the private
  toolchain into the root crate (`src/doctor.rs`), so both binaries print the
  same report and the guided help pages are identical; only the settled
  provisioner-observation renderer remains in the toolchain, and only
  `build --target rust` still needs the private host.
- Added exact offline `semaprax help library <module|name|stable-id>` lookup,
  returning only the generated dependency row, required profile, signature,
  effects, and contracts while preserving the full catalog bytes. The guarded
  `std.core.compare` lookup stays within 512 bytes and 128 lexical units and is
  more than 50 times smaller than the 22,076-byte, 6,662-unit catalog in both
  measures.
- The VS Code adapter adds `Show Ownership, Contracts, and Effects` (the
  compiler's bounded `context` facets for a chosen callable) and `Inspect Agent
  Definition` (`agent inspect` over the saved AgentDefinition v1 file), both
  bounded like check-on-save and covered by `test/navigation.test.js`.
- Added `semaprax agent run <definition.json> <task.json> <transcript.json>
  [--evidence|--trace]` and `semaprax agent replay ... <evidence.json>`: a
  scripted transcript of provider responses and tool results drives the
  bounded Agent Runtime v1 through the definition's derived profile with no
  transport, clock, or tool authority, so runs are deterministic and a replay
  proves an evidence capsule byte for byte (`SPX-V221` malformed transcript,
  `SPX-V222` replay mismatch). `resume` and `reconcile` stay unadmitted.
- Added the bounded, authority-free Universal Semantic Transaction v1 kernel
  over Canonical Semantic Workspace Revision v1, with one typed
  `RenameDisplayName` operation, exact base/old-name preconditions,
  deterministic intent/impact/review/result/evidence, fresh exact replay, and
  a locally passed focused Project-candidate gate. The additive slice does not
  alter legacy Project, workspace, Image, Semantic Change, or Candidate bytes.
- The bundled standard-library catalog (`semaprax help library`,
  `std/catalog.json`) is now rendered from the `semaprax doc` documentation
  model, with every signature cross-checked against the source text and each
  declaration's leading comments carried as its description.
- Added `semaprax add <dir>|semaprax.toml <package> <range>`, which appends
  one byte-sorted `[dependencies]` row to a Package Manifest v1 table manifest
  and rewrites it canonically only after the result re-parses (`SPX-J127` for
  frozen layouts and duplicates), and `semaprax fetch <cache-dir>
  <subject.json>...`, which replays Subject-v3 envelopes and files them into
  the resolver's content-addressed cache by digest with one receipt line
  (`SPX-J128` on tampering or collisions), with no registry or network access.
- The VS Code adapter navigates by meaning: `Go to Declaration by Stable ID`,
  `Show Callers of a Declaration`, and `Show Module Documentation` run the
  selected compiler's read-only `query --json` and `doc` over the saved active
  file, and code lenses show each declaration's `@id`, effects, and contract
  counts (`semaprax.codeLens`). The `doc` and `query` JSON projections now
  carry each declaration's and member's `location`.
- Fixed Project owned-API target preparation to retain a distinct,
  already-admitted entry-plus-export HIR closure without changing entry-only
  execution or cleanup semantics, and updated both typed-expression schema
  gates for the two newly admitted numeric-to-String operation alternatives.
- Updated cleanup and protocol regression fixtures for aggregate-equality
  rejection, stable-ID native contract details, and the precise scalar-profile
  signature diagnostic while preserving owned-result and lazy-temporary
  cleanup coverage.
- Kept the freestanding C profile libc-free after native contract details
  gained argument rendering by replacing hosted formatting with a bounded
  byte copy and eliding per-call formatting, refreshed the affected native
  known answers, and made the depth-512 HIR oracle independent of the parser's
  depth-128 source admission boundary.
- Added the locally exercised Canonical Semantic Workspace Revision v1
  foundation: one immutable authority-free object derived from an admitted
  Project, with nine typed node projections, distinct semantic, source
  projection, manifest, and dependency-closure digests, one composite revision,
  and exact fresh replay. Existing Project, managed Workspace, and Semantic
  Workspace Image v1 schemas, bytes, and revision identities remain unchanged;
  universal transactions, full semantic coverage, persistent service, `.spx`
  agent syntax, and publication authority remain separate work.
- Added Bounded Language Network I/O v1: six compiler-owned, effect-gated TCP
  client operations (`net_connect`, `net_send`, owned `net_recv`,
  transcript-streaming `net_stream_stdout`, bounded-readiness `net_wait`,
  `net_close`) with the closed `semaprax.network.v1` status domain, a
  `NetworkV1` operation profile, invocation-scoped handles, a deterministic
  `semaprax.network-fixture.v1` provider, a real `TcpNetworkProvider` for the
  hosted interpreter seam, native C11 POSIX/Winsock lowering, and Core Wasm
  closed `env` imports with fixture injection; plus pure `std.net`,
  `std.http`, and `std.async` helper packages and the `net_http_get` example.
- Fixed the native C11 borrowed-view context extension: the `call_depth`
  field added to `spx_context` had silently detached the text anchors that
  splice in `borrowed_str_depth`, so every native program with a
  `borrow Slice<u8>` or `borrow str` parameter failed to compile; the anchors
  now target the current struct and the emitter asserts that they matched.
- Added `semaprax query <file|project> [filters] [--json]`, a read-only
  declaration search over a checked module or every authenticated Project
  source with `--kind`, `--name`, `--id`, `--effect`, `--calls`, and
  `--called-by` filters. Project results name owning paths and exact revisions,
  and use the retained semantic graph for cross-file call predicates; unknown
  kinds or identities fail closed with `SPX-V211`/`SPX-V212`.
- `semaprax context <file|project> <stable-id>` now accepts a Project directory
  or manifest and renders a compact authenticated, bounded cross-file context
  without requiring agents to discover and reopen one source. The calculator
  gate caps it at 2 KiB, 600 lexical units, and one sixth of the full graph.
- Added the `semaprax package report|lock|resolve` namespace, each subcommand
  exactly its long-form offline package route.
- Split CLI option parsing and single-file execution/reporting out of the
  command dispatcher, bringing `src/cli_driver.rs` below the module-size limit
  while retaining the moved surfaces in the source-locked doctor contract.
- Added `semaprax verify`, one verb for every independent evidence verifier:
  the capsule's `schema` selects the owning route (semantic patch evidence
  v1/v2, workspace patch evidence, semantic workspace change, structural
  change, and operations evidence, agent graph bundles, and project images)
  and the receipt is that route's own bytes; unrecognized or unreadable
  capsules fail closed with `SPX-V201`/`SPX-V202` before any verifier runs.
- Added `semaprax agent inspect <definition.json> [--profile]`, which compiles
  a canonical AgentDefinition v1 and prints its AgentGraph v1 or its Agent
  Runtime Profile v1 projection; the other lifecycle verbs stay unadmitted.
  The guided help gains an `Agents` group and lists `verify` under `Change by
  meaning`, with shapes shortened to hold the 2048-byte bound.
- Added `semaprax doc <file> [--json]`, the documentation projection of one
  checked module: a Markdown page or one `semaprax.doc.v1` document of every
  declaration's identity, canonical signature, ownership modes, effects,
  contracts, members, and leading `//` comments, bound to the graph revision.
  The projections harness proves the page and `semaprax graph` name the same
  declarations at the same revision on every committed example. The guided
  help lists it under `Inspect meaning`; several guide summaries were
  shortened to keep both capability pages under the 2048-byte bound.
- The canonical graph-operational agent workflow now uses compact candidate
  source-review, function-summary, and impact-summary projections while full
  candidate and semantic-delta replay stays inside the verifier. Its regression
  rejects the older full-report routes and enforces aggregate protocol and
  review-material byte/lexical-unit ceilings, preventing silent context-cost
  regressions in the fixed twelve-step application change. Immutable review
  data is transferred once and reused across the expected conflict; recovery
  replay proves the candidate and source review stayed exact without two
  duplicate protocol responses.
- Project-link diagnostics now name and locate the exact entry, test, or
  provider module responsible for missing or invalid `main` declarations and
  distinguish capability exclusions from declaration-shape exclusions.
- CLI and parser diagnostic gaps now retain stable codes and actionable source
  anchors: missing `fmt` inputs use `SPX-I001`/`SPX-J102`, unknown `context`
  symbols use `SPX-G404`, bare identifier statements point at their token,
  UTF-8 BOMs name their removal, and semantic-review patch decoding shares the
  ordinary `SPX-I202` wording.
- Improved newcomer diagnostics: statement-position `if` failures now name
  the mandatory `else` and discard form, immutable parameters show the
  mutable-copy repair, and unknown bundled standard-library functions name
  their manifest dependency and offline catalog route.
- Added reserved `string_from_i64` and `string_from_usize` operations with
  canonical decimal spelling across the interpreter, native C11, and Core
  Wasm lanes, allowing computed integers to be printed without handwritten
  digit tables.
- Malformed three-token help requests now identify the unexpected extra
  operand instead of misreporting `help` as an unknown command. CLI report and
  analysis option parsers also live in a bounded driver submodule, keeping the
  shared dispatcher comfortably below its recorded module-size cap.
- Build target errors now use input- and toolchain-specific catalogs; scoped
  help and the CLI guide document the Web-compatible `wasm` alias, `-o` /
  `--output`, target and destination defaults, and structured `build --json`
  results. Profile Web collisions report Web-specific `SPX-I307`, concurrent
  project native builds have one create-new winner, and command-profile
  `run` output explains that it executes the entry while built adapters invoke
  the manifest command.
- Single-file native and Web/Wasm builds now require fresh destinations.
  Native output is reserved before compiler invocation and Web output uses an
  atomic create-new directory, so existing sources/artifacts and concurrent
  winners are never overwritten or merged; invalid parents report `SPX-I301`
  and existing destinations report `SPX-I307`.
- Native contract-failure stderr now includes the canonical clause, persistent
  function identity, and declaration-ordered observed arguments, matching the
  interpreter's human repair detail while preserving the normalized status
  and exit code.
- Reference-interpreter frames now use indexed binding slots instead of
  reverse linear scans. Interned `ValueId` handles also make executed `let`
  binding insertion allocation-free after HIR construction; scalar reads keep
  their existing by-value copy path. The runtime loop is retained in the
  Criterion interpreter benchmark as a regression gate.
- Single-file `semaprax run` now executes `app.main` through the bounded
  reference interpreter, accepts `--json`, `--max-steps`, and `--max-bytes`,
  and automatically admits the exact bounded stdout-transcript profile. The
  former generated C11 behavior remains available explicitly as `--native`.
- Generated native executables now guard the same 256-frame call-depth bound
  used by the reference interpreter. Deep and mutual recursion return the
  deterministic `semaprax.runtime.v1/1` capacity outcome with visible stderr
  and exit 73 instead of terminating through an empty-stderr stack signal.
- Web packages now preserve semantic status domains for byte-range failures
  and checked i32, u8, and usize arithmetic. Generated JavaScript exposes the
  same frozen `{schema, domain_id, code}` observation for these failures as
  the interpreter and native lanes instead of mislabeling or bare trapping.
- Native builds now accept legal scalar self-comparisons such as `x == x`
  under the generated C warning policy, including the idiomatic floating-point
  NaN test shape, while retaining `-Werror` for actionable generator warnings.
- Fixed right-nested i32 arithmetic in the scalar Core-Wasm emitter by keeping
  the outer widened operand on the Wasm value stack until the nested operand
  finishes. Nested literal and function-call expressions now match native and
  interpreter results at multiple depths.
- Fixed the scalar Core-Wasm local layout so i32, u8, and usize arithmetic
  scratch locals follow function parameters instead of aliasing parameters or
  user `let` bindings. Parameterized narrow-integer programs now validate and
  agree with the reference interpreter.
- The CLI now rejects single-file semantic-patch no-ops and read-only sources
  before staging, admits Context byte budgets only from the viable 2048-byte
  envelope floor, and refuses `fmt` source, manifest, or project-directory
  symlink/reparse aliases with `SPX-J102`.

- Cleanup replay now validates long scalar checked-status sequences through
  bounded status-source/edge/exit summaries instead of cloning every failed
  path's successful prefix, eliminating quadratic replay memory and preflight
  rejection for large straight-line functions.

- Cleanup replay now recognizes decision-only CFGs with no cleanup state and
  validates them structurally without enumerating every lazy-boolean outcome,
  so ordinary long `&&`/`||` chains no longer hit the path budget.

- Source verification now skips lazy-branch snapshots for ordinary binary
  operators, tracks whether a scope has local borrows before liveness work,
  and indexes declared record fields once, removing quadratic rescans from
  wide scalar blocks and record literals.

- Formatter capacity accounting now measures all expression-subtree lengths
  during one canonical traversal instead of re-rendering every subtree, making
  revision hashing linear in expression size while preserving exact bytes.

- Cleanup replay's preflight now accounts for every constructor-field
  continuation, so wide record and variant literals no longer exhaust an
  underestimated per-function skeleton budget.

- Corrected the installed language card: `while` repetition is controlled by
  the re-evaluated condition, while the required body tail is discarded; the
  card now names the Copy-scalar and aggregate restrictions behind `SPX-T252`.
- Misspelled variant constructors and patterns now suggest the nearest unique
  case and preserve the nominal type after a bad constructor, suppressing the
  downstream unknown-binding and incompatible-match cascade.
- String ordering now emits only `SPX-T250`, without a duplicate numeric
  `SPX-T208`; aggregate equality in contracts now fails at the clause with
  located `SPX-T207` and scalar-field/match guidance before backend lowering.

- Nominal aggregate-valued `match` arms now fail during source verification
  with a located `SPX-T258` and an `if`/scalar-extraction remedy. `check`,
  native, and Wasm agree before unsupported record/variant lowering begins.

- Added a deterministic 128-level source-nesting limit. Deep balanced or
  truncated delimiters, unary chains, and expression trees now fail with a
  located `SPX-P207` and extraction help instead of overflowing the Rust
  runtime stack in front-end commands.

- Empty function identities now fail at source verification with located
  `SPX-S102` suffix guidance, and the 4,096-function byte-data capacity limit
  uses located `SPX-T270` with the bound and a module-splitting remedy instead
  of an unlocated internal replay diagnostic.

- `semaprax check` now resolves and validates HIR, cleanup plans, and replay
  budgets after source verification, matching the verdict used by `graph`,
  `run`, and both build targets instead of accepting backend-invalid source.

- Agent Context v2 now projects `while` statements in modern byte-data
  function bodies, so every declaration in `examples/text_analytics.spx` is
  available through the bounded context route when the full graph succeeds.

- Pinned source-verifier rejection of unsuffixed `i64` literals mixed with
  `usize`, `u8`, or `i32` arithmetic. `SPX-T208` now has explicit regression
  coverage for the suffix help before HIR or a backend can observe the input.

- Rejected a trailing semicolon after a block's value with the existing
  `SPX-P106` expression-statement diagnostic. Canonical formatting no longer
  accepts and silently removes that source token.
- Offline language/library help now shows the compiler-bundled dependency
  route and each `std.*` package's required consumer profile. `semaprax new`
  writes the extensible table scaffold and the calculator demonstrates a
  stable-ID import from `src/core.spx`. Table-manifest structural diagnostics
  report independent failures together and point to both scaffold routes.

- Project command operands now accept shell-natural `.` and `..` spellings,
  including `--manifest-path`, consistently across check, run, test, lock,
  build, and new-project verification. Manifest-declared source paths retain
  their strict no-alias rule.

- Scalar Project v1 now retains module-local record declarations through HIR
  replay, while aggregate function boundaries fail at their declaration with
  actionable `SPX-G174` guidance. The language card and generated project
  agent guide now state that boundary explicitly.

- Workspace declaration replay now retains classes as `Class` rather than
  `Record`, includes their owned methods in the independent fact map, and names
  the first differing stable identity in genuine `SPX-G173` disagreements.
  Class-bearing projects can therefore reach their ordinary execution lanes.

- Source byte-data capacity verification borrows the ordinary-function index
  instead of cloning its full `BTreeMap` once per function, and rejects the
  4,096-function bound at the start of declaration verification with the first
  excess declaration's source span.

- Canonical formatting now emits comment hooks for variant cases, variant
  payload fields, resource lifecycle items, and their closing braces. Comments
  in those bodies survive exactly once and formatting is a fixed point.

- `semaprax patch` rejects every surplus positional argument or unknown option
  with usage status 2 before reading or rewriting the source, matching the
  strict `impact` and `review` command grammars.

- `fmt --check` reports the first differing line and documents compact
  single-line `match` projection; `resolve` validates its target before
  dependency availability, and `new .` now explains that an explicit project
  name is required.
- CLI success and usage surfaces are now consistent for automation: successful
  `check --json` emits a verified envelope, `fmt --check` accepts flag-first
  order, `lock`/`resolve` print one recovery hint, and bare native-callable
  output names resolve against the current directory.
- `test` treats missing operands as domain failures rather than usage errors,
  `--max-steps` uses one closed usage-error range, and failed project summaries
  distinguish `main` from their consistently counted named cases.
- Added a replayable Agent Payment Graph and unified injected-host harness that
  compiles one AgentDefinition into Runtime v1, binds an independently admitted
  Economic Agent Policy, and carries a completed canonical Payment Intent into
  the existing approval/custody/broadcast/reconciliation state machine. The
  graph binds all three semantic digests and grants no model, wallet, signing,
  network, journal, approval, custody, or publication authority.
- Added exact project dependency inputs: scalar Package Manifest projects can
  replay and link a complete project-local Subject-v3 SEMAPRAX closure across
  check, test, run, analysis, and build routes, while generated Native Rust SDK
  packages carry exact Cargo versions/features and deterministic crate
  re-exports. An offline executable consumer now proves that a non-allowlisted
  crate can implement a typed `import rust fn` adapter and return its result
  through a SEMAPRAX export. Both routes remain bounded, authenticated, and
  free of implicit registry or network authority.
- Deepened four existing standard-library packages without widening ambient
  authority: `std.time` rounds durations upward and measures elapsed
  milliseconds, `std.path`
  exposes parent and extension boundaries, `std.data.csv` validates quote
  placement in complete records, and `std.data.toml` locates assignment
  delimiters outside simple quoted keys and comments. Each addition is covered
  by the package examples and conformance cases on every standard-library
  backend.
- Added `std.data.toml` as the fourth executable `portable`-tier package, with
  allocation-free bare-key validation, blank/comment line recognition, and
  first assignment-delimiter location over borrowed bytes. Full keys, values,
  tables, decoding, validation, and encoding remain Missing.
- Added `std.path` as the third executable `portable`-tier package, with
  allocation-free inspection of canonical slash-separated path bytes for
  absoluteness, trailing separators, nonempty segment counts, and filename
  position. Typed values, normalization, traversal policy, safe joining, and
  host-platform conversion remain Missing.
- Added the second executable `portable`-tier package, `std.url`, with ASCII
  scheme and unreserved-byte classification plus percent-triplet validation
  and decoding. The package depends on `std.encoding`; a consumer that names
  only `std.url` receives both bundled sources through deterministic transitive
  closure, with no acquisition authority.
- Added the first executable `test`-tier package, `std.test`, with scalar
  equality predicates and deterministic 0/1 or caller-selected failure status
  helpers for the current Project return-code test model. It is portable and
  compiler-bundled; rich diagnostics, fixtures, property tests, fuzzing, and
  snapshots remain Missing.
- Added the first executable `portable`-tier data-format package,
  `std.data.csv`, with allocation-free single-record field counting that
  respects quoted commas and escaped quotes, plus balanced-quote validation.
  It runs on every standard-library backend and is available through the
  closed compiler-bundled dependency inventory; streaming, typed fields,
  dialects, and writing remain Missing.
- Added the eighth executable `core`-tier package, `std.time`, with
  nonnegative millisecond conversion and decomposition, deadline comparison,
  remaining-duration calculation, and saturating addition. The package is
  effect-free and portable; clock reads, sleeps, timers, and other
  authority-bearing time operations remain explicitly Missing.
- Added the seventh executable `core`-tier package, `std.random`, with a pure
  Park–Miller generator, total seed normalization, bounded deterministic
  advancement, and range sampling. Secure randomness remains unavailable
  without a future explicit capability boundary; the deterministic package
  runs on the interpreter, native C11, and Core Wasm lanes and is included in
  the closed compiler-bundled dependency inventory.
- `semaprax test` names a `test_`-prefixed function that is not a case (it
  takes parameters, does not return `i64`, or has no explicit `@id`) with a
  `note:` line on stderr instead of skipping it silently; the JSON envelope is
  unchanged. The generated `AGENTS.md` now explains the test module and named
  cases, so the scaffold capsule digests change.
- `semaprax project-scaffold --layout tables` emits a new project whose
  `semaprax.toml` uses the extensible `semaprax.manifest.v1` table layout,
  under a new additive capsule schema `semaprax.project-scaffold.v3`
  ([Public Project Scaffold Capsule v3](docs/PROJECT-SCAFFOLD-V3.md)). The
  default (`--layout frozen`) is byte-for-byte the shipped v2 capsule with the
  frozen `semaprax.project.v1` manifest, so no existing scaffold byte or digest
  moves. The calculator's table layout adds a separate core module and imports
  its exported function by stable identity; both layouts lower to the same
  Project v1 contract. `tests/project.rs::scaffold` and `::scaffold_cli` pin it.

- Added the sixth executable `core`-tier package, `std.encoding`, with bounded
  ASCII-byte classification, hexadecimal value conversion, byte-pair decoding,
  lowercase/uppercase hex digit encoding, standard Base64 digit conversion,
  and unpadded four-digit decoding to a 24-bit value. Its contracted examples and
  conformance suite run on the interpreter, native C11, and Core Wasm lanes,
  and package manifests can import the compiler-bundled module at version
  `0.1.0` without acquisition authority.
- Extended `std.bytes` with length-aware suffix matching over borrowed byte
  slices, including empty, exact, proper-suffix, prefix-only, and longer-suffix
  conformance cases on every listed backend.
- Extended `std.text` with exact, length-aware borrowed UTF-8 equality and
  direct empty, Unicode, embedded-NUL, equal, and unequal interpreter,
  native-C11, and Core-Wasm assertions.
- Project manifests can now link the closed compiler-bundled `std.*` inventory
  at version `0.1.0` without cache, network, or acquisition authority. Exact,
  tilde, and caret ranges are checked, transitive standard dependencies are
  expanded deterministically, and one Project can link multiple packages by
  stable identity; ordinary resolved-package builds remain open.
- The Useful Text workspace boundary now links exact non-escaping `borrow str`
  providers across files, enabling the new partial `std.text` package with
  byte-length, emptiness, prefix, and substring operations across interpreter,
  native C11, and Core Wasm conformance lanes.
- The full toolchain's held-parent `new` authority now admits the exact
  six-file library scaffold as well as the calculator, preserving fixed
  inventories, create-new writes, no-replace publication, and post-publication
  authentication.

- `semaprax lock` and `semaprax resolve` accept `[<dir>|semaprax.toml]`,
  resolving directory arguments to `<dir>/semaprax.toml` and defaulting to
  `./semaprax.toml` when omitted, matching `check`, `fmt`, `run`, `test`, and
  `build`. Outside a project without arguments, both commands attach the
  standard missing-manifest guidance hint. `tests/project.rs::project_lock_v1`
  and `tests/project.rs::dependency_resolution_v1` pin the ergonomics.

- Canonical project comments now remain valid inputs to Project semantic-graph
  construction and persisted frontend-cache replay, while the parsed semantic
  program remains comment-free. Project-format and install-guide fixtures use
  native path spelling on every host and explicitly create the required lock
  before executing a freshly formatted project.

- `semaprax lock` gains `--emit-interface` and `--compare-interface
  <baseline.json>`: a fine-grained per-export compatibility for Project v1
  scalar packages. `--emit-interface` prints the scalar WIT interface
  descriptor to store as a baseline; `--compare-interface` diffs the current
  project against it and names exactly which export was added or removed, or had
  its parameter or result type change, exiting nonzero on a breaking change. It
  is purely additive and does not touch the `semaprax.lock` format; the coarse
  `--compare` stays. `tests/project.rs::project_lock_v1` and the
  `scalar_wit_compare` unit tests pin it.

- The `useful-data.v1` byte-data profile admits `requires` and `ensures`
  contracts throughout its function inventory. The Core-Wasm data emitter
  walks contracts with bodies and lets a false contract publish status 9 or
  10 through the data status global, the generated facade already maps those
  to `SemapraxDataError` in the `semaprax.contract.v1` domain, and the npm
  semantic recipe renders contract lines so replay binds them byte for byte.
  Functions with effects are still rejected. `std.bytes` ships on the profile
  with byte conversion, guarded indexing, search, counting, ASCII
  classification, equality and prefix tests, and endian reads, all
  contracted and run on every lane; the catalogs are regenerated.
- `semaprax test` runs every `fn test_<name>() -> i64` of the manifest-declared
  test module as a named case after `main`, each with its own step budget, and
  names each failing case with its outcome (`failed
  calculator.tests.test_add: returned 2`) followed by `project tests failed: K
  of N in <module>` and a `help` line; a failing `main` is reported the same
  way instead of the bare `project tests failed with result N`. The
  `semaprax.project-execution.v1` test envelope gains an always-present
  additive `cases` array under the unchanged schema string and payload-digest
  domain, and `project::verify_execution_envelope` verifies it. Entry envelopes
  and the passing-test line without cases are unchanged.
  [Project Test Cases v1](docs/PROJECT-TEST-CASES-V1.md) owns the rule and
  `tests/project.rs::developer_loop` pins it.

- A violated `requires` or `ensures` under `semaprax run` or `semaprax test`
  now names the failing function's stable id, the clause kind and source text,
  and the call's argument values, both as two indented lines after the
  unchanged language-status line and as an additive `failure` member of the
  `language_failure` outcome. The interpreter records the detail at the failing
  frame (`src/interpreter/failure_detail.rs`); the status object, cleanup, and
  exit status are untouched, and the native path is unchanged. The legacy
  resolved-entry evaluator moved verbatim into `src/interpreter/resolved_case.rs`
  so a named function can be evaluated without being the entrypoint.

- `semaprax check` on a project whose `use` names a module no listed source
  declares keeps `SPX-G172` and its message and adds a `help` line: it names
  the unlisted `.spx` file that declares the module and the `sources` key in
  `semaprax.toml`, or says that no listed file declares the module. The hint is
  added by the project loader in `src/project/source_hint.rs`, so human and
  JSON diagnostics agree; [Project Manifest v1](docs/PROJECT-MANIFEST-V1.md)
  owns the rule and `tests/project_cli_v1.rs` pins it.
- `scripts/quality.sh changed` routes CLI and editor changes narrowly. Paths
  under `src/cli/` and `src/bin/`, plus `src/cli_driver.rs` and
  `src/main.rs`, classify as `cli-surface` and append a `test-cli` gate that
  runs the CLI harnesses of the standalone package and the full toolchain;
  paths under `editors/` classify as `editor-adapter` and append `test-editor`,
  which runs the extension's `node --test` suite and the documentation
  harness. Both follow the fixed `changed` gates in one order, and the
  executor rejects a repeated or reordered surface gate. Other paths route as
  before, `full`'s gate list is unchanged, and the plan schema stays
  `semaprax.quality-route.v2`; `tests/quality_routing.rs` pins the routes and
  the executor's dispatch.

- `AGENTS.md` forbids pointing a worktree's Cargo `target-dir` at another
  worktree or at any path a different checkout's tests depend on, and the
  development guide gives the private `CARGO_TARGET_DIR`,
  `CARGO_INCREMENTAL=0`, and `CARGO_PROFILE_TEST_DEBUG=0` setup with the disk
  a full gate needs.

- The VS Code extension checks on save. Saving a `.spx` file or
  `semaprax.toml` runs the user-selected `semaprax.compilerPath` binary as
  `check <nearest semaprax.toml or file> --json`, maps each JSON diagnostic to
  an editor diagnostic (`code: message` plus the help on a new line, range
  from the reported line and column), and clears entries the re-check no
  longer reports. `SEMAPRAX: Check Project` runs the same check explicitly and
  names the setting to fill when none is set; the machine setting
  `semaprax.checkOnSave` (default `true`) turns the save trigger off. The
  child is spawned without a shell, capped at 4 MiB of output and 30 seconds,
  and writes nothing. Activation adds `onLanguage:semaprax` and the new
  command; `editors/vscode/diagnostics.js` holds the pure logic and
  `test/diagnostics.test.js` covers it.
- The `SPX-J121` build rejection for a manifest with `[dependencies]` now points
  at `semaprax resolve --write` to resolve and pin the dependency graph, instead
  of claiming no resolution route exists; only a build that links resolved
  dependencies is still unimplemented. The agent quick reference gains a short
  locking-and-dependencies note covering `lock` and `resolve`.

- `semaprax resolve` gains `--write` and `--verify`: `--write` pins the
  resolution evidence to `semaprax.resolution-<target>.json` beside the
  manifest, and `--verify` re-resolves and confirms that pin still holds byte
  for byte, failing closed with `SPX-J126` when the cache no longer produces the
  recorded selection. Because resolution is deterministic the pin is a stable
  per-target dependency lockfile a CI job can check.
  `tests/project.rs::dependency_resolution_v1` pins it.

- `semaprax lock <manifest> --compare <baseline.lock>` classifies a project's
  current interface against a baseline `semaprax.lock` and prints a
  `semaprax.project-lock-compatibility.v1` verdict, exiting nonzero on a
  breaking change so a CI gate fails. A removed export, a widened required
  capability, a removed target, a changed package name or contract, or a
  changed interface descriptor digest with the same export set are breaking; an
  added export, a narrowed capability, an added target are not; a pure display
  rename or a version-only change is not. It is a coarse project-level
  counterpart to the offline Compatibility Evidence; `tests/project.rs::project_lock_v1`
  pins it.

- `semaprax resolve <manifest> --target <native64|wasm32> --cache <dir>`
  resolves a project's `[dependencies]` against a local content-addressed cache
  of Subject-v3 envelopes and prints the offline resolver's evidence
  ([Project Dependency Resolution v1](docs/PROJECT-DEPENDENCY-RESOLUTION-V1.md)).
  It selects one version per package that satisfies the manifest ranges and
  their transitive requirements, deterministically and per target, reading the
  cache as an explicit effect with no registry, acquisition, or build. Cache
  files are named by their subject digest, so a misfiled subject is rejected;
  `SPX-J126` covers missing dependencies, a target outside the matrix, and
  cache faults. Manifest dependency names are now dotted lowercase package
  identities matching the resolver, so `examples.meaning` is admitted;
  `tests/project.rs::dependency_resolution_v1` is the gate.

- Cross-platform CI now preserves the exact verifier hint while accepting
  native line endings in CLI help, and deep standalone-String Wasm planning
  uses narrow recursive walkers so the contracted nesting depth fits the
  default macOS test stack. Supply-chain command dispatch also moved into its
  audited submodule to restore the CLI driver's source-size budget.

- The help catalog test's dispatcher inventory lists the `lock` command that
  landed with the deterministic `semaprax.lock`, so the catalog and dispatcher
  closure check passes again in both executables.

- `semaprax help library` prints the generated standard-library catalog, the
  fourth `help` shape beside `help language`, so an installed compiler lists
  every `std.*` function and contract offline.
- Project-shape rejections now carry their fix: a Project v1 manifest whose six
  lines are missing, extra, or unterminated lists the exact lines in order, an
  `entry` that names a module without `main` explains the `entry` key, and an
  unknown function with no near name shows the `use function @id(…) from
  module as name;` import line. `tests/project/manifest_hints.rs` pins the
  manifest and CLI cases.
- `semaprax fmt` accepts a project directory or `semaprax.toml`, like `check`,
  `run`, `test`, and `build`: it formats every `sources` entry in manifest
  order through the comment-preserving projection, parses every file before
  writing any, and with `--check` prints one `<path> is not canonically
  formatted` line per drifting file. Previously `fmt .` failed with `cannot
  read .: Is a directory`. `tests/projections/fmt_comments.rs` and
  `tests/project_cli_v1.rs` pin it.

- `semaprax new --template library` creates the scaffold's library template
  in the standalone compiler; the success line is now `created <template>
  project <destination>`, and an unknown template is rejected with `expected
  calculator or library`. The full toolchain's `new` still publishes only the
  calculator inventory and refuses `library` with a message naming the
  standalone route. `tests/project/new_cli.rs` pins the library project's
  bytes and that it checks, tests, runs, and is canonical.

- `semaprax patch`, `patch-with-evidence`, and `patch-with-evidence-v2` keep
  the file's `//` comments: the patched candidate is parsed with its comments
  and rendered through the same projection as `fmt`, so a comment above a
  renamed function stays above it and the patched file passes `fmt --check`.
  Graph revisions and evidence digests are unchanged. [Canonical comments
  v1](docs/CANONICAL-COMMENTS-V1.md) lists the preserved routes;
  `tests/semantic/patch.rs` pins the regression.

- `semaprax lock <manifest>` renders the deterministic `semaprax.lock` beside a
  project ([Project Lock v1](docs/PROJECT-LOCK-V1.md)): the canonical manifest
  and its contract, the project revision as the program root, every source
  file's revision and digest, the retained interface descriptor digest, the
  declared target matrix, required capabilities, the compiler, and the
  resolution policy. `--write` persists it atomically and `--verify` re-renders
  and compares bytes, failing closed with `SPX-J123` when a source, manifest,
  or compiler drifts and naming the drifted fields. Like every package
  operation the lock is explicit and never touched by `check`;
  `tests/project.rs::project_lock_v1` is the gate.

- `semaprax fmt` keeps `//` comments. The lexer records each comment's
  position, and the canonical formatter prints it above the item it preceded
  or right after the item it followed, at that item's depth; formatting is
  idempotent and a comment-free file formats to the same bytes as before.
  Only `fmt` restores comments; `patch` and other rewriting transactions still
  emit comment-free text. [Canonical comments v1](docs/CANONICAL-COMMENTS-V1.md)
  owns the placement rules, `src/format/comments.rs` and
  `tests/projections/fmt_comments.rs` pin them, and the formatter's capacity
  accounting moved verbatim into `src/format/capacity.rs`.

- Every generated project now carries an `AGENTS.md`: the commands to check,
  test, run, format, and build it, and the rules that differ from other
  languages, written for coding agents and people alike. The scaffold capsule
  becomes `semaprax.project-scaffold.v2` with five files and a new digest
  domain, the generated `README.md` points at `AGENTS.md` and uses directory
  operands, and both `new` routes publish the same five files. The library
  template gains the same file. The `_v1` API names are unchanged; the schema
  string and digest domain are v2.
  [Public Project Scaffold Capsule v2](docs/PROJECT-SCAFFOLD-V2.md) owns the
  contract.

- `semaprax new <destination>` now works on the standalone compiler. It
  derives the same calculator template as the full toolchain, refuses anything
  but a fresh destination under an existing real directory, writes every file
  with create-new semantics, reads the files back, authenticates the project,
  and prints the same success line. The full toolchain keeps its held-parent
  staged publication; [Standalone project creation v1](docs/NEW-PROJECT-STANDALONE-V1.md)
  owns the bounded route and its non-claims, `tests/project/new_cli.rs` pins
  it, and the install guide, quickstart, and README no longer require the
  full toolchain to create a project.
- `semaprax.toml` gains one extensible table layout, `semaprax.manifest.v1`
  ([Package Manifest v1](docs/PACKAGE-MANIFEST-V1.md)): `[package]`,
  `[modules]`, `[exports]`, `[command]`, `[capabilities]`, `[dependencies]`,
  and `[targets]` tables lower onto the frozen Project v1-v11 profile
  contracts, so every project route, descriptor, and generated artifact is
  unchanged and only the manifest bytes differ. Reserved and unknown tables or
  keys reject with `SPX-J120`, a declared dependency fails every build closed
  with `SPX-J121`, a build target outside `[targets] matrix` rejects with
  `SPX-J122`, and a non-canonical manifest names its first differing line.
  The frozen layouts remain admitted byte-for-byte;
  `tests/project.rs::package_manifest_v1` is the gate.

- The standard-library contract and the agent quick reference explain how a
  Project consumes a `std.*` module today, by vendoring its library file and
  importing by `@id`; the gate vendors every package into a fresh project and
  runs its examples and conformance there.

- `std.num` gains checked `pow`, `isqrt`, `digit_count`, `is_power_of_two`,
  `log2_floor`, and `log10_floor`, each with contracts and conformance checks
  on every lane; the catalogs are regenerated.

- `semaprax project-scaffold --template library` prints a library package in
  the standard-library shape: `src/lib.spx` with one contracted function,
  `src/examples.spx` as the entry, and `src/tests.spx` as the conformance
  suite, all checked and tested at derivation and replayable only as the
  library template. The calculator capsule bytes are unchanged, and the
  private `new` still admits only the calculator inventory.

- Added the standard-library contract, [Standard Library v1](docs/STANDARD-LIBRARY-V1.md),
  and its first `core`-tier packages under `std/`: `std.core` (ordering as
  `-1`/`0`/`1`, extrema, clamping, range membership, `bool` conversions and
  connectives), `std.num` (sign, absolute value, parity, Euclidean division and
  remainder, greatest common divisor), and `std.num.overflow` (overflow
  predicates and wrapping and saturating arithmetic). Each package is a
  Project whose entry is its examples module and whose test module is its
  conformance suite; `tests/project.rs::standard_library` runs both on the
  interpreter, native C11 at O0/O2, and Core Wasm under Node, checks
  identities and conformance coverage, and generates the human
  [catalog](docs/STANDARD-LIBRARY-CATALOG.md) and `std/catalog.json`.

- The Workspace Semantic Graph builder pre-bound now charges structural bytes,
  string contents, and per-shape identity slots separately instead of the
  `Try` and string rates for every node. The 16 MiB budget and every reported
  field are unchanged, but `used_builder_bytes` values move, so the frozen
  known-answer digests in the workspace change, operations, structural-change,
  and analysis tests, the workspace CLI harness, and the browser fixture's
  `project_graph_digest` answers were re-pinned. Before the split a 4.9 KiB
  module of twenty scalar functions was rejected with `SPX-G171`; the `std/`
  packages are the regression.

- The workspace CLI tests that assert exact command usages now read them from
  `semaprax help all`, the exhaustive catalog, instead of the guided one-screen
  `--help` page that replaced it.
- `check`, `run`, `test`, and `build` invoked with no input outside a project
  now attach a hint to the unchanged `SPX-J102` missing-manifest diagnostic
  naming the three admitted inputs: a `.spx` file, a project directory, or
  running from inside a project. An explicitly named manifest is unchanged.

- `semaprax help language` prints the compiler-checked agent quick reference
  byte for byte from the installed binary, so an agent or developer without the
  source checkout can read the admitted shapes, the diagnostics foreign habits
  trigger, and their fixes offline. Both help harnesses pin the bytes and the
  guided page lists the form.

- The VS Code extension now contributes the `.spx` language declaratively:
  a TextMate grammar and language configuration give highlighting, `//`
  comment toggling, bracket matching, and auto-closing pairs without starting a
  session or running code. The documentation gate checks that the grammar
  names every keyword the parser recognises and every literal suffix.

- Checking one module of a multi-file project on its own now explains the
  next step: `SPX-G172` (the module imports other modules) and `SPX-T105`
  (the module has no `main`) keep their codes and messages and gain a hint
  naming `semaprax check <project-dir>`.

- `check`, `run`, `test`, and `build` accept a project directory as their
  positional operand and select the `semaprax.toml` inside it, so
  `semaprax check examples/calculator-project` and `semaprax run .` work
  without naming the manifest. Inert `.` components are removed before the
  manifest is authenticated; `--manifest-path` is still taken literally, and a
  directory without a manifest reports the ordinary `SPX-J102` for that path
  instead of an unreadable directory. Scoped help and the catalog show `<dir>`.

- A source file that does not start with its `module` line now carries a fix
  hint under the unchanged `SPX-P104` ``expected `module` `` diagnostic,
  naming the `module dotted.name;` header a pasted or truncated file is
  missing.

- `semaprax --help`, `help`, `-h`, and the empty invocation now print a guided
  one-screen overview: the commands for writing, checking, running, inspecting,
  and changing programs, grouped by task with a one-line purpose each, bounded
  to 2048 bytes and filtered by the executable's capability class. The former
  7 KB exhaustive page moved to the new `semaprax help all` form with its bytes
  otherwise unchanged; scoped help, typo guidance, and recovery hints are
  unchanged. [Guided CLI Help v4](docs/CLI-HELP-V4.md) owns the contract and
  the standalone and full-toolchain help harnesses pin it.
- A borrowed view taken directly from a string literal, an array literal, or a
  call result (`str_as_bytes("hi")`, `array_as_slice([1u8])`) now names the
  `let` binding step in its `SPX-T266` help, and the README routes coding agents
  to the agent quick reference.

- More first-attempt habits now carry their fix: `struct`/`enum`/`pub`/`const`
  declarations, a missing trailing `,` after the last field or match arm,
  `x += 1`, a missing `->` result type or a `()` unit type, an uninitialised
  `let`, `=` in an `if` condition, `a[0]` indexing, `Some(1)`/`None` shorthand,
  a method call on a `string`, byte, record, or variant value, and foreign type
  names such as `String`, `int`, `double`, `boolean`, or `Vec`. Codes and
  messages are unchanged; `tests/language/foreign_syntax_hints.rs` and
  `tests/language/verifier_hints.rs` pin each case. Type syntax parsing moved
  verbatim into `src/parser/types.rs` to keep the grammar root under budget.

- An owned `string` or byte value passed to a user function's `borrow str` or
  `borrow Slice<u8>` parameter now names the view conversion in its `SPX-T205`
  help, the parser's expression-statement hint shows the admitted `let _ = …;`
  discard, and the agent quick reference explains that a failing project test
  reports only its return value.

- Verifier diagnostics now carry fix hints for the type-level habits an agent
  brings from other languages: an unknown function names the nearest declared
  or compiler-owned function (`did you mean `string_len`?`) or, for the
  print family, the one admitted output route; a generic call or generic type
  without explicit type arguments shows the `id<i64>(…)` and
  `Option<i64>::Some { value: … }` shapes; an unsuffixed integer literal against
  a `usize`, `i32`, or `u8` operand names the suffix to write; and an owned
  `string` handed to `str_as_bytes`, a byte operation, or `stdout_write` names
  the `string_as_str`/`str_as_bytes` conversion. Codes, messages, and spans are
  unchanged, and the iterative verifier and the test-only oracle share the
  helpers in `src/source_verify/hints.rs`; `tests/language/verifier_hints.rs`
  pins each case and the no-hint baselines.
- Fixed the stale descendant expectation in
  `tests/language/generic_records.rs`. Admitting concrete generic owned
  variants made `Maybe<Bytes>` a legal standalone owned value, so the
  descendant of `own Box<Maybe<Bytes>>` stopped reporting `SPX-T268` on its
  own. The shape itself stayed closed throughout - the record carrier reports
  `SPX-T223` in source verification and resolved-HIR classification returns
  `OutsideProfile`, matching the identical case already pinned in
  `tests/owned_data/nested_generic_owned_record_frontend_hir.rs` - so no
  admission changed. The test now asserts carrier closure, pins the standalone
  variant admission that explains the descendant's silence, and adds two
  descendant cases that must still report `SPX-T268`: a variant without a
  persistent `@id` under the same carrier, and an admitted owned variant stored
  as a declared record field.

## Earlier releases

The detailed 0.3.5, 0.2.0, and 0.1.0 history is preserved in the [changelog archive](docs/CHANGELOG-ARCHIVE.md).

- R20 private actual Step successor: fixed same-hold cleanup/transfer/Transition ACKs, actual ordered release receipts and compiler-empty Complete origin; cumulative/public/terminal/recovery acceptance remains pending.

- Authored additive Wasm Text Toolkit v1 with checked pure text operations,
  borrowed String conversion, numeric conversion/comparison, owned String
  variant transport/matching, explicit file-read provider authority, and a
  digest-bound standalone Web route. Combined executable gates remain pending.

- OPT #750: remaining retained byte-helper and finite scratch proof walkers use saved borrowed cursors with actual enlarged scratch reservations; independent order/work/depth and allocator-layout regressions are authored, not yet executed.

- Source native-container flag discovery compares the exact native import result kinds directly, retaining the original owned-Type constructor as an independent control and removing its discarded temporary backing. Source-only pending focused qualification.

- Restore the originally pinned legacy scaffold guide introduction; keep current
  bounded route guidance in capsule v8. No legacy digest or limit was updated.

- Avoid repeated final-HIR lifecycle collection for successful exact zero-argument
  declarations within one function's growing effect obligations. Preserve complete
  prior receivers and generic collection; allocation-through-Drop, exact-short,
  diagnostic and repeated-call controls are authored. Application fit under the
  unchanged graph cap remains pending focused qualification.

- Avoid authored cache-key spare directory backing for imported projections on
  the actual uncached resolved-core route. Retain complete cache receiving owners
  and full old oracle assertions. Constructor/Drop and full semantic controls are
  authored; the independent recursive full-receiver funding deficit remains open.

- Replace iterative variant-match coverage tree constructors with sorted borrowed
  case backing and prepaid speculative Or checkpoints. Preserve complete old
  coverage/dispatch controls, diagnostic bytes and all limits; physical Drop,
  exact-short and full receiver controls are authored pending focused execution.

- Prepay ordinary replay DAG destruction frontiers and checked structural bounds
  before node publication, retaining the original destructor and an independent
  old receiver. Construction and release work share the existing replay budget.
  Legacy refusal destruction remains a documented compatibility boundary;
  allocation, weak-reference and cross-ledger qualification is pending.

Source-only successor: scoped Vec field reads retain their authored explicit
lookup or row-derived form so checked previous-row lookups compose with a
whole-root record traversal freeze. Row indices and source replay remain
strict; Graph v85/current checked cache v11 and focused hostile/backend owners
are authored. Qualification is pending; Catalog corpus and limits are unchanged.

- Add affine typed filesystem change/structural/operations reporting routes,
  retaining selected replay report ownership through preparation and unlock;
  preserve complete original Vec routes and unlock diagnostic precedence.

- Source-only #781 successor: carry selected-local Session entry, membership and
  profile refusals as prepaid static data while preserving complete legacy Owned
  receivers, first receipt/stage and pending full-layout/physical/work controls.

- Source-only #827 Legacy successor: preserve complete old nominal validation,
  then share explicitly unfunded immutable payloads with isolated iterative COW;
  keep paid provenance and funded mutation guards separate. Qualification pending.

- Source-only #816 successor: reuse complete independent status-source case
  proof in ordinary arithmetic receiving, preserving full direct receivers,
  exact held invocation membership and pending whole-Drop/refusal controls.

- Source-only #827 Legacy final-link successor retains exact checked case-field
  coordinates without promoting unfunded storage; complete immediate prior
  finalizer, mutation, Owned baseline and iterative Drop controls await the
  next combined qualification.

- Source-only #831 keeps singleton weighted successor targets inline, promoting
  only on a distinct second child after full payment. Complete prior receiver
  and new algebra/physical/work/authority controls await combined execution;
  no cap changes or application recovery claim.

- Reuse the complete immutable closure for one unit-weight canonical input, preserving every work debit and full successor check while paying receiving metadata and retaining the entire previous producer.

- Source-only #854 adds prepaid canonical state/signature arenas and borrowed signature hits, with complete independent immediate-parent receivers and explicit unfavorable tiny/unique-wide cases. Runtime qualification and application effects remain pending.

- The private #854 receiving successor explicitly admits both inner arena Vec header constructions and query/traversal borrow receiver pairs; generic search/mutation roles carry no numeric removed-layout credit. Earlier source checkpoints and all original physical assertions remain preserved.

- Source-only #781 certificate receiving: preserve complete original receivers,
  add closed static refusals and real same-ledger primitive banks, and remove
  dead Deferred slots from seven read-only scalar entry scopes. Actual runtime
  gates remain pending; transitive owned-Diagnostic residuals remain open.

- Source-only #781 boundary admission and selected chain receiving: preserve
  complete prior algorithms, lexical callback/order semantics, and explicit
  unmigrated Diagnostic children. Four runtime owners remain unexecuted.

- Correct the compact HIR residual receiving frontier (#855): replace owned
  `try_new(Type)` forwarding with admission before lexical Box construction,
  preserve original Type producer/error order and parser-independent fixtures,
  and retain complete Main models/cache controls. Source-only; no new executable
  qualification or measured saving is claimed.

- Source-only #781 selected type/drop closure: remove nested query/formatter
  forwarding through lexical receiving in the existing certificate permit,
  retain full prior algorithms and ordinary dynamic fallback, and add four
  unexecuted whole-query/certificate controls. Remaining #781 families stay open.

- Join source-only selected receiving, canonical arenas, fixed JSON transport and Main residual construction with independent complete historical views. Original fixtures and guards remain; memory, cost and application outcomes await the next qualification.

- OPT850 next source component removes actual optional-presence transport from
  the production ordinary directory factory, retaining its full preceding
  receiver, get/auth/work behavior and original callable/phase gates. Actual
  focused qualification and graph-pin phases remain pending; no admission or
  measured saving is claimed.

- OPT798 next source transport keeps complete live Rust audit inputs compiled
  as separate pieces and joins only inside existing unmeasured integration
  source/layout audits. No production behavior, gate or memory benefit claim.

- Source-only #781 path boundary/finalizer and borrowed-chain tranche: direct per-error-policy implementations retain complete prior algorithms and diagnostic order; closed semantic atoms use actual same-ledger child/node receiving. Earlier receiving refusal frontiers are explicit. Three focused owners remain unexecuted; raw inventory/schema/dynamic descendants keep #781 open.

- Source-only #854 acceptance controls now retain independently built equivalent automata, real signature hit/miss and node counts, sticky/foreign/restored-owner checks and complete Drop; all focused outcomes remain unexecuted.

- Reconcile Maina3 vector reuse through a paid lexical first-work frontier;
  preserve independent Main vector controls, ownership-leaf cloning and
  artifact-free CI. Source-only qualification and actual cost remain pending.
- Acquire imported owned-function backing once at the first real owned payload,
  preserving the original checked bound and paying both actual method borrows.
- Add typed raw-inventory refusals at genuine primitive failure sites and transfer
  only sealed budget failures through the same paid ledger. Preserve the complete
  original callback/builder; schema and supplemental families remain open.

- Source-authored #765 invocation-paid private-authority roots backing leases
  rebuild logical roots/work on every complete caller, retain exclusive cleanup
  guards through consumer use, and preserve independent full old receivers.
  Zero/exact/short/floor/sticky/foreign/Drop/parity controls await qualification;
  no measured savings or application admission is claimed.

- Source-only OPT831 follow-up: empty canonical signatures omit actual borrowed
  child-query and Zip receivers, retaining the full immediate d962 receiver,
  unchanged strict paid gate and all wider-case controls. Qualification pending.

- Private OPT847 retained-wrapper rename source tranche: lend provider payloads through paid stable presentation cells, verifier/HIR receivers and typed specialization refusal; invariant and unsupported shapes retain owning production. Focused compile/runtime qualification and independent frozen-engine execution remain pending.
- Fix missing-row delegation in the layered CI source reader, retaining the complete frozen legacy inventory and rejecting altered inputs.
